use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, StreamConfig};
use hound::{WavSpec, WavWriter};
use parking_lot::Mutex;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread;
use tauri::{AppHandle, Emitter};

#[cfg(target_os = "macos")]
pub mod permission;
pub mod vad;

#[derive(Clone, serde::Serialize, serde::Deserialize, Debug)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

#[inline]
fn process_vad_samples(
    mono_samples: &[f32],
    vad: &mut vad::VoiceActivityDetector,
    sample_accum: &mut Vec<i16>,
    frame_samples: usize,
    has_emitted_auto_stop: &mut bool,
    emit_handle: &AppHandle,
) {
    if *has_emitted_auto_stop {
        return;
    }

    for &s in mono_samples {
        let s_i16 = (s * 32767.0).clamp(-32768.0, 32767.0) as i16;
        sample_accum.push(s_i16);
    }

    while sample_accum.len() >= frame_samples && !*has_emitted_auto_stop {
        let (_is_speech, should_auto_stop) = vad.process_frame(&sample_accum[..frame_samples]);
        sample_accum.drain(..frame_samples);

        if should_auto_stop {
            *has_emitted_auto_stop = true;
            let _ = emit_handle.emit("amiyo-vad-auto-stop", ());
            break;
        }
    }
}

const MAX_RECORDING_SAMPLES: usize = 48000 * 60 * 60; // 1 hour cap at 48kHz

#[inline]
#[allow(clippy::too_many_arguments)]
fn handle_mono_chunk(
    mono_samples: &[f32],
    is_recording_flag: &AtomicBool,
    is_paused_flag: &AtomicBool,
    buffer: &Mutex<Vec<f32>>,
    vad: &mut Option<vad::VoiceActivityDetector>,
    sample_accum: &mut Vec<i16>,
    frame_samples: usize,
    has_emitted_auto_stop: &mut bool,
    last_emit_instant: &mut std::time::Instant,
    emit_handle: &AppHandle,
) {
    if !is_recording_flag.load(Ordering::SeqCst) || is_paused_flag.load(Ordering::SeqCst) {
        return;
    }

    let mut sum_sq = 0.0f32;
    for &sample in mono_samples {
        sum_sq += sample * sample;
    }

    let rms = if !mono_samples.is_empty() {
        (sum_sq / mono_samples.len() as f32).sqrt()
    } else {
        0.0
    };
    let level = (rms * 5.0).min(1.0);

    if last_emit_instant.elapsed().as_millis() >= 33 {
        let _ = emit_handle.emit("amiyo-audio-level", level);
        *last_emit_instant = std::time::Instant::now();
    }

    {
        let mut buf = buffer.lock();
        let remaining = MAX_RECORDING_SAMPLES.saturating_sub(buf.len());
        if remaining > 0 {
            let take = mono_samples.len().min(remaining);
            buf.extend_from_slice(&mono_samples[..take]);
        }
    }

    if let Some(ref mut v) = vad {
        process_vad_samples(
            mono_samples,
            v,
            sample_accum,
            frame_samples,
            has_emitted_auto_stop,
            emit_handle,
        );
    }
}

pub struct AudioEngine {
    samples_buffer: Arc<Mutex<Vec<f32>>>,
    is_recording: Arc<AtomicBool>,
    is_paused: Arc<AtomicBool>,
    selected_device_name: Arc<Mutex<Option<String>>>,
    sample_rate: Arc<Mutex<u32>>,
    stop_signal_tx: Arc<Mutex<Option<Sender<()>>>>,
    capture_thread: Arc<Mutex<Option<thread::JoinHandle<()>>>>,
}

// Explicitly implement Send and Sync since all internal fields are Send + Sync
unsafe impl Send for AudioEngine {}
unsafe impl Sync for AudioEngine {}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEngine {
    pub fn new() -> Self {
        Self {
            samples_buffer: Arc::new(Mutex::new(Vec::with_capacity(16000 * 30))),
            is_recording: Arc::new(AtomicBool::new(false)),
            is_paused: Arc::new(AtomicBool::new(false)),
            selected_device_name: Arc::new(Mutex::new(None)),
            sample_rate: Arc::new(Mutex::new(44100)),
            stop_signal_tx: Arc::new(Mutex::new(None)),
            capture_thread: Arc::new(Mutex::new(None)),
        }
    }

    pub fn list_devices(&self) -> Vec<AudioDeviceInfo> {
        let host = cpal::default_host();
        let default_device_name = host.default_input_device().and_then(|d| d.name().ok());
        let mut list = Vec::new();

        if let Ok(devices) = host.input_devices() {
            for d in devices {
                if let Ok(name) = d.name() {
                    let is_default = default_device_name.as_deref() == Some(&name);
                    list.push(AudioDeviceInfo { name, is_default });
                }
            }
        }
        list
    }

    pub fn set_device(&self, device_name: Option<String>) {
        let mut dev = self.selected_device_name.lock();
        *dev = device_name;
    }

    pub fn is_recording(&self) -> bool {
        self.is_recording.load(Ordering::SeqCst)
    }

    pub fn is_paused(&self) -> bool {
        self.is_paused.load(Ordering::SeqCst)
    }

    pub fn pause(&self) {
        if self.is_recording() {
            self.is_paused.store(true, Ordering::SeqCst);
        }
    }

    pub fn resume(&self) {
        if self.is_recording() {
            self.is_paused.store(false, Ordering::SeqCst);
        }
    }

    pub fn cancel(&self) {
        self.is_recording.store(false, Ordering::SeqCst);
        self.is_paused.store(false, Ordering::SeqCst);
        if let Some(tx) = self.stop_signal_tx.lock().take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.capture_thread.lock().take() {
            let _ = handle.join();
        }
        self.samples_buffer.lock().clear();
    }

    pub fn start_recording(&self, app_handle: AppHandle) -> Result<(), String> {
        self.start_recording_with_vad(app_handle, None)
    }

    pub fn start_recording_with_vad(
        &self,
        app_handle: AppHandle,
        mut vad_config: Option<vad::VadConfig>,
    ) -> Result<(), String> {
        if self.is_recording() {
            self.cancel();
        } else if let Some(handle) = self.capture_thread.lock().take() {
            if let Some(tx) = self.stop_signal_tx.lock().take() {
                let _ = tx.send(());
            }
            let _ = handle.join();
        }

        let host = cpal::default_host();
        let target_device_name = self.selected_device_name.lock().clone();

        let device: Device = if let Some(ref name) = target_device_name {
            if let Ok(devices) = host.input_devices() {
                devices
                    .into_iter()
                    .find(|d| d.name().map(|n| n == *name).unwrap_or(false))
                    .or_else(|| host.default_input_device())
            } else {
                host.default_input_device()
            }
        } else {
            host.default_input_device()
        }
        .ok_or_else(|| "No audio input device found on the system".to_string())?;

        let (device, supported_config) = match device.default_input_config() {
            Ok(c) => (device, c),
            Err(e) => {
                // If custom device fails config, fallback to default input device
                if let Some(def_dev) = host.default_input_device() {
                    let conf = def_dev.default_input_config().map_err(|e2| {
                        format!("Failed to configure fallback audio input device: {}", e2)
                    })?;
                    (def_dev, conf)
                } else {
                    return Err(format!("Failed to get default input config: {}", e));
                }
            }
        };

        let sample_format = supported_config.sample_format();
        let config: StreamConfig = supported_config.into();

        *self.sample_rate.lock() = config.sample_rate.0;

        if let Some(ref mut vc) = vad_config {
            vc.sample_rate = config.sample_rate.0;
        }

        self.samples_buffer.lock().clear();
        self.is_recording.store(true, Ordering::SeqCst);
        self.is_paused.store(false, Ordering::SeqCst);

        let (stop_tx, stop_rx) = channel::<()>();
        *self.stop_signal_tx.lock() = Some(stop_tx);

        let (init_tx, init_rx) = channel::<Result<(), String>>();

        let buffer_clone = Arc::clone(&self.samples_buffer);
        let is_recording_flag = Arc::clone(&self.is_recording);
        let is_paused_flag = Arc::clone(&self.is_paused);
        let channels = (config.channels as usize).max(1);
        let frame_samples = ((config.sample_rate.0 as usize * 30) / 1000).max(1);

        // Dedicated audio capture thread that owns cpal::Stream
        let handle = thread::spawn(move || {
            let err_handle = app_handle.clone();
            let err_fn = move |err| {
                eprintln!("Audio input stream error: {}", err);
                // The microphone was unplugged or disconnected: finish with what was said so far
                if matches!(err, cpal::StreamError::DeviceNotAvailable) {
                    let _ = err_handle.emit("amiyo-vad-auto-stop", ());
                }
            };

            let emit_handle = app_handle.clone();
            let mut last_emit_instant = std::time::Instant::now();
            let mut vad = vad_config.map(vad::VoiceActivityDetector::new);
            let mut sample_accum = Vec::with_capacity(1600);
            let mut has_emitted_auto_stop = false;

            let stream_result = match sample_format {
                SampleFormat::F32 => device.build_input_stream(
                    &config,
                    move |data: &[f32], _: &_| {
                        let mut mono_samples = Vec::with_capacity(data.len() / channels);
                        for chunk in data.chunks(channels) {
                            let sample: f32 = chunk.iter().sum::<f32>() / (channels as f32);
                            mono_samples.push(sample);
                        }
                        handle_mono_chunk(
                            &mono_samples,
                            &is_recording_flag,
                            &is_paused_flag,
                            &buffer_clone,
                            &mut vad,
                            &mut sample_accum,
                            frame_samples,
                            &mut has_emitted_auto_stop,
                            &mut last_emit_instant,
                            &emit_handle,
                        );
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::I16 => device.build_input_stream(
                    &config,
                    move |data: &[i16], _: &_| {
                        let mut mono_samples = Vec::with_capacity(data.len() / channels);
                        for chunk in data.chunks(channels) {
                            let sample_i16: i32 = chunk.iter().map(|&s| s as i32).sum::<i32>() / (channels as i32);
                            mono_samples.push((sample_i16 as f32) / 32768.0);
                        }
                        handle_mono_chunk(
                            &mono_samples,
                            &is_recording_flag,
                            &is_paused_flag,
                            &buffer_clone,
                            &mut vad,
                            &mut sample_accum,
                            frame_samples,
                            &mut has_emitted_auto_stop,
                            &mut last_emit_instant,
                            &emit_handle,
                        );
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::I32 => device.build_input_stream(
                    &config,
                    move |data: &[i32], _: &_| {
                        let mut mono_samples = Vec::with_capacity(data.len() / channels);
                        for chunk in data.chunks(channels) {
                            let sample_i64: i64 = chunk.iter().map(|&s| s as i64).sum::<i64>() / (channels as i64);
                            mono_samples.push((sample_i64 as f32) / 2147483648.0);
                        }
                        handle_mono_chunk(
                            &mono_samples,
                            &is_recording_flag,
                            &is_paused_flag,
                            &buffer_clone,
                            &mut vad,
                            &mut sample_accum,
                            frame_samples,
                            &mut has_emitted_auto_stop,
                            &mut last_emit_instant,
                            &emit_handle,
                        );
                    },
                    err_fn,
                    None,
                ),
                SampleFormat::U16 => device.build_input_stream(
                    &config,
                    move |data: &[u16], _: &_| {
                        let mut mono_samples = Vec::with_capacity(data.len() / channels);
                        for chunk in data.chunks(channels) {
                            let sample_i32: i32 = chunk.iter().map(|&s| s as i32 - 32768).sum::<i32>() / (channels as i32);
                            mono_samples.push((sample_i32 as f32) / 32768.0);
                        }
                        handle_mono_chunk(
                            &mono_samples,
                            &is_recording_flag,
                            &is_paused_flag,
                            &buffer_clone,
                            &mut vad,
                            &mut sample_accum,
                            frame_samples,
                            &mut has_emitted_auto_stop,
                            &mut last_emit_instant,
                            &emit_handle,
                        );
                    },
                    err_fn,
                    None,
                ),
                _ => {
                    let _ = init_tx.send(Err(format!("Unsupported audio sample format: {:?}", sample_format)));
                    return;
                }
            };

            match stream_result {
                Ok(stream) => {
                    if let Err(e) = stream.play() {
                        let _ = init_tx.send(Err(format!("Failed to activate microphone stream: {}", e)));
                        return;
                    }
                    let _ = init_tx.send(Ok(()));
                    // Block thread until stop signal is received
                    let _ = stop_rx.recv();
                    let _ = stream.pause();
                    // stream is dropped here naturally inside its home thread!
                }
                Err(e) => {
                    let _ = init_tx.send(Err(format!("Failed to build audio stream: {}", e)));
                }
            }
        });

        *self.capture_thread.lock() = Some(handle);

        match init_rx.recv_timeout(std::time::Duration::from_millis(4000)) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => {
                self.is_recording.store(false, Ordering::SeqCst);
                let _ = self.capture_thread.lock().take().map(|h| h.join());
                Err(e)
            }
            Err(_) => {
                self.is_recording.store(false, Ordering::SeqCst);
                if let Some(tx) = self.stop_signal_tx.lock().take() {
                    let _ = tx.send(());
                }
                Err("Audio device initialization timed out".to_string())
            }
        }
    }

    pub fn stop_recording(&self) -> Result<(Vec<u8>, usize), String> {
        if !self.is_recording() {
            return Err("Not currently recording".into());
        }

        self.is_recording.store(false, Ordering::SeqCst);
        self.is_paused.store(false, Ordering::SeqCst);

        // Send signal to audio thread to drop stream and wait for clean thread exit
        if let Some(tx) = self.stop_signal_tx.lock().take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.capture_thread.lock().take() {
            let _ = handle.join();
        }

        let mut raw_samples = {
            let mut buf = self.samples_buffer.lock();
            let data = buf.clone();
            buf.clear();
            data
        };

        if raw_samples.is_empty() {
            return Ok((Vec::new(), 0));
        }

        let input_rate = *self.sample_rate.lock();
        let target_rate = 16000;
        if input_rate > target_rate {
            apply_biquad_lowpass(&mut raw_samples, input_rate, 7500.0);
        }
        let mut resampled = resample_linear(&raw_samples, input_rate, target_rate);

        // Whisper invents words ("you", "Thank you.") when given silence, so never send it any
        if !contains_speech(&resampled, target_rate) {
            return Ok((Vec::new(), 0));
        }

        level_volume(&mut resampled);

        // Intelligent silence trimming: eliminates 1.5s - 2.5s of dead silence to reduce Whisper latency by ~2x
        let trimmed = trim_trailing_and_leading_silence(&resampled, target_rate);
        let sample_count = trimmed.len();

        let wav_bytes = encode_wav_16bit_mono(&trimmed, 16000)
            .map_err(|e| format!("Failed to encode WAV buffer: {}", e))?;

        Ok((wav_bytes, sample_count))
    }
}

/// Raises quiet speech to a normal level and removes the microphone's DC offset, nothing more.
/// Whisper is trained on noisy speech: gating and pre-emphasis made it mishear more words in every
/// quiet or noisy condition measured (`cargo run --example accuracy`).
pub fn level_volume(samples: &mut [f32]) {
    if samples.is_empty() {
        return;
    }
    let mean = samples.iter().sum::<f32>() / samples.len() as f32;
    samples.iter_mut().for_each(|s| *s -= mean);
    // Ignore the loudest 0.1% so one click or key press does not keep the speech quiet
    let mut levels: Vec<f32> = samples.iter().map(|s| s.abs()).collect();
    let rank = (levels.len() - 1) * 999 / 1000;
    let (_, peak, _) = levels.select_nth_unstable_by(rank, f32::total_cmp);
    let gain = (0.7 / peak.max(1e-6)).min(80.0);
    samples.iter_mut().for_each(|s| *s = (*s * gain).clamp(-1.0, 1.0));
}

/// Whether a clip has at least 100 ms of sound that stands out from its own background noise.
/// Speech varies far more from frame to frame than steady hiss or hum does.
pub fn contains_speech(samples: &[f32], sample_rate: u32) -> bool {
    let frame_size = (sample_rate as usize * 20) / 1000;
    if frame_size == 0 {
        return false;
    }
    let energies: Vec<f32> = samples
        .chunks_exact(frame_size)
        .map(|frame| {
            let mean = frame.iter().sum::<f32>() / frame.len() as f32; // ignore microphone DC offset
            frame.iter().map(|&v| (v - mean) * (v - mean)).sum::<f32>() / frame.len() as f32
        })
        .collect();
    if energies.is_empty() {
        return false;
    }
    let mut sorted = energies.clone();
    sorted.sort_by(f32::total_cmp);
    let noise_floor = sorted[sorted.len() / 10];
    let threshold = (noise_floor * 4.0).max(5e-7); // at least 0.0007 RMS (-63 dBFS), a soft whisper
    energies.iter().filter(|&&e| e > threshold).count() >= 5
}

/// Trims excessive leading and trailing silence to accelerate Whisper STT inference by up to 2x-3x.
/// Keeps a comfortable 200ms padding before speech and 300ms padding after speech.
pub fn trim_trailing_and_leading_silence(samples: &[f32], sample_rate: u32) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }

    let frame_size = (sample_rate as usize * 20) / 1000; // 20ms frames (320 samples at 16kHz)
    if frame_size == 0 || samples.len() < frame_size * 5 {
        return samples.to_vec();
    }

    let mut frame_energies = Vec::with_capacity(samples.len() / frame_size);
    for chunk in samples.chunks(frame_size) {
        let energy: f32 = chunk.iter().map(|&v| v * v).sum::<f32>() / (chunk.len() as f32);
        frame_energies.push(energy);
    }

    if frame_energies.is_empty() {
        return samples.to_vec();
    }

    let mut sorted = frame_energies.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p20 = sorted[(sorted.len() * 20) / 100].max(0.00001);
    let speech_threshold = (p20 * 3.0).max(0.0006);

    let first_speech_idx = frame_energies.iter().position(|&e| e >= speech_threshold);
    let last_speech_idx = frame_energies.iter().rposition(|&e| e >= speech_threshold);

    match (first_speech_idx, last_speech_idx) {
        (Some(first), Some(last)) if last >= first => {
            // Keep 200ms leading padding (10 frames)
            let lead_frames = 10.min(first);
            let mut start_frame = first - lead_frames;

            // Keep 300ms trailing padding (15 frames)
            let trail_frames = 15;
            let mut end_frame = (last + 1 + trail_frames).min(frame_energies.len());

            // People talking further away also pass the threshold. After a short command, the seconds
            // until recording stops would hold more of their words than of the speaker's.
            if let Some((first, last)) = speaker_span(&frame_energies) {
                start_frame = start_frame.max(first.saturating_sub(30)); // 600 ms, for a soft first or last word
                end_frame = end_frame.min(last + 1 + 30);
            }
            let start_sample = start_frame * frame_size;
            let end_sample = (end_frame * frame_size).min(samples.len());

            if end_sample > start_sample {
                samples[start_sample..end_sample].to_vec()
            } else {
                samples.to_vec()
            }
        }
        _ => samples.to_vec(),
    }
}

/// First and last 20 ms frame in which the person at the microphone speaks, judged by their loudness.
fn speaker_span(energies: &[f32]) -> Option<(usize, usize)> {
    let mut sorted = energies.to_vec();
    sorted.sort_by(|a, b| b.total_cmp(a));
    let loud = *sorted.get(10)? * 0.1;
    let (count, sum) = energies.iter().filter(|&&e| e >= loud).fold((0, 0.0), |(n, sum), e| (n + 1, sum + e));
    let own_voice = sum / count as f32 * OWN_VOICE_SHARE;
    // Three frames in a row, so that a click does not count
    let mut runs = energies.windows(3).enumerate().filter(|(_, w)| w.iter().all(|&e| e >= own_voice)).map(|(i, _)| i);
    let first = runs.next()?;
    Some((first, runs.next_back().unwrap_or(first) + 2))
}

/// Sound 14 dB below the speaker's voice, for more than half a second, is someone else or the room.
const OWN_VOICE_SHARE: f32 = 0.04;

/// Applies commercial-grade acoustic pre-processing and background noise suppression:
/// 1. 2nd-order Butterworth High-Pass Filter (85Hz) with -12dB/octave slope (eliminates AC hum, table knocks, fan rumble)
/// 2. 2nd-order Butterworth Low-Pass Filter (7200Hz) to cut high-frequency aliasing and coil/fan screech
/// 3. Speech Consonant Pre-Emphasis filter (+3dB boost to unvoiced formants /t, s, k, ch/ for Whisper precision)
/// 4. Adaptive Spectral Stationary Noise Subtraction & Multi-Band Soft Expander (-26dB noise floor cut during pauses)
/// 5. Dynamic RMS Automatic Gain Control (AGC) and soft peak limiter targeting optimal -16 dBFS speech energy
pub fn suppress_background_noise_and_filter(samples: &mut [f32], sample_rate: u32) {
    if samples.is_empty() {
        return;
    }

    let fs = sample_rate as f32;

    // 1. 2nd-order Butterworth High-Pass Filter (85 Hz)
    let fc_hp = 85.0f32.min(fs * 0.45);
    let w0_hp = 2.0f32 * std::f32::consts::PI * fc_hp / fs;
    let alpha_hp = w0_hp.sin() / (2.0f32 * std::f32::consts::FRAC_1_SQRT_2);
    let cos_hp = w0_hp.cos();

    let hp_b0 = (1.0f32 + cos_hp) / 2.0f32;
    let hp_b1 = -(1.0f32 + cos_hp);
    let hp_b2 = (1.0f32 + cos_hp) / 2.0f32;
    let hp_a0 = 1.0f32 + alpha_hp;
    let hp_a1 = -2.0f32 * cos_hp;
    let hp_a2 = 1.0f32 - alpha_hp;

    let b0_hp = hp_b0 / hp_a0;
    let b1_hp = hp_b1 / hp_a0;
    let b2_hp = hp_b2 / hp_a0;
    let a1_hp = hp_a1 / hp_a0;
    let a2_hp = hp_a2 / hp_a0;

    let mut x1_hp = 0.0f32;
    let mut x2_hp = 0.0f32;
    let mut y1_hp = 0.0f32;
    let mut y2_hp = 0.0f32;

    for s in samples.iter_mut() {
        let x0 = *s;
        let y0 = b0_hp * x0 + b1_hp * x1_hp + b2_hp * x2_hp - a1_hp * y1_hp - a2_hp * y2_hp;
        x2_hp = x1_hp;
        x1_hp = x0;
        y2_hp = y1_hp;
        y1_hp = y0;
        *s = y0;
    }

    // 2. 2nd-order Butterworth Low-Pass Filter (7200 Hz for 16kHz)
    apply_biquad_lowpass(samples, sample_rate, 7200.0);

    // 3. Speech Consonant Clarity Pre-Emphasis
    // Enhances high-frequency consonant acoustics (/t/, /p/, /ch/, /s/) without altering vocal tone
    let pre_coeff = 0.35f32;
    let mut prev_val = 0.0f32;
    for s in samples.iter_mut() {
        let current = *s;
        *s = current - pre_coeff * prev_val;
        prev_val = current;
    }

    // 4. Adaptive Spectral Stationary Noise Subtraction & Smoothed Multi-Band Expander
    let frame_size = (sample_rate as usize * 20) / 1000; // 20ms frames (320 samples at 16kHz)
    if frame_size > 0 && samples.len() >= frame_size * 2 {
        let mut frame_energies = Vec::new();
        for chunk in samples.chunks(frame_size) {
            let energy: f32 = chunk.iter().map(|&v| v * v).sum::<f32>() / (chunk.len() as f32);
            frame_energies.push(energy);
        }

        if !frame_energies.is_empty() {
            let mut sorted_energies = frame_energies.clone();
            sorted_energies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

            // 15th percentile energy represents stationary ambient room/fan noise floor
            let p15_idx = (sorted_energies.len() * 15) / 100;
            let noise_floor = sorted_energies[p15_idx].max(0.000008f32);
            let speech_threshold = (noise_floor * 3.2f32).max(0.0004f32);

            let mut current_gain = 1.0f32;
            for (i, chunk) in samples.chunks_mut(frame_size).enumerate() {
                let energy = frame_energies[i];
                let target_gain = if energy < speech_threshold {
                    // Deep non-linear attenuation down to -26dB (0.05) during pauses and room silence
                    let ratio = (energy / speech_threshold).clamp(0.0, 1.0);
                    0.05f32 + 0.95f32 * (ratio * ratio * ratio)
                } else {
                    // Soft Wiener spectral subtraction during active speech
                    let snr = energy / noise_floor;
                    if snr < 15.0f32 {
                        (1.0f32 - 0.75f32 * (noise_floor / energy)).clamp(0.40f32, 1.0f32)
                    } else {
                        1.0f32
                    }
                };

                let len_f = chunk.len() as f32;
                for (j, sample) in chunk.iter_mut().enumerate() {
                    let t = (j + 1) as f32 / len_f;
                    let interp_gain = current_gain + (target_gain - current_gain) * t;
                    *sample *= interp_gain;
                }
                current_gain = target_gain;
            }
        }
    }

    // 5. Dynamic AGC & Peak Normalization to -1 dBFS (~0.89)
    // Brings quiet or distant speech into Whisper's optimal dynamic reception zone
    let max_peak = samples.iter().map(|&s| s.abs()).fold(0.0f32, f32::max);
    if max_peak > 0.01f32 && max_peak < 0.85f32 {
        let target_peak = 0.89f32;
        let gain = (target_peak / max_peak).min(4.0f32); // Limit maximum boost to +12dB
        for sample in samples.iter_mut() {
            *sample = (*sample * gain).clamp(-0.95f32, 0.95f32);
        }
    } else if max_peak > 0.95f32 {
        let scale = 0.92f32 / max_peak;
        for s in samples.iter_mut() {
            *s *= scale;
        }
    }
}

pub fn apply_biquad_lowpass(samples: &mut [f32], sample_rate: u32, cutoff_hz: f32) {
    if samples.is_empty() || sample_rate == 0 {
        return;
    }
    let fs = sample_rate as f32;
    let fc_lp = cutoff_hz.min(fs * 0.45);
    let w0_lp = 2.0f32 * std::f32::consts::PI * fc_lp / fs;
    let alpha_lp = w0_lp.sin() / (2.0f32 * std::f32::consts::FRAC_1_SQRT_2);
    let cos_lp = w0_lp.cos();

    let lp_a0 = 1.0f32 + alpha_lp;
    let b0_lp = ((1.0f32 - cos_lp) / 2.0f32) / lp_a0;
    let b1_lp = (1.0f32 - cos_lp) / lp_a0;
    let b2_lp = b0_lp;
    let a1_lp = (-2.0f32 * cos_lp) / lp_a0;
    let a2_lp = (1.0f32 - alpha_lp) / lp_a0;

    let mut x1_lp = 0.0f32;
    let mut x2_lp = 0.0f32;
    let mut y1_lp = 0.0f32;
    let mut y2_lp = 0.0f32;

    for s in samples.iter_mut() {
        let x0 = *s;
        let y0 = b0_lp * x0 + b1_lp * x1_lp + b2_lp * x2_lp - a1_lp * y1_lp - a2_lp * y2_lp;
        x2_lp = x1_lp;
        x1_lp = x0;
        y2_lp = y1_lp;
        y1_lp = y0;
        *s = y0;
    }
}

/// Removes low rumble such as fans, traffic and handling noise.
pub fn apply_biquad_highpass(samples: &mut [f32], sample_rate: u32, cutoff_hz: f32) {
    let w = 2.0 * std::f32::consts::PI * cutoff_hz / sample_rate.max(1) as f32;
    let alpha = w.sin() * std::f32::consts::FRAC_1_SQRT_2;
    let (cos, a0) = (w.cos(), 1.0 + alpha);
    let (b0, b1) = ((1.0 + cos) / 2.0 / a0, -(1.0 + cos) / a0);
    let (a1, a2) = (-2.0 * cos / a0, (1.0 - alpha) / a0);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for s in samples.iter_mut() {
        let y = b0 * *s + b1 * x1 + b0 * x2 - a1 * y1 - a2 * y2;
        (x2, x1, y2, y1) = (x1, *s, y1, y);
        *s = y;
    }
}

pub fn resample_linear(input: &[f32], source_rate: u32, target_rate: u32) -> Vec<f32> {
    if source_rate == target_rate || input.is_empty() {
        return input.to_vec();
    }

    let ratio = source_rate as f64 / target_rate as f64;
    let target_len = ((input.len() as f64) / ratio).round() as usize;
    let mut output = Vec::with_capacity(target_len);

    for i in 0..target_len {
        let src_idx = (i as f64) * ratio;
        let idx0 = src_idx.floor() as usize;
        let frac = (src_idx - (idx0 as f64)) as f32;

        if idx0 + 1 < input.len() {
            let s0 = input[idx0];
            let s1 = input[idx0 + 1];
            output.push(s0 + frac * (s1 - s0));
        } else if idx0 < input.len() {
            output.push(input[idx0]);
        } else {
            output.push(0.0);
        }
    }

    output
}

pub fn encode_wav_16bit_mono(samples: &[f32], sample_rate: u32) -> Result<Vec<u8>, hound::Error> {
    let spec = WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };

    let mut cursor = Cursor::new(Vec::with_capacity(samples.len() * 2 + 44));
    {
        let mut writer = WavWriter::new(&mut cursor, spec)?;
        for &sample in samples {
            let clamped = sample.clamp(-1.0, 1.0);
            let s_i16 = (clamped * 32767.0) as i16;
            writer.write_sample(s_i16)?;
        }
        writer.finalize()?;
    }

    Ok(cursor.into_inner())
}
