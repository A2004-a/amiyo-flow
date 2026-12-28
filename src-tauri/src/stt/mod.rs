// Local On-Device Speech Recognition Engine (whisper.cpp architecture)
// Operates 100% locally with ZERO external network calls during transcription.

mod invented;
#[cfg(target_os = "macos")]
pub mod native;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct SttWorker {
    _child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Drop for SttWorker {
    fn drop(&mut self) {
        let _ = self._child.kill();
    }
}

static WARM_WORKER: Mutex<Option<SttWorker>> = Mutex::new(None);
static CACHED_PYTHON: Mutex<Option<(std::time::Instant, Option<PathBuf>)>> = Mutex::new(None);
static CACHED_WHISPER_CLI: Mutex<Option<(std::time::Instant, Option<PathBuf>)>> = Mutex::new(None);

const RUNTIME_CACHE_TTL_SECS: u64 = 60;

/// Speech model shipped inside the macOS app bundle, used until the user downloads another one.
const BUNDLED_MODEL_ID: &str = "base.en";
static BUNDLED_MODELS_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Tells the engine where the app bundle keeps its built-in models (called once at startup).
pub fn set_bundled_models_dir(dir: PathBuf) {
    let _ = BUNDLED_MODELS_DIR.set(dir);
}

fn is_model_file(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.is_file() && m.len() > 1024 * 1024).unwrap_or(false)
}

/// Finds the model file for `model_id`: the user's downloaded copy first, then the bundled one.
pub fn find_model_file(model_id: &str) -> Option<PathBuf> {
    let clean = model_id.trim_start_matches("ggml-").trim_end_matches(".bin");
    let downloaded = get_models_dir().join(format!("ggml-{}.bin", clean));
    if is_model_file(&downloaded) {
        return Some(downloaded);
    }
    BUNDLED_MODELS_DIR
        .get()
        .map(|dir| dir.join(format!("ggml-{}-q5_1.bin", clean)))
        .filter(|p| is_model_file(p))
}

/// Picks the model to run: custom path, then the selected model, then the bundled model.
/// The bundled model only stands in for other English models, since it cannot transcribe anything else.
fn resolve_model_file(model_name: &str, custom_model_path: Option<&str>) -> Option<PathBuf> {
    if let Some(custom) = custom_model_path.map(str::trim).filter(|p| !p.is_empty()) {
        let path = PathBuf::from(custom);
        if is_model_file(&path) {
            return Some(path);
        }
    }
    find_model_file(model_name).or_else(|| {
        if model_name.ends_with(".en") {
            find_model_file(BUNDLED_MODEL_ID)
        } else {
            None
        }
    })
}

/// Vocabulary hints for Whisper: the correct spellings (`replacement`), never the misheard forms
/// (`word`). Whisper imitates its prompt, so listing the mistakes would produce more of them.
pub fn prompt_terms(dictionary: &[crate::db::DictionaryItem]) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for item in dictionary {
        let term = item.replacement.trim();
        if !term.is_empty() && !terms.iter().any(|t| t.eq_ignore_ascii_case(term)) {
            terms.push(term.to_string());
        }
    }
    terms
}

/// Whisper copies the style of its prompt, so a bare list of names makes it Write Like This.
/// An ordinary sentence keeps normal capitals and punctuation.
pub fn prompt_sentence(terms: &[String]) -> String {
    if terms.is_empty() {
        return String::new();
    }
    format!("Okay, so I was talking about {}, and then we moved on.", terms.join(", "))
}

/// Removes markers Whisper emits for non-speech audio, such as "[BLANK_AUDIO]" or "(wind blowing)".
pub fn strip_non_speech_markers(text: &str) -> String {
    static MARKERS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = MARKERS.get_or_init(|| {
        regex::Regex::new(
            r"(?i)\[[^\]]*\]|\((?:[a-z ]*(?:silence|music|noise|blowing|applause|laughter|laughs|coughs|sighs|inaudible|static|beep|click)[a-z ]*)\)|♪",
        )
        .unwrap()
    });
    re.replace_all(text, " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Checks whether an executable name exists in PATH without spawning any subprocess
fn resolve_in_path(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() && p.exists() {
        return Some(p.to_path_buf());
    }
    let has_ext = p.extension().is_some();
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
            if cfg!(windows) && !has_ext {
                let exe_candidate = dir.join(format!("{}.exe", name));
                if exe_candidate.is_file() {
                    return Some(exe_candidate);
                }
            }
        }
    }
    None
}

/// Invalidates cached runtime detections (e.g. after installing/downloading models)
pub fn invalidate_runtime_cache() {
    *CACHED_PYTHON.lock() = None;
    *CACHED_WHISPER_CLI.lock() = None;
}

/// Returns true if a local STT runtime (`whisper-cli` or Python `faster_whisper`) is available.
pub fn is_local_stt_runtime_available() -> bool {
    cfg!(target_os = "macos") || find_local_whisper_cli().is_some() || find_python().is_some()
}

/// Creates a Command that suppresses console window creation on Windows
pub fn create_silent_command<P: AsRef<std::ffi::OsStr>>(program: P) -> Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(program);
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        cmd
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new(program)
    }
}

/// Warms up the local speech engine in the background during recording
pub fn warmup_engine(model_name: &str, custom_model_path: Option<&str>) {
    #[cfg(target_os = "macos")]
    if let Some(model) = resolve_model_file(model_name, custom_model_path) {
        if let Err(e) = native::warmup(&model) {
            eprintln!("Speech engine warm-up failed: {}", e);
        }
        return;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = custom_model_path;

    if let Some(python_path) = find_python() {
        let mut guard = WARM_WORKER.lock();
        if guard.is_none() {
            if let Ok(worker) = spawn_stt_worker(&python_path) {
                *guard = Some(worker);
            }
        }
        if let Some(worker) = guard.as_mut() {
            let req = serde_json::json!({
                "cmd": "warmup",
                "model": model_name
            });
            if writeln!(worker.stdin, "{}", req).is_ok() && worker.stdin.flush().is_ok() {
                let mut resp_line = String::new();
                let _ = worker.stdout.read_line(&mut resp_line);
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalSpeechModelInfo {
    pub id: String,
    pub name: String,
    pub size_mb: u32,
    pub ram_required_mb: u32,
    pub description: String,
    pub is_downloaded: bool,
    pub file_path: String,
    #[serde(default)]
    pub tier: String,
    #[serde(default)]
    pub quantization: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub parameters: String,
}

/// Returns the home directory cross-platform
fn get_user_home() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        PathBuf::from(profile)
    } else if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home)
    } else {
        PathBuf::from(".")
    }
}

/// Returns the default directory for local speech models: ~/.amiyo-flow/models/speech/
pub fn get_models_dir() -> PathBuf {
    let home = get_user_home();
    let dir = home.join(".amiyo-flow").join("models").join("speech");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Checks if a faster-whisper INT8 model is cached locally in Hugging Face Hub
fn is_faster_whisper_model_cached(model_id: &str) -> bool {
    let home = get_user_home();
    let hf_hub = home.join(".cache").join("huggingface").join("hub");
    if !hf_hub.exists() {
        return false;
    }

    let clean = model_id.trim_start_matches("ggml-").trim_end_matches(".bin");
    let stripped_distil = clean.trim_start_matches("distil-");
    let candidates = vec![
        format!("models--Systran--faster-whisper-{}", clean),
        format!("models--mobiuslabsgmbh--faster-whisper-{}", clean),
        format!("models--Systran--faster-whisper-{}", clean.replace(".en", "")),
        format!("models--Systran--faster-distil-whisper-{}", stripped_distil),
        format!("models--deepdml--faster-whisper-{}", clean),
        format!("models--distil-whisper--{}", clean),
        format!("models--distil-whisper--distil-{}", stripped_distil),
    ];

    for c in candidates {
        let p = hf_hub.join(c).join("snapshots");
        if p.exists() {
            if let Ok(entries) = fs::read_dir(p) {
                if entries.count() > 0 {
                    return true;
                }
            }
        }
    }
    false
}

/// Enumerate supported on-device Whisper models and their local presence
pub fn list_local_speech_models() -> Vec<LocalSpeechModelInfo> {
    let models = vec![
        ("tiny.en", "Whisper Tiny (English)", 31, 120, "The smallest and fastest model, for older computers", "Smallest", "Q5_1", vec!["English", "Fastest"], "39M"),
        ("base.en", "Whisper Base (English)", 57, 210, "Quick and accurate for everyday dictation. Included with the Mac app", "Default", "Q5_1", vec!["English", "Fast"], "74M"),
        ("small.en", "Whisper Small (English)", 181, 600, "Fewer mistakes than Base, especially with accents and noise, but slower", "More accurate", "Q5_1", vec!["English", "Accents", "Noise"], "244M"),
        ("base", "Whisper Base (Multilingual)", 57, 220, "Quick recognition in many languages, including Hindi and Bengali", "Multilingual", "Q5_1", vec!["99 languages", "Fast"], "74M"),
        ("small", "Whisper Small (Multilingual)", 181, 650, "More accurate than Base in many languages, including Hindi and Bengali", "Multilingual", "Q5_1", vec!["99 languages", "Accents"], "244M"),
        ("distil-large-v3", "Whisper Distil-Large v3", 1449, 2000, "A faster version of the Large model, for English", "Large", "F16", vec!["English", "Large download"], "756M"),
        ("large-v3-turbo", "Whisper Large v3 Turbo", 547, 980, "The strongest multilingual model here. Needs a fast computer", "Large", "Q5_0", vec!["99 languages", "Accents", "Noise"], "809M"),
        ("medium.en", "Whisper Medium (English)", 514, 1200, "More accurate than Small, but clearly slower", "Large", "Q5_0", vec!["English"], "769M"),
        ("medium", "Whisper Medium (Multilingual)", 514, 1400, "More accurate than Small in many languages, but clearly slower", "Large", "Q5_0", vec!["99 languages"], "769M"),
    ];

    models
        .into_iter()
        .map(|(id, name, size, ram, desc, tier, quant, tags, params)| {
            let ggml_path = find_model_file(id);
            let has_ggml = ggml_path.is_some();
            let has_fw = is_faster_whisper_model_cached(id);
            let is_downloaded = has_ggml || has_fw;

            LocalSpeechModelInfo {
                id: id.to_string(),
                name: name.to_string(),
                size_mb: size,
                ram_required_mb: ram,
                description: desc.to_string(),
                is_downloaded,
                file_path: if let Some(path) = ggml_path {
                    path.to_string_lossy().to_string()
                } else if has_fw {
                    format!("faster-whisper:{}", id)
                } else {
                    String::new()
                },
                tier: tier.to_string(),
                quantization: quant.to_string(),
                tags: tags.into_iter().map(|s| s.to_string()).collect(),
                parameters: params.to_string(),
            }
        })
        .collect()
}

/// Downloads official quantized speech models on demand from Hugging Face / ggerganov
pub async fn download_speech_model(model_id: &str) -> Result<String, String> {
    if !list_local_speech_models().iter().any(|m| m.id == model_id) {
        return Err(format!("Unknown speech model '{}'", model_id));
    }
    let dir = get_models_dir();
    let filename = format!("ggml-{}.bin", model_id);
    let target_path = dir.join(&filename);
    let part_path = dir.join(format!("{}.part", filename));

    // If python with faster-whisper is available, ensure INT8 model is cached locally without blocking Tokio
    let mut fw_cached = false;
    // (macOS runs GGML models natively, so the Python copy would never be used there).
    let download_python = if cfg!(target_os = "macos") { None } else { find_python() };
    if let Some(python_path) = download_python {
        let clean = model_id.trim_start_matches("ggml-").trim_end_matches(".bin").to_string();
        let fw_ok = tokio::task::spawn_blocking(move || {
            let mut cmd = create_silent_command(&python_path);
            cmd.arg("-c")
                .arg("import sys; from faster_whisper import WhisperModel; WhisperModel(sys.argv[1], device='cpu', compute_type='int8')")
                .arg(&clean);
            cmd.output().map(|o| o.status.success()).unwrap_or(false)
        })
        .await
        .unwrap_or(false);
        fw_cached = fw_ok || is_faster_whisper_model_cached(model_id);
        if fw_cached && find_local_whisper_cli().is_none() {
            invalidate_runtime_cache();
            return Ok(format!("faster-whisper:{}", model_id));
        }
    }

    let url = if model_id == "distil-large-v3" {
        "https://huggingface.co/distil-whisper/distil-large-v3-ggml/resolve/main/ggml-distil-large-v3.bin".to_string()
    } else {
        // The compact versions: a third of the size, and what the accuracy tests were run with
        let compact = if model_id.starts_with("medium") || model_id.starts_with("large") { "q5_0" } else { "q5_1" };
        format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{model_id}-{compact}.bin")
    };

    let client = reqwest::Client::builder()
        // Limit stalls rather than total time: large models take over 10 minutes on slow connections.
        .connect_timeout(std::time::Duration::from_secs(20))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| format!("Failed to create download client: {}", e))?;

    let mut res = match client.get(&url).send().await {
        Ok(r) => r,
        Err(e) => {
            if fw_cached {
                return Ok(format!("faster-whisper:{}", model_id));
            }
            return Err(format!("Failed to connect to model repository: {}", e));
        }
    };

    if !res.status().is_success() {
        if fw_cached || is_faster_whisper_model_cached(model_id) {
            return Ok(format!("faster-whisper:{}", model_id));
        }
        return Err(format!("Model download failed with HTTP status {}", res.status()));
    }

    let expected_bytes = res.content_length();
    let written: Result<u64, String> = async {
        let mut file = fs::File::create(&part_path)
            .map_err(|e| format!("Failed to create model temp file: {}", e))?;
        let mut total_bytes: u64 = 0;
        while let Some(chunk) = res
            .chunk()
            .await
            .map_err(|e| format!("Failed while streaming model download: {}", e))?
        {
            file.write_all(&chunk)
                .map_err(|e| format!("Failed to write model chunk to disk: {}", e))?;
            total_bytes += chunk.len() as u64;
        }
        file.sync_all()
            .map_err(|e| format!("Failed to flush model file: {}", e))?;
        Ok(total_bytes)
    }
    .await;

    let total_bytes = match written {
        Ok(n) => n,
        Err(e) => {
            let _ = fs::remove_file(&part_path);
            return Err(e);
        }
    };
    if total_bytes < 1024 * 1024 || expected_bytes.is_some_and(|n| n != total_bytes) {
        let _ = fs::remove_file(&part_path);
        return Err("The model download was incomplete. Please try again.".to_string());
    }

    fs::rename(&part_path, &target_path)
        .map_err(|e| format!("Failed to finalize model file on disk: {}", e))?;

    invalidate_runtime_cache();
    Ok(target_path.to_string_lossy().to_string())
}

fn decode_wav(wav_bytes: &[u8]) -> Result<Vec<f32>, String> {
    let mut reader =
        hound::WavReader::new(std::io::Cursor::new(wav_bytes)).map_err(|e| format!("Invalid audio: {}", e))?;
    let spec = reader.spec();
    if spec.sample_rate != 16_000 || spec.channels != 1 || spec.bits_per_sample != 16 {
        return Err(format!("Expected 16 kHz mono 16-bit audio, got {:?}", spec));
    }
    reader
        .samples::<i16>()
        .map(|s| s.map(|v| v as f32 / 32768.0).map_err(|e| format!("Invalid audio: {}", e)))
        .collect()
}

/// Removes text that an external engine made up from a clip without speech.
fn only_if_said(text: String, wav_bytes: &[u8]) -> String {
    match decode_wav(wav_bytes) {
        Ok(samples) if invented::examine(&samples).did_not_say(&text, None) => String::new(),
        _ => text,
    }
}

/// 100% On-Device Transcription Engine
/// Strictly operates without external network requests.
pub async fn transcribe_audio(
    model_name: &str,
    custom_model_path: Option<&str>,
    wav_bytes: Vec<u8>,
    language: Option<&str>,
    dictionary_prompt: Option<&str>,
) -> Result<String, String> {
    if wav_bytes.is_empty() {
        return Err("Audio payload is empty".to_string());
    }

    let model_file = resolve_model_file(model_name, custom_model_path);

    let mut errors: Vec<String> = Vec::new();

    // macOS: whisper.cpp is built into the app
    #[cfg(target_os = "macos")]
    match model_file.clone() {
        Some(path) => {
            let language = language.map(str::to_string);
            let prompt = dictionary_prompt.map(str::to_string);
            let audio = wav_bytes.clone();
            let result = tokio::task::spawn_blocking(move || {
                native::transcribe(&path, &audio, language.as_deref(), prompt.as_deref())
            })
            .await
            .map_err(|e| format!("Speech engine task failed: {}", e))?;
            match result {
                Ok(t) => return Ok(t),
                Err(e) => {
                    eprintln!("Built-in speech engine failed: {}", e);
                    errors.push(e);
                }
            }
        }
        None => {
            return Err(format!(
                "Speech model '{}' is not downloaded yet. Download it in Local AI Models, or select another model.",
                model_name
            ));
        }
    }

    // 1. If a physical local whisper-cli binary is available on the machine, run native inference
    if let Some(cli_path) = find_local_whisper_cli() {
        if let Some(model_file) = model_file.as_ref() {
            match run_local_whisper_cli(&cli_path, model_file, &wav_bytes, language, dictionary_prompt).await {
                Ok(t) => return Ok(only_if_said(strip_non_speech_markers(&t), &wav_bytes)),
                Err(e) => {
                    eprintln!("Local whisper-cli failed: {}", e);
                    errors.push(e);
                }
            }
        } else {
            errors.push(format!("GGML model file for '{}' not found", model_name));
        }
    }

    // 2. High-performance on-device faster-whisper INT8 inference via local Python
    if let Some(python_path) = find_python() {
        match run_faster_whisper(&python_path, model_name, &wav_bytes, language, dictionary_prompt).await {
            Ok(t) => {
                return Ok(only_if_said(t.trim().to_string(), &wav_bytes));
            }
            Err(e) => {
                eprintln!("Local faster-whisper failed: {}", e);
                errors.push(e);
            }
        }
    }

    let detail = if errors.is_empty() {
        "Neither 'whisper-cli' nor Python with 'faster-whisper' was detected on this machine.".to_string()
    } else {
        errors.join(" | ")
    };

    Err(format!(
        "Local STT engine unavailable: {}. Install Python 'faster-whisper' or place 'whisper-cli' and download '{}' in Local AI Models.",
        detail, model_name
    ))
}

/// Finds a local Python installation that has faster-whisper available.
/// Prefers pythonw.exe on Windows to prevent console flashing/blinking.
/// Uses PATH pre-resolution + TTL caching so unavailable probes never stall the UI.
pub fn find_python() -> Option<PathBuf> {
    {
        let guard = CACHED_PYTHON.lock();
        if let Some((checked_at, cached)) = guard.as_ref() {
            if checked_at.elapsed().as_secs() < RUNTIME_CACHE_TTL_SECS {
                if let Some(path) = cached {
                    if path.exists() {
                        return Some(path.clone());
                    }
                } else {
                    return None;
                }
            }
        }
    }

    let home = get_user_home();
    let mut raw_candidates = Vec::new();

    // Cross-platform dedicated venv inside ~/.amiyo-flow/venv
    raw_candidates.push(home.join(".amiyo-flow").join("venv").join("Scripts").join("pythonw.exe"));
    raw_candidates.push(home.join(".amiyo-flow").join("venv").join("Scripts").join("python.exe"));
    raw_candidates.push(home.join(".amiyo-flow").join("venv").join("bin").join("python3"));

    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let base_py = PathBuf::from(&local_app_data).join("Programs").join("Python");
        for py_ver in &["Python315", "Python314", "Python313", "Python312", "Python311", "Python310"] {
            let base = base_py.join(py_ver);
            raw_candidates.push(base.join("pythonw.exe"));
            raw_candidates.push(base.join("python.exe"));
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(&profile);
        for py_ver in &["Python315", "Python314", "Python313", "Python312", "Python311", "Python310"] {
            let base = p.join("AppData").join("Local").join("Programs").join("Python").join(py_ver);
            raw_candidates.push(base.join("pythonw.exe"));
            raw_candidates.push(base.join("python.exe"));
        }
    }
    #[cfg(target_os = "windows")]
    for py_ver in &["Python315", "Python314", "Python313", "Python312", "Python311", "Python310"] {
        let base = PathBuf::from(format!("C:\\{}", py_ver));
        raw_candidates.push(base.join("pythonw.exe"));
        raw_candidates.push(base.join("python.exe"));
        let pf_base = PathBuf::from(format!("C:\\Program Files\\{}", py_ver));
        raw_candidates.push(pf_base.join("pythonw.exe"));
        raw_candidates.push(pf_base.join("python.exe"));
    }

    // macOS & Linux standard locations
    #[cfg(not(target_os = "windows"))]
    {
        raw_candidates.push(PathBuf::from("/opt/homebrew/bin/python3"));
        raw_candidates.push(PathBuf::from("/usr/local/bin/python3"));
        raw_candidates.push(home.join(".local").join("bin").join("python3"));
        raw_candidates.push(PathBuf::from("/usr/bin/python3"));
    }

    for path_name in &["pythonw.exe", "python.exe", "python3", "python", "py"] {
        if let Some(resolved) = resolve_in_path(path_name) {
            raw_candidates.push(resolved);
        }
    }

    let mut result: Option<PathBuf> = None;

    for candidate in raw_candidates {
        if !candidate.exists() {
            continue;
        }
        // If candidate is a python.exe and pythonw.exe exists next to it, prefer pythonw.exe
        let effective_candidate = if candidate.file_name().map(|n| n == "python.exe").unwrap_or(false) {
            let sibling_w = candidate.with_file_name("pythonw.exe");
            if sibling_w.exists() {
                sibling_w
            } else {
                candidate
            }
        } else {
            candidate
        };

        // Skip 0-byte Microsoft Store WindowsApps app-execution alias stubs
        if cfg!(windows)
            && effective_candidate.to_string_lossy().contains("WindowsApps")
            && fs::metadata(&effective_candidate).map(|m| m.len() == 0).unwrap_or(false)
        {
            continue;
        }

        let mut cmd = create_silent_command(&effective_candidate);
        cmd.arg("-c").arg("import faster_whisper");
        if let Ok(output) = cmd.output() {
            if output.status.success() {
                result = Some(effective_candidate);
                break;
            }
        }
    }

    *CACHED_PYTHON.lock() = Some((std::time::Instant::now(), result.clone()));
    result
}

/// Writes or returns the path to the on-device Python transcription runner script
fn get_or_create_transcription_script() -> Result<PathBuf, String> {
    let home = get_user_home();
    let bin_dir = home.join(".amiyo-flow").join("bin");
    let _ = fs::create_dir_all(&bin_dir);
    let script_path = bin_dir.join("transcribe_whisper.py");

    let script_content = r#"import sys
import os

def transcribe():
    if len(sys.argv) < 3:
        return
    model_name = sys.argv[1]
    wav_path = sys.argv[2]
    lang = sys.argv[3] if len(sys.argv) > 3 and sys.argv[3] not in ("auto", "", "None") else None
    prompt = sys.argv[4] if len(sys.argv) > 4 and sys.argv[4] not in ("auto", "", "None") else None

    clean_model = model_name
    if clean_model.startswith("ggml-"):
        clean_model = clean_model[5:]
    if clean_model.endswith(".bin"):
        clean_model = clean_model[:-4]

    initial_prompt = prompt.strip() if prompt and prompt.strip() else "Dictation with clean punctuation."

    try:
        from faster_whisper import WhisperModel
        try:
            model = WhisperModel(clean_model, device="cpu", compute_type="int8", local_files_only=True)
        except Exception:
            try:
                model = WhisperModel("base.en", device="cpu", compute_type="int8", local_files_only=True)
            except Exception:
                model = WhisperModel("tiny.en", device="cpu", compute_type="int8", local_files_only=True)

        segments, _ = model.transcribe(
            wav_path,
            language=lang,
            initial_prompt=initial_prompt,
            beam_size=1,
            vad_filter=False,
            condition_on_previous_text=False,
            temperature=0.0
        )
        text = " ".join(s.text.strip() for s in segments if s.text).strip()
        print(text.strip())
    except Exception as e:
        sys.stderr.write(str(e))
        sys.exit(1)

if __name__ == "__main__":
    transcribe()
"#;

    if !script_path.exists() || fs::read_to_string(&script_path).map(|c| c != script_content).unwrap_or(true) {
        fs::write(&script_path, script_content)
            .map_err(|e| format!("Failed to create transcribe script: {}", e))?;
    }

    Ok(script_path)
}

/// Writes or returns the path to the persistent faster-whisper daemon script
fn get_or_create_daemon_script() -> Result<PathBuf, String> {
    let home = get_user_home();
    let bin_dir = home.join(".amiyo-flow").join("bin");
    let _ = fs::create_dir_all(&bin_dir);
    let script_path = bin_dir.join("transcribe_daemon.py");

    let script_content = r#"import sys
import json
import os

model = None
current_model_name = None

def get_model(name):
    global model, current_model_name
    clean = name
    if clean.startswith("ggml-"):
        clean = clean[5:]
    if clean.endswith(".bin"):
        clean = clean[:-4]
    if model is None or current_model_name != clean:
        from faster_whisper import WhisperModel
        try:
            model = WhisperModel(clean, device="cpu", compute_type="int8", local_files_only=True)
            current_model_name = clean
        except Exception:
            try:
                model = WhisperModel("base.en", device="cpu", compute_type="int8", local_files_only=True)
                current_model_name = "base.en"
            except Exception:
                model = WhisperModel("tiny.en", device="cpu", compute_type="int8", local_files_only=True)
                current_model_name = "tiny.en"
    return model

sys.stdout.write(json.dumps({"status": "ready"}) + "\n")
sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        req = json.loads(line)
        cmd = req.get("cmd")
        if cmd == "ping":
            sys.stdout.write(json.dumps({"status": "pong"}) + "\n")
            sys.stdout.flush()
        elif cmd == "warmup":
            model_name = req.get("model", "base.en")
            get_model(model_name)
            sys.stdout.write(json.dumps({"status": "warmed"}) + "\n")
            sys.stdout.flush()
        elif cmd == "transcribe":
            wav_path = req.get("wav")
            model_name = req.get("model", "base.en")
            lang = req.get("lang")
            if lang in ("auto", "", "None"):
                lang = None
            prompt = req.get("prompt")
            if prompt and isinstance(prompt, str) and prompt.strip():
                initial_prompt = prompt.strip()
            else:
                initial_prompt = "Dictation with clean punctuation."

            model = get_model(model_name)
            # Transcribe full recorded audio without aggressive Silero VAD dropping mid-sentence segments
            segments, _ = model.transcribe(
                wav_path,
                language=lang,
                initial_prompt=initial_prompt,
                beam_size=1,
                vad_filter=False,
                condition_on_previous_text=False,
                temperature=0.0
            )
            text = " ".join(s.text.strip() for s in segments if s.text).strip()
            sys.stdout.write(json.dumps({"status": "ok", "text": text}) + "\n")
            sys.stdout.flush()
        else:
            sys.stdout.write(json.dumps({"status": "error", "message": "unknown command"}) + "\n")
            sys.stdout.flush()
    except Exception as e:
        sys.stdout.write(json.dumps({"status": "error", "message": str(e)}) + "\n")
        sys.stdout.flush()
"#;

    if !script_path.exists() || fs::read_to_string(&script_path).map(|c| c != script_content).unwrap_or(true) {
        fs::write(&script_path, script_content)
            .map_err(|e| format!("Failed to create daemon script: {}", e))?;
    }

    Ok(script_path)
}

/// Spawns a persistent faster-whisper daemon process
fn spawn_stt_worker(python_path: &Path) -> Result<SttWorker, String> {
    let daemon_script = get_or_create_daemon_script()?;
    let mut cmd = create_silent_command(python_path);
    cmd.arg(&daemon_script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null()); // Prevents pipe buffer deadlock on Windows

    let mut child = cmd.spawn().map_err(|e| format!("Failed to spawn STT worker: {}", e))?;
    let stdin = child.stdin.take().ok_or("Failed to open worker stdin")?;
    let mut stdout = BufReader::new(child.stdout.take().ok_or("Failed to open worker stdout")?);

    let mut handshake = String::new();
    stdout.read_line(&mut handshake).map_err(|e| format!("Worker handshake failed: {}", e))?;

    Ok(SttWorker {
        _child: child,
        stdin,
        stdout,
    })
}

/// Executes faster-whisper on-device via warm daemon or one-shot fallback
async fn run_faster_whisper(
    python_path: &Path,
    model_name: &str,
    wav_bytes: &[u8],
    language: Option<&str>,
    dictionary_prompt: Option<&str>,
) -> Result<String, String> {
    let python_path = python_path.to_path_buf();
    let model_name = model_name.to_string();
    let wav_bytes = wav_bytes.to_vec();
    let language = language.map(|s| s.to_string());
    let dictionary_prompt = dictionary_prompt.map(|s| s.to_string());

    tokio::task::spawn_blocking(move || {
        run_faster_whisper_blocking(
            &python_path,
            &model_name,
            &wav_bytes,
            language.as_deref(),
            dictionary_prompt.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("STT worker task panicked: {}", e))?
}

fn run_faster_whisper_blocking(
    python_path: &Path,
    model_name: &str,
    wav_bytes: &[u8],
    language: Option<&str>,
    dictionary_prompt: Option<&str>,
) -> Result<String, String> {
    let temp_audio_dir = std::env::temp_dir().join("amiyo_flow");
    let _ = fs::create_dir_all(&temp_audio_dir);
    let temp_audio_file = temp_audio_dir.join(format!(
        "dictation_{}_{}.wav",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    ));

    fs::write(&temp_audio_file, wav_bytes)
        .map_err(|e| format!("Failed to write temporary audio file: {}", e))?;

    // Attempt 1: Ultra-fast persistent daemon worker (model already warm in RAM)
    {
        let mut guard = WARM_WORKER.lock();
        if guard.is_none() {
            if let Ok(w) = spawn_stt_worker(python_path) {
                *guard = Some(w);
            }
        }

        if let Some(worker) = guard.as_mut() {
            let req = serde_json::json!({
                "cmd": "transcribe",
                "wav": temp_audio_file.to_string_lossy(),
                "model": model_name,
                "lang": language,
                "prompt": dictionary_prompt
            });

            if writeln!(worker.stdin, "{}", req).is_ok() && worker.stdin.flush().is_ok() {
                let mut resp_line = String::new();
                if worker.stdout.read_line(&mut resp_line).is_ok() {
                    if let Ok(res) = serde_json::from_str::<serde_json::Value>(&resp_line) {
                        if res["status"] == "ok" {
                            let _ = fs::remove_file(&temp_audio_file);
                            return Ok(res["text"].as_str().unwrap_or("").to_string());
                        }
                    }
                }
            }
            // Reset worker if communication failed
            *guard = None;
        }
    }

    // Attempt 2: High-reliability one-shot fallback
    let script_path = get_or_create_transcription_script()?;
    let mut cmd = create_silent_command(python_path);
    cmd.arg(&script_path)
        .arg(model_name)
        .arg(&temp_audio_file);

    if let Some(l) = language {
        if l != "auto" && !l.is_empty() {
            cmd.arg(l);
        } else {
            cmd.arg("auto");
        }
    } else {
        cmd.arg("auto");
    }

    if let Some(dp) = dictionary_prompt {
        cmd.arg(dp);
    }

    let output = cmd
        .output()
        .map_err(|e| format!("Failed to execute faster-whisper fallback: {}", e))?;

    let _ = fs::remove_file(temp_audio_file);

    if !output.status.success() {
        let err_msg = String::from_utf8_lossy(&output.stderr);
        return Err(format!("faster-whisper execution error: {}", err_msg));
    }

    let transcript = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(transcript)
}

/// Searches standard local paths and PATH for pre-compiled whisper.cpp binary
fn find_local_whisper_cli() -> Option<PathBuf> {
    {
        let guard = CACHED_WHISPER_CLI.lock();
        if let Some((checked_at, cached)) = guard.as_ref() {
            if checked_at.elapsed().as_secs() < RUNTIME_CACHE_TTL_SECS {
                if let Some(path) = cached {
                    if path.exists() {
                        return Some(path.clone());
                    }
                } else {
                    return None;
                }
            }
        }
    }

    let candidate_names = if cfg!(windows) {
        vec!["whisper-cli.exe", "whisper.exe", "main.exe"]
    } else {
        // Not "whisper" or "main": on macOS/Linux those are usually unrelated programs.
        vec!["whisper-cli"]
    };

    let home = get_user_home();
    let mut search_dirs = vec![
        home.join(".amiyo-flow").join("bin"),
        PathBuf::from("resources").join("bin"),
        PathBuf::from("."),
    ];
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        search_dirs.push(exe_dir.join("resources").join("bin"));
        search_dirs.push(exe_dir.join("bin"));
        search_dirs.push(exe_dir);
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        search_dirs.push(PathBuf::from(local_app_data).join("AMIYO FLOW").join("bin"));
    }

    let mut found: Option<PathBuf> = None;
    'outer: for dir in search_dirs {
        for name in &candidate_names {
            let p = dir.join(name);
            if p.is_file() {
                found = Some(p);
                break 'outer;
            }
        }
    }

    if found.is_none() {
        for name in &candidate_names {
            if let Some(resolved) = resolve_in_path(name) {
                found = Some(resolved);
                break;
            }
        }
    }

    *CACHED_WHISPER_CLI.lock() = Some((std::time::Instant::now(), found.clone()));
    found
}

/// Executes local whisper.cpp executable with 0% network involvement
async fn run_local_whisper_cli(
    cli_path: &Path,
    model_path: &Path,
    wav_bytes: &[u8],
    language: Option<&str>,
    dictionary_prompt: Option<&str>,
) -> Result<String, String> {
    let cli_path = cli_path.to_path_buf();
    let model_path = model_path.to_path_buf();
    let wav_bytes = wav_bytes.to_vec();
    let language = language.map(|s| s.to_string());
    let dictionary_prompt = dictionary_prompt.map(|s| s.to_string());

    tokio::task::spawn_blocking(move || {
        run_local_whisper_cli_blocking(
            &cli_path,
            &model_path,
            &wav_bytes,
            language.as_deref(),
            dictionary_prompt.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("whisper-cli worker task panicked: {}", e))?
}

fn run_local_whisper_cli_blocking(
    cli_path: &Path,
    model_path: &Path,
    wav_bytes: &[u8],
    language: Option<&str>,
    dictionary_prompt: Option<&str>,
) -> Result<String, String> {
    let temp_audio_dir = std::env::temp_dir().join("amiyo_flow");
    let _ = fs::create_dir_all(&temp_audio_dir);
    let temp_audio_file = temp_audio_dir.join(format!(
        "whisper_cli_{}_{}.wav",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    ));

    fs::write(&temp_audio_file, wav_bytes)
        .map_err(|e| format!("Failed to write temporary local audio file: {}", e))?;

    let mut cmd = create_silent_command(cli_path);
    cmd.arg("-m")
        .arg(model_path)
        .arg("-f")
        .arg(&temp_audio_file)
        .arg("--no-prints")
        .arg("-nt"); // no timestamps

    if let Some(lang) = language {
        // whisper-cli assumes English unless told otherwise, so "auto" must be passed explicitly
        cmd.arg("-l").arg(if lang.is_empty() { "auto" } else { lang });
    }

    if let Some(prompt) = dictionary_prompt {
        if !prompt.trim().is_empty() {
            cmd.arg("--prompt").arg(prompt.trim());
        }
    }

    let output = cmd
        .output()
        .map_err(|e| format!("Failed to execute local whisper.cpp: {}", e))?;

    let _ = fs::remove_file(temp_audio_file);

    if !output.status.success() {
        let err_msg = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Local whisper execution error: {}", err_msg));
    }

    let transcript = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(transcript)
}
