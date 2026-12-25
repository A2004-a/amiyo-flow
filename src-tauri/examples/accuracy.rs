//! Developer benchmark: word error rate and speed of the full dictation chain on spoken test sentences.
//! Run: cargo run --release --example accuracy [model-file]
#[cfg(target_os = "macos")]
fn main() {
    use amiyo_flow_lib::{ai, audio, db::Database, security::network_audit::NetworkAuditor, stt};
    use std::{path::PathBuf, process::Command, time::Instant};

    const SENTENCES: &[&str] = &[
        "Please open port eighty on the server and restart the service",
        "I excel at writing and every word matters in this document",
        "She actually likes the blue one, so let's keep it",
        "I mean what I say and I say what I mean",
        "There is no way we can finish this by Monday",
        "He said that that was the right answer",
        "The charging device is on the kitchen table next to the lamp",
        "You know the answer, so just tell me what you think",
        "We need to wait for the results before we make a decision",
        "Can you send me the invoice for the last two months",
        "The doctor said I should rest for a week and drink more water",
        "Turn left at the traffic light, then go straight for two kilometres",
        "I would like to order a large coffee and a slice of cake",
        "My flight leaves at six thirty in the morning from terminal three",
        "The new version is faster, but it uses more memory",
        "Is there anything else that you need from me today",
        "It was very, very cold last night",
        "Write a function that sorts a list and returns the largest number",
        "I like the design, it looks like something from a magazine",
        "The period after the war was a time of great change",
        "My name is Amiyo Garai and I live in the city",
        "Ask Claude to explain this code and then check it in ChatGPT",
        "I use Gemini for search and DeepSeek for maths",
        "Open Antigravity and start a new project",
        "I installed Docker and Kubernetes on Windows 11",
        "Please write the interface in TypeScript",
        "OpenCode is running in the other window",
        "Hello, this is Amiyo, please call me back",
        "The meeting is on Thursday the fourteenth of March",
        "Could you please check whether the payment went through",
        "My mother bought three kilos of rice and some fresh vegetables",
        "The teacher asked us to finish the chapter by next week",
        "We should have left earlier because the traffic is terrible",
        "The battery lasts about ten hours if you lower the brightness",
        "I am not sure whether they will accept the offer",
        "Reply to the email and tell them we will be ready on Friday",
        "The weather was beautiful, so we walked along the river",
        "Her brother works at a hospital in the north of the country",
        "Save the file, close the program and restart the computer",
        "Nobody knew what had happened until the police arrived",
    ];
    // Other accents: AMIYO_BENCH_VOICES="Aman,Tara,Rishi"
    let voices = std::env::var("AMIYO_BENCH_VOICES").unwrap_or_else(|_| "Samantha,Daniel,Rishi".into());
    let voices: Vec<&str> = voices.split(',').collect();

    let words = |t: &str| -> Vec<String> {
        // "80" for "eighty" is correct dictation, so spell both sides the same way before comparing
        let mut t = format!(" {} ", t.to_lowercase().replace("6.30", "six thirty").replace("6:30", "six thirty").replace("2km", "two kilometers"));
        for (from, to) in [("80", "eighty"), (" 3", " three"), (" 2 ", " two "), ("deep seek", "deepseek"), ("open code", "opencode"), (" 14th", " fourteenth"), (" 10 ", " ten "), ("kilometres", "kilometers"), (" km", " kilometers")] {
            t = t.replace(from, to);
        }
        t
            .replace(['-', '’'], " ")
            .split_whitespace()
            .map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
            .filter(|w: &String| !w.is_empty())
            .collect()
    };
    let distance = |a: &[String], b: &[String]| -> usize {
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, x) in a.iter().enumerate() {
            let mut prev = row[0];
            row[0] = i + 1;
            for (j, y) in b.iter().enumerate() {
                let cur = row[j + 1];
                row[j + 1] = (prev + usize::from(x != y)).min(cur + 1).min(row[j] + 1);
                prev = cur;
            }
        }
        row[b.len()]
    };

    let model = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/models/ggml-base.en-q5_1.bin")
    });
    let db = Database::new_in_memory().unwrap();
    let (dictionary, snippets) = (db.get_dictionary().unwrap(), db.get_snippets().unwrap());
    let prompt = if std::env::var("AMIYO_BENCH_NOPROMPT").is_ok() { String::new() } else { stt::prompt_sentence(&stt::prompt_terms(&dictionary)) };
    let router = ai::router::AiRouterConfig::default();
    let auditor = NetworkAuditor::new();
    let rt = tokio::runtime::Runtime::new().unwrap();
    stt::native::warmup(&model).unwrap();

    // (name, speaking rate, speech level, hiss level, background talker level)
    const CONDITIONS: &[(&str, &str, f32, f32, f32)] = &[
        ("normal", "175", 0.25, 0.002, 0.0),
        ("fast", "240", 0.25, 0.002, 0.0),
        ("quiet", "175", 0.03, 0.0005, 0.0),
        ("whisper-quiet", "175", 0.01, 0.0004, 0.0),
        ("noisy room", "175", 0.15, 0.02, 0.0),
        ("people talking", "175", 0.20, 0.002, 0.03),
    ];
    let speak = |text: &str, voice: &str, rate: &str, tag: &str| -> Vec<f32> {
        let path = std::env::temp_dir().join(format!("amiyo_bench_{}_{tag}.wav", std::process::id()));
        Command::new("say").args(["-v", voice, "-r", rate, "--data-format=LEI16@48000", "-o"]).arg(&path).arg(text).status().unwrap();
        let samples = hound::WavReader::open(&path).unwrap().samples::<i16>().map(|s| s.unwrap() as f32 / 32768.0).collect();
        let _ = std::fs::remove_file(&path);
        samples
    };
    let background = speak("The committee discussed several unrelated matters including parking, lunch and the weather in the northern region last week before moving on to budgets.", "Karen", "175", "bg");
    // Speech synthesis is the slow part, so prepare every clip in parallel
    let clips: Vec<Vec<Vec<f32>>> = ["175", "240"].iter().map(|rate| std::thread::scope(|scope| {
        let jobs: Vec<_> = SENTENCES.iter().enumerate().map(|(i, s)| {
            let (speak, voice) = (&speak, voices[i % voices.len()]);
            scope.spawn(move || speak(s, voice, rate, &format!("{rate}_{i}")))
        }).collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    })).collect();

    let show = std::env::var("AMIYO_BENCH_SHOW").is_ok();
    println!("{:<15} {:>9} {:>9} {:>9} {:>8}", "condition", "filtered", "leveled", "final", "ms");
    for (name, rate, level, hiss, talker) in CONDITIONS {
        let (mut total, mut filtered_err, mut leveled_err, mut final_err, mut times) = (0, 0, 0, 0, Vec::new());
        for (i, sentence) in SENTENCES.iter().enumerate() {
            let mut seed = 7u32 + i as u32;
            let mut low: Vec<f32> = clips[usize::from(*rate == "240")][i].iter().enumerate().map(|(n, s)| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                s * level + ((seed >> 16) as f32 / 32768.0 - 1.0) * hiss + background[n % background.len()] * talker
            }).collect();
            audio::apply_biquad_lowpass(&mut low, 48_000, 7500.0);
            let plain = audio::resample_linear(&low, 48_000, 16_000);
            if !audio::contains_speech(&plain, 16_000) {
                println!("  {name}: rejected as silence: {sentence}");
            }
            let mut filtered = plain.clone();
            audio::suppress_background_noise_and_filter(&mut filtered, 16_000);
            let filtered = audio::trim_trailing_and_leading_silence(&filtered, 16_000);
            let mut leveled = plain;
            audio::level_volume(&mut leveled);
            let leveled = audio::trim_trailing_and_leading_silence(&leveled, 16_000);
            let run = |s: &[f32]| stt::native::transcribe(&model, &audio::encode_wav_16bit_mono(s, 16_000).unwrap(), Some("auto"), Some(&prompt)).unwrap();
            let a = run(&filtered);
            let started = Instant::now();
            let b = run(&leveled);
            times.push(started.elapsed().as_millis());
            let c = rt.block_on(ai::clean_transcript_routed_full(&router, &b, "Professional", "TextEdit", &dictionary, &snippets, &auditor, true, true, true, true, &[])).unwrap();
            let want = words(sentence);
            total += want.len();
            let errors = [&a, &b, &c].map(|t| distance(&want, &words(t)));
            filtered_err += errors[0];
            leveled_err += errors[1];
            final_err += errors[2];
            if show && errors.iter().any(|e| *e > 0) {
                println!("  SAID {sentence}\n    filtered {}: {a}\n    leveled  {}: {b}\n    final    {}: {c}", errors[0], errors[1], errors[2]);
            }
        }
        times.sort();
        let pct = |e: usize| format!("{:.1}%", 100.0 * e as f64 / total as f64);
        println!("{name:<15} {:>9} {:>9} {:>9} {:>8}", pct(filtered_err), pct(leveled_err), pct(final_err), times[times.len() / 2]);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
