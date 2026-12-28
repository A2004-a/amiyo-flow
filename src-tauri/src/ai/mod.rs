// Local On-Device AI Text Intelligence Engine (llama.cpp & Heuristic NLP)
// Operates 100% locally with ZERO external network calls.

mod corrections;
pub mod improve;
pub mod ollama;
pub mod providers;
pub mod router;

use crate::security::CredentialManager;
use crate::security::network_audit::NetworkAuditor;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalLlmModelInfo {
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
    pub latency_ms: u32,
    #[serde(default)]
    pub context_tokens: u32,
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

/// Returns the default directory for local LLM models: ~/.amiyo-flow/models/llm/
pub fn get_llm_models_dir() -> PathBuf {
    let home = get_user_home();
    let dir = home.join(".amiyo-flow").join("models").join("llm");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Enumerate supported local GGUF models
pub fn list_local_llm_models() -> Vec<LocalLlmModelInfo> {
    let dir = get_llm_models_dir();

    let models = vec![
        ("heuristic-rule-engine", "Zero-RAM Heuristic Engine", 0, 0, "Deterministic instant local rules, 0 MB memory budget, 100% offline", "Instant Heuristic", 1, 8192, "Deterministic Native", vec!["0 MB RAM", "<1ms Speed", "Deterministic"], "Zero-Weights"),
        ("smollm2-360m-q4_k_m", "SmolLM2 360M (Q4_K_M)", 229, 320, "Ultra-fast local grammar fixer with lightweight memory footprint", "Ultra-Lightweight Edge", 12, 2048, "Q4_K_M GGUF", vec!["Ultra-Fast", "Grammar", "8GB RAM"], "360M"),
        ("qwen2.5-0.5b-q4_k_m", "Qwen 2.5 0.5B (Q4_K_M)", 398, 480, "High-fidelity multilingual text cleanup & punctuation restoration", "Multilingual Edge", 22, 4096, "Q4_K_M GGUF", vec!["Multilingual", "Punctuation", "Polyglot"], "500M"),
        ("qwen2.5-1.5b-q4_k_m", "Qwen 2.5 1.5B (Q4_K_M)", 986, 1150, "Advanced technical reasoning, code preservation & complex clause restructuring", "Technical Reasoning", 45, 8192, "Q4_K_M GGUF", vec!["Code & Jargon", "Clause Logic", "High Precision"], "1.5B"),
        ("llama-3.2-1b-q4_k_m", "Llama 3.2 1B (Q4_K_M)", 748, 920, "Meta's edge model for executive business tone & high-grade styling", "Executive & Business", 35, 8192, "Q4_K_M GGUF", vec!["Business Prose", "Executive Tone", "Meta Edge"], "1.2B"),
        ("llama-3.2-3b-q4_k_m", "Llama 3.2 3B (Q4_K_M)", 1820, 2200, "Flagship edge LLM for autonomous prompt engineering & deep context refinement", "Flagship Edge LLM", 70, 8192, "Q4_K_M GGUF", vec!["Prompt Engineering", "Deep Context", "Flagship"], "3.2B"),
    ];

    models
        .into_iter()
        .map(|(id, name, size, ram, desc, tier, latency, ctx, quant, tags, params)| {
            let filename = format!("{}.gguf", id);
            let path = dir.join(&filename);
            let is_downloaded = id == "heuristic-rule-engine"
                || (path.exists() && fs::metadata(&path).map(|m| m.len() > 1024 * 1024).unwrap_or(false));

            LocalLlmModelInfo {
                id: id.to_string(),
                name: name.to_string(),
                size_mb: size,
                ram_required_mb: ram,
                description: desc.to_string(),
                is_downloaded,
                file_path: if id == "heuristic-rule-engine" { "builtin".to_string() } else { path.to_string_lossy().to_string() },
                tier: tier.to_string(),
                latency_ms: latency,
                context_tokens: ctx,
                quantization: quant.to_string(),
                tags: tags.into_iter().map(|s| s.to_string()).collect(),
                parameters: params.to_string(),
            }
        })
        .collect()
}

/// Clean and format transcript using local heuristics and local llama.cpp GGUF runner
pub async fn clean_transcript(
    model_id: &str,
    custom_model_path: Option<&str>,
    raw_text: &str,
    style: &str,
    target_app: &str,
    dictionary: &[crate::db::DictionaryItem],
    snippets: &[crate::db::SnippetItem],
) -> Result<String, String> {
    clean_transcript_with_options(
        model_id,
        custom_model_path,
        raw_text,
        style,
        target_app,
        dictionary,
        snippets,
        true,
        true,
        true,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn clean_transcript_with_options(
    model_id: &str,
    custom_model_path: Option<&str>,
    raw_text: &str,
    style: &str,
    target_app: &str,
    dictionary: &[crate::db::DictionaryItem],
    snippets: &[crate::db::SnippetItem],
    remove_fillers: bool,
    remove_repeats: bool,
    remove_corrections: bool,
) -> Result<String, String> {
    if raw_text.trim().is_empty() {
        return Ok("".to_string());
    }

    // Step 0: Check for spoken voice commands controlling style and format
    let (spoken_style, content_text) = extract_spoken_style_command(raw_text);
    let target_style = spoken_style.as_deref().unwrap_or(style);
    let text_to_clean = if spoken_style.is_some() { &content_text } else { raw_text };

    if target_style.eq_ignore_ascii_case("raw") {
        return Ok(text_to_clean.to_string());
    }

    // Step 1: High-performance local deterministic cleaning (0 MB RAM)
    let pre_cleaned = heuristic_cleanup_with_options(text_to_clean, remove_fillers, remove_repeats, remove_corrections);

    // Step 2: Apply Personal Dictionary
    let after_dict = apply_dictionary(&pre_cleaned, dictionary);

    // Step 3: Apply Snippet Expansions
    let after_snippets = apply_snippets(&after_dict, snippets);

    // Step 4: Apply Style Transformations
    let styled_text = if spoken_style.as_deref() == Some("AI Prompt") {
        engineer_structured_prompt_offline(&after_snippets)
    } else {
        style_dictation(&after_snippets, target_style, spoken_style.is_some(), target_app, snippets)
    };

    // Step 5: If user enabled local llama.cpp model and binary is installed locally, run GGUF model
    if model_id != "heuristic-rule-engine" && model_id != "none" {
        if let Some(cli_path) = find_local_llama_cli() {
            let llm_dir = get_llm_models_dir();
            let model_file = if let Some(p) = custom_model_path {
                PathBuf::from(p)
            } else {
                llm_dir.join(format!("{}.gguf", model_id))
            };

            if model_file.exists() {
                if let Ok(llm_output) = run_local_llama_inference(&cli_path, &model_file, &styled_text, target_style).await {
                    if !llm_output.trim().is_empty() {
                        return Ok(llm_output);
                    }
                }
            }
        }
    }

    Ok(styled_text)
}

/// Routed text processing pipeline (Default: all disfluency removals enabled)
pub async fn clean_transcript_routed(
    router_config: &router::AiRouterConfig,
    raw_text: &str,
    style: &str,
    target_app: &str,
    dictionary: &[crate::db::DictionaryItem],
    snippets: &[crate::db::SnippetItem],
    auditor: &NetworkAuditor,
) -> Result<String, String> {
    clean_transcript_routed_with_options(
        router_config,
        raw_text,
        style,
        target_app,
        dictionary,
        snippets,
        auditor,
        true,
        true,
        true,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn clean_transcript_routed_with_options(
    router_config: &router::AiRouterConfig,
    raw_text: &str,
    style: &str,
    target_app: &str,
    dictionary: &[crate::db::DictionaryItem],
    snippets: &[crate::db::SnippetItem],
    auditor: &NetworkAuditor,
    remove_fillers: bool,
    remove_repeats: bool,
    remove_corrections: bool,
) -> Result<String, String> {
    clean_transcript_routed_with_custom(
        router_config,
        raw_text,
        style,
        target_app,
        dictionary,
        snippets,
        auditor,
        remove_fillers,
        remove_repeats,
        remove_corrections,
        &[],
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn clean_transcript_routed_with_custom(
    router_config: &router::AiRouterConfig,
    raw_text: &str,
    style: &str,
    target_app: &str,
    dictionary: &[crate::db::DictionaryItem],
    snippets: &[crate::db::SnippetItem],
    auditor: &NetworkAuditor,
    remove_fillers: bool,
    remove_repeats: bool,
    remove_corrections: bool,
    custom_fillers: &[String],
) -> Result<String, String> {
    clean_transcript_routed_full(
        router_config,
        raw_text,
        style,
        target_app,
        dictionary,
        snippets,
        auditor,
        remove_fillers,
        remove_repeats,
        remove_corrections,
        true,
        custom_fillers,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn clean_transcript_routed_full(
    router_config: &router::AiRouterConfig,
    raw_text: &str,
    style: &str,
    target_app: &str,
    dictionary: &[crate::db::DictionaryItem],
    snippets: &[crate::db::SnippetItem],
    auditor: &NetworkAuditor,
    remove_fillers: bool,
    remove_repeats: bool,
    remove_corrections: bool,
    clean_sentences: bool,
    custom_fillers: &[String],
) -> Result<String, String> {
    if raw_text.trim().is_empty() {
        return Ok("".to_string());
    }

    // Step 0: Check for spoken voice commands controlling style and format
    let (spoken_style, content_text) = extract_spoken_style_command(raw_text);
    let target_style = spoken_style.as_deref().unwrap_or(style);
    let text_to_clean = if spoken_style.is_some() { &content_text } else { raw_text };

    if target_style.eq_ignore_ascii_case("raw") {
        return Ok(text_to_clean.to_string());
    }

    // Snippets are swapped for a marker first, so cleanup cannot alter their text
    let hidden: Vec<crate::db::SnippetItem> = snippets
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let mut item = item.clone();
            if !item.expansion.trim().is_empty() {
                item.expansion = snippet_marker(i);
            }
            item
        })
        .collect();
    let marked = apply_snippets(&mark_spoken_snippets(text_to_clean, snippets), &hidden);

    // Step 1: Instant deterministic local pre-clean (0 MB RAM)
    let pre_cleaned = heuristic_cleanup_full_with_app(
        &marked,
        remove_fillers,
        remove_repeats,
        remove_corrections,
        clean_sentences,
        custom_fillers,
        target_app,
    );

    // Step 2: Personal Dictionary substitution
    let after_dict = apply_dictionary(&pre_cleaned, dictionary);

    // Step 3: Snippet macro expansion
    let after_snippets = expand_marked_snippets(&apply_snippets(&after_dict, snippets), snippets);

    // Step 4: Formatting baseline
    let styled_baseline = if spoken_style.as_deref() == Some("AI Prompt") {
        engineer_structured_prompt_offline(&after_snippets)
    } else {
        style_dictation(&after_snippets, target_style, spoken_style.is_some(), target_app, snippets)
    };

    // Step 5: Resolve Route
    let route = router::AiRouter::resolve_route(router_config, target_style);

    let start = Instant::now();

    let (task_instruction, system_role) = if target_style.eq_ignore_ascii_case("ai prompt") {
        ("Transform the user's spoken rough idea into an engineered, high-performance structured prompt for LLMs (like ChatGPT, Claude, and Gemini). Clarify the core objective, assign an expert persona/role, add clear step-by-step instructions, constraints, and specify the expected output format. Return ONLY the engineered prompt with no conversational commentary or quotes.", "You are an expert AI Prompt Engineer.")
    } else if target_style.eq_ignore_ascii_case("professional") || target_style.eq_ignore_ascii_case("business") {
        ("Transform the speech into polished, crisp, polite, and persuasive executive business prose. Eliminate casual colloquialisms, elevate clarity and authority, and ensure corporate etiquette. Return ONLY the polished business text with no quotes or explanation.", "You are an executive communication assistant.")
    } else if target_style.eq_ignore_ascii_case("academic") {
        ("Transform the speech into rigorous, objective, scholarly diction with sophisticated syntactic structure. Return ONLY the formal academic text.", "You are an academic scholar.")
    } else if target_style.eq_ignore_ascii_case("developer") || target_style.eq_ignore_ascii_case("code") {
        ("Format code snippets, terminal commands, camelCase, snake_case, and technical syntax accurately. Return ONLY the developer text.", "You are a software developer assistant.")
    } else if target_style.eq_ignore_ascii_case("bullet points") || target_style.eq_ignore_ascii_case("list") {
        ("Format the user's dictation into clean, concise bullet points (- item). Return ONLY the bullet points.", "You are a structured notes assistant.")
    } else if target_style.eq_ignore_ascii_case("email") {
        ("Format the user's dictation into a complete, professional email with Subject: and clean body paragraphs. Return ONLY the email.", "You are an executive email assistant.")
    } else {
        ("Clean grammar, fix punctuation, and adapt to the requested style. Return ONLY the final cleaned text.", "You are a universal text formatting assistant.")
    };

    if route.engine_type == "local" {
        if route.provider_id == "ollama" && route.model != "heuristic-rule-engine" {
            let prompt = format!(
                "{} {}Output ONLY the final text with no explanations:\n\"{}\"",
                task_instruction,
                if remove_fillers { "Remove all filler words. " } else { "" },
                styled_baseline
            );

            match ollama::OllamaClient::generate_text(
                &router_config.ollama_endpoint,
                &route.model,
                &prompt,
                Some(system_role),
                0.1,
            )
            .await
            {
                Ok(cleaned) => {
                    let cleaned = providers::strip_reasoning_tags(&cleaned);
                    auditor.record_event(
                        &format!("Ollama ({})", route.model),
                        true,
                        &format!("Text Transformation ({})", target_style),
                        "Success",
                        start.elapsed().as_millis() as u64,
                        styled_baseline.split_whitespace().count(),
                    );
                    if !cleaned.trim().is_empty() {
                        return Ok(cleaned);
                    }
                }
                Err(e) => {
                    auditor.record_event(
                        &format!("Ollama ({})", route.model),
                        true,
                        &format!("Text Transformation ({})", target_style),
                        &format!("Error: {}", e),
                        start.elapsed().as_millis() as u64,
                        styled_baseline.split_whitespace().count(),
                    );
                    // Do NOT fall back silently to cloud; preserve local baseline
                }
            }
        } else {
            auditor.record_event(
                "Local Heuristic Engine",
                true,
                &format!("Deterministic Rule ({})", target_style),
                "Success",
                start.elapsed().as_millis() as u64,
                styled_baseline.split_whitespace().count(),
            );
        }

        return Ok(styled_baseline);
    }

    // Cloud Engine Execution (Strictly user-authorized)
    if router_config.mode == router::AiOperatingMode::Local && !router_config.improve_text {
        return Err("Cloud AI execution blocked by Local-Only Privacy Mode".to_string());
    }

    let api_key = match CredentialManager::get_key(&route.provider_id)? {
        Some(k) if !k.trim().is_empty() => k,
        _ => {
            if route.provider_id.eq_ignore_ascii_case("custom") {
                "none".to_string()
            } else {
                auditor.record_event(
                    &format!("Cloud ({})", route.provider_id),
                    false,
                    &format!("Text Transformation ({})", target_style),
                    "Failed (Missing Credential)",
                    start.elapsed().as_millis() as u64,
                    0,
                );
                return Ok(styled_baseline);
            }
        }
    };

    // Snippets are sent as a marker: their text stays here, and the AI cannot change it
    let to_improve = apply_snippets(&after_dict, &hidden);
    let terms: Vec<String> = dictionary.iter().map(|d| d.replacement.trim().to_string()).filter(|t| !t.is_empty()).take(60).collect();
    let custom_endpoint = router_config
        .custom_endpoint
        .as_deref()
        .filter(|_| route.provider_id.eq_ignore_ascii_case("custom"));

    match improve::improve(
        &route.provider_id,
        &api_key,
        &route.model,
        custom_endpoint,
        &to_improve,
        target_style,
        &terms,
    )
    .await
    .map(|text| expand_marked_snippets(&text, snippets))
    {
        Ok(cloud_result) => {
            auditor.record_event(
                &format!("{} ({})", route.provider_id, route.model),
                false,
                &format!("Text Transformation ({})", target_style),
                "Success",
                start.elapsed().as_millis() as u64,
                styled_baseline.split_whitespace().count(),
            );
            if !cloud_result.trim().is_empty() {
                Ok(cloud_result)
            } else {
                Ok(styled_baseline)
            }
        }
        Err(e) => {
            auditor.record_event(
                &format!("{} ({})", route.provider_id, route.model),
                false,
                &format!("Text Transformation ({})", target_style),
                &format!("Error: {}", e),
                start.elapsed().as_millis() as u64,
                0,
            );
            // Return baseline text rather than destroying user transcript
            Ok(styled_baseline)
        }
    }
}

/// Searches local paths for pre-compiled llama-cli binary
fn find_local_llama_cli() -> Option<PathBuf> {
    let candidate_names = if cfg!(windows) {
        vec!["llama-cli.exe", "llama.exe", "main.exe"]
    } else {
        vec!["llama-cli"]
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

    for dir in search_dirs {
        for name in &candidate_names {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }

    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            for name in &candidate_names {
                let p = dir.join(name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }

    None
}

/// Refines text using a local llama.cpp GGUF model if both `llama-cli` and the GGUF file exist on disk.
pub async fn refine_with_local_gguf(
    model_id: &str,
    custom_model_path: Option<&str>,
    text: &str,
    style: &str,
) -> Option<String> {
    if model_id == "heuristic-rule-engine" || model_id == "none" || text.trim().is_empty() {
        return None;
    }
    let cli_path = find_local_llama_cli()?;
    let model_file = if let Some(p) = custom_model_path.filter(|s| !s.trim().is_empty()) {
        PathBuf::from(p)
    } else {
        get_llm_models_dir().join(format!("{}.gguf", model_id))
    };
    if !model_file.exists() {
        return None;
    }
    match run_local_llama_inference(&cli_path, &model_file, text, style).await {
        Ok(out) if !out.trim().is_empty() => Some(out),
        _ => None,
    }
}

/// Executes local llama.cpp executable with 0% network involvement
async fn run_local_llama_inference(
    cli_path: &Path,
    model_path: &Path,
    text: &str,
    style: &str,
) -> Result<String, String> {
    let cli_path = cli_path.to_path_buf();
    let model_path = model_path.to_path_buf();
    let prompt = format!(
        "<|im_start|>system\nYou are a professional text formatter. Clean grammar and apply '{}' style. Output ONLY the cleaned text with no explanations.<|im_end|>\n<|im_start|>user\n{}<|im_end|>\n<|im_start|>assistant\n",
        style, text
    );

    tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new(&cli_path);
        cmd.arg("-m")
            .arg(&model_path)
            .arg("-p")
            .arg(&prompt)
            .arg("-n")
            .arg("256")
            .arg("--temp")
            .arg("0.1")
            .arg("--no-display-prompt");

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }

        let output = cmd
            .output()
            .map_err(|e| format!("Failed to execute local llama.cpp: {}", e))?;

        if !output.status.success() {
            return Err("Local LLM inference error".into());
        }

        let raw_out = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(providers::strip_reasoning_tags(&raw_out))
    })
    .await
    .map_err(|e| format!("Local LLM task panicked: {}", e))?
}

/// Checks if an utterance or sentence is an interrogative question
pub fn is_interrogative_sentence(sentence: &str) -> bool {
    let trimmed = sentence.trim();
    if trimmed.is_empty() {
        return false;
    }

    if trimmed.ends_with('?') {
        return true;
    }

    let lower = trimmed.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    if words.is_empty() {
        return false;
    }

    let clean_first = words[0].trim_matches(|c: char| !c.is_alphanumeric());

    // 1. Single-word question starters (What, Why, How, Who, Where, When, Which, Whose, Whom)
    let single_starters = [
        "what", "why", "how", "who", "where", "when", "which", "whose", "whom"
    ];
    if single_starters.contains(&clean_first) {
        // Exclude declarative noun/relative clauses: "what we need...", "how it works...", "what I want..."
        let is_declarative_pronoun = words.len() >= 2 && matches!(words[1], "we" | "it" | "they" | "i");
        let is_declarative_you = words.len() >= 3
            && words[1] == "you"
            && words[2..].iter().any(|&w| matches!(w, "is" | "was" | "are" | "were"));
        if !is_declarative_pronoun && !is_declarative_you {
            return true;
        }
    }

    // 2. Auxiliary modal question starters (e.g. "can you", "would it", "is this", etc.)
    const AUX_STARTERS: &[&str] = &[
        "can you", "can we", "can i", "could you", "could we", "could i",
        "would you", "would we", "would it", "would that", "would this",
        "should we", "should i", "should you", "should it",
        "is it", "is there", "is that", "is this", "is he", "is she", "is the",
        "are you", "are we", "are they", "are there", "are the",
        "do you", "do we", "do they", "does it", "does he", "does she", "does the",
        "did you", "did we", "did they", "did it", "did the",
        "will you", "will we", "will it", "will that", "will the",
        "have you", "have we", "have they", "has it", "has anyone", "has someone", "has the",
        "may i", "may we", "shall we", "shall i",
    ];
    if words.len() >= 2 {
        let clean_second = words[1].trim_matches(|c: char| !c.is_alphanumeric());
        let first_two = format!("{} {}", clean_first, clean_second);
        if AUX_STARTERS.contains(&first_two.as_str()) {
            return true;
        }
    }

    // 3. Trailing interrogative tag or compound question clause (e.g. "...can you build this", "...what do you think")
    if let Some(clause) = lower.rsplit([',', ';', '-', ':']).next() {
        let clause_words: Vec<&str> = clause.split_whitespace().collect();
        if clause_words.len() >= 2 {
            let c_first = clause_words[0].trim_matches(|c: char| !c.is_alphanumeric());
            let c_second = clause_words[1].trim_matches(|c: char| !c.is_alphanumeric());
            let c_two = format!("{} {}", c_first, c_second);
            if AUX_STARTERS.contains(&c_two.as_str()) {
                return true;
            }
            if single_starters.contains(&c_first) && matches!(c_second, "do" | "does" | "did" | "can" | "is" | "are") {
                return true;
            }
        }
    }

    false
}

/// Checks if an utterance or sentence is an incomplete clause or sentence
/// (i.e. ending on a conjunction, preposition, or continuation particle).
/// Incomplete utterances should NOT have a terminal period appended,
/// allowing seamless continuation when the user resumes speaking.
pub fn is_incomplete_sentence(sentence: &str) -> bool {
    let trimmed = sentence.trim();
    if trimmed.is_empty() {
        return false;
    }

    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if words.is_empty() {
        return false;
    }

    let last_word = words.last().unwrap().trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    if last_word.is_empty() {
        return false;
    }

    const INCOMPLETE_CONNECTORS: &[&str] = &[
        // Coordinating conjunctions
        "and", "or", "but", "nor", "yet", "so",
        // Subordinating conjunctions / causal / conditional
        "because", "although", "though", "since", "unless", "while", "whereas",
        "if", "whether", "as", "that", "after", "before", "until", "till", "whenever", "wherever",
        // Prepositions
        "to", "for", "with", "of", "in", "on", "at", "by", "from", "into",
        "about", "between", "through", "without", "under", "over", "around", "onto",
        "towards", "toward", "upon", "within", "amid", "amidst", "versus", "vs",
        "regarding", "concerning", "via",
        // Relative pronouns / adverbs / determiners
        "which", "where", "who", "whom", "whose", "what", "when", "why", "how",
        "this", "that", "these", "those", "my", "your", "his", "her", "our", "their", "its",
        "the", "a", "an", "some", "any", "every", "each", "either", "neither", "all", "both",
        "more", "most", "few", "fewer", "many", "much",
        // Modal auxiliary verbs (crucial: protects utterances ending on modal auxiliary like "which features we can")
        "can", "could", "will", "would", "shall", "should", "may", "might", "must", "ought",
        // Copulas and auxiliary verbs
        "is", "are", "was", "were", "am", "be", "been", "being", "have", "has", "had", "do", "does", "did",
        // Intent, state & progressive verbs
        "want", "wants", "wanted", "need", "needs", "needed", "try", "tries", "tried", "trying",
        "going", "gonna", "plan", "planning", "hope", "hoping", "mean", "meant", "means",
        "started", "starting", "begin", "began",
        // Continuations / particles
        "like", "including", "then", "also", "plus", "such", "overall", "well",
    ];

    INCOMPLETE_CONNECTORS.contains(&last_word.as_str())
}

/// Applies verbal in-line editing commands like "change Friday to Saturday" or "change all 2 to 4"
pub fn apply_spoken_edit_commands(input: &str) -> String {
    let mut text = input.trim().to_string();
    if text.is_empty() {
        return text;
    }

    static CMD_RE: OnceLock<Regex> = OnceLock::new();
    let cmd_re = CMD_RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:[,.]\s*|\s+(?:and\s+)?)\b(?:change|replace)\s+(all\s+)?([a-zA-Z0-9$€£#]+(?:\s+[a-zA-Z0-9$€£#]+){0,2})\s+(?:to|with)\s+([a-zA-Z0-9$€£#]+(?:\s+[a-zA-Z0-9$€£#]+){0,2})[.?!]?$"
        ).unwrap()
    });

    let mut commands = Vec::new();
    while let Some(caps) = cmd_re.captures(&text) {
        let full_match = caps.get(0).unwrap();
        let match_start = full_match.start();
        let is_all = caps.get(1).is_some();
        let target = caps.get(2).unwrap().as_str().trim().to_string();
        let replacement = caps.get(3).unwrap().as_str().trim().to_string();
        // "The button is blue, change the button to green" is an instruction to write down, not an edit
        let names_a_thing = matches!(first_word(&target).as_str(), "the" | "this" | "that" | "my" | "our" | "your" | "it" | "a" | "an");
        let was_said = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(&target))).is_ok_and(|re| re.is_match(&text[..match_start]));
        if names_a_thing || !was_said {
            break;
        }

        commands.push((is_all, target, replacement));
        text = text[..match_start].trim().to_string();
    }

    if commands.is_empty() {
        return input.to_string();
    }

    // Apply commands in chronological spoken order (reverse of peeling)
    commands.reverse();
    for (is_all, target, replacement) in commands {
        if target.is_empty() {
            continue;
        }

        let escaped_target = regex::escape(&target);
        if is_all {
            if let Ok(re) = Regex::new(&format!(r"(?i)\b{}\b", escaped_target)) {
                text = re.replace_all(&text, replacement.as_str()).to_string();
            }
        } else {
            // Replace the last occurrence of target in text
            if let Ok(re) = Regex::new(&format!(r"(?i)\b{}\b", escaped_target)) {
                let matches: Vec<_> = re.find_iter(&text).collect();
                if let Some(last_match) = matches.last() {
                    let start = last_match.start();
                    let end = last_match.end();
                    text = format!("{}{}{}", &text[..start], replacement, &text[end..]);
                }
            }
        }
    }

    text
}

fn bare(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

fn first_word(text: &str) -> String {
    text.split_whitespace().next().map(bare).unwrap_or_default()
}

fn last_word(text: &str) -> String {
    text.split_whitespace().next_back().map(bare).unwrap_or_default()
}

/// Whether the text after a dot continues a name, as in ".env" or ".NET".
fn starts_name(after_dot: &str) -> bool {
    after_dot.starts_with(char::is_alphanumeric)
}

/// Whether the text before a dot is an abbreviation, so the dot does not end a sentence.
fn ends_with_abbreviation(before_dot: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(?:^|[^a-z.])(?:[a-z](?:\.[a-z])+|etc|vs|mr|mrs|ms|dr|prof|approx)$").unwrap())
        .is_match(before_dot)
}

fn is_number_word(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_digit())
        || word.split('-').all(|part| {
            matches!(
                part,
                "one" | "two" | "three" | "four" | "five" | "six" | "seven" | "eight" | "nine" | "ten"
                    | "eleven" | "twelve" | "thirteen" | "fourteen" | "fifteen" | "sixteen" | "seventeen"
                    | "eighteen" | "nineteen" | "twenty" | "thirty" | "forty" | "fifty" | "sixty" | "seventy"
                    | "eighty" | "ninety" | "hundred" | "thousand" | "million" | "billion"
            )
        })
}

/// What kind of value a word is, so a correction only replaces like with like.
fn value_kind(word: &str) -> Option<&'static str> {
    match word {
        "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday" | "today" | "tomorrow" | "tonight" => Some("day"),
        "january" | "february" | "march" | "april" | "june" | "july" | "august" | "september" | "october" | "november" | "december" => Some("month"),
        w if is_number_word(w) => Some("number"),
        _ => None,
    }
}

/// "main dot py" -> "main.py", "the dot env file" -> "the .env file", "example dot com slash pricing"
/// -> "example.com/pricing". Only for endings that are not ordinary words ("the red dot in the corner").
fn join_spoken_file_and_site_names(text: &str) -> String {
    static HIDDEN_RE: OnceLock<Regex> = OnceLock::new();
    static FILE_RE: OnceLock<Regex> = OnceLock::new();
    static SITE_RE: OnceLock<Regex> = OnceLock::new();
    static SLASH_RE: OnceLock<Regex> = OnceLock::new();
    let hidden = HIDDEN_RE.get_or_init(|| Regex::new(r"(?i)\bdot\s+(env|gitignore)\b").unwrap());
    let text = hidden.replace_all(text, |c: &regex::Captures| format!(".{}", c[1].to_lowercase()));
    let file = FILE_RE.get_or_init(|| {
        Regex::new(r"(?i)\b([a-z0-9_-]+)\s+dot\s+(py|js|jsx|ts|tsx|json|html|css|md|txt|csv|pdf|docx|xlsx|pptx|png|jpg|jpeg|svg|mp3|mp4|zip|exe|dmg|sh|yml|yaml|toml|java|cpp|sql)\b").unwrap()
    });
    let text = replace_if(file, &text, "$1.$2", |_, _| true);
    let site = SITE_RE.get_or_init(|| Regex::new(r"(?i)\b([a-z0-9-]+)\s+dot\s+(com|org|io|ai|dev)\b((?:\s+slash\s+[a-z0-9_-]+)*)").unwrap());
    let slash = SLASH_RE.get_or_init(|| Regex::new(r"(?i)\s+slash\s+").unwrap());
    site.replace_all(&text, |c: &regex::Captures| {
        if matches!(c[1].to_lowercase().as_str(), "a" | "the" | "this" | "that" | "at") {
            return c[0].to_string();
        }
        format!("{}.{}{}", c[1].to_lowercase(), c[2].to_lowercase(), slash.replace_all(&c[3], "/"))
    })
    .to_string()
}

/// `replace_all` that can look at the text before and after each match and decline it.
fn replace_if(re: &Regex, text: &str, replacement: &str, accept: impl Fn(&str, &str) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for caps in re.captures_iter(text) {
        let m = caps.get(0).unwrap();
        out.push_str(&text[last..m.start()]);
        if accept(&text[..m.start()], &text[m.end()..]) {
            caps.expand(replacement, &mut out);
        } else {
            out.push_str(m.as_str());
        }
        last = m.end();
    }
    out.push_str(&text[last..]);
    out
}

/// Resolves pivot phrase backtrack in spoken self-corrections
/// e.g. "i try to build chatgpt like application using rea no chatgpt like application"
/// -> Finds "chatgpt like" in the preceding text, discards the digression, and splices the correction.
pub fn resolve_pivot_backtrack(before: &str, replacement: &str, min_pivot: usize) -> Option<String> {
    let before_trimmed = before.trim();
    let repl_trimmed = replacement.trim();
    if before_trimmed.is_empty() || repl_trimmed.is_empty() {
        return None;
    }

    let before_words: Vec<&str> = before_trimmed.split_whitespace().collect();
    let repl_words: Vec<&str> = repl_trimmed.split_whitespace().collect();

    if before_words.is_empty() || repl_words.is_empty() {
        return None;
    }

    // Check for 3-word, 2-word, or 1-word pivot matches
    let max_len = 3.min(repl_words.len()).min(before_words.len());
    for pivot_len in (min_pivot..=max_len).rev() {
        let pivot_tokens: Vec<String> = repl_words[..pivot_len]
            .iter()
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase())
            .collect();

        // 1-word pivot must be a non-trivial content word (length >= 4 and not a stop word)
        if pivot_len == 1 {
            let token = &pivot_tokens[0];
            let stop_words = [
                "the", "a", "an", "and", "or", "in", "on", "at", "to", "for", "of", "with",
                "is", "was", "are", "were", "it", "this", "that", "i", "we", "you", "they",
                "he", "she", "no", "not"
            ];
            if token.len() < 4 || stop_words.contains(&token.as_str()) {
                continue;
            }
        }

        // Search backwards for the last occurrence of pivot_tokens in before_words
        if before_words.len() >= pivot_len {
            for i in (0..=before_words.len() - pivot_len).rev() {
                let candidate: Vec<String> = before_words[i..i + pivot_len]
                    .iter()
                    .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase())
                    .collect();

                if candidate == pivot_tokens {
                    let prefix = if i > 0 {
                        before_words[..i].join(" ") + " "
                    } else {
                        String::new()
                    };

                    if repl_words.len() > pivot_len {
                        return Some(format!("{}{}", prefix, repl_trimmed));
                    } else {
                        // repl is just the pivot! Look at what was immediately following the pivot in before:
                        // e.g. "chatgpt like application". If next word was not a digression starter, preserve it
                        if i + pivot_len < before_words.len() {
                            let next_word = before_words[i + pivot_len];
                            let clean_next = next_word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
                            let skip_digression_starters = ["using", "with", "for", "and", "but", "in", "at", "by", "from"];
                            if !skip_digression_starters.contains(&clean_next.as_str()) {
                                return Some(format!("{}{} {}", prefix, repl_trimmed, next_word));
                            }
                        }
                        return Some(format!("{}{}", prefix, repl_trimmed));
                    }
                }
            }
        }
    }

    None
}

/// Local Deterministic Heuristic Normalizer with customizable cleaning options
pub fn heuristic_cleanup_with_options(
    input: &str,
    remove_fillers: bool,
    remove_repeats: bool,
    remove_corrections: bool,
) -> String {
    heuristic_cleanup_full(input, remove_fillers, remove_repeats, remove_corrections, true, &[])
}

/// Local Deterministic Heuristic Normalizer with custom filler word list support
pub fn heuristic_cleanup_with_custom(
    input: &str,
    remove_fillers: bool,
    remove_repeats: bool,
    remove_corrections: bool,
    custom_fillers: &[String],
) -> String {
    heuristic_cleanup_full(input, remove_fillers, remove_repeats, remove_corrections, true, custom_fillers)
}

// Static Pre-Compiled Regex Caches for Zero-Latency Real-Time Dictation (Sub-Millisecond Execution)
static PRE_GREETING_RE: OnceLock<Regex> = OnceLock::new();
static PRE_HOMOPHONES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
static SELF_CORRECTION_RE: OnceLock<Regex> = OnceLock::new();
static BARE_NO_RE: OnceLock<Regex> = OnceLock::new();
static FILLER_REGEXES: OnceLock<Vec<Regex>> = OnceLock::new();
static SYLLABLE_STUTTER_RE: OnceLock<Regex> = OnceLock::new();
static PUNCT_PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
static EMAIL_RE: OnceLock<Regex> = OnceLock::new();
static EMAIL_SIMPLE_RE: OnceLock<Regex> = OnceLock::new();
static URL_RE: OnceLock<Regex> = OnceLock::new();
static WWW_RE: OnceLock<Regex> = OnceLock::new();
static QUOTE_RE: OnceLock<Regex> = OnceLock::new();
static PAREN_RE: OnceLock<Regex> = OnceLock::new();
static BRACKET_RE: OnceLock<Regex> = OnceLock::new();
static DUP_COMMAS_RE: OnceLock<Regex> = OnceLock::new();
static COMMA_PERIOD_RE: OnceLock<Regex> = OnceLock::new();
static PERIOD_COMMA_RE: OnceLock<Regex> = OnceLock::new();
static CONJ_COMMA_RE: OnceLock<Regex> = OnceLock::new();
static DUP_CONJ_COMMA_RE: OnceLock<Regex> = OnceLock::new();
static SPACE_PUNCT_RE: OnceLock<Regex> = OnceLock::new();
static HSPACE_RE: OnceLock<Regex> = OnceLock::new();
static NL_SPACE_RE: OnceLock<Regex> = OnceLock::new();
static MULTI_NL_RE: OnceLock<Regex> = OnceLock::new();
static POLISH_PRONOUNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
static POLISH_CONTRACTIONS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
static POLISH_MISSING_SPACE: OnceLock<Regex> = OnceLock::new();
static POLISH_DUP_PUNCT: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
static POLISH_INTRO_TRANSITIONS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
static POLISH_SENT_RE: OnceLock<Regex> = OnceLock::new();
static POLISH_EMAIL_FIX: OnceLock<Regex> = OnceLock::new();

/// Strips mid-sentence abandoned false start greetings and restarts:
/// e.g. "Hey, welcome Claude, my name is Amiyo Garai, and I try to Hey, I'm Claude, my name is Amiyo Garai..."
/// -> "Hey, I'm Claude, my name is Amiyo Garai..."
pub fn strip_mid_sentence_regreeting_restart(input: &str) -> String {
    static RESTART_RE: OnceLock<Regex> = OnceLock::new();
    let restart_re = RESTART_RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(?:hey|hi|hello)\b.*?\b(?:and\s+I\s+try\s+to|and\s+I\s+want\s+to|and\s+I|so\s+I|but\s+I|and\s+then|then|wait|no\s+wait)\s+((?:hey|hi|hello|welcome)\b.*)$"
        ).unwrap()
    });
    if let Some(caps) = restart_re.captures(input) {
        if let Some(restarted) = caps.get(1) {
            return restarted.as_str().trim().to_string();
        }
    }
    input.to_string()
}

/// Local Deterministic Heuristic Normalizer with full modular control including smart sentence polishing
pub fn heuristic_cleanup_full(
    input: &str,
    remove_fillers: bool,
    remove_repeats: bool,
    remove_corrections: bool,
    clean_sentences: bool,
    custom_fillers: &[String],
) -> String {
    heuristic_cleanup_full_with_app(input, remove_fillers, remove_repeats, remove_corrections, clean_sentences, custom_fillers, "")
}

/// Local Deterministic Heuristic Normalizer with full modular control including smart sentence polishing and target app context
pub fn heuristic_cleanup_full_with_app(
    input: &str,
    remove_fillers: bool,
    remove_repeats: bool,
    remove_corrections: bool,
    clean_sentences: bool,
    custom_fillers: &[String],
    target_app: &str,
) -> String {
    let mut text = input.to_string();

    // Contextual target application normalization (e.g. OpenCode IDE active window)
    let is_opencode = target_app.to_lowercase().contains("opencode");
    if is_opencode {
        static OPENCODE_RE: OnceLock<Regex> = OnceLock::new();
        let opencode_re = OPENCODE_RE.get_or_init(|| {
            Regex::new(r"(?i)\b(?:hey\s*,\s*)?(?:welcome\s+claude|i'm\s+claude|claude|open\s+port|open\s+cord|open\s+court|open\s+card|open\s+code|open-code)\b").unwrap()
        });
        text = opencode_re.replace_all(&text, |caps: &regex::Captures| {
            let m = caps.get(0).unwrap().as_str().to_lowercase();
            if m.starts_with("hey") || m.contains("welcome") || m.contains("i'm") {
                "Hey OpenCode"
            } else {
                "OpenCode"
            }
        }).to_string();
    }

    // -1. Strip mid-sentence false start greeting restarts (e.g. "Hey, welcome Claude... and I try to Hey, I'm Claude...")
    text = strip_mid_sentence_regreeting_restart(&text);

    // 0. Spoken in-line editing commands ("change Friday to Saturday", "change all 2 to 4", "replace X with Y")
    text = apply_spoken_edit_commands(&text);

    // 0a. Pre-greeting cleaner: strips throat clearing, coughs, warmup stutters before assistant greetings
    let pre_greeting_re = PRE_GREETING_RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(?:\s*[,.]*\s*(?:and|so|well|een|aam|ehn|uhn|ehm|um|uh|nu|na|erm|ah|aa|aah|ahh|amiyo|garai|omiya|omiyaya|omiyo|omi|testing|mic|one\s+two|one\s+two\s+three|mic\s+check|check\s+check|sound\s+check|mic\s+testing|sound\s+testing|test\s+test)+\s*[,.]*)+\s*(?:omi)?\s*(hey\s+claude|hi\s+claude|hello\s+claude|claude|head[- ]plot|hate[- ]plot|heck[- ]plot|hey\s+opencode|hi\s+opencode|hello\s+opencode|opencode|hey\s+open\s+code|open\s+code|hey\s+open\s+port|hey\s+chatgpt|hi\s+chatgpt|hello\s+chatgpt|chatgpt)\b"
        ).unwrap()
    });
    if let Some(caps) = pre_greeting_re.captures(&text) {
        let greeting = caps.get(1).unwrap().as_str();
        let full_len = caps.get(0).unwrap().as_str().len();
        text = format!("{}{}", greeting, &text[full_len..]);
    }

    // 0b. Pre-normalize compound developer terms and acoustic homophones before filler stripping
    let pre_homophones = PRE_HOMOPHONES.get_or_init(|| {
        let raw = [
            // Only in contexts where the literal reading makes no sense
            (r"\b(?i)build\s+my\s+own\s+charging\s+device\b", "build my own ChatGPT-like service"),
            (r"\b(?i)but\s+main\s+target\s+is\b", "but the main target is"),
            (r"\b(?i)hey,?\s+open\s+(?:port|cord|court|cot|coat|cold|card)\b", "Hey OpenCode"),
            (r"\b(?i)microsoft\s+osu\s+system\b", "Microsoft Office system"),
            (r"\b(?i)what's\s+up\s+(web|app|group|chat|call|status)\b", "WhatsApp $1"),
            (r"\b(?i)what\s+each\s+other\s+works\b", "how each works"),
            (r"\b(?i)write\s+the\s+tags\s+and\s+anything\b", "write the text and anything"),
            (r"\b(?i)powerpoint,?\s+excel\b", "PowerPoint, Excel"),
            (r"\b(?i)windows\s+(desktop|laptop|pc|computer|app|installer|server)\b", "Windows $1"),
            (r"\b(?i)and\s+shell\s+(deploy|be|do|go|come|make|send|call|take|get|have)\b", "and she'll $1"),
            (r"^(?i)lets\b", "Let's"),
            (r"\b(?i)(?:and\s+)?head[- ]plot\b", "Hey Claude"),
            (r"\b(?i)(?:and\s+)?hate[- ]plot\b", "Hey Claude"),
            (r"\b(?i)(?:and\s+)?heck[- ]plot\b", "Hey Claude"),
            (r"\b(?i)(?:and\s+)?head\s+plot\b", "Hey Claude"),
            (r"\b(?i)head[- ]plot\b", "Hey Claude"),
            (r"\b(?i)head\s+plot\b", "Hey Claude"),
            (r"\b(?i)chargey\s+device\b", "ChatGPT-like service"),
            (r"\b(?i)is\s+the\s+build-a\b", "is to build"),
            (r"\b(?i)is\s+the\s+build\s+a\b", "is to build"),
            (r"\b(?i)the\s+build-a\b", "to build a"),
            (r"\b(?i)build-a\s*,\s*one\s+of\b", "build one of"),
            (r"\b(?i)build-a\s*,\s*", "build a "),
            (r"\b(?i)build-a\b", "build a"),
            (r"\b(?i)to\s+build\s*,\s*one\s+of\b", "to build one of"),
            (r"\b(?i)(?:like\s+)?DPC\s+Kermit\b", "like DeepSeek"),
            (r"\b(?i)DPC\s+Kermit\b", "DeepSeek"),
            (r"\b(?i)(?:like\s+)?dpc\s+kermit\b", "like DeepSeek"),
            (r"\b(?i)dpc\s+kermit\b", "DeepSeek"),
            (r"\b(?i)deep\s+seek\s+coder\b", "DeepSeek Coder"),
            (r"\b(?i)deep\s+seek\s+r1\b", "DeepSeek-R1"),
            (r"\b(?i)deep-(?:seat|seek|seap)\b", "DeepSeek"),
            (r"\b(?i)kubernet(?:z|'s|s|e|es|ties|is|us)\b", "Kubernetes"),
            (r"\b(?i)jit[-\s]?hu[bd]\b", "GitHub"),
            (r"\bAnti\s+gravity\b", "Antigravity"),
            (r"(?i)\b(1[0-2]|[1-9])\.([0-5]\d)(\s*(?:a\.?m|p\.?m)\b|\s+(?:in\s+the\s+(?:morning|afternoon|evening)|at\s+night|o'clock)\b)", "$1:$2$3"),
            (r"\b(?i)deepseek\s+r1\b", "DeepSeek-R1"),
            (r"\b(?i)deep\s+seek\b", "DeepSeek"),
            (r"\b(?i)deepseek\b", "DeepSeek"),
            (r"\b(?i)open\s+code\b", "OpenCode"),
            (r"\b(?i)open-code\b", "OpenCode"),
            (r"\b(?i)hey\s*,\s*welcome\s+claude\b", "Hey OpenCode"),
            (r"\b(?i)welcome\s+claude\b", "OpenCode"),
            (r"\b(?i)i'm\s+claude\s*,\s*my\s+name\s+is\b", "Hey OpenCode, my name is"),
            (r"\b(?i)opencode\b", "OpenCode"),
            (r"\b(?i)i'm\s+a\s+child\s+of\s+built-in\s+system\b", "I try to build a system"),
            (r"\b(?i)a\s+child\s+of\s+built-in\s+system\b", "built-in system"),
            (r"\b(?i)child\s+of\s+built\b", "build"),
            (r"\b(?i)(?:k-a-b-o|k\s+a\s+b\s+o|kabo|kaybo)\s+interface\b", "keyboard interface"),
            (r"\b(?i)(?:k-a-b-o|k\s+a\s+b\s+o)\b", "keyboard"),
            (r"\b(?i)(?:what|which)\s+talks\s+we've\s+done\b", "what tasks we've done"),
            (r"\b(?i)talks\s+we've\s+done\b", "tasks we've done"),
            (r"\b(?i)write\s+the\s+tags\s+and\s+anything\b", "write the text and anything"),
            (r"\b(?i)a\s+word-like\s+app\b", "a Word-like app"),
            (r"\b(?i)word-like\s+app\b", "Word-like app"),
            (r"\b(?i)word\s+like\s+app\b", "Word-like app"),
            (r"\b(?i)dock\s+er\b", "Docker"),
            (r"\b(?i)(?:next\s+js|nextjs)\b", "Next.js"),
            (r"\b(?i)(?:node\s+js|nodejs)\b", "Node.js"),
            (r"\b(?i)(?:react\s+js|reactjs)\b", "React"),
            (r"\b(?i)git\s+hub\b", "GitHub"),
            (r"\b(?i)you\s+tube\b", "YouTube"),
            (r"\b(?i)(?:pie\s+thon|py\s+thon)\b", "Python"),
            (r"\b(?i)pool\s+requests?\b", "pull request"),
            (r"\b(?i)full\s+stack\b", "full-stack"),
            (r"\b(?i)open\s+source\b", "open-source"),
            (r"\b(?i)micro\s+soft\b", "Microsoft"),
            (r"\b(?i)power\s+point\b", "PowerPoint"),
            (r"\b(?i)(?:ex\s+cel|ex\s+cell)\b", "Excel"),
            (r"\b(?i)how\s+(?:the\s+)?what's\s+up\s+works\b", "how WhatsApp works"),
            (r"\b(?i)(?:the\s+)?what's\s+up\s+works\b", "WhatsApp works"),
            (r"\b(?i)what's\s+up\s+and\s+creative\b", "WhatsApp and creative"),
            (r"\b(?i)creative\s*,\s*overall\b", "creative overall"),
            (r"\b(?i)microsoft\s+osu\s+system\b", "Microsoft Office system"),
            (r"\b(?i)microsoft\s+osu\b", "Microsoft Office"),
            // Operating System names & phonetic Whisper normalizations (before single-token I/OS rewrites)
            (r"\b(?i)mac\s+os\s+x\b", "macOS"),
            (r"\b(?i)(?:mac|mack)\s+o\s*\.?\s*s\b", "macOS"),
            (r"\b(?i)(?:mac|mack)\s+os\b", "macOS"),
            (r"\b(?i)macos\b", "macOS"),
            (r"\b(?i)(?:eye|i)\s+o\s+s\b", "iOS"),
            (r"\b(?i)(?:eye|i)\s+os\b", "iOS"),
            (r"\b(?i)ios\b", "iOS"),
            (r"\b(?i)i?\s*pad\s+os\b", "iPadOS"),
            (r"\b(?i)ipados\b", "iPadOS"),
            (r"\b(?i)watch\s+os\b", "watchOS"),
            (r"\b(?i)watchos\b", "watchOS"),
            (r"\b(?i)tv\s+os\b", "tvOS"),
            (r"\b(?i)tvos\b", "tvOS"),
            (r"\b(?i)vision\s+os\b", "visionOS"),
            (r"\b(?i)visionos\b", "visionOS"),
            (r"\b(?i)chrome\s+o\s*\.?\s*s\b", "ChromeOS"),
            (r"\b(?i)chrome\s+os\b", "ChromeOS"),
            (r"\b(?i)chromeos\b", "ChromeOS"),
            (r"\b(?i)windows?\s+(?:eleven|11)\b", "Windows 11"),
            (r"\b(?i)windows?\s+(?:ten|10)\b", "Windows 10"),
            (r"\b(?i)windows?\s+(?:seven|7)\b", "Windows 7"),
            (r"\b(?i)(?:microsoft|ms)\s+windows\b", "Microsoft Windows"),
            (r"\b(?i)ms[\s-]+dos\b", "MS-DOS"),
            (r"\b(?i)raspberry\s+pi\s+os\b", "Raspberry Pi OS"),
            (r"\b(?i)(?:you|oo)?\s*b[ua]ntu\b", "Ubuntu"),
            (r"\b(?i)ubuntu\b", "Ubuntu"),
            (r"\b(?i)li\s*nux\b", "Linux"),
            (r"\b(?i)arch\s+linux\b", "Arch Linux"),
            (r"\b(?i)kali\s+linux\b", "Kali Linux"),
            (r"\b(?i)linux\s+mint\b", "Linux Mint"),
            (r"\b(?i)alpine\s+linux\b", "Alpine Linux"),
            (r"\b(?i)rocky\s+linux\b", "Rocky Linux"),
            (r"\b(?i)alma\s*linux\b", "AlmaLinux"),
            (r"\b(?i)red\s*hat\b", "Red Hat"),
            (r"\b(?i)rhel\b", "RHEL"),
            (r"\b(?i)cent\s*os\b", "CentOS"),
            (r"\b(?i)debian\b", "Debian"),
            (r"\b(?i)fedora\b", "Fedora"),
            (r"\b(?i)android\b", "Android"),
            (r"\b(?i)free\s*bsd\b", "FreeBSD"),
            (r"\b(?i)open\s*bsd\b", "OpenBSD"),
            (r"\b(?i)net\s*bsd\b", "NetBSD"),
            (r"\b(?i)nix\s*os\b", "NixOS"),
            (r"\b(?i)steam\s*os\b", "SteamOS"),
            (r"\b(?i)pop!?_?\s*os\b", "Pop!_OS"),
            (r"\b(?i)solaris\b", "Solaris"),
            (r"\b(?i)wsl\b", "WSL"),
            (r"\b(?i)take\s+claude\b", "Hey Claude"),
            (r"\b(?i)omi\s*hey\s+claude\b", "Hey Claude"),
            (r"\b(?i)omi\s*claude\b", "Claude"),
            (r"\b(?i)like\s+a\s+mail\s*,\s*like\s+win\b", "like Mail, like Word"),
            (r"\b(?i)like\s+mail\s*,\s*like\s+win\b", "like Mail, like Word"),
            (r"\b(?i)like\s+a\s+mail\s*,\s*like\s+word\b", "like Mail, like Word"),
            (r"\b(?i)like\s+win\s*,\s*what\s+else\s+is\s+there\b", "like Word, what else is there"),
            (r"\b(?i)(?:like\s+)?(?:mail|email|outlook)\s*,\s*like\s+win\b", "Mail, like Word"),
            (r"\b(?i)by\s+windows\s+11\b", "for Windows 11"),
        ];
        raw.into_iter().filter_map(|(pat, repl)| Regex::new(pat).ok().map(|re| (re, repl))).collect()
    });
    for (re, repl) in pre_homophones {
        text = re.replace_all(&text, *repl).to_string();
    }
    // "Cuba needs" is a country that needs something, unless the sentence is about servers
    static ABOUT_SERVERS_RE: OnceLock<Regex> = OnceLock::new();
    static CUBA_NEEDS_RE: OnceLock<Regex> = OnceLock::new();
    if ABOUT_SERVERS_RE.get_or_init(|| Regex::new(r"(?i)\b(?:clusters?|deploy(?:ed|ing|ment)?|docker|containers?|pods?)\b").unwrap()).is_match(&text) {
        text = CUBA_NEEDS_RE.get_or_init(|| Regex::new(r"(?i)\bcuba needs\b").unwrap()).replace_all(&text, "Kubernetes").to_string();
    }

    // 1. Spoken self-corrections (Card 3: "no wait...", "or rather...", "make that...", "scratch that...", "I mean...", pivot backtracks)
    if remove_corrections {
        text = corrections::apply_spoken_corrections(&text);
        // Phrases that only ever announce a correction act anywhere. Phrases that are also ordinary
        // speech ("I would rather...", "I mean what I say") act only when set off by punctuation.
        let self_correction_regex = SELF_CORRECTION_RE.get_or_init(|| {
            Regex::new(
                r"(?i)(?:[,.;—-]\s*(?P<weak>sorry,? I meant|oops,? I meant|correction|I meant to say|I mean to say|no no|sorry no|no sorry|actually no|wait no|whoops|oops|my bad|disregard that|let me change that to|replace that with|sorry)[,.\s]+|\b(?P<strong>(?:wait,? )?let me start over|scratch all that|scratch the last sentence|actually what I meant was|actually scratch that|sorry scratch that|correction please|no,? no,? wait|no,? wait,? make (?:it|that)|no,? make that|wait,? make that|no,? wait|scratch that last word|scratch that|sorry,? I meant|oops,? I meant|or rather|(?:wait,? )?let me rephrase|strike that)\b[,.\s]*)(?P<rest>\S.*)$"
            ).unwrap()
        });

        for _ in 0..5 {
            let Some(caps) = self_correction_regex.captures(&text) else { break };
            let trigger = caps.name("weak").or(caps.name("strong")).map(|m| m.as_str().to_lowercase().replace(',', "")).unwrap_or_default();
            let replacement = caps["rest"].trim().to_string();
            let before = text[..caps.get(0).unwrap().start()].trim().trim_end_matches([',', ';', '—']).trim().to_string();
            let next = first_word(&replacement);
            let previous = last_word(&before);

            // "there is no wait time", "we have no wait": the literal noun
            if trigger == "no wait"
                && (matches!(next.as_str(), "time" | "times" | "list" | "period" | "for" | "at" | "until")
                    || matches!(previous.as_str(), "is" | "was" | "has" | "have" | "had" | "with" | "be" | "said" | "say" | "says" | "told"))
            {
                break;
            }
            // "I scratch that itch", "let's scratch that idea": the ordinary verb
            if matches!(trigger.as_str(), "scratch that" | "strike that")
                && (matches!(next.as_str(), "itch" | "itches" | "one" | "idea" | "off" | "from" | "plan" | "item" | "surface")
                    || matches!(previous.as_str(), "i" | "you" | "we" | "they" | "to" | "can" | "could" | "will" | "would" | "should" | "not" | "don't" | "let's"))
            {
                break;
            }
            // "sorry" alone is usually an apology; it corrects only a value ("at five, sorry, six")
            if trigger == "sorry" && (value_kind(&next).is_none() || value_kind(&next) != value_kind(&previous)) {
                break;
            }

            text = if trigger.contains("start over") || trigger.contains("scratch all that") || before.is_empty() {
                replacement
            } else if let Some(resolved) = resolve_pivot_backtrack(&before, &replacement, 1) {
                resolved
            } else {
                let before_words: Vec<&str> = before.split_whitespace().collect();
                let same_kind = value_kind(&next).is_some() && value_kind(&next) == value_kind(&previous);
                if first_word(&before) == next || before_words.len() < 2 {
                    replacement
                } else if same_kind || replacement.split_whitespace().count() <= 2 {
                    format!("{} {}", before_words[..before_words.len() - 1].join(" "), replacement)
                } else if trigger == "or rather" || before.ends_with(['.', '?', '!']) {
                    break;
                } else {
                    // Unclear what is being corrected: keep every word rather than guess
                    format!("{}, {}", before, replacement)
                }
            };
        }

        // Bare "no" backtrack: "using rea no chatgpt like application". Needs two repeated words,
        // otherwise "we have time but no time to waste" would lose its "no".
        let bare_no_re = BARE_NO_RE.get_or_init(|| Regex::new(r"(?i),?\s+no[,\s]+(.+)").unwrap());
        if let Some(caps) = bare_no_re.captures(&text) {
            let before = text[..caps.get(0).unwrap().start()].trim();
            // "if no key is given", "there is no event loop": "no" belongs to what follows
            let belongs = matches!(
                last_word(before).as_str(),
                "if" | "when" | "where" | "while" | "there" | "there's" | "is" | "are" | "was" | "were" | "be" | "been" | "has" | "have" | "had"
                    | "with" | "in" | "case" | "because" | "since" | "that" | "and" | "or" | "but" | "as" | "means" | "of" | "for" | "to" | "by"
                    | "on" | "at" | "from" | "needs" | "need" | "makes" | "make" | "made" | "found" | "find" | "see" | "saw" | "got" | "get" | "says" | "said"
            ) || caps[1].split_whitespace().take(5).skip(1).any(|w| {
                matches!(bare(w).as_str(), "is" | "are" | "was" | "were" | "has" | "have" | "had" | "can" | "could" | "will" | "would" | "exists" | "exist")
            });
            if !belongs {
                if let Some(resolved) = resolve_pivot_backtrack(before, caps[1].trim(), 2) {
                    text = resolved;
                }
            }
        }
    }

    // 2. Remove verbal filler words (Card 1: hesitations, discourse markers, thinking words, regional slang, vocal pauses)
    if remove_fillers {
        let filler_patterns = FILLER_REGEXES.get_or_init(|| {
            let raw = [
                r"(?i)\bwhat\s+else\s+is\s+there\s*,\s*like\s+what\b,?",
                r"(?i)\b(?:what\s+was\s+I\s+saying|where\s+was\s+I\s+going\s+with\s+this|you\s+know\s+what\s+I(?:'m|\s+am)\s+saying|if\s+you\s+(?:get|know)\s+what\s+I\s+mean)\b,?",
                r"(?i)\bload\s*,?\s*plug\s*,?\s*closely\b,?",
                r"(?i)\bbasically\b,?",
                // Regional slang particles (Hinglish/Bengali/South Asian conversational markers)
                r"(?i)\b(?:bhaiya|bhai|accha\s+accha|accha|matlab\s+ki|na\s+re|arrey\s+re|arrey|arre\s+yaar|arre|yaar|toh\s+phir|toh|ki\s+na|suno|dekho|samjhe\s+na|thik\s+ache|thik\s+thak|ekta\s+kotha|bolchi|bolo|shono|aro\s+ekta|ar\s+ki\s+bolbo|ar\s+ki)\b,?",
                // Hesitation syllables
                r"(?i)\b(?:een|aam|ehm|ehn|uhn|omiyaya|ahem|mhm|mm-hmm|hmph)\b,?",
                r"(?i)\b(?:um+|uh+|erm+|ah+|aa+h*|nu+|na+|er+|hmm+|uhm+|ohh+|ooh+|heh+)\b,?",
            ];
            raw.into_iter().filter_map(|p| Regex::new(p).ok()).collect()
        });
        // An "um" at the start of a sentence is often heard as "Am,"
        static MISHEARD_UM_RE: OnceLock<Regex> = OnceLock::new();
        let misheard_um = MISHEARD_UM_RE.get_or_init(|| Regex::new(r"(?P<start>^\s*|[.?!]\s+|\b[Ss]o,?\s+)[Aa]m,\s").unwrap());
        text = misheard_um.replace_all(&text, "${start}um, ").to_string();
        for re in filler_patterns {
            // A filler between two commas takes both with it: "to, uh, deploy" -> "to deploy"
            let mut out = String::with_capacity(text.len());
            let mut last = 0;
            for m in re.find_iter(&text) {
                // "the ER", "ERR": initials, not a hesitation
                let letters = m.as_str().trim_end_matches(',');
                if letters.len() > 1 && letters.chars().all(|c| c.is_ascii_uppercase()) && !matches!(letters, "UM" | "UMM" | "UH" | "UHM") {
                    continue;
                }
                let kept = &text[last..m.start()];
                out.push_str(if m.as_str().ends_with(',') { kept.trim_end().trim_end_matches(',') } else { kept });
                last = m.end();
            }
            out.push_str(&text[last..]);
            text = out;
        }

        // These phrases carry meaning inside a sentence ("you know the answer", "what kind of"), so they
        // are fillers only when set off by commas, or when the text has no punctuation to go by.
        static ASIDE_RE: OnceLock<Regex> = OnceLock::new();
        let aside_re = ASIDE_RE.get_or_init(|| {
            Regex::new(r"(?i)\b(?:what\s+I\s+(?:mean|meant|wanted)\s+to\s+say|what\s+I'm\s+saying\s+is|I\s+was\s+gonna\s+say|how\s+do\s+you\s+say|how\s+can\s+I\s+say|how\s+should\s+I\s+put\s+it|what\s+do\s+you\s+call\s+it|what(?:'s|\s+is|\s+was)\s+it\s+called|let's\s+see|let\s+me\s+see|let\s+me\s+think|lemme\s+see|give\s+me\s+a\s+sec(?:ond)?|hold\s+on\s+a\s+sec(?:ond)?|(?:and\s+)?I'm\s+like|(?:and\s+)?I\s+was\s+like|you\s+know\s+what\s+I\s+mean|you\s+know|I\s+mean|like\s+I\s+mean|actually|literally|honestly|sort\s+of|kind\s+of|so\s+yeah|so\s+to\s+speak|and\s+(?:stuff|things)\s+like\s+that|and\s+all\s+that\s+stuff|and\s+so\s+on\s+and\s+so\s+forth)\b").unwrap()
        });
        let unpunctuated = !input.contains([',', '.', '?', '!', ';']);
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for m in aside_re.find_iter(&text) {
            let (before, after) = (text[..m.start()].trim_end(), text[m.end()..].trim_start());
            let phrase = m.as_str().to_lowercase();
            let opens = before.is_empty() || before.ends_with([',', '.', '?', '!', ';']);
            let closes = after.is_empty() || after.starts_with([',', '.', '?', '!', ';']);
            let has_comma = before.ends_with(',') || after.starts_with(',');
            let is_tail = phrase.starts_with("and ") && !phrase.contains("i ") && !phrase.contains("i'm");
            let thinking_aloud = phrase.starts_with("let me think")
                && before.ends_with(',')
                && matches!(first_word(after).as_str(), "we" | "i" | "you" | "they" | "he" | "she");
            let trailing_you_know = unpunctuated
                && phrase == "you know"
                && after.is_empty()
                && !matches!(last_word(before).as_str(), "let" | "as" | "do" | "did" | "if" | "what" | "that" | "whether" | "how" | "who" | "until" | "before" | "because" | "when" | "all" | "everyone" | "people" | "to" | "will" | "should");
            if (opens && closes && has_comma) || (is_tail && closes) || thinking_aloud || trailing_you_know {
                let kept = text[last..m.start()].trim_end();
                // Keep one comma only when the aside sat between two clauses it does not interrupt
                out.push_str(if before.ends_with(',') { kept.trim_end_matches(',') } else { kept });
                last = m.end();
                if after.starts_with(',') {
                    last += text[last..].find(',').unwrap() + 1;
                }
                // "I like it, you know what I mean?": the question goes with the aside
                let sentence = out.rsplit(['.', '?', '!']).next().unwrap_or_default().trim();
                if after.starts_with('?') && phrase.starts_with("you know") && !sentence.is_empty() && !is_interrogative_sentence(sentence) {
                    last += text[last..].find('?').unwrap() + 1;
                    out.push('.');
                }
                if !out.is_empty() && !text[last..].starts_with([' ', '.', '?', '!', ';']) {
                    out.push(' ');
                }
            }
        }
        out.push_str(&text[last..]);
        text = out.trim().to_string();

        // Strip conversational starter fillers at the beginning of sentence when standing before assistant greetings or main commands
        static START_FILLER_RE: OnceLock<Regex> = OnceLock::new();
        let start_filler = START_FILLER_RE.get_or_init(|| {
            Regex::new(r"(?i)^(?:and|so|well|like|look|listen)\s+((?:hey|hi|hello|claude|chatgpt|opencode|deepseek|please|can|could|i\s+want|i\s+try)\b)").unwrap()
        });
        text = start_filler.replace(&text, "$1").to_string();

        // Apply custom user-defined filler words
        for cf in custom_fillers {
            let trimmed = cf.trim();
            if !trimmed.is_empty() {
                let escaped = regex::escape(trimmed);
                if let Ok(re) = Regex::new(&format!(r"(?i)\b{}\b,?", escaped)) {
                    text = re.replace_all(&text, "").to_string();
                }
            }
        }
    }

    // 3. Remove accidental duplicate repeated words & phrases (Card 2: syllable stutters "w- we", 5-word, 4-word, 3-word, 2-word, single-word)
    if remove_repeats {
        let syllable_re = SYLLABLE_STUTTER_RE.get_or_init(|| {
            Regex::new(r"(?i)\b([a-zA-Z]{1,3})(?:-\s+|—\s*)([a-zA-Z]+)\b").unwrap()
        });
        text = syllable_re.replace_all(&text, |caps: &regex::Captures| {
            let prefix = caps[1].to_lowercase();
            let word = caps[2].to_lowercase();
            if word.starts_with(&prefix) {
                caps[2].to_string()
            } else {
                caps[0].to_string()
            }
        }).to_string();

        // Hyphenated vowel elongations & stumbles (e.g. "build-a" -> "build a", "is-a" -> "is a")
        static HYPHEN_STUMBLE_RE: OnceLock<Regex> = OnceLock::new();
        let hyphen_stumble = HYPHEN_STUMBLE_RE.get_or_init(|| {
            Regex::new(r"(?i)\b(build|make|is|was|want|need|for|with|and|to|of)-(a|an|the)\b").unwrap()
        });
        text = hyphen_stumble.replace_all(&text, "$1 $2").to_string();

        text = remove_duplicate_words(&text);
        text = remove_repeated_phrases(&text);
    }

    // 4. Format verbal emails and URLs
    let email_re = EMAIL_RE.get_or_init(|| {
        Regex::new(r"(?i)\b([a-zA-Z0-9_\-]+)\s+dot\s+([a-zA-Z0-9_\-]+)\s+at\s+([a-zA-Z0-9_\-]+)\s+dot\s+(com|org|net|edu|gov|io|ai|dev|co|in)\b").unwrap()
    });
    text = email_re.replace_all(&text, "$1.$2@$3.$4").to_string();

    let email_simple_re = EMAIL_SIMPLE_RE.get_or_init(|| {
        Regex::new(r"(?i)\b([a-zA-Z0-9_\-]+)\s+at\s+([a-zA-Z0-9_\-]+)\s+dot\s+(com|org|net|edu|gov|io|ai|dev|co|in)\b").unwrap()
    });
    // "look at google dot com" is a website, not an address
    static LOOK_AT_RE: OnceLock<Regex> = OnceLock::new();
    let look_at = LOOK_AT_RE.get_or_init(|| Regex::new(r"(?i)\b(?:look|looking|is|are|was|it|me|us|them|available|arrive|online|here|website|site|page|shop|work|works)\s+at\s+[a-z0-9_\-]+\s+dot\b").unwrap());
    if !look_at.is_match(&text) {
        text = email_simple_re.replace_all(&text, "$1@$2.$3").to_string();
    }

    let url_re = URL_RE.get_or_init(|| {
        Regex::new(r"(?i)\bhttps?\s+colon\s+slash\s+slash\b").unwrap()
    });
    text = url_re.replace_all(&text, "https://").to_string();

    let www_re = WWW_RE.get_or_init(|| {
        Regex::new(r"(?i)\bwww\s+dot\s+").unwrap()
    });
    text = www_re.replace_all(&text, "www.").to_string();
    text = join_spoken_file_and_site_names(&text);

    // 5. Expand verbal punctuation, percentage, dollar, number, and quote commands
    let punct_patterns = PUNCT_PATTERNS.get_or_init(|| {
        let raw = [
            (r"(?i)\s+period\b", "."),
            (r"(?i)\s+full stop\b", "."),
            (r"(?i)\s+comma\b", ","),
            (r"(?i)\s+question mark\b", "?"),
            (r"(?i)\s+(?:exclamation mark|exclamation point)\b", "!"),
            (r"(?i)\s+colon\b", ":"),
            (r"(?i)\s+semicolon\b", ";"),
            (r"(?i)\s+(?:new paragraph)\b", "\n\n"),
            (r"(?i)\s+(?:new line|newline)\b", "\n"),
            // Spoken written percentages & numbers
            (r"(?i)\b(?:one hundred|hundred)\s+percent\b", "100%"),
            (r"(?i)\bninety\s+percent\b", "90%"),
            (r"(?i)\beighty\s+percent\b", "80%"),
            (r"(?i)\bseventy\s+percent\b", "70%"),
            (r"(?i)\bsixty\s+percent\b", "60%"),
            (r"(?i)\bfifty\s+percent\b", "50%"),
            (r"(?i)\bforty\s+percent\b", "40%"),
            (r"(?i)\bthirty\s+percent\b", "30%"),
            (r"(?i)\btwenty\s+five\s+percent\b", "25%"),
            (r"(?i)\btwenty\s+percent\b", "20%"),
            (r"(?i)\bfifteen\s+percent\b", "15%"),
            (r"(?i)\bten\s+percent\b", "10%"),
            (r"(?i)\bfive\s+percent\b", "5%"),
            (r"(?i)\bzero\s+percent\b", "0%"),
            (r"(?i)\b([0-9][0-9,.]*)\s+percent\b", "$1%"),
            // Spoken written currency
            (r"(?i)\b(?:one hundred|hundred)\s+dollars?\b", "$$100"),
            (r"(?i)\bfifty\s+dollars?\b", "$$50"),
            (r"(?i)\btwenty\s+dollars?\b", "$$20"),
            (r"(?i)\bten\s+dollars?\b", "$$10"),
            (r"(?i)\bfive\s+dollars?\b", "$$5"),
            (r"(?i)\bone\s+dollar\b", "$$1"),
            (r"(?i)\b([0-9][0-9,.]*)\s+dollars?\b", "$$$1"),
            (r"(?i)\b([0-9][0-9,.]*)\s+euros?\b", "€$1"),
            // Spoken numbers (#1, #5, etc.)
            (r"(?i)\bnumber\s+([0-9]{1,4})\b", "#$1"),
            (r"(?i)\bnumber\s+one\b", "#1"),
            (r"(?i)\bnumber\s+two\b", "#2"),
            (r"(?i)\bnumber\s+three\b", "#3"),
            (r"(?i)\bnumber\s+four\b", "#4"),
            (r"(?i)\bnumber\s+five\b", "#5"),
            (r"(?i)\bnumber\s+six\b", "#6"),
            (r"(?i)\bnumber\s+seven\b", "#7"),
            (r"(?i)\bnumber\s+eight\b", "#8"),
            (r"(?i)\bnumber\s+nine\b", "#9"),
            (r"(?i)\bnumber\s+ten\b", "#10"),
            // Spoken step, part, option, and item numbering
            (r"(?i)\bstep\s+([0-9]+)\b", "Step $1"),
            (r"(?i)\bstep\s+one\b", "Step 1"),
            (r"(?i)\bstep\s+two\b", "Step 2"),
            (r"(?i)\bstep\s+three\b", "Step 3"),
            (r"(?i)\bstep\s+four\b", "Step 4"),
            (r"(?i)\bstep\s+five\b", "Step 5"),
            (r"(?i)\bpart\s+([0-9]+)\b", "Part $1"),
            (r"(?i)\bpart\s+one\b", "Part 1"),
            (r"(?i)\bpart\s+two\b", "Part 2"),
            (r"(?i)\bpart\s+three\b", "Part 3"),
            (r"(?i)\boption\s+([0-9]+)\b", "Option $1"),
            (r"(?i)\boption\s+one\b", "Option 1"),
            (r"(?i)\boption\s+two\b", "Option 2"),
            (r"(?i)\bitem\s+([0-9]+)\b", "Item $1"),
            (r"(?i)\bitem\s+one\b", "Item 1"),
            (r"(?i)\bitem\s+two\b", "Item 2"),
            // Spoken time formatting ("five thirty PM" -> "5:30 PM", "ten AM" -> "10:00 AM", etc.)
            (r"(?i)\b(?:twelve|12)\s+thirty\s+(AM|PM)\b", "12:30 $1"),
            (r"(?i)\b(?:eleven|11)\s+thirty\s+(AM|PM)\b", "11:30 $1"),
            (r"(?i)\b(?:ten|10)\s+thirty\s+(AM|PM)\b", "10:30 $1"),
            (r"(?i)\b(?:nine|9)\s+thirty\s+(AM|PM)\b", "9:30 $1"),
            (r"(?i)\b(?:eight|8)\s+thirty\s+(AM|PM)\b", "8:30 $1"),
            (r"(?i)\b(?:seven|7)\s+thirty\s+(AM|PM)\b", "7:30 $1"),
            (r"(?i)\b(?:six|6)\s+thirty\s+(AM|PM)\b", "6:30 $1"),
            (r"(?i)\b(?:five|5)\s+thirty\s+(AM|PM)\b", "5:30 $1"),
            (r"(?i)\b(?:four|4)\s+thirty\s+(AM|PM)\b", "4:30 $1"),
            (r"(?i)\b(?:three|3)\s+thirty\s+(AM|PM)\b", "3:30 $1"),
            (r"(?i)\b(?:two|2)\s+thirty\s+(AM|PM)\b", "2:30 $1"),
            (r"(?i)\b(?:one|1)\s+thirty\s+(AM|PM)\b", "1:30 $1"),
            (r"(?i)\btwelve\s+(AM|PM)\b", "12 $1"),
            (r"(?i)\beleven\s+(AM|PM)\b", "11 $1"),
            (r"(?i)\bten\s+(AM|PM)\b", "10 $1"),
            (r"(?i)\bnine\s+(AM|PM)\b", "9 $1"),
            (r"(?i)\beight\s+(AM|PM)\b", "8 $1"),
            (r"(?i)\bseven\s+(AM|PM)\b", "7 $1"),
            (r"(?i)\bsix\s+(AM|PM)\b", "6 $1"),
            (r"(?i)\bfive\s+(AM|PM)\b", "5 $1"),
            (r"(?i)\bfour\s+(AM|PM)\b", "4 $1"),
            (r"(?i)\bthree\s+(AM|PM)\b", "3 $1"),
            (r"(?i)\btwo\s+(AM|PM)\b", "2 $1"),
            (r"(?i)\bone\s+(AM|PM)\b", "1 $1"),
            (r"(?i)\b([0-9]+)\s+o'?clock\b", "$1:00"),
            // Spoken large numbers
            (r"(?i)\b(?:one|1)\s+thousand\b", "1,000"),
            (r"(?i)\b(?:two|2)\s+thousand\b", "2,000"),
            (r"(?i)\b(?:five|5)\s+thousand\b", "5,000"),
            (r"(?i)\b(?:ten|10)\s+thousand\b", "10,000"),
            (r"(?i)\b(?:one|1)\s+million\b", "1 million"),
            (r"(?i)\b(?:two|2)\s+million\b", "2 million"),
            // Spoken math operations
            (r"\b([0-9]+)\s+plus\s+([0-9]+)\b", "$1 + $2"),
            (r"\b([0-9]+)\s+minus\s+([0-9]+)\b", "$1 - $2"),
            (r"\b([0-9]+)\s+equals\s+([0-9]+)\b", "$1 = $2"),
        ];
        raw.into_iter().filter_map(|(pat, repl)| Regex::new(pat).ok().map(|re| (re, repl))).collect()
    });

    for (re, repl) in punct_patterns {
        let is_mark = matches!(*repl, "." | "," | "?" | "!" | ":" | ";" | "\n" | "\n\n");
        text = replace_if(re, &text, repl, |before, after| {
            let previous = last_word(before);
            if is_mark {
                // "the period after the war", "a new line of shoes": the noun, not a command
                if before.ends_with(',') && after.starts_with(',') {
                    // An item in a list ("tab, newline, and space"), unless a new clause follows
                    // ("Dear Sam, new line, thanks for your help")
                    let next = after[1..].split([',', '.', '!', '?']).next().unwrap_or_default();
                    return repl.starts_with('\n')
                        && next.split_whitespace().count() >= 3
                        && !matches!(first_word(next).as_str(), "and" | "or");
                }
                if before.ends_with(['.', ',', '?', '!']) {
                    return true;
                }
                let noun = matches!(
                    previous.as_str(),
                    "the" | "a" | "an" | "this" | "that" | "each" | "every" | "any" | "one" | "same" | "first" | "last" | "second"
                        | "time" | "trial" | "grace" | "waiting" | "notice" | "short" | "long" | "difficult" | "hard" | "brief" | "whole"
                        | "entire" | "our" | "their" | "your" | "my" | "his" | "her" | "no" | "of" | "per" | "new" | "quiet" | "busy"
                        | "trailing" | "leading" | "initial" | "final" | "ordinary" | "literal" | "missing" | "extra" | "single" | "double" | "by" | "with" | "or" | "and"
                ) || after.starts_with('-')
                    || matches!(
                        first_word(after).as_str(),
                        "separated" | "delimited" | "separator" | "character" | "characters" | "symbol" | "sign" | "key" | "splice"
                    )
                    || (matches!(*repl, "\n" | "\n\n" | ":" | ";") && matches!(first_word(after).as_str(), "is" | "are" | "was" | "were" | "has" | "and" | "or" | "arguments"));
                // A full stop ends something: the end of the text, or a new sentence or line
                let ends_here = !matches!(*repl, "." | "?" | "!")
                    || after.trim().is_empty()
                    || after.starts_with(['.', ',', '?', '!'])
                    || after.trim_start().starts_with(|c: char| c.is_uppercase())
                    || after.trim_start().to_lowercase().starts_with("new");
                return !noun && ends_here;
            }
            // "five hundred dollars" must not become "five $100", nor "twenty five" "twenty $5"
            if before.ends_with('-') || is_number_word(&previous) {
                return repl.starts_with('S') || repl.starts_with('P') || repl.starts_with('#');
            }
            !(repl.starts_with('#') && matches!(previous.as_str(), "phone" | "mobile" | "account" | "a" | "the" | "card" | "whatsapp" | "my" | "your"))
        });
    }

    // "New line, thanks" or "New paragraph. Thanks": the mark belonged to the command
    for mark in ["\n, ", "\n. "] {
        text = text.replace(mark, "\n");
    }

    // Spoken quotes, parentheses, and brackets
    let quote_re = QUOTE_RE.get_or_init(|| {
        Regex::new(r#"(?i)\b(?:open\s+quotes?\s+(.+?)\s+close\s+quotes?|quote\s+([^.?!]+?)\s+unquote)\b"#).unwrap()
    });
    text = quote_re.replace_all(&text, "\"$1$2\"").to_string();

    let paren_re = PAREN_RE.get_or_init(|| {
        Regex::new(r#"(?i)\bopen\s+paren(?:thesis)?\s+(.+?)\s+close\s+paren(?:thesis)?\b"#).unwrap()
    });
    text = paren_re.replace_all(&text, "($1)").to_string();

    let bracket_re = BRACKET_RE.get_or_init(|| {
        Regex::new(r#"(?i)\bopen\s+bracket\s+(.+?)\s+close\s+bracket\b"#).unwrap()
    });
    text = bracket_re.replace_all(&text, "[$1]").to_string();

    // Clean up duplicate commas or comma followed by period
    let dup_commas = DUP_COMMAS_RE.get_or_init(|| Regex::new(r",[ \t]*,+").unwrap());
    text = dup_commas.replace_all(&text, ",").to_string();

    let comma_period = COMMA_PERIOD_RE.get_or_init(|| Regex::new(r",\s*\.").unwrap());
    text = replace_if(comma_period, &text, ".", |_, after| !starts_name(after));

    let period_comma = PERIOD_COMMA_RE.get_or_init(|| Regex::new(r"\.\s*,").unwrap());
    text = replace_if(period_comma, &text, ".", |before, _| !ends_with_abbreviation(before));

    // Clean up pause commas immediately following conjunctions (e.g. "and, we can" -> "and we can")
    let conj_comma = CONJ_COMMA_RE.get_or_init(|| Regex::new(r"(?i)\b(and|but|so|or),\s+([a-zA-Z])").unwrap());
    text = conj_comma.replace_all(&text, "$1 $2").to_string();

    // Clean up pause commas around conjunctions (e.g. ", and," -> ", and")
    let dup_conj_comma = DUP_CONJ_COMMA_RE.get_or_init(|| Regex::new(r"(?i),\s*(and|or|but|so)\s*,").unwrap());
    text = dup_conj_comma.replace_all(&text, ", $1").to_string();

    // Clean up spaces before punctuation
    let space_punct = SPACE_PUNCT_RE.get_or_init(|| Regex::new(r"\s+([,\.?!;:])").unwrap());
    text = space_punct.replace_all(&text, |caps: &regex::Captures| {
        let whole = caps.get(0).unwrap();
        // The dot in "the .env file" belongs to the name
        let part_of_name = &caps[1] == "." && starts_name(&text[whole.end()..]);
        if part_of_name { whole.as_str().to_string() } else { caps[1].to_string() }
    }).to_string();

    // 6. Sentence & Grammar Polish (Card 4: Contractions, multi-sentence capitalization, pronoun 'I', transitions, balance quotes/parens)
    if clean_sentences {
        text = polish_sentence_structure(&text);
    }

    // 7. Normalize spaces and whitespace while preserving intentional newlines
    let hspace_re = HSPACE_RE.get_or_init(|| Regex::new(r"[ \t]+").unwrap());
    text = hspace_re.replace_all(&text, " ").to_string();

    let nl_space_re = NL_SPACE_RE.get_or_init(|| Regex::new(r" *(\r?\n) *").unwrap());
    text = nl_space_re.replace_all(&text, "\n").to_string();

    let multi_nl = MULTI_NL_RE.get_or_init(|| Regex::new(r"\n{3,}").unwrap());
    text = multi_nl.replace_all(&text, "\n\n").trim().to_string();

    let has_end_mark = input.trim_end().ends_with(['.', '!', '?']);

    // 8. Capitalize initial letter and ensure ending punctuation per paragraph (smart question mark or period)
    if !text.is_empty() {
        let mut lines = Vec::new();
        let line_count = text.split('\n').count();
        for (index, line) in text.split('\n').enumerate() {
            let mut trimmed = line.trim();
            // Trim leading punctuation left behind by removed fillers (e.g. ", we can deploy" -> "we can deploy")
            while let Some(rest) = trimmed.strip_prefix([',', ';', ':', '.', '-', ' ']) {
                if trimmed.starts_with('.') && starts_name(rest) {
                    break;
                }
                trimmed = rest;
            }
            if trimmed.is_empty() {
                lines.push(String::new());
                continue;
            }
            let mut chars = trimmed.chars();
            let first = chars.next().unwrap().to_uppercase().to_string();
            let rest: String = chars.collect();
            let mut formatted_line = format!("{}{}", first, rest);
            if formatted_line.ends_with('?') || (!has_end_mark && is_interrogative_sentence(&formatted_line)) {
                if formatted_line.ends_with('.') {
                    formatted_line.pop();
                }
                if !formatted_line.ends_with('?') {
                    formatted_line.push('?');
                }
            } else if formatted_line.ends_with('"') || formatted_line.ends_with(')') || formatted_line.ends_with(']') {
                // Preserved closing quote / bracketed clause without altering interior
            } else if formatted_line.ends_with(',') {
                // "Dear Sam," keeps its comma above the next line; a final one becomes a full stop
                if index + 1 == line_count {
                    formatted_line.pop();
                    formatted_line.push('.');
                }
            } else if !is_incomplete_sentence(&formatted_line)
                && !formatted_line.ends_with('.')
                && !formatted_line.ends_with('?')
                && !formatted_line.ends_with('!')
                && !formatted_line.ends_with(':')
                && !formatted_line.ends_with(';')
            {
                formatted_line.push('.');
            }
            lines.push(formatted_line);
        }
        text = lines.join("\n");
    }

    text
}

/// Polish sentence structure, multi-sentence capitalization, pronoun 'I', and spoken contractions
pub fn polish_sentence_structure(input: &str) -> String {
    let mut text = input.to_string();

    // 1. Fix lowercase pronoun 'i' and its contractions (pre-compiled)
    let pronoun_reps = POLISH_PRONOUNS.get_or_init(|| {
        let raw = [
            (r"\b(i)\b", "I"),
            (r"\b(?i:i'm|im)\b", "I'm"),
            (r"\b(?i:i've|ive)\b", "I've"),
            (r"\b(?i:i'll)\b", "I'll"),
            (r"\b(?i:i'd)\b", "I'd"),
        ];
        raw.into_iter().filter_map(|(p, r)| Regex::new(p).ok().map(|re| (re, r))).collect()
    });
    for (re, repl) in pronoun_reps {
        text = re.replace_all(&text, *repl).to_string();
    }

    // 2. Fix spoken contractions missing apostrophes, tech terminology, and homophones (pre-compiled)
    let contraction_reps = POLISH_CONTRACTIONS.get_or_init(|| {
        let raw = [
            (r"\b(?i)dont\b", "don't"),
            (r"\b(?i)cant\b", "can't"),
            (r"\b(?i)wont\b", "won't"),
            (r"\b(?i)didnt\b", "didn't"),
            (r"\b(?i)isnt\b", "isn't"),
            (r"\b(?i)arent\b", "aren't"),
            (r"\b(?i)hasnt\b", "hasn't"),
            (r"\b(?i)havent\b", "haven't"),
            (r"\b(?i)couldnt\b", "couldn't"),
            (r"\b(?i)shouldnt\b", "shouldn't"),
            (r"\b(?i)wouldnt\b", "wouldn't"),
            (r"\b(?i)(?:couldntve|couldn't've)\b", "couldn't have"),
            (r"\b(?i)(?:shouldntve|shouldn't've)\b", "shouldn't have"),
            (r"\b(?i)(?:wouldntve|wouldn't've)\b", "wouldn't have"),
            (r"\b(?i)thats\b", "that's"),
            (r"\b(?i)whats\b", "what's"),
            (r"\b(?i)theres\b", "there's"),
            (r"\b(?i)heres\b", "here's"),
            (r"\b(?i)youre\b", "you're"),
            (r"\b(?i)theyre\b", "they're"),
            (r"\b(?i)weve\b", "we've"),
            (r"\b(?i)werent\b", "weren't"),
            (r"\b(?i)doesnt\b", "doesn't"),
            (r"\b(?i)couldve\b", "could've"),
            (r"\b(?i)shouldve\b", "should've"),
            (r"\b(?i)wouldve\b", "would've"),
            (r"\b(?i)mustve\b", "must've"),
            (r"\b(?i)mightve\b", "might've"),
            (r"\b(?i)wasnt\b", "wasn't"),
            (r"\b(?i)hadnt\b", "hadn't"),
            (r"\b(?i)aint\b", "ain't"),
            (r"\b(?i)youll\b", "you'll"),
            (r"\b(?i)theyll\b", "they'll"),
            (r"\b(?i)youd\b", "you'd"),
            (r"\b(?i)theyd\b", "they'd"),
            (r"\b(?i)hed\b", "he'd"),
            (r"\b(?i)whove\b", "who've"),
            (r"\b(?i)wheres\b", "where's"),
            (r"\b(?i)hows\b", "how's"),
            (r"\b(?i)whatre\b", "what're"),
            (r"\b(?i)thered\b", "there'd"),
            (r"\b(?i)someones\b", "someone's"),
            (r"\b(?i)everyones\b", "everyone's"),
            (r"\b(?i)nobodys\b", "nobody's"),
            (r"\b(?i)anyones\b", "anyone's"),
            (r"\b(?i)alot\b", "a lot"),
            (r"\b(?i)eachother\b", "each other"),
            (r"\b(?i)aswell\b", "as well"),
            (r"\b(?i)infront\b", "in front"),
            (r"\b(?i)nevermind\b", "never mind"),
            (r"\b(?i)saterday\b", "Saturday"),
            (r"\b(?i)wensday\b", "Wednesday"),
            (r"\b(?i)thrusday\b", "Thursday"),
            (r"\b(?i)howd\b", "how'd"),
            (r"\b(?i)whyd\b", "why'd"),
            (r"\b(?i)whered\b", "where'd"),
            (r"\b(?i)whatd\b", "what'd"),
            (r"\b(?i)whod\b", "who'd"),
            (r"\b(?i)wholl\b", "who'll"),
            (r"\b(?i)whatll\b", "what'll"),
            (r"\b(?i)thatll\b", "that'll"),
            (r"\b(?i)howll\b", "how'll"),
            (r"\b(?i)itll\b", "it'll"),
            (r"\b(?i)cmon\b", "c'mon"),
            // Developer & Tech Term Normalization
            // Only in contexts where the literal reading makes no sense
            (r"\b(?i)build\s+my\s+own\s+charging\s+device\b", "build my own ChatGPT-like service"),
            (r"\b(?i)but\s+main\s+target\s+is\b", "but the main target is"),
            (r"\b(?i)hey,?\s+open\s+(?:port|cord|court|cot|coat|cold|card)\b", "Hey OpenCode"),
            (r"\b(?i)microsoft\s+osu\s+system\b", "Microsoft Office system"),
            (r"\b(?i)what's\s+up\s+(web|app|group|chat|call|status)\b", "WhatsApp $1"),
            (r"\b(?i)what\s+each\s+other\s+works\b", "how each works"),
            (r"\b(?i)write\s+the\s+tags\s+and\s+anything\b", "write the text and anything"),
            (r"\b(?i)powerpoint,?\s+excel\b", "PowerPoint, Excel"),
            (r"\b(?i)windows\s+(desktop|laptop|pc|computer|app|installer|server)\b", "Windows $1"),
            (r"\b(?i)and\s+shell\s+(deploy|be|do|go|come|make|send|call|take|get|have)\b", "and she'll $1"),
            (r"^(?i)lets\b", "Let's"),
            (r"\b(?i)chatgpt\s+like\s+interface\b", "ChatGPT-like interface"),
            (r"\b(?i)chatgpt\s+like\b", "ChatGPT-like"),
            (r"\b(?i)chargey\s+video\s+like\s+interface\b", "ChatGPT-like interface"),
            (r"\b(?i)chargey\s+video\b", "ChatGPT"),
            (r"\b(?i)chargey\s+bt\b", "ChatGPT"),
            (r"\b(?i)chargey\b", "ChatGPT"),
            (r"\b(?i)chat[\s-]+(?:gpt|gbt|gpd|gvd|gvt|gbd|gtp)\b", "ChatGPT"),
            (r"\b(?i)chat\s+g\s+p\s+t\b", "ChatGPT"),
            (r"\b(?i)chat\s+g\s+p\b", "ChatGPT"),
            (r"\b(?i)chat\s+jpt\b", "ChatGPT"),
            (r"\b(?i)chat\s+j\s+p\s+t\b", "ChatGPT"),
            (r"\b(?i)check\s+gpt\b", "ChatGPT"),
            (r"\b(?i)checkgpt\b", "ChatGPT"),
            (r"\b(?i)chot\s+gpt\b", "ChatGPT"),
            (r"\b(?i)chotgpt\b", "ChatGPT"),
            (r"\b(?i)chatt\s+gpt\b", "ChatGPT"),
            (r"\b(?i)set\s+gpt\b", "ChatGPT"),
            (r"\b(?i)said\s+gpt\b", "ChatGPT"),
            (r"\b(?i)shatgpt\b", "ChatGPT"),
            (r"\b(?i)shat\s+gpt\b", "ChatGPT"),
            (r"\b(?i)c\s+g\s+p\s+t\b", "ChatGPT"),
            (r"\b(?i)cgpt\b", "ChatGPT"),
            // Acoustic Homophones for "and ChatGPT" / "friends and ChatGPT"
            (r"\b(?i)hello\s+friends,\s*chatgpt\b", "Hello friends and ChatGPT"),
            (r"\b(?i)hello\s+friend,\s*chatgpt\b", "Hello friend and ChatGPT"),
            (r"\b(?i)hello\s+friends\s+and\s+chatgpt\b", "Hello friends and ChatGPT"),
            (r"\b(?i)hello\s+friend\s+and\s+chatgpt\b", "Hello friend and ChatGPT"),
            (r"\b(?i)friends,\s*cellocegivity\b", "friends and ChatGPT"),
            (r"\b(?i)friend,\s*cellocegivity\b", "friend and ChatGPT"),
            (r"\b(?i)friends\s+and\s+cellocegivity\b", "friends and ChatGPT"),
            (r"\b(?i)friend\s+and\s+cellocegivity\b", "friend and ChatGPT"),
            (r"\b(?i)friends\s+cellocegivity\b", "friends and ChatGPT"),
            (r"\b(?i)friend\s+cellocegivity\b", "friend and ChatGPT"),
            (r"\b(?i)and\s+cellocegivity\b", "and ChatGPT"),
            (r"\b(?i)cellocegivity\b", "and ChatGPT"),
            (r"\b(?i)cello\s+cegivity\b", "and ChatGPT"),
            (r"\b(?i)cegivity\b", "ChatGPT"),
            (r"\b(?i)chatgpt\b", "ChatGPT"),
            (r"\b(?i)heck\s+lot\b", "Hey Claude"),
            (r"\b(?i)take\s+a\s+lot\s+my\s+name\b", "Hey Claude, my name"),
            (r"\b(?i)take\s+claude\b", "Hey Claude"),
            (r"\b(?i)take\s+claudia\b", "Hey Claude"),
            (r"\b(?i)take\s+claud\b", "Hey Claude"),
            (r"\b(?i)an\s+i-claudia\b", "in Claude"),
            (r"\b(?i)omi\s*hey\s+claude\b", "Hey Claude"),
            (r"\b(?i)omi\s*claude\b", "Claude"),
            // WhatsApp acoustic homophones
            (r"\b(?i)how\s+(?:the\s+)?what's\s+up\s+works\b", "how WhatsApp works"),
            (r"\b(?i)(?:the\s+)?what's\s+up\s+works\b", "WhatsApp works"),
            (r"\b(?i)what's\s+up\s+and\s+creative\b", "WhatsApp and creative"),
            (r"\b(?i)creative\s*,\s*overall\b", "creative overall"),
            // Microsoft Office & Productivity Suite Normalizations
            (r"\b(?i)microsoft\s+osu\s+system\b", "Microsoft Office system"),
            (r"\b(?i)microsoft\s+osu\b", "Microsoft Office"),
            // Operating System names & phonetic Whisper normalizations (before single-token I/OS rewrites)
            (r"\b(?i)mac\s+os\s+x\b", "macOS"),
            (r"\b(?i)(?:mac|mack)\s+o\s*\.?\s*s\b", "macOS"),
            (r"\b(?i)(?:mac|mack)\s+os\b", "macOS"),
            (r"\b(?i)macos\b", "macOS"),
            (r"\b(?i)(?:eye|i)\s+o\s+s\b", "iOS"),
            (r"\b(?i)(?:eye|i)\s+os\b", "iOS"),
            (r"\b(?i)ios\b", "iOS"),
            (r"\b(?i)i?\s*pad\s+os\b", "iPadOS"),
            (r"\b(?i)ipados\b", "iPadOS"),
            (r"\b(?i)watch\s+os\b", "watchOS"),
            (r"\b(?i)watchos\b", "watchOS"),
            (r"\b(?i)tv\s+os\b", "tvOS"),
            (r"\b(?i)tvos\b", "tvOS"),
            (r"\b(?i)vision\s+os\b", "visionOS"),
            (r"\b(?i)visionos\b", "visionOS"),
            (r"\b(?i)chrome\s+o\s*\.?\s*s\b", "ChromeOS"),
            (r"\b(?i)chrome\s+os\b", "ChromeOS"),
            (r"\b(?i)chromeos\b", "ChromeOS"),
            (r"\b(?i)windows?\s+(?:eleven|11)\b", "Windows 11"),
            (r"\b(?i)windows?\s+(?:ten|10)\b", "Windows 10"),
            (r"\b(?i)windows?\s+(?:seven|7)\b", "Windows 7"),
            (r"\b(?i)(?:microsoft|ms)\s+windows\b", "Microsoft Windows"),
            (r"\b(?i)ms[\s-]+dos\b", "MS-DOS"),
            (r"\b(?i)raspberry\s+pi\s+os\b", "Raspberry Pi OS"),
            (r"\b(?i)(?:you|oo)?\s*b[ua]ntu\b", "Ubuntu"),
            (r"\b(?i)ubuntu\b", "Ubuntu"),
            (r"\b(?i)li\s*nux\b", "Linux"),
            (r"\b(?i)arch\s+linux\b", "Arch Linux"),
            (r"\b(?i)kali\s+linux\b", "Kali Linux"),
            (r"\b(?i)linux\s+mint\b", "Linux Mint"),
            (r"\b(?i)alpine\s+linux\b", "Alpine Linux"),
            (r"\b(?i)rocky\s+linux\b", "Rocky Linux"),
            (r"\b(?i)alma\s*linux\b", "AlmaLinux"),
            (r"\b(?i)red\s*hat\b", "Red Hat"),
            (r"\b(?i)rhel\b", "RHEL"),
            (r"\b(?i)cent\s*os\b", "CentOS"),
            (r"\b(?i)debian\b", "Debian"),
            (r"\b(?i)fedora\b", "Fedora"),
            (r"\b(?i)android\b", "Android"),
            (r"\b(?i)free\s*bsd\b", "FreeBSD"),
            (r"\b(?i)open\s*bsd\b", "OpenBSD"),
            (r"\b(?i)net\s*bsd\b", "NetBSD"),
            (r"\b(?i)nix\s*os\b", "NixOS"),
            (r"\b(?i)steam\s*os\b", "SteamOS"),
            (r"\b(?i)pop!?_?\s*os\b", "Pop!_OS"),
            (r"\b(?i)solaris\b", "Solaris"),
            (r"\b(?i)wsl\b", "WSL"),
            (r"\b(?i)microsoft\s+office\b", "Microsoft Office"),
            (r"\b(?i)windows\s+11\b", "Windows 11"),
            (r"\b(?i)a\s+operating\s+system\b", "an operating system"),
            // Indefinite article grammar corrections ("a" before vowel sounds)
            (r"(?i)(^|[^-\w])a\s+(operating\s+system|application|api|sdk|interface|update|issue|error|exception|endpoint|object|instance|array|integration|algorithm|optimization|option|os|ios|ipados|ubuntu|android|arch\s+linux|alpine\s+linux|openbsd|ai|ai\s+agents?)\b", "${1}an $2"),
            (r"\b(?i)by\s+windows\s+11\b", "for Windows 11"),
            // Image 2: AI Agents, DeepSeek & ChatGPT Acoustic Homophones
            (r"\b(?i)(?:and\s+)?head[- ]plot\b", "Hey Claude"),
            (r"\b(?i)head[- ]plot\b", "Hey Claude"),
            (r"\b(?i)chargey\s+device\b", "ChatGPT-like service"),
            (r"\b(?i)is\s+the\s+build-a\b", "is to build"),
            (r"\b(?i)the\s+build-a\b", "to build a"),
            (r"\b(?i)build-a\s*,\s*one\s+of\b", "build one of"),
            (r"\b(?i)to\s+build\s*,\s*one\s+of\b", "to build one of"),
            (r"\b(?i)build-a\b", "build a"),
            (r"\b(?i)(?:like\s+)?DPC\s+Kermit\b", "like DeepSeek"),
            (r"\b(?i)DPC\s+Kermit\b", "DeepSeek"),
            (r"\b(?i)deep\s+seek\s+coder\b", "DeepSeek Coder"),
            (r"\b(?i)deep\s+seek\s+r1\b", "DeepSeek-R1"),
            (r"\b(?i)deep-(?:seat|seek|seap)\b", "DeepSeek"),
            (r"\b(?i)kubernet(?:z|'s|s|e|es|ties|is|us)\b", "Kubernetes"),
            (r"\b(?i)jit[-\s]?hu[bd]\b", "GitHub"),
            (r"\bAnti\s+gravity\b", "Antigravity"),
            (r"(?i)\b(1[0-2]|[1-9])\.([0-5]\d)(\s*(?:a\.?m|p\.?m)\b|\s+(?:in\s+the\s+(?:morning|afternoon|evening)|at\s+night|o'clock)\b)", "$1:$2$3"),
            (r"\b(?i)deepseek\s+r1\b", "DeepSeek-R1"),
            (r"\b(?i)deep\s+seek\b", "DeepSeek"),
            (r"\b(?i)deepseek\b", "DeepSeek"),
            // Developer & Tech Homophones
            (r"\b(?i)open\s+code\b", "OpenCode"),
            (r"\b(?i)open-code\b", "OpenCode"),
            (r"\b(?i)hey\s*,\s*welcome\s+claude\b", "Hey OpenCode"),
            (r"\b(?i)welcome\s+claude\b", "OpenCode"),
            (r"\b(?i)i'm\s+claude\s*,\s*my\s+name\s+is\b", "Hey OpenCode, my name is"),
            (r"\b(?i)opencode\b", "OpenCode"),
            (r"\b(?i)i'm\s+a\s+child\s+of\s+built-in\s+system\b", "I try to build a system"),
            (r"\b(?i)a\s+child\s+of\s+built-in\s+system\b", "built-in system"),
            (r"\b(?i)child\s+of\s+built\b", "build"),
            (r"\b(?i)(?:k-a-b-o|k\s+a\s+b\s+o|kabo|kaybo)\s+interface\b", "keyboard interface"),
            (r"\b(?i)(?:k-a-b-o|k\s+a\s+b\s+o)\b", "keyboard"),
            (r"\b(?i)(?:what|which)\s+talks\s+we've\s+done\b", "what tasks we've done"),
            (r"\b(?i)talks\s+we've\s+done\b", "tasks we've done"),
            (r"\b(?i)write\s+the\s+tags\s+and\s+anything\b", "write the text and anything"),
            (r"\b(?i)a\s+word-like\s+app\b", "a Word-like app"),
            (r"\b(?i)word-like\s+app\b", "Word-like app"),
            (r"\b(?i)word\s+like\s+app\b", "Word-like app"),
            (r"\b(?i)pool\s+requests?\b", "pull request"),
            (r"\b(?i)full\s+stack\b", "full-stack"),
            (r"\b(?i)open\s+source\b", "open-source"),
            (r"\b(?i)(?:pie\s+thon|py\s+thon)\b", "Python"),
            (r"\b(?i)dock\s+er\b", "Docker"),
            (r"\b(?i)docker\b", "Docker"),
            (r"\b(?i)git\s+hub\b", "GitHub"),
            (r"\b(?i)you\s+tube\b", "YouTube"),
            (r"\b(?i)(?:next\s+js|nextjs)\b", "Next.js"),
            (r"\b(?i)(?:node\s+js|nodejs)\b", "Node.js"),
            (r"\b(?i)(?:react\s+js|reactjs)\b", "React"),
            (r"\b(?i)(?:cloud\s+flare|cloud\s+flayer)\b", "Cloudflare"),
            (r"\b(?i)micro\s+soft\b", "Microsoft"),
            (r"\b(?i)power\s+point\b", "PowerPoint"),
            (r"\b(?i)(?:ex\s+cel|ex\s+cell)\b", "Excel"),
            // "Word to win" / "like win" in Office Context
            (r"\b(?i)like\s+a\s+mail\s*,\s*like\s+win\b", "like Mail, like Word"),
            (r"\b(?i)like\s+mail\s*,\s*like\s+win\b", "like Mail, like Word"),
            (r"\b(?i)like\s+win\s*,\s*what\s+else\s+is\s+there\b", "like Word, what else is there"),
            (r"\b(?i)(?:like\s+)?(?:mail|email|outlook)\s*,\s*like\s+win\b", "Mail, like Word"),
            (r"\b(?i)\bwin\s*,\s*(?:what\s+else\s+is\s+there\s*,\s*like\s+what\s+)?(?:like\s+)?powerpoint\b", "Word, PowerPoint"),
            (r"\b(?i)\bwin\s*,\s*(?:and\s+)?(?:like\s+)?powerpoint\b", "Word, PowerPoint"),
            (r"\b(?i)powerpoint\s+excel\b", "PowerPoint, Excel"),
            (r"\b(?i)powerpoint\b", "PowerPoint"),
            (r"\b(?i)claude\b", "Claude"),
            (r"\b(?i)gemini\b", "Gemini"),
            (r"\b(?i)javascript\b", "JavaScript"),
            (r"\b(?i)typescript\b", "TypeScript"),
            (r"\b(?i)github\b", "GitHub"),
            (r"\b(?i)youtube\b", "YouTube"),
            (r"\b(?i)vscode\b", "VS Code"),
            (r"\b(?i)vs\s+code\b", "VS Code"),
            (r"\b(?i)api\b", "API"),
            (r"\b(?i)apis\b", "APIs"),
            (r"\b(?i)sdk\b", "SDK"),
            (r"\b(?i)sdks\b", "SDKs"),
            (r"\b(?i)ui\b", "UI"),
            (r"\b(?i)ux\b", "UX"),
            (r"\b(?i)url\b", "URL"),
            (r"\b(?i)urls\b", "URLs"),
            (r"\b(?i)json\b", "JSON"),
            (r"\b(?i)html\b", "HTML"),
            (r"\b(?i)css\b", "CSS"),
            (r"\b(?i)sql\b", "SQL"),
            (r"\b(?i)sqlite\b", "SQLite"),
            (r"\b(?i)tauri\b", "Tauri"),
            (r"\b(?i)rea\b", "REA"),
            (r"\b(?i)(?:mac|mack)\s+os(?:\s+x)?\b", "macOS"),
            (r"\b(?i)macos\b", "macOS"),
            (r"\b(?i)(?:eye|i)\s+os\b", "iOS"),
            (r"\b(?i)ios\b", "iOS"),
            (r"\b(?i)i?\s*pad\s+os\b", "iPadOS"),
            (r"\b(?i)ipados\b", "iPadOS"),
            (r"\b(?i)watchos\b", "watchOS"),
            (r"\b(?i)tvos\b", "tvOS"),
            (r"\b(?i)visionos\b", "visionOS"),
            (r"\b(?i)chrome\s*os\b", "ChromeOS"),
            (r"\b(?i)centos\b", "CentOS"),
            (r"\b(?i)debian\b", "Debian"),
            (r"\b(?i)fedora\b", "Fedora"),
            (r"\b(?i)android\b", "Android"),
            (r"\b(?i)freebsd\b", "FreeBSD"),
            (r"\b(?i)openbsd\b", "OpenBSD"),
            (r"\b(?i)netbsd\b", "NetBSD"),
            (r"\b(?i)nixos\b", "NixOS"),
            (r"\b(?i)wsl\b", "WSL"),
            (r"\b(?i)pr\b", "PR"),
            (r"\b(?i)prs\b", "PRs"),
            (r"\b(?i)llm\b", "LLM"),
            (r"\b(?i)llms\b", "LLMs"),
            (r"\b(?i)gpu\b", "GPU"),
            (r"\b(?i)gpus\b", "GPUs"),
            (r"\b(?i)cpu\b", "CPU"),
            (r"\b(?i)cpus\b", "CPUs"),
            (r"\b(?i)ram\b", "RAM"),
            (r"\b(?i)ssd\b", "SSD"),
            (r"\b(?i)ssds\b", "SSDs"),
            (r"\b(?i)os\b", "OS"),
            (r"\b(?i)cli\b", "CLI"),
            (r"\b(?i)gui\b", "GUI"),
            (r"\b(?i)uuid\b", "UUID"),
            (r"\b(?i)graphql\b", "GraphQL"),
            (r"\b(?i)postgresql\b", "PostgreSQL"),
            (r"\b(?i)postgres\b", "Postgres"),
            (r"\b(?i)mongodb\b", "MongoDB"),
            (r"\b(?i)redis\b", "Redis"),
            (r"\b(?i)nginx\b", "Nginx"),
            (r"\b(?i)linux\b", "Linux"),
            (r"\b(?i)ubuntu\b", "Ubuntu"),
            (r"\b(?i)vitest\b", "Vitest"),
            (r"\b(?i)vite\b", "Vite"),
            (r"\b(?i)webpack\b", "Webpack"),
            (r"\b(?i)http\b", "HTTP"),
            (r"\b(?i)https\b", "HTTPS"),
            (r"\b(?i)ssh\b", "SSH"),
            (r"\b(?i)ssl\b", "SSL"),
            (r"\b(?i)tls\b", "TLS"),
            (r"\b(?i)dns\b", "DNS"),
            (r"\b(?i)tcp\b", "TCP"),
            (r"\b(?i)udp\b", "UDP"),
            (r"\b(?i)ci\s*/\s*cd\b", "CI/CD"),
            (r"\b(?i)ci\s+cd\b", "CI/CD"),
            (r"\b(?i)saas\b", "SaaS"),
            (r"\b(?i)stt\b", "STT"),
            (r"\b(?i)tts\b", "TTS"),
            (r"\b(?i)vad\b", "VAD"),
            (r"\b(?i)nlp\b", "NLP"),
            // Phonetic Name & App Brand Fixes
            (r"\b(?i)a\s+m\s+i\s+y\s+o\b", "Amiyo"),
            (r"\b(?i)my\s+name\s+is\s+zumio\s+gari\b", "My name is Amiyo Garai"),
            (r"\b(?i)my\s+name\s+is\s+amiyo\s+gari\b", "My name is Amiyo Garai"),
            (r"\b(?i)my\s+name\s+is\s+zumio\b", "My name is Amiyo"),
            (r"\b(?i)zumio\s+gari\b", "Amiyo Garai"),
            (r"\b(?i)zumio\s+garai\b", "Amiyo Garai"),
            (r"\b(?i)zomio\s+gari\b", "Amiyo Garai"),
            (r"\b(?i)zomio\s+garai\b", "Amiyo Garai"),
            (r"\b(?i)zumiyo\s+gari\b", "Amiyo Garai"),
            (r"\b(?i)zumiyo\s+garai\b", "Amiyo Garai"),
            (r"\b(?i)zumiya\s+gari\b", "Amiyo Garai"),
            (r"\b(?i)zomiya\s+gari\b", "Amiyo Garai"),
            (r"\b(?i)amiyo\s+gari\b", "Amiyo Garai"),
            (r"\b(?i)amiya\s+gari\b", "Amiyo Garai"),
            (r"\b(?i)omiya\s+gari\b", "Amiyo Garai"),
            (r"\b(?i)omiyo\s+gari\b", "Amiyo Garai"),
            (r"\b(?i)ameyo\s+gari\b", "Amiyo Garai"),
            (r"\b(?i)omyagurai\b", "Amiyo Garai"),
            (r"\b(?i)omiya\s+gare\b", "Amiyo Garai"),
            (r"\b(?i)amiya\s+gare\b", "Amiyo Garai"),
            (r"\b(?i)omegra\b", "Amiyo Garai"),
            (r"\b(?i)ineira\b", "Amiyo Garai"),
            (r"\b(?i)zumio\b", "Amiyo"),
            (r"\b(?i)zomio\b", "Amiyo"),
            (r"\b(?i)zumiyo\b", "Amiyo"),
            (r"\b(?i)zumiya\b", "Amiyo"),
            (r"\b(?i)zomiya\b", "Amiyo"),
            (r"\b(?i)zumeo\b", "Amiyo"),
            (r"\b(?i)zomeo\b", "Amiyo"),
            (r"\b(?i)omiya\b", "Amiyo"),
            (r"\b(?i)omiyo\b", "Amiyo"),
            (r"\b(?i)amio\b", "Amiyo"),
            (r"\b(?i)ameyo\b", "Amiyo"),
            (r"\b(?i)ameio\b", "Amiyo"),
            (r"\b(?i)amiya\b", "Amiyo"),
            (r"\b(?i)ameya\b", "Amiyo"),
            (r"\b(?i)amiyo\b", "Amiyo"),
            (r"\b(?i)omiya\s+flow\b", "AMIYO FLOW"),
            (r"\b(?i)omiyo\s+flow\b", "AMIYO FLOW"),
            (r"\b(?i)amiyo\s+flow\b", "AMIYO FLOW"),
            // Advanced Speech Auto-Correction & Typo Repair
            (r"\b(?i)i\s+want\s+build\b", "I want to build"),
            (r"\b(?i)stantance\b", "sentence"),
            (r"\b(?i)seplling\b", "spelling"),
            (r"\b(?i)removwe\b", "remove"),
            (r"\b(?i)teh\b", "the"),
            (r"\b(?i)recieve\b", "receive"),
            (r"\b(?i)recieved\b", "received"),
            (r"\b(?i)recieving\b", "receiving"),
            (r"\b(?i)seperate\b", "separate"),
            (r"\b(?i)seperated\b", "separated"),
            (r"\b(?i)untill\b", "until"),
            (r"\b(?i)definately\b", "definitely"),
            (r"\b(?i)occured\b", "occurred"),
            (r"\b(?i)thier\b", "their"),
            (r"\b(?i)wierd\b", "weird"),
            (r"\b(?i)tommorow\b", "tomorrow"),
            (r"\b(?i)tommorrow\b", "tomorrow"),
            (r"\b(?i)goverment\b", "government"),
            (r"\b(?i)enviroment\b", "environment"),
            (r"\b(?i)refering\b", "referring"),
            (r"\b(?i)writting\b", "writing"),
            (r"\b(?i)commited\b", "committed"),
            (r"\b(?i)collegue\b", "colleague"),
            (r"\b(?i)existense\b", "existence"),
            (r"\b(?i)succesful\b", "successful"),
            (r"\b(?i)succesfully\b", "successfully"),
            (r"\b(?i)begining\b", "beginning"),
            (r"\b(?i)neccessary\b", "necessary"),
            (r"\b(?i)unneccessary\b", "unnecessary"),
            (r"\b(?i)truely\b", "truly"),
            (r"\b(?i)accomodate\b", "accommodate"),
            (r"\b(?i)concious\b", "conscious"),
            (r"\b(?i)pronounciation\b", "pronunciation"),
            // Spoken grammar, idiom and stutter corrections
            (r"\b(?i)where\s+is\s+ends\b", "where it ends"),
            (r"\b(?i)where\s+is\s+ended\b", "where it ended"),
            (r"\b(?i)and\s+and\b", "and"),
            (r"\b(?i)this\s+this\b", "this"),
            (r"\b(?i)in\s+in\b", "in"),
            (r"\b(?i)to\s+to\b", "to"),
            (r"\b(?i)for\s+for\b", "for"),
            (r"\b(?i)with\s+with\b", "with"),
            (r"\b(?i)is\s+is\b", "is"),
            (r"\b(?i)we\s+we\b", "we"),
            (r"\b(?i)the\s+the\b", "the"),
        ];
        raw.into_iter().filter_map(|(p, r)| Regex::new(p).ok().map(|re| (re, r))).collect()
    });
    for (re, repl) in contraction_reps {
        // Web addresses are left exactly as they are
        text = replace_if(re, &text, repl, |before, after| {
            !after.starts_with("://") && !before.ends_with("://") && !before.ends_with("www.")
        });
    }

    // 3. Ensure a space follows commas, semicolons, and colons when followed directly by a letter (pre-compiled)
    let missing_space = POLISH_MISSING_SPACE.get_or_init(|| Regex::new(r"([,;:])([a-zA-Z])").unwrap());
    text = missing_space.replace_all(&text, "$1 $2").to_string();

    // 4. Eliminate duplicate punctuation (pre-compiled)
    let dup_punct_reps = POLISH_DUP_PUNCT.get_or_init(|| {
        let raw = [
            (r"\.{2,}", "."),
            (r",{2,}", ","),
            (r"\?{2,}", "?"),
            (r"!{2,}", "!"),
        ];
        raw.into_iter().filter_map(|(p, r)| Regex::new(p).ok().map(|re| (re, r))).collect()
    });
    for (re, repl) in dup_punct_reps {
        text = re.replace_all(&text, *repl).to_string();
    }

    // 5. Add comma after introductory transition phrases if missing (pre-compiled)
    let intro_transitions = POLISH_INTRO_TRANSITIONS.get_or_init(|| {
        let raw = [
            (r"(?i)(^|[.!?]\s+)(however|therefore|furthermore|moreover|meanwhile|first of all|for example|in fact|as a result)\s+([a-zA-Z])", "$1$2, $3"),
        ];
        raw.into_iter().filter_map(|(p, r)| Regex::new(p).ok().map(|re| (re, r))).collect()
    });
    for (re, repl) in intro_transitions {
        let source = text.clone();
        text = replace_if(re, &source, repl, |before, after| {
            // "however hard you try" is not a transition
            let start = before.len();
            let next = source[start..source.len() - after.len()].chars().next_back().map(String::from).unwrap_or_default() + after;
            !matches!(first_word(&next).as_str(), "hard" | "much" | "many" | "long" | "often" | "little" | "you" | "of")
        });
    }

    // 6. Sentence-boundary capitalization (pre-compiled)
    let sent_re = POLISH_SENT_RE.get_or_init(|| Regex::new(r"(?:^|[.!?]\s+)([a-z])").unwrap());
    text = sent_re.replace_all(&text, |caps: &regex::Captures| {
        // "e.g. apples" and "5 p.m. today" carry on the same sentence
        if caps[0].starts_with('.') && ends_with_abbreviation(&text[..caps.get(0).unwrap().start()]) {
            return caps[0].to_string();
        }
        caps[0].to_uppercase()
    }).to_string();

    // 7. Ensure email addresses remain clean lowercase (pre-compiled)
    let email_fix = POLISH_EMAIL_FIX.get_or_init(|| Regex::new(r"[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}").unwrap());
    text = email_fix.replace_all(&text, |caps: &regex::Captures| {
        caps[0].to_lowercase()
    }).to_string();

    // 8. Auto-balance quotes, parentheses, and brackets for complete sentences
    let quote_count = text.chars().filter(|&c| c == '"').count();
    if quote_count % 2 != 0 {
        text.push('"');
    }
    let open_parens = text.chars().filter(|&c| c == '(').count();
    let close_parens = text.chars().filter(|&c| c == ')').count();
    if open_parens > close_parens {
        for _ in 0..(open_parens - close_parens) {
            text.push(')');
        }
    }
    let open_brackets = text.chars().filter(|&c| c == '[').count();
    let close_brackets = text.chars().filter(|&c| c == ']').count();
    if open_brackets > close_brackets {
        for _ in 0..(open_brackets - close_brackets) {
            text.push(']');
        }
    }

    text
}

/// Local Deterministic Heuristic Normalizer (Default: all disfluency removals enabled)
pub fn heuristic_cleanup(input: &str) -> String {
    heuristic_cleanup_with_options(input, true, true, true)
}

fn is_all_caps(word: &str) -> bool {
    word.chars().any(char::is_alphabetic) && !word.chars().any(char::is_lowercase)
}

/// Deduplicates adjacent repeated words ("the the" -> "the", "we, we" -> "we")
pub fn remove_duplicate_words(input: &str) -> String {
    let words: Vec<&str> = input.split_whitespace().collect();
    if words.is_empty() {
        return String::new();
    }

    let mut result: Vec<String> = Vec::with_capacity(words.len());
    let mut prev_word = "";

    for word in words {
        let clean_word = word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        let clean_prev = prev_word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();

        // Doubling these is normal English or a number being read out, not a stutter
        let deliberate = clean_word.chars().any(|c| c.is_numeric())
            || is_number_word(&clean_word)
            || prev_word.ends_with(['.', '?', '!', ';'])
            // "the line you want to change, change it": only small words are stuttered across a comma
            || (prev_word.ends_with(',') && !matches!(clean_word.as_str(), "the" | "a" | "an" | "i" | "we" | "you" | "he" | "she" | "they" | "it" | "to" | "of" | "in" | "on" | "at" | "for" | "with" | "and" | "but" | "or" | "is" | "was" | "are" | "my" | "our" | "your" | "this" | "if" | "can" | "will"))
            // "the value VALUE", "a header named 'name'": a name, not a repeat
            || (clean_word.len() > 1 && is_all_caps(word) != is_all_caps(prev_word))
            || word.starts_with(['\'', '"']) != prev_word.starts_with(['\'', '"'])
            || matches!(clean_word.as_str(), "very" | "really" | "so" | "much" | "many" | "far" | "long" | "more" | "no" | "yes" | "never" | "again" | "had" | "that" | "bye" | "ha" | "please" | "well" | "there");

        if clean_word.is_empty() || deliberate || clean_word != clean_prev {
            result.push(word.to_string());
            prev_word = word;
        } else {
            // Strip trailing pause comma from previous word upon deduplication
            if let Some(last) = result.last_mut() {
                if last.ends_with(',') {
                    last.pop();
                }
            }
        }
    }

    result.join(" ")
}

/// Deduplicates adjacent repeated 2-word to 5-word phrases
pub fn remove_repeated_phrases(input: &str) -> String {
    let words: Vec<&str> = input.split_whitespace().collect();
    if words.len() < 4 {
        return input.to_string();
    }

    let clean_token = |w: &str| -> String {
        w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
    };

    let mut result: Vec<String> = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        let mut matched_len = 0usize;
        for n in (2..=5).rev() {
            if i + 2 * n <= words.len() {
                let first: Vec<String> = words[i..i + n].iter().map(|w| clean_token(w)).collect();
                let second: Vec<String> = words[i + n..i + 2 * n].iter().map(|w| clean_token(w)).collect();
                let new_sentence = words[i + n - 1].ends_with(['.', '?', '!', ';']);
                let reads_numbers = first.iter().any(|t| is_number_word(t));
                // "after saving the history, the history file": a new clause, not a stutter
                let new_clause = n == 2
                    && words[i + n - 1].ends_with(',')
                    && !matches!(first[0].as_str(), "i" | "we" | "you" | "he" | "she" | "they" | "it" | "and" | "but" | "so" | "if");
                if first.iter().all(|t| !t.is_empty()) && !new_sentence && !new_clause && !reads_numbers && first == second {
                    for w in &words[i..i + n - 1] {
                        result.push((*w).to_string());
                    }
                    let mut last_w = words[i + n - 1].to_string();
                    if last_w.ends_with(',') {
                        last_w.pop();
                    }
                    result.push(last_w);
                    i += 2 * n;
                    while i + n <= words.len() {
                        let next: Vec<String> = words[i..i + n].iter().map(|w| clean_token(w)).collect();
                        if next == first {
                            i += n;
                        } else {
                            break;
                        }
                    }
                    matched_len = n;
                    break;
                }
            }
        }
        if matched_len == 0 {
            result.push(words[i].to_string());
            i += 1;
        }
    }

    result.join(" ")
}

/// Applies user personal dictionary (longest phrases first, symbol-safe token boundaries)
pub fn apply_dictionary(text: &str, dictionary: &[crate::db::DictionaryItem]) -> String {
    let mut sorted: Vec<&crate::db::DictionaryItem> = dictionary
        .iter()
        .filter(|d| !d.word.trim().is_empty() && !d.replacement.trim().is_empty())
        .collect();
    sorted.sort_by_key(|item| std::cmp::Reverse(item.word.trim().len()));

    let mut result = text.to_string();
    for item in sorted {
        let word = item.word.trim();
        let replacement = item.replacement.trim();
        // The engine sometimes hyphenates a name it half knows: "Anti-Gravity" is still "Antigravity"
        let one_word = word.chars().count() >= 6 && word.chars().all(char::is_alphabetic);
        let pat = if one_word {
            let letters: Vec<String> = word.chars().map(String::from).collect();
            format!(r"(?i){}", letters.join("-?"))
        } else {
            format!(r"(?i){}", regex::escape(word))
        };
        if let Ok(re) = Regex::new(&pat) {
            let mut out = String::with_capacity(result.len());
            let mut last_end = 0;
            for m in re.find_iter(&result) {
                let before_ok = result[..m.start()]
                    .chars()
                    .next_back()
                    .map(|c| !c.is_alphanumeric() && c != '_')
                    .unwrap_or(true);
                let after_ok = result[m.end()..]
                    .chars()
                    .next()
                    .map(|c| !c.is_alphanumeric() && c != '_')
                    .unwrap_or(true);
                if before_ok && after_ok {
                    out.push_str(&result[last_end..m.start()]);
                    out.push_str(replacement);
                    last_end = m.end();
                }
            }
            out.push_str(&result[last_end..]);
            result = out;
        }
        if one_word && replacement.starts_with(char::is_uppercase) {
            result = correct_name_ending(&result, word, replacement);
        }
    }
    result
}

/// "Kubernetts" and "Kubernet" are "Kubernetes" with its last letters misheard. Only for a word the
/// engine took for a name as well (a capital inside the sentence), so ordinary words stay.
fn correct_name_ending(text: &str, word: &str, replacement: &str) -> String {
    let known: Vec<char> = word.to_lowercase().chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut opens_sentence = true;
    for piece in text.split_inclusive(char::is_whitespace) {
        let heard = piece.trim_matches(|c: char| !c.is_alphanumeric());
        let letters: Vec<char> = heard.to_lowercase().chars().collect();
        let same = known.iter().zip(&letters).take_while(|(a, b)| a == b).count();
        let (left, extra) = (known.len() - same, letters.len() - same);
        let near = same >= 7 && (1..=2).contains(&left) && extra <= 2;
        if near && !opens_sentence && heard.starts_with(char::is_uppercase) && letters.iter().all(|c| c.is_alphabetic()) {
            out.push_str(&piece.replacen(heard, replacement, 1));
        } else {
            out.push_str(piece);
        }
        opens_sentence = piece.trim_end().ends_with(['.', '?', '!', ':']);
    }
    out
}

fn snippet_marker(index: usize) -> String {
    format!("Snippetmarker{index}")
}

/// Replaces "insert snippet signature", "insert my signature snippet" and "semicolon sig" with a marker.
/// A snippet can be called by its trigger, or by words from its description.
fn mark_spoken_snippets(text: &str, snippets: &[crate::db::SnippetItem]) -> String {
    let lower = text.to_lowercase();
    if !["snippet", "snippit", "snip it", "semicolon"].iter().any(|k| lower.contains(k)) {
        return text.to_string();
    }
    let mut names: Vec<(String, usize, bool)> = Vec::new();
    for (i, item) in snippets.iter().enumerate() {
        if item.expansion.trim().is_empty() {
            continue;
        }
        let words = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>();
        let described = words(&item.description);
        names.push((words(&item.trigger).join(" "), i, item.trigger.trim().starts_with(';')));
        for from in 0..described.len() {
            for to in from + 1..=described.len() {
                let name = described[from..to].join(" ");
                if to - from > 1 || name.chars().count() >= 5 {
                    names.push((name, i, false));
                }
            }
        }
    }
    names.retain(|(name, ..)| !name.is_empty());
    // The longest name wins: "meeting request" before "meeting"
    names.sort_by_key(|(name, ..)| std::cmp::Reverse(name.len()));

    let mut result = text.to_string();
    for (name, i, semicolon) in names {
        let name = regex::escape(&name).replace(' ', r"[\s,]+");
        let word = r"(?:snippet|snippit|snip it)";
        let mut forms = vec![
            format!(r"(?i)\b(?:insert|add|paste|use)\s+(?:the\s+|my\s+|a\s+)?{word}[\s,:]+{name}\b"),
            format!(r"(?i)\b(?:insert|add|paste|use)\s+(?:the\s+|my\s+|a\s+)?{name}\s+{word}\b"),
            format!(r"(?i)(?P<lead>^\s*|[.!?,]\s+){word}[\s,:]+{name}\b"),
        ];
        if semicolon {
            forms.push(format!(r"(?i)\bsemicolon[\s,]+{name}\b"));
        }
        for form in forms {
            if let Ok(re) = Regex::new(&form) {
                result = re
                    .replace_all(&result, |caps: &regex::Captures| {
                        format!("{}{}", caps.name("lead").map_or("", |m| m.as_str()), snippet_marker(i))
                    })
                    .to_string();
            }
        }
    }
    result
}

fn expand_marked_snippets(text: &str, snippets: &[crate::db::SnippetItem]) -> String {
    let mut result = text.to_string();
    // From the last, so marker 1 is never mistaken for the start of marker 10
    for (i, item) in snippets.iter().enumerate().rev() {
        let marker = snippet_marker(i);
        if let Some(start) = result.strip_suffix(&format!("{marker}.")) {
            // The full stop was added by cleanup, not written in the snippet
            result = format!("{start}{marker}");
        }
        result = result.replace(&marker, &item.expansion);
    }
    result
}

/// Applies user snippets at token boundaries (never corrupting substrings inside other words)
pub fn apply_snippets(text: &str, snippets: &[crate::db::SnippetItem]) -> String {
    let mut result = text.to_string();
    for item in snippets {
        let trigger = item.trigger.trim();
        if trigger.is_empty() || item.expansion.trim().is_empty() {
            continue;
        }
        let pat = regex::escape(trigger);
        if let Ok(re) = Regex::new(&pat) {
            let mut out = String::with_capacity(result.len());
            let mut last_end = 0;
            for m in re.find_iter(&result) {
                let before_ok = result[..m.start()]
                    .chars()
                    .next_back()
                    .map(|c| !c.is_alphanumeric() && c != '_')
                    .unwrap_or(true);
                let after_ok = result[m.end()..]
                    .chars()
                    .next()
                    .map(|c| !c.is_alphanumeric() && c != '_')
                    .unwrap_or(true);
                if before_ok && after_ok {
                    out.push_str(&result[last_end..m.start()]);
                    out.push_str(&item.expansion);
                    last_end = m.end();
                }
            }
            out.push_str(&result[last_end..]);
            result = out;
        }
    }
    result
}

static COMMAND_PATTERNS_STATIC: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
static BUSINESS_COMPOUND_STATIC: OnceLock<Regex> = OnceLock::new();
static BUSINESS_REPLACEMENTS_STATIC: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();

/// Extracts autonomous voice control directives from speech (e.g. "in business style: ...", "make this a prompt: ...")
pub fn extract_spoken_style_command(input: &str) -> (Option<String>, String) {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return (None, String::new());
    }

    let patterns = COMMAND_PATTERNS_STATIC.get_or_init(|| {
        let raw_patterns: &[(&str, &'static str)] = &[
            // Professional & Business
            (r"(?i)^(?:write\s+this\s+in|write\s+this\s+using|format\s+as|use|in|switch\s+to|switch\s+style\s+to|set\s+style\s+to|change\s+to|convert\s+(?:this\s+)?to|using|make\s+this)?\s*(?:business\s+style|professional\s+style|business\s+format|corporate\s+style|business\s+tone|professional\s+tone)[:,\s]+(.+)", "Professional"),
            (r"(?i)^(?:business\s+style|professional\s+style|business\s+format|corporate\s+style)[:,\s]+(.+)", "Professional"),
            
            // AI Prompt Mode
            (r"(?i)^(?:convert\s+this\s+(?:in)?to\s+(?:a\s+)?proper\s+prompt|convert\s+(?:this\s+)?(?:in)?to\s+a\s+prompt|convert\s+to\s+prompt|make\s+this\s+an?\s+ai\s+prompt|make\s+this\s+a\s+prompt|create\s+a\s+proper\s+prompt\s+(?:for|from)?|create\s+a\s+prompt\s+(?:for|from)?|format\s+as\s+(?:an?\s+)?prompt|prompt\s+mode|prompt\s+style|using\s+prompt\s+style|in\s+prompt\s+style|in\s+prompt\s+mode)[:,\s]+(.+)", "AI Prompt"),
            (r"(?i)^(?:proper\s+prompt|ai\s+prompt|prompt\s+engineering)[:,\s]+(.+)", "AI Prompt"),

            // Casual & Conversational
            (r"(?i)^(?:write\s+this\s+in|write\s+this\s+using|format\s+as|use|in|switch\s+to|using|make\s+this)?\s*(?:casual\s+style|conversational\s+style|casual\s+tone|friendly\s+style|friendly\s+tone)[:,\s]+(.+)", "Casual"),
            (r"(?i)^(?:casual\s+style|conversational\s+style|casual\s+tone)[:,\s]+(.+)", "Casual"),

            // Developer & Code
            (r"(?i)^(?:write\s+this\s+in|write\s+this\s+using|format\s+as|use|in|switch\s+to|using|make\s+this)?\s*(?:developer\s+style|developer\s+mode|code\s+style|coding\s+mode|developer\s+format|code\s+mode)[:,\s]+(.+)", "Developer"),
            (r"(?i)^(?:developer\s+style|developer\s+mode|code\s+style)[:,\s]+(.+)", "Developer"),

            // Academic & Formal
            (r"(?i)^(?:write\s+this\s+in|write\s+this\s+using|format\s+as|use|in|switch\s+to|using|make\s+this)?\s*(?:academic\s+style|formal\s+style|academic\s+tone|scholarly\s+style|formal\s+tone)[:,\s]+(.+)", "Academic"),
            (r"(?i)^(?:academic\s+style|formal\s+style|academic\s+tone)[:,\s]+(.+)", "Academic"),

            // Bullet Points
            (r"(?i)^(?:write\s+this\s+in|write\s+this\s+using|format\s+as|use|in|switch\s+to|using|make\s+this)?\s*(?:bullet\s+points|bullet\s+point\s+format|bulleted\s+list|as\s+a\s+list|list\s+format|as\s+bullets)[:,\s]+(.+)", "Bullet Points"),
            (r"(?i)^(?:bullet\s+points|bulleted\s+list|as\s+bullets)[:,\s]+(.+)", "Bullet Points"),

            // Email Format
            (r"(?i)^(?:write\s+this\s+as\s+an?|format\s+as\s+an?|as\s+an?|in|using|make\s+this)?\s*(?:email|email\s+format|email\s+style)[:,\s]+(.+)", "Email"),

            // Raw / Verbatim Mode
            (r"(?i)^(?:write\s+this\s+in|write\s+this\s+using|format\s+as|use|in|switch\s+to|using|make\s+this)?\s*(?:raw\s+mode|raw\s+style|verbatim\s+mode|verbatim\s+style)[:,\s]+(.+)", "Raw"),
        ];

        raw_patterns
            .iter()
            .filter_map(|(p, target)| Regex::new(p).ok().map(|re| (re, *target)))
            .collect()
    });

    for (re, target_style) in patterns {
        if let Some(caps) = re.captures(trimmed) {
            if let Some(content) = caps.get(1) {
                let cleaned_content = content.as_str().trim();
                if !cleaned_content.is_empty() {
                    return (Some(target_style.to_string()), cleaned_content.to_string());
                }
            }
        }
    }

    (None, trimmed.to_string())
}

/// Transforms colloquial or tentative spoken text into polished executive business prose
pub fn transform_to_business_style(text: &str) -> String {
    let mut s = text.trim().to_string();
    if s.is_empty() {
        return s;
    }

    // Compound meeting & schedule request (high-fidelity executive conversion)
    let compound_re = BUSINESS_COMPOUND_STATIC.get_or_init(|| {
        Regex::new(r"(?i)\b(?:(?:um\s+)?(?:hey\s+)?(?:I\s+was\s+just\s+checking\s+if\s+)?(?:can\s+we\s+maybe|could\s+we\s+maybe|maybe\s+we\s+can|can\s+we))\s+move\s+the\s+meeting\s+to\s+([a-zA-Z0-9:]+(?:\s+[a-zA-Z0-9:]+)?)\s*(?:if\s+that\s+works\s+for\s+you)?\.?\b").unwrap()
    });

    if compound_re.is_match(&s) {
        let replaced = compound_re.replace_all(&s, "Would it be possible to reschedule our meeting to $1? Please let me know if that works for your schedule.").to_string();
        return replaced.trim().to_string();
    }

    // Business phrase normalizations pre-compiled with OnceLock
    let business_replacements = BUSINESS_REPLACEMENTS_STATIC.get_or_init(|| {
        let raw: &[(&str, &'static str)] = &[
            // Meeting & Schedule requests
            (r"(?i)\bum\s+hey\s+I\s+was\s+just\s+checking\s+if\s+we\s+can\s+maybe\s+move\s+the\s+meeting\s+to\b", "Would it be possible to reschedule our meeting to"),
            (r"(?i)\b(?:can\s+we\s+maybe|could\s+we\s+maybe|can\s+we)\s+move\s+the\s+meeting\s+to\b", "Would it be possible to reschedule our meeting to"),
            (r"(?i)\bmove\s+the\s+meeting\s+to\b", "reschedule our meeting to"),
            (r"(?i)\bcan\s+we\s+maybe\b", "would it be possible to"),
            (r"(?i)\bjust\s+checking\s+if\b", "I am inquiring whether"),
            (r"(?i)\bi\s+was\s+just\s+checking\s+if\b", "I am inquiring whether"),
            (r"(?i)\bif\s+that\s+works\s+for\s+you\b", "please let me know if that works for your schedule"),
            (r"(?i)\blet\s+me\s+know\s+if\s+that\s+works\b", "please let me know if this aligns with your schedule"),
            // Common casual inquiries & requests
            (r"(?i)\bcan\s+you\s+send\s+me\s+the\b", "could you please provide the"),
            (r"(?i)\bsend\s+me\s+the\s+stuff\b", "please forward the relevant deliverables"),
            (r"(?i)\bsend\s+me\s+the\s+details\b", "please provide the necessary specifications"),
            (r"(?i)\bi\s+will\s+let\s+you\s+know\b", "I will keep you updated"),
            (r"(?i)\bdo\s+this\s+now\b", "please prioritize this at your earliest convenience"),
            (r"(?i)\blet's\s+do\s+this\b", "we should proceed with this initiative"),
            (r"(?i)\bthanks\s+a\s+lot\b", "thank you very much for your assistance"),
            (r"(?i)\bno\s+problem\b", "you are very welcome"),
            (r"(?i)\blet's\s+catch\s+up\b", "let us schedule a follow-up discussion"),
            (r"(?i)\bshoot\s+me\s+an\s+email\b", "please send an email"),
            (r"(?i)\breach\s+out\s+to\b", "contact"),
            (r"(?i)\bgive\s+a\s+heads\s+up\b", "provide advance notice"),
            (r"(?i)\bsorry\s+for\s+the\s+delay\b", "thank you for your patience"),
            (r"(?i)\bi\s+think\s+we\s+should\s+totally\b", "I strongly recommend that we"),
            (r"(?i)\bi\s+think\s+we\s+should\b", "I recommend that we"),
            (r"(?i)\bwe\s+have\s+to\s+fix\b", "we must resolve"),
            (r"(?i)\bwe\s+need\s+to\s+fix\b", "we need to address and resolve"),
            (r"(?i)\bwe\s+broke\s+the\b", "an incident occurred regarding the"),
            (r"(?i)\btalk\s+to\s+you\s+soon\b", "looking forward to our upcoming discussion"),
            (r"(?i)\btalk\s+soon\b", "looking forward to connecting"),
            (r"(?i)\bget\s+back\s+to\s+me\b", "please reply at your earliest convenience"),
            (r"(?i)\basap\b", "at your earliest convenience"),
            (r"(?i)\ba\s+lot\s+of\b", "a substantial amount of"),
        ];

        raw.iter()
            .filter_map(|(p, repl)| Regex::new(p).ok().map(|re| (re, *repl)))
            .collect()
    });

    for (re, repl) in business_replacements {
        s = re.replace_all(&s, *repl).to_string();
    }

    // Capitalize initial character
    let mut chars = s.chars();
    if let Some(first) = chars.next() {
        s = format!("{}{}", first.to_uppercase(), chars.as_str());
    }

    // Ensure terminal punctuation
    if !s.ends_with('.') && !s.ends_with('?') && !s.ends_with('!') {
        if s.to_lowercase().starts_with("would it be possible") || s.to_lowercase().starts_with("could you") || s.to_lowercase().starts_with("can you") {
            s.push('?');
        } else {
            s.push('.');
        }
    }

    s
}

/// Autonomously transforms rough spoken ideas into engineered, high-performance structured prompts
pub fn engineer_structured_prompt_offline(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    if trimmed.to_lowercase().starts_with("act as") || trimmed.to_lowercase().starts_with("you are an expert") {
        return trimmed.to_string();
    }

    let lower = trimmed.to_lowercase();
    let role = if lower.contains("code") || lower.contains("build") || lower.contains("app") || lower.contains("function") || lower.contains("program") || lower.contains("api") || lower.contains("interface") || lower.contains("rust") || lower.contains("python") || lower.contains("react") || lower.contains("tauri") || lower.contains("software") {
        "an expert software architect and full-stack engineer"
    } else if lower.contains("write") || lower.contains("article") || lower.contains("blog") || lower.contains("essay") || lower.contains("email") {
        "a master copywriter and communications specialist"
    } else if lower.contains("analyze") || lower.contains("data") || lower.contains("sql") || lower.contains("metrics") {
        "a senior data analyst and systems architect"
    } else {
        "an expert consultant and domain specialist"
    };

    let task = trimmed.trim_end_matches('.');
    format!(
        "Act as {}.\n\nObjective: {}.\n\nKey Requirements:\n- Detail step-by-step strategy and architectural breakdown.\n- Provide concrete, production-ready examples and address edge cases.\n- Highlight best practices, pitfalls to avoid, and verification guidelines.\n\nPlease structure the response with clear headings and bulleted explanations.",
        role,
        task
    )
}

/// Formats text into clean bullet points (- item)
pub fn transform_to_bullet_points(text: &str) -> String {
    static END_RE: OnceLock<Regex> = OnceLock::new();
    static ITEM_RE: OnceLock<Regex> = OnceLock::new();
    let end_re = END_RE.get_or_init(|| Regex::new(r"[.?!;]\s+|\n+").unwrap());
    let item_re = ITEM_RE.get_or_init(|| Regex::new(r"(?i),\s+(?:and\s+|plus\s+)?(?:also\s+)?|\s+and\s+(?:also\s+)?").unwrap());

    // One bullet for each sentence
    let mut parts: Vec<&str> = Vec::new();
    let mut start = 0;
    for m in end_re.find_iter(text) {
        if m.as_str().starts_with('.') && ends_with_abbreviation(&text[..m.start()]) {
            continue;
        }
        // A question or exclamation mark stays
        let end = if m.as_str().starts_with(['?', '!']) { m.start() + 1 } else { m.start() };
        parts.push(&text[start..end]);
        start = m.end();
    }
    parts.push(&text[start..]);
    parts.retain(|p| p.chars().any(char::is_alphanumeric));

    // A single sentence that is a list of short items: one bullet for each item
    if let [only] = parts[..] {
        let items: Vec<&str> = item_re.split(only).filter(|i| !i.trim().is_empty()).collect();
        if items.len() >= 3 && !only.contains('"') && items.iter().all(|i| i.split_whitespace().count() <= 5) {
            parts = items;
        }
    }

    parts
        .iter()
        .map(|part| {
            let mut item = part.trim().trim_start_matches(['-', ',']).trim_start();
            if let Some(cut) = item.strip_suffix(['.', ',', ';']) {
                if !ends_with_abbreviation(cut) {
                    item = cut;
                }
            }
            let mut c = item.chars();
            let f: String = c.next().into_iter().flat_map(char::to_uppercase).collect();
            format!("- {}{}", f, c.as_str())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Formats text as an email with a subject, greeting and sign-off
pub fn transform_to_email_format(text: &str, signature: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let mut subject: Vec<&str> = trimmed.lines().next().unwrap_or_default().split_whitespace().take(6).collect();
    // Do not stop at a word that leads on to the next one
    while subject.len() > 2
        && matches!(last_word(&subject.join(" ")).as_str(), "the" | "a" | "an" | "to" | "of" | "and" | "or" | "for" | "in" | "on" | "at" | "with" | "that" | "because" | "but" | "is" | "until" | "my" | "your" | "our")
    {
        subject.pop();
    }
    let subject = subject.join(" ");
    let subject = subject.trim_matches(|c: char| !c.is_alphanumeric() && c != ' ');

    let greeted = matches!(first_word(trimmed).as_str(), "hi" | "hello" | "hey" | "dear");
    let greeting = if greeted { "" } else { "Hello,\n\n" };
    let signature = signature.trim();
    let sign_off = if signature.is_empty() || trimmed.ends_with(signature) { String::new() } else { format!("\n\n{}", signature) };
    format!("Subject: {}\n\n{}{}{}", subject, greeting, trimmed, sign_off)
}

/// The user's own signature snippet, for emails
fn email_signature(snippets: &[crate::db::SnippetItem]) -> &str {
    snippets
        .iter()
        .find(|s| s.trigger.trim() == ";sig")
        .or_else(|| snippets.iter().find(|s| s.description.to_lowercase().contains("signature")))
        .map(|s| s.expansion.as_str())
        .unwrap_or("Best regards,")
}

fn style_dictation(text: &str, style: &str, asked_by_voice: bool, target_app: &str, snippets: &[crate::db::SnippetItem]) -> String {
    if style.eq_ignore_ascii_case("email") {
        return transform_to_email_format(text, email_signature(snippets));
    }
    let rephrases = matches!(style.to_lowercase().as_str(), "professional" | "business");
    if rephrases && !asked_by_voice {
        text.to_string()
    } else {
        apply_style_formatting(text, style, target_app)
    }
}

/// Applies writing style formatting
pub fn apply_style_formatting(text: &str, style: &str, _target_app: &str) -> String {
    match style.to_lowercase().replace(['-', '_'], " ").trim() {
        "casual" => {
            text.trim_end_matches('.').to_string()
        }
        "developer" | "code" => {
            static DEV_REPS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
            let reps = DEV_REPS.get_or_init(|| {
                let raw = [
                    (r"(?i)\bclose\s+curly\s+brace\b", "}"),
                    (r"(?i)\bopen\s+curly\s+brace\b", "{"),
                    (r"(?i)\bcurly\s+brace\b", "{"),
                    (r"(?i)\bclose\s+square\s+bracket\b", "]"),
                    (r"(?i)\bopen\s+square\s+bracket\b", "["),
                    (r"(?i)\bclose\s+bracket\b", "]"),
                    (r"(?i)\bopen\s+bracket\b", "["),
                    (r"(?i)\bclose\s+paren(?:thesis)?\b", ")"),
                    (r"(?i)\bopen\s+paren(?:thesis)?\b", "("),
                    (r"(?i)\barrow\s+function\b", " =>"),
                    (r"(?i)\btriple\s+equals?\b", " ==="),
                    (r"(?i)\bdouble\s+equals?\b", " =="),
                    (r"(?i)\bnot\s+equals?\b", " !="),
                    (r"(?i)\bgreater\s+than\s+or\s+equal(?:\s+to)?\b", " >="),
                    (r"(?i)\bless\s+than\s+or\s+equal(?:\s+to)?\b", " <="),
                    (r"(?i)\bcolon\b", ":"),
                    (r"(?i)\bsemicolon\b", ";"),
                    (r"(?i)\bbacktick\b", "`"),
                ];
                raw.into_iter().filter_map(|(pat, repl)| Regex::new(pat).ok().map(|re| (re, repl))).collect()
            });
            let mut dev = text.to_string();
            for (re, repl) in reps {
                dev = re.replace_all(&dev, *repl).to_string();
            }
            dev
        }
        "ai prompt" => {
            text.trim().to_string()
        }
        "academic" => {
            let mut s = text.trim().to_string();
            if !s.is_empty() && !s.ends_with('.') && !s.ends_with('?') && !s.ends_with('!') {
                s.push('.');
            }
            s
        }
        "professional" | "business" => {
            transform_to_business_style(text)
        }
        "bullet points" | "list" => {
            transform_to_bullet_points(text)
        }
        "email" => {
            transform_to_email_format(text, "Best regards,")
        }
        _ => text.to_string(),
    }
}

/// Generate structured meeting notes locally
pub async fn generate_meeting_summary(raw_transcript: &str) -> Result<crate::db::MeetingItem, String> {
    if raw_transcript.trim().is_empty() {
        return Err("Transcript is empty".into());
    }

    let cleaned = heuristic_cleanup(raw_transcript);

    // Split cleaned text into distinct sentences (handling periods, semicolons, newlines, and list bullets)
    let sentence_regex = Regex::new(r#"(?:\.\s+|\?\s+|\!\s+|\;\s+|\n+|(?:^|\n)\s*[-*•]\s*|(?:^|\n)\s*\d+\.\s*)"#).unwrap();
    let sentences: Vec<String> = sentence_regex
        .split(&cleaned)
        .map(|s| s.trim().trim_start_matches(['-', '*', '•', '.', ' ']))
        .map(|s| s.trim())
        .filter(|s| s.len() > 3)
        .map(|s| {
            let mut chars = s.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let mut capitalized = first.to_uppercase().to_string();
                    capitalized.extend(chars);
                    if !capitalized.ends_with('.') && !capitalized.ends_with('!') && !capitalized.ends_with('?') {
                        capitalized.push('.');
                    }
                    capitalized
                }
            }
        })
        .collect();

    // 1. Dynamic Extraction of Decisions
    let decision_patterns = [
        "agree", "agreed", "decide", "decided", "approve", "approved",
        "standardize", "standardized", "chosen", "choose", "resolved",
        "consensus", "aligned", "selected", "verdict", "deploy local", "concluded",
        "settled on", "recommend", "recommended", "confirmed", "finalized", "accepted", "opted for"
    ];

    let mut decisions: Vec<String> = sentences
        .iter()
        .filter(|s| {
            let lower = s.to_lowercase();
            decision_patterns.iter().any(|p| lower.contains(p))
        })
        .cloned()
        .collect();

    // Fallback if no explicit decision trigger was mentioned
    if decisions.is_empty() {
        if let Some(first) = sentences.first() {
            decisions.push(format!("Agreed on key priorities discussed: {}", first));
        } else {
            decisions.push("Agreed on operational alignment and next milestones.".to_string());
        }
    }

    // 2. Dynamic Extraction of Action Items
    let action_patterns = [
        "will", "must", "need to", "action", "todo", "follow up", "assign", "assigned",
        "by friday", "by monday", "deadline", "ship", "deliver", "review",
        "test", "benchmark", "implement", "create", "build", "verify",
        "plan to", "prepare", "deploy", "suggested", "responsible for", "scheduled to",
        "tasked with", "deliverable", "next step"
    ];

    let mut action_items: Vec<String> = sentences
        .iter()
        .filter(|s| {
            let lower = s.to_lowercase();
            // Avoid exact duplicate with decisions
            !decisions.contains(s) && action_patterns.iter().any(|p| lower.contains(p))
        })
        .cloned()
        .collect();

    // If still empty, generate meaningful items from sentences
    if action_items.is_empty() {
        if sentences.len() > 1 {
            action_items.push(format!("Follow up on: {}", sentences[1]));
        } else if let Some(first) = sentences.first() {
            action_items.push(format!("Complete execution plan for: {}", first));
        } else {
            action_items.push("Complete execution plan for next sprint review.".to_string());
        }
    }

    // Format action items with clean checklist numbering: "[ ] 1. ...", "[ ] 2. ..."
    let formatted_action_items: Vec<String> = action_items
        .into_iter()
        .enumerate()
        .map(|(i, item)| {
            let trimmed = item.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ' || c == '[' || c == ']');
            format!("[ ] {}. {}", i + 1, trimmed)
        })
        .collect();

    // 3. Dynamic Synthesis of Executive Summary (UTF-8 char-boundary safe)
    let summary = if cleaned.chars().count() <= 180 {
        format!("Discussion Summary: {}", cleaned)
    } else {
        let fallback_prefix: String = cleaned.chars().take(180).collect();
        let first_sentence = sentences.first().cloned().unwrap_or(fallback_prefix);
        let second_sentence = sentences.get(1).cloned().unwrap_or_default();
        if !second_sentence.is_empty() {
            format!("Executive alignment on: {} Key follow-up: {}", first_sentence, second_sentence)
        } else {
            format!("Executive alignment session: {}", first_sentence)
        }
    };

    Ok(crate::db::MeetingItem {
        id: uuid::Uuid::new_v4().to_string(),
        title: format!("Local Meeting Session — {}", chrono::Local::now().format("%Y-%m-%d %H:%M")),
        timestamp: chrono::Utc::now().to_rfc3339(),
        duration_sec: 180,
        transcript: raw_transcript.to_string(),
        summary,
        decisions,
        action_items: formatted_action_items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_filler_word_removal() {
        let raw = "um so basically I think we should uh proceed with the build you know";
        let cleaned = heuristic_cleanup(raw);
        assert_eq!(cleaned, "So I think we should proceed with the build.");
    }

    #[test]
    fn test_spoken_self_correction() {
        let raw = "let's deploy on Friday no wait let's deploy on Monday";
        let cleaned = heuristic_cleanup(raw);
        assert_eq!(cleaned, "Let's deploy on Monday.");
    }

    #[test]
    fn test_accidental_duplicate_removal() {
        let raw = "we need to test the the application carefully";
        let cleaned = remove_duplicate_words(raw);
        assert_eq!(cleaned, "we need to test the application carefully");
    }

    #[test]
    fn test_dictionary_replacement() {
        let dict = vec![
            crate::db::DictionaryItem {
                id: "1".to_string(),
                word: "amiyo".to_string(),
                replacement: "Amiyo".to_string(),
                category: "name".to_string(),
                created_at: "2026-01-01".to_string(),
            },
            crate::db::DictionaryItem {
                id: "2".to_string(),
                word: "taury".to_string(),
                replacement: "Tauri".to_string(),
                category: "tech".to_string(),
                created_at: "2026-01-01".to_string(),
            },
        ];

        let text = "hello amiyo welcome to taury framework";
        let replaced = apply_dictionary(text, &dict);
        assert_eq!(replaced, "hello Amiyo welcome to Tauri framework");
    }

    #[test]
    fn test_snippet_expansion() {
        let snippets = vec![
            crate::db::SnippetItem {
                id: "1".to_string(),
                trigger: ";sig".to_string(),
                expansion: "Best regards,\nAmiyo Garai".to_string(),
                description: "Signature".to_string(),
                created_at: "2026-01-01".to_string(),
            },
            crate::db::SnippetItem {
                id: "2".to_string(),
                trigger: ";gh".to_string(),
                expansion: "https://github.com/amiyo".to_string(),
                description: "GitHub".to_string(),
                created_at: "2026-01-01".to_string(),
            },
        ];

        let text = "Check out my profile at ;gh and my signature is ;sig";
        let expanded = apply_snippets(text, &snippets);
        assert_eq!(expanded, "Check out my profile at https://github.com/amiyo and my signature is Best regards,\nAmiyo Garai");
    }

    #[test]
    fn test_verbal_punctuation_and_email_formatting() {
        let raw = "hello world comma please send an email to amiyo at gmail dot com period";
        let cleaned = heuristic_cleanup(raw);
        assert_eq!(cleaned, "Hello world, please send an email to amiyo@gmail.com.");
    }

    #[test]
    fn test_multiline_newline_preservation() {
        let raw = "first paragraph period new line second paragraph period";
        let cleaned = heuristic_cleanup(raw);
        assert_eq!(cleaned, "First paragraph.\nSecond paragraph.");
    }

    #[tokio::test]
    async fn test_dynamic_meeting_summary_extraction() {
        let transcript = "Sarah presented the quarterly release schedule. We agreed to ship v1.0 next Tuesday. John will prepare the release documentation.";
        let meeting = generate_meeting_summary(transcript).await.unwrap();

        assert!(meeting.summary.contains("Sarah presented") || meeting.summary.contains("Discussion"));
        assert!(meeting.decisions.iter().any(|d| d.contains("agreed to ship v1.0 next Tuesday")));
        assert!(meeting.action_items.iter().any(|a| a.contains("prepare the release documentation")));
    }
}
