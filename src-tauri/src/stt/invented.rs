//! Whisper invents phrases ("Thanks for watching!") when a clip holds only key clicks, taps or
//! breathing. A clip with almost no voice in it must therefore produce believable text to be used.

/// How much of a 16 kHz clip sounds like someone talking.
pub struct Sound {
    /// Almost no voiced sound (a steady pitch). True for noise, whispering and very short words.
    pub little_voice: bool,
    /// Voiced time, counted only up to `CERTAIN_VOICE_MS`.
    voiced_ms: usize,
    /// Time that stands out from the background noise.
    active_ms: usize,
}

const RATE: usize = 16_000;
/// Clicks, breaths and taps measured up to 200 ms, and ordinary short sentences 400 ms or more.
const ENOUGH_VOICE_MS: usize = 250;
/// Repeated tapping reaches more. The favourite inventions take at least this long to really say.
const CERTAIN_VOICE_MS: usize = 400;

pub fn examine(samples: &[f32]) -> Sound {
    let mut clip = samples.to_vec();
    crate::audio::apply_biquad_highpass(&mut clip, RATE as u32, 70.0);
    const FRAME: usize = RATE / 25; // 40 ms
    const HOP: usize = RATE / 100; // 10 ms
    let energies: Vec<f32> =
        clip.windows(FRAME).step_by(HOP).map(|f| f.iter().map(|v| v * v).sum::<f32>() / FRAME as f32).collect();
    let mut sorted = energies.clone();
    sorted.sort_by(f32::total_cmp);
    let Some(&floor) = sorted.get(sorted.len() / 10) else {
        return Sound { little_voice: true, voiced_ms: 0, active_ms: 0 };
    };

    // Relative to the clip itself, so a very quiet recording counts just as much as a loud one
    let faint = sorted[(sorted.len() - 1) * 19 / 20] * 1e-3 + 1e-14;

    let mut voiced_ms = 0;
    for (frame, energy) in clip.windows(FRAME).step_by(HOP).zip(&energies) {
        if *energy > (floor * 2.0).max(faint) && has_pitch(frame) {
            voiced_ms += 10;
            if voiced_ms >= CERTAIN_VOICE_MS {
                break; // ordinary speech: no need to look at the rest
            }
        }
    }
    let active = energies.iter().filter(|&&e| e > (floor * 4.0).max(faint)).count();
    Sound { little_voice: voiced_ms < ENOUGH_VOICE_MS, voiced_ms, active_ms: active * 10 }
}

/// Whether the frame repeats itself at the pitch of a human voice (70 to 400 Hz).
fn has_pitch(frame: &[f32]) -> bool {
    (RATE / 400..RATE / 70).any(|lag| {
        let (now, later) = (&frame[..frame.len() - lag], &frame[lag..]);
        let (mut both, mut a, mut b) = (0.0f32, 1e-12f32, 1e-12f32);
        for (x, y) in now.iter().zip(later) {
            both += x * y;
            a += x * x;
            b += y * y;
        }
        // The last factor rejects taps, which die away quickly instead of holding their level
        both / (a * b).sqrt() * (a.min(b) / a.max(b)).sqrt() > 0.6
    })
}

impl Sound {
    /// Whether `text` was probably made up. `confidence` is the average log-probability, if known.
    pub fn did_not_say(&self, text: &str, confidence: Option<f32>) -> bool {
        if self.voiced_ms >= CERTAIN_VOICE_MS || text.is_empty() {
            return false;
        }
        let words: Vec<String> = text
            .to_lowercase()
            .split_whitespace()
            .map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
            .filter(|w| !w.is_empty())
            .collect();
        let line = words.join(" ");
        const FAVOURITES: &[&str] = &[
            "for watching", "subscribe", "more videos", "see you next time", "see you in the next",
            "go back to the next one", "going to make a video", "we moved on",
        ];
        if FAVOURITES.iter().any(|f| line.contains(f)) {
            return true;
        }
        if !self.little_voice {
            return false;
        }
        // Nobody says more than about eleven words a second
        let too_many = words.len() > 1 + self.active_ms / 90;
        // "Shh", "Pfft", "Tch"
        let only_noises = words.iter().all(|w| !w.contains(|c: char| "aeiouy".contains(c) || c.is_numeric() || !c.is_ascii()));
        too_many || only_noises || confidence.is_some_and(|c| c < -0.45)
    }
}

/// Share of words (0 to 1) that two listens have in common. Real words stay, invented ones change.
#[cfg(any(target_os = "macos", test))] // the second listen runs only in the built-in Mac engine
pub fn shared_words(a: &str, b: &str) -> f32 {
    const NUMBERS: &[&str] =
        &["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    let words = |t: &str| -> Vec<String> {
        t.to_lowercase().split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            // The same number may be written "6" once and "six" the next time
            .map(|w| w.parse::<usize>().ok().and_then(|n| NUMBERS.get(n)).copied().unwrap_or(w).to_string())
            .collect()
    };
    let (a, b) = (words(a), words(b));
    // "Never mind" and "Nevermind" are the same words
    if !a.is_empty() && a.concat() == b.concat() {
        return 1.0;
    }
    a.iter().filter(|w| b.contains(w)).count() as f32 / a.len().max(b.len()).max(1) as f32
}

/// Whether the text resembles the hint given to Whisper ("... and then we moved on") or its usual
/// inventions. People do say these, so it is only a reason to listen again.
#[cfg(any(target_os = "macos", test))] // the second listen runs only in the built-in Mac engine
pub fn sounds_familiar(text: &str) -> bool {
    let line = text.to_lowercase();
    ["moved on", "talking about it", "thinking about it", "for watching", "subscribe", "let's go", "next one"]
        .iter()
        .any(|f| line.contains(f))
}

/// Whether the whole text is one phrase of three or more words said again and again, which is
/// how Whisper fills a recording that holds no clear speech.
#[cfg(any(target_os = "macos", test))] // the second listen runs only in the built-in Mac engine
pub fn goes_in_circles(text: &str) -> bool {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty() && *w != "and")
        .map(String::from)
        .collect();
    (3..=words.len() / 2).any(|n| words.len().is_multiple_of(n) && words.chunks(n).all(|c| c == &words[..n]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: usize, level: f32) -> Vec<f32> {
        (0..RATE * ms / 1000).map(|i| (i as f32 * 150.0 * std::f32::consts::TAU / RATE as f32).sin() * level).collect()
    }

    #[test]
    fn text_from_a_clip_without_voice_must_be_believable() {
        let mut clicks = vec![0.0; RATE * 2];
        for start in [500, 9_000, 25_000] {
            for i in 0..400 {
                clicks[start + i] = if (i * i) % 7 < 3 { 0.2 } else { -0.2 } * (1.0 - i as f32 / 400.0);
            }
        }
        let sound = examine(&clicks);
        for made_up in ["Thanks for watching. Bye bye.", "I'm going to go back to the next one.", "I'm going to go.", "Pfft! Pfft!"] {
            assert!(sound.did_not_say(made_up, Some(-0.05)), "{made_up}");
        }
        assert!(!sound.did_not_say("Stop.", Some(-0.1)), "a short clipped word is still allowed");
        assert!(sound.did_not_say("Stop.", Some(-0.9)));
        assert!(!sound.did_not_say("", None));
    }

    #[test]
    fn spoken_text_is_never_doubted() {
        let mut voice = vec![0.0; RATE / 2];
        voice.extend(tone(600, 0.2));
        voice.extend(vec![0.0; RATE / 2]);
        for level in [1.0, 0.01, 0.0005] {
            let quieter: Vec<f32> = voice.iter().map(|v| v * level).collect();
            assert!(!examine(&quieter).did_not_say("Thanks for watching.", Some(-0.9)), "level {level}");
        }
    }

    #[test]
    fn two_listens_are_compared_by_their_words() {
        for (a, b) in [("Never mind.", "Nevermind."), ("Bye bye.", "Bye-bye!"), ("6.", "Six."), ("Please send it on Friday.", "He sent it on Friday.")] {
            assert!(shared_words(a, b) >= 0.5, "{a} {b}");
        }
        for (a, b) in [("And then we moved on.", ""), ("I'm going to go.", "Thank you."), ("", "")] {
            assert!(shared_words(a, b) < 0.2, "{a} {b}");
        }
    }

    #[test]
    fn echoes_of_the_hint_are_noticed() {
        assert!(sounds_familiar("And then we moved on to the end of the day.") && sounds_familiar("Thanks for watching!"));
        assert!(!sounds_familiar("Please move the meeting to Friday."));
    }

    #[test]
    fn repeated_phrases_are_noticed() {
        assert!(goes_in_circles("I was thinking about it, and I was thinking about it. I was thinking about it, and I was thinking about it."));
        assert!(goes_in_circles("I'm not going to do it. I'm not going to do it."));
        for fine in ["No, no, no.", "Bye bye.", "", "Send it to Sam and send it to Tom.", "Please send the report on Friday."] {
            assert!(!goes_in_circles(fine), "{fine}");
        }
    }

    #[test]
    fn tiny_clips_do_not_panic() {
        assert!(examine(&[]).little_voice && examine(&[0.1; 100]).little_voice);
    }
}
