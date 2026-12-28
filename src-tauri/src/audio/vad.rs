/// Local Voice Activity Detection (VAD) Engine
/// Decides, frame by frame, whether the user is speaking, and when they have finished.
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct VadConfig {
    pub sample_rate: u32,
    pub frame_size_ms: usize,
    pub energy_threshold_ratio: f32,
    pub zcr_speech_threshold: f32,
    pub silence_cutoff_ms: u64,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            sample_rate: 16000,
            frame_size_ms: 30, // 30ms frames (480 samples at 16kHz)
            energy_threshold_ratio: 4.0,
            zcr_speech_threshold: 0.08,
            silence_cutoff_ms: 2500, // 2.5s silence stops dictation (conversational 2 to 3s wait)
        }
    }
}

/// Loudness of the last three seconds, enough to hold a pause between words.
const RECENT_FRAMES: usize = 100;
/// Nothing said at all: give up instead of recording forever.
const NOTHING_SAID_MS: u64 = 30_000;
/// Shorter sounds, such as a cough or a click, are not yet dictation.
const ENOUGH_SPEECH_MS: u64 = 240;
/// Bridges the short gaps between words.
const SPEECH_HANGOVER_MS: u64 = 400;
/// Sound more than 10 dB below the speaker's voice is the room or someone further away. Measured with
/// speakers who drop to half their volume: none was cut off, and nearby talk rarely kept it going.
const VOICE_SHARE: f32 = 0.1;
/// Unbroken speech that counts as going on after a pause.
const SPEAKING_AGAIN_MS: u64 = 90;
/// Below this (-66 dBFS) even a whisper cannot be understood.
const FAINTEST: f32 = 2.5e-7;

pub struct VoiceActivityDetector {
    config: VadConfig,
    recent: VecDeque<f32>,
    /// Average energy of the speaker's voice so far.
    voice: f32,
    speech_ms: u64,
    silence_ms: u64,
    elapsed_ms: u64,
    hangover_ms: u64,
    burst_ms: u64,
}

impl VoiceActivityDetector {
    pub fn new(config: VadConfig) -> Self {
        Self {
            config,
            recent: VecDeque::with_capacity(RECENT_FRAMES),
            voice: 0.0,
            speech_ms: 0,
            silence_ms: 0,
            elapsed_ms: 0,
            hangover_ms: 0,
            burst_ms: 0,
        }
    }

    /// Processes a chunk of 16-bit PCM audio samples.
    /// Returns (is_speech: bool, should_auto_stop: bool).
    ///
    /// Nothing here depends on a fixed loudness, so soft voices and quiet microphones work too:
    /// speech must stand out from the room as it was in the last seconds, and be about as loud as
    /// the speaker has been, which leaves out a fan that starts or people talking further away.
    pub fn process_frame(&mut self, samples: &[i16]) -> (bool, bool) {
        if samples.is_empty() {
            return (false, false);
        }
        let count = samples.len() as f32;
        let mean = samples.iter().map(|&s| s as f32).sum::<f32>() / count; // microphone DC offset
        let energy = samples.iter().map(|&s| ((s as f32 - mean) / 32768.0).powi(2)).sum::<f32>() / count;
        let frame_ms = (samples.len() as u64 * 1000).checked_div(self.config.sample_rate as u64).unwrap_or(30).max(1);

        self.elapsed_ms += frame_ms;
        if self.recent.len() == RECENT_FRAMES {
            self.recent.pop_front();
        }
        self.recent.push_back(energy);
        let mut sorted: Vec<f32> = self.recent.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        let room = sorted[sorted.len() / 10];

        let is_speech = energy > (room * self.config.energy_threshold_ratio).max(self.voice * VOICE_SHARE).max(FAINTEST);
        if is_speech {
            // Settles quickly on the first words, then follows the speaker slowly
            let weight = if self.speech_ms < 600 { 0.2 } else { 0.03 };
            self.voice += (energy - self.voice) * weight;
            self.speech_ms += frame_ms;
            self.burst_ms += frame_ms;
            // A click or a stray syllable from across the room does not restart the wait
            if self.burst_ms >= SPEAKING_AGAIN_MS || self.hangover_ms > 0 {
                self.silence_ms = 0;
                self.hangover_ms = SPEECH_HANGOVER_MS;
            }
        } else if self.hangover_ms > 0 {
            self.burst_ms = 0;
            self.hangover_ms = self.hangover_ms.saturating_sub(frame_ms);
        } else {
            self.burst_ms = 0;
            self.silence_ms += frame_ms;
        }

        // Someone who talks from the first instant leaves no quiet room to compare with until the first
        // pause, so look back at what was already said
        if self.speech_ms < ENOUGH_SPEECH_MS {
            let said: Vec<f32> = self.recent.iter().copied().filter(|&e| e > (room * self.config.energy_threshold_ratio).max(FAINTEST)).collect();
            if said.len() as u64 * frame_ms >= ENOUGH_SPEECH_MS {
                self.voice = said.iter().sum::<f32>() / said.len() as f32;
                self.speech_ms = ENOUGH_SPEECH_MS;
                self.silence_ms = 0;
                self.hangover_ms = SPEECH_HANGOVER_MS;
            }
        }

        let has_spoken = self.speech_ms >= ENOUGH_SPEECH_MS;
        let wait = if has_spoken { self.config.silence_cutoff_ms } else { NOTHING_SAID_MS.max(self.config.silence_cutoff_ms) };
        (is_speech, self.silence_ms >= wait || (!has_spoken && self.elapsed_ms >= wait))
    }

    pub fn reset(&mut self) {
        *self = Self::new(self.config.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vad_silence_detection() {
        let mut vad = VoiceActivityDetector::new(VadConfig::default());
        let silence_frame = vec![0i16; 480];

        for _ in 0..15 {
            let (is_speech, auto_stop) = vad.process_frame(&silence_frame);
            assert!(!is_speech, "Silence frame should not be speech");
            assert!(!auto_stop, "Auto stop should not trigger without prior speech");
        }
    }

    /// BUG-108: with a soft voice, or when nothing was said, recording never stopped by itself.
    #[test]
    fn soft_voices_stop_too_and_an_empty_recording_ends() {
        let frame = |level: f32| -> Vec<i16> { (0..480).map(|i| ((i as f32 * 0.06).sin() * level) as i16).collect() };
        for level in [12_000.0, 1_000.0, 150.0] {
            let mut vad = VoiceActivityDetector::new(VadConfig::default());
            let (talk, pause) = (frame(level), frame(3.0));
            for n in 0..100 {
                // Two words, a short gap, and so on
                let stop = vad.process_frame(if n % 10 < 7 { &talk } else { &pause }).1;
                assert!(!stop, "stopped while speaking at level {level}");
            }
            let after = (0..200).find(|_| vad.process_frame(&pause).1);
            assert!(after.is_some_and(|n| (90..110).contains(&n)), "level {level}: {after:?}");
        }
        let mut vad = VoiceActivityDetector::new(VadConfig::default());
        let after = (0..2_000).find(|_| vad.process_frame(&frame(3.0)).1).unwrap();
        assert!((990..1_010).contains(&after), "about 30 seconds, not {after} frames");
    }

    #[test]
    fn test_vad_speech_and_cutoff() {
        let mut vad = VoiceActivityDetector::new(VadConfig {
            silence_cutoff_ms: 100, // 100ms for quick test
            ..Default::default()
        });

        // 1. Calibrate with silence
        let silence_frame = vec![0i16; 480];
        for _ in 0..10 {
            vad.process_frame(&silence_frame);
        }

        // 2. Synthesize speech frames (high energy alternating waveform across 10 frames = 300ms)
        let mut speech_frame = Vec::with_capacity(480);
        for i in 0..480 {
            let val = if i % 4 < 2 { 15000i16 } else { -15000i16 };
            speech_frame.push(val);
        }

        for _ in 0..10 {
            let (is_speech, _) = vad.process_frame(&speech_frame);
            assert!(is_speech, "High-energy alternating wave should be detected as speech");
        }

        // 3. Short pause within hangover (e.g. 5 frames * 30ms = 150ms < 400ms hangover)
        for _ in 0..5 {
            let (_, should_stop) = vad.process_frame(&silence_frame);
            assert!(!should_stop, "Speech hangover should prevent auto-stop during short breathing pause");
        }

        // 4. Followed by sustained silence exceeding hangover + cutoff (20 frames * 30ms = 600ms > 400ms + 100ms)
        let mut auto_stopped = false;
        for _ in 0..20 {
            let (_, should_stop) = vad.process_frame(&silence_frame);
            if should_stop {
                auto_stopped = true;
                break;
            }
        }

        assert!(auto_stopped, "VAD should trigger auto-stop after speech followed by sustained silence");
    }
}
