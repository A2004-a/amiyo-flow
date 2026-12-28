//! In-process whisper.cpp engine (Metal-accelerated), compiled into the macOS app.
//! Needs no Python, Homebrew or external binary, and never touches the network.

use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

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

pub fn transcribe(
    model_path: &Path,
    wav_bytes: &[u8],
    language: Option<&str>,
    prompt: Option<&str>,
) -> Result<String, String> {
    let mut samples = super::decode_wav(wav_bytes)?;
    let sound = super::invented::examine(&samples);
    if samples.len() < MIN_SAMPLES {
        samples.resize(MIN_SAMPLES, 0.0);
    }

    let mut guard = MODEL.lock();
    ensure_loaded(&mut guard, model_path)?;
    let context = &guard.as_ref().ok_or("Speech model is not loaded")?.context;
    let mut state = context
        .create_state()
        .map_err(|e| format!("Could not start speech engine: {}", e))?;

    let language = match language.map(str::trim) {
        // English-only models cannot detect or decode other languages.
        _ if !context.is_multilingual() => "en",
        None | Some("") | Some("auto") => "auto",
        Some(code) => code,
    };
    let prompt = prompt.map(str::trim).unwrap_or_default();
    let end_of_text = context.token_eot();

    let mut best = listen(&mut state, &samples, language, prompt, false, end_of_text)?;
    let unsure = best.confidence < UNSURE;
    // When the engine is unsure, listen again in a different way and keep the most confident result.
    // On 600 new test recordings this removed one wrong word in six. It happens for about one
    // sentence in eleven. Silence stays silent, and long recordings are not repeated.
    if !best.text.is_empty() && unsure && samples.len() <= MAX_REPEAT_SAMPLES {
        // Without the user's words: in noise, names in the hint can replace what was really said
        let neutral = if language == "en" { NEUTRAL_PROMPT } else { "" };
        let mut delayed = vec![0.0; 4_800];
        delayed.extend_from_slice(&samples);
        best = best.or_better(listen(&mut state, &delayed, language, neutral, true, end_of_text));

        if best.confidence < UNSURE {
            let mut no_rumble = vec![0.0; 1_600];
            no_rumble.extend_from_slice(&samples);
            crate::audio::apply_biquad_highpass(&mut no_rumble, 16_000, 150.0);
            best = best.or_better(listen(&mut state, &no_rumble, language, prompt, true, end_of_text));
        }
    }
    if sound.did_not_say(&best.text, Some(best.confidence)) {
        return Ok(String::new());
    }
    // Steady hum and distant voices sound "voiced" too, but a listen without any hint then hears
    // nothing or something else. Of 600 real sentences all shared more than a fifth of their words.
    let circles = super::invented::goes_in_circles(&best.text);
    if !best.text.is_empty() && (sound.little_voice || circles || unsure || super::invented::sounds_familiar(&best.text)) {
        let mut later = vec![0.0; 6_400];
        later.extend_from_slice(&samples);
        let again = listen(&mut state, &later, language, "", false, end_of_text)?;
        let needed = if sound.little_voice || circles { 0.5 } else { 0.2 };
        if super::invented::shared_words(&best.text, &again.text) < needed {
            return Ok(String::new());
        }
    }
    Ok(best.text)
}

/// Average log-probability per word piece below which a result is worth checking again.
const UNSURE: f32 = -0.2;
const MAX_REPEAT_SAMPLES: usize = 16_000 * 30;
const NEUTRAL_PROMPT: &str = "Okay, so I was talking about it, and then we moved on.";

struct Heard {
    text: String,
    confidence: f32,
}

impl Heard {
    /// A second try that failed or heard nothing never replaces a usable result.
    fn or_better(self, other: Result<Heard, String>) -> Heard {
        match other {
            Ok(o) if !o.text.is_empty() && o.confidence > self.confidence => o,
            _ => self,
        }
    }
}

fn listen(
    state: &mut WhisperState,
    samples: &[f32],
    language: &str,
    prompt: &str,
    thorough: bool,
    end_of_text: i32,
) -> Result<Heard, String> {
    // Measured in `examples/accuracy.rs`: beam search for every sentence is slower with no reliable
    // gain, and shortening `audio_ctx` is faster but some lengths made one word in four wrong.
    let mut params = FullParams::new(if thorough {
        SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 }
    } else {
        SamplingStrategy::Greedy { best_of: 1 }
    });
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 6);
    params.set_n_threads(threads as i32);
    params.set_language(Some(language));
    if !prompt.is_empty() {
        // A NUL byte would panic inside whisper-rs.
        params.set_initial_prompt(&prompt.replace('\0', " "));
    }
    params.set_no_context(true);
    params.set_suppress_blank(true);
    params.set_suppress_nst(true);
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);

    state
        .full(params, samples)
        .map_err(|e| format!("Transcription failed: {}", e))?;

    let (mut text, mut total, mut pieces) = (String::new(), 0.0f32, 0u32);
    for segment in state.as_iter() {
        if segment.no_speech_probability() > 0.8 {
            continue;
        }
        if let Ok(part) = segment.to_str_lossy() {
            text.push_str(&part);
        }
        for token in (0..segment.n_tokens()).filter_map(|i| segment.get_token(i)) {
            if token.token_id() < end_of_text {
                total += token.token_probability().max(1e-6).ln();
                pieces += 1;
            }
        }
    }
    Ok(Heard {
        text: super::strip_non_speech_markers(&text),
        confidence: if pieces == 0 { f32::MIN } else { total / pieces as f32 },
    })
}

#[cfg(test)]
mod tests {
    use super::Heard;

    #[test]
    fn a_second_try_only_wins_with_real_and_more_certain_text() {
        let heard = |text: &str, confidence| Heard { text: text.into(), confidence };
        let pick = |other| heard("first", -0.5).or_better(other).text;
        assert_eq!(pick(Ok(heard("second", -0.1))), "second");
        assert_eq!(pick(Ok(heard("second", -0.9))), "first");
        assert_eq!(pick(Ok(heard("", 0.0))), "first");
        assert_eq!(pick(Err("failed".into())), "first");
    }
}
