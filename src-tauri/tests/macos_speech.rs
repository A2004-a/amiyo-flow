//! End-to-end speech test: real spoken audio through the app's own pipeline and built-in engine.
//! Skips itself if the bundled model has not been fetched (scripts/fetch-model.sh).
#![cfg(target_os = "macos")]

use amiyo_flow_lib::{audio, stt};
use std::path::PathBuf;
use std::process::Command;

fn model() -> Option<PathBuf> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/models/ggml-base.en-q5_1.bin");
    path.is_file().then_some(path)
}

/// Speaks `text` with the system voice and returns 48 kHz samples, like a real microphone.
fn speak(name: &str, text: &str) -> Vec<f32> {
    let path = std::env::temp_dir().join(format!("amiyo_test_{}_{}.wav", std::process::id(), name));
    let ok = Command::new("say")
        .args(["--data-format=LEI16@48000", "-o"])
        .arg(&path)
        .arg(text)
        .status()
        .unwrap()
        .success();
    assert!(ok, "say failed");
    let samples = hound::WavReader::open(&path)
        .unwrap()
        .samples::<i16>()
        .map(|s| s.unwrap() as f32 / 32768.0)
        .collect();
    let _ = std::fs::remove_file(path);
    samples
}

/// The same steps AudioEngine::stop_recording applies to microphone audio. None: no speech found.
fn process(mut samples: Vec<f32>) -> Option<Vec<u8>> {
    audio::apply_biquad_lowpass(&mut samples, 48_000, 7500.0);
    let mut resampled = audio::resample_linear(&samples, 48_000, 16_000);
    if !audio::contains_speech(&resampled, 16_000) {
        return None;
    }
    audio::suppress_background_noise_and_filter(&mut resampled, 16_000);
    let trimmed = audio::trim_trailing_and_leading_silence(&resampled, 16_000);
    Some(audio::encode_wav_16bit_mono(&trimmed, 16_000).unwrap())
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

const PROMPT: &str = "Amiyo Garai, ChatGPT, Claude, OpenCode, TypeScript, Kubernetes";

fn noise(seconds: usize, amplitude: f32) -> Vec<f32> {
    let mut seed = 1u32;
    (0..48_000 * seconds)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 16) as f32 / 32768.0 - 1.0) * amplitude
        })
        .collect()
}

#[test]
fn transcribes_real_speech() {
    let Some(model) = model() else { return };
    let long = "Please send the quarterly report to the finance team before Friday afternoon and schedule a meeting for next week";
    let normal = speak("long", long);
    // A quiet talker in a room with audible hiss
    let quiet: Vec<f32> = normal.iter().zip(noise(20, 0.001)).map(|(s, n)| s * 0.05 + n).collect();
    for (name, spoken, samples) in [
        ("long", long, normal),
        ("quiet", long, quiet),
        ("short", "Yes please", speak("short", "Yes please")),
    ] {
        let wav = process(samples).unwrap_or_else(|| panic!("{name}: speech not detected"));
        let started = std::time::Instant::now();
        let got = stt::native::transcribe(&model, &wav, Some("auto"), Some(PROMPT)).unwrap();
        println!("{name}: {got:?} in {:?}", started.elapsed());
        let got_words = words(&got);
        let expected = words(spoken);
        let hits = expected.iter().filter(|w| got_words.contains(w)).count();
        assert!(hits * 10 >= expected.len() * 9, "expected {spoken:?}, got {got:?}");
        assert!(got_words.len() <= expected.len() + 2, "extra words in {got:?}");
    }
}

#[test]
fn silence_and_steady_noise_are_not_speech() {
    assert!(process(vec![0.0; 48_000 * 3]).is_none());
    assert!(process(noise(3, 0.004)).is_none());
    assert!(process(noise(3, 0.05)).is_none());
}

#[test]
fn removes_non_speech_markers_but_keeps_real_text() {
    assert_eq!(stt::strip_non_speech_markers("[BLANK_AUDIO]"), "");
    assert_eq!(stt::strip_non_speech_markers(" (wind blowing) Hello  there."), "Hello there.");
    assert_eq!(stt::strip_non_speech_markers("Call me (not him) today"), "Call me (not him) today");
}
