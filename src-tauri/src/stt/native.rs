//! In-process whisper.cpp engine (Metal-accelerated), compiled into the macOS app.
//! Needs no Python, Homebrew or external binary, and never touches the network.

use parking_lot::Mutex;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

struct LoadedModel {
    path: PathBuf,
    context: WhisperContext,
}

/// The model stays loaded between dictations so only the first one pays the load cost.
static MODEL: Mutex<Option<LoadedModel>> = Mutex::new(None);

/// whisper.cpp rejects very short clips, so pad them with silence to just over a second.
const MIN_SAMPLES: usize = 16_000 + 1_600;

extern "C" {
    fn atexit(callback: extern "C" fn()) -> i32;
    fn _exit(status: i32) -> !;
}

/// ggml aborts the process if its Metal device is torn down while a model is still loaded, which
/// would make every normal quit look like a crash. Runs before ggml's own exit handlers.
extern "C" fn unload_at_exit() {
    match MODEL.try_lock_for(std::time::Duration::from_secs(2)) {
        Some(mut slot) => *slot = None,
        // Still transcribing: skip the remaining handlers instead of aborting.
        None => unsafe { _exit(0) },
    }
}

fn ensure_loaded(slot: &mut Option<LoadedModel>, model_path: &Path) -> Result<(), String> {
    if slot.as_ref().is_some_and(|m| m.path == model_path) {
        return Ok(());
    }
    // Free the previous model before loading the next one to keep peak memory low.
    *slot = None;

    static QUIET_LOGS: std::sync::Once = std::sync::Once::new();
    QUIET_LOGS.call_once(whisper_rs::install_logging_hooks);

    // Flash attention: about 15% faster with no loss of accuracy in `examples/accuracy.rs`
    let options = WhisperContextParameters {
        flash_attn: true,
        ..Default::default()
    };
    let context = WhisperContext::new_with_params(model_path, options)
        .map_err(|e| format!("Could not load speech model {}: {}", model_path.display(), e))?;
    *slot = Some(LoadedModel {
        path: model_path.to_path_buf(),
        context,
    });
    // Handlers run newest first, so register only after ggml has set up its own.
    static EXIT_HOOK: std::sync::Once = std::sync::Once::new();
    EXIT_HOOK.call_once(|| unsafe {
        atexit(unload_at_exit);
    });
    Ok(())
}

/// Loads the model ahead of time (called while the user is still speaking).
pub fn warmup(model_path: &Path) -> Result<(), String> {
    ensure_loaded(&mut MODEL.lock(), model_path)
}

fn decode_wav(wav_bytes: &[u8]) -> Result<Vec<f32>, String> {
    let mut reader =
        hound::WavReader::new(Cursor::new(wav_bytes)).map_err(|e| format!("Invalid audio: {}", e))?;
    let spec = reader.spec();
    if spec.sample_rate != 16_000 || spec.channels != 1 || spec.bits_per_sample != 16 {
        return Err(format!("Expected 16 kHz mono 16-bit audio, got {:?}", spec));
    }
    reader
        .samples::<i16>()
        .map(|s| s.map(|v| v as f32 / 32768.0).map_err(|e| format!("Invalid audio: {}", e)))
        .collect()
}

pub fn transcribe(
    model_path: &Path,
    wav_bytes: &[u8],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Result<String, String> {
    let mut samples = decode_wav(wav_bytes)?;
    if samples.len() < MIN_SAMPLES {
        samples.resize(MIN_SAMPLES, 0.0);
    }

    let mut guard = MODEL.lock();
    ensure_loaded(&mut guard, model_path)?;
    let context = &guard.as_ref().ok_or("Speech model is not loaded")?.context;
    let mut state = context
        .create_state()
        .map_err(|e| format!("Could not start speech engine: {}", e))?;

    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 6);
    params.set_n_threads(threads as i32);
    let language = match language.map(str::trim) {
        // English-only models cannot detect or decode other languages.
        _ if !context.is_multilingual() => "en",
        None | Some("") | Some("auto") => "auto",
        Some(code) => code,
    };
    params.set_language(Some(language));
    if let Some(p) = prompt.map(str::trim).filter(|p| !p.is_empty()) {
        // A NUL byte would panic inside whisper-rs.
        params.set_initial_prompt(&p.replace('\0', " "));
    }
    params.set_no_context(true);
    params.set_suppress_blank(true);
    params.set_suppress_nst(true);
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);

    state
        .full(params, &samples)
        .map_err(|e| format!("Transcription failed: {}", e))?;

    let mut text = String::new();
    for segment in state.as_iter() {
        if segment.no_speech_probability() > 0.8 {
            continue;
        }
        if let Ok(part) = segment.to_str_lossy() {
            text.push_str(&part);
        }
    }
    Ok(super::strip_non_speech_markers(&text))
}
