use crate::ai;
use crate::audio;
use crate::db::{AnalyticsSummary, DictionaryItem, HistoryItem, MeetingItem, SnippetItem};
use crate::input::{self, ForegroundWindowInfo};
use crate::stt;
use crate::AppState;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct RecordingStateResponse {
    pub is_recording: bool,
    pub is_paused: bool,
    pub is_processing: bool,
    pub target_app: String,
    pub target_title: String,
    pub duration_ms: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DictationResult {
    pub success: bool,
    pub raw_text: String,
    pub cleaned_text: String,
    pub duration_ms: u64,
    pub word_count: usize,
    pub target_app: String,
    pub error: Option<String>,
    /// True when this call did nothing because the recording was already being finished
    #[serde(default)]
    pub ignored: bool,
}

/// Hides the pill after a delay, unless a new dictation has started in the meantime.
fn hide_pill_later(app_handle: &AppHandle, delay_ms: u64) {
    let app = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        let session = app.state::<AppState>().session.load(Ordering::SeqCst);
        tokio::time::sleep(tokio::time::Duration::from_millis(delay_ms)).await;
        let state = app.state::<AppState>();
        if state.session.load(Ordering::SeqCst) == session && !state.audio.is_recording() {
            if let Some(pill) = app.get_webview_window("pill") {
                let _ = pill.hide();
            }
        }
    });
}

/// Shows why a recording could not start. The pill is the only visible place when a hotkey was used.
fn report_start_failure(app_handle: &AppHandle, message: &str) {
    let _ = app_handle.emit("amiyo-dictation-failed", message);
    if let Some(pill) = app_handle.get_webview_window("pill") {
        crate::show_pill(&pill);
    }
    hide_pill_later(app_handle, 6000);
}

/// Time recorded so far, not counting pauses.
fn active_duration_ms(state: &AppState) -> u64 {
    let total = match *state.recording_start.lock() {
        Some(started) => started.elapsed(),
        None => return 0,
    };
    let (paused_since, paused_total) = *state.pause_clock.lock();
    let paused = paused_total + paused_since.map(|p| p.elapsed()).unwrap_or_default();
    total.saturating_sub(paused).as_millis() as u64
}

#[tauri::command]
pub async fn get_audio_devices(state: State<'_, AppState>) -> Result<Vec<audio::AudioDeviceInfo>, String> {
    let audio = state.audio.clone();
    tokio::task::spawn_blocking(move || audio.list_devices())
        .await
        .map_err(|e| format!("Failed to enumerate audio devices: {}", e))
}

#[tauri::command]
pub fn set_audio_device(device_name: Option<String>, state: State<'_, AppState>) {
    state.audio.set_device(device_name);
}

#[tauri::command]
pub fn get_foreground_window() -> Option<ForegroundWindowInfo> {
    input::get_foreground_window()
}

#[tauri::command]
pub fn get_recording_state(state: State<'_, AppState>) -> RecordingStateResponse {
    let mut is_rec = state.audio.is_recording();
    let is_pau = state.audio.is_paused();
    let is_proc = state.is_processing.load(Ordering::SeqCst);
    let app_name = state.target_app_name.lock().clone();
    let app_title = state.target_app_title.lock().clone();
    let mut duration = active_duration_ms(&state);

    // Auto-recover from stale/zombie recordings (> 60 minutes without completion)
    if is_rec && duration > 3_600_000 && !state.meeting_mode.load(Ordering::SeqCst) {
        state.audio.cancel();
        *state.recording_start.lock() = None;
        is_rec = false;
        duration = 0;
    }

    RecordingStateResponse {
        is_recording: is_rec,
        is_paused: is_pau,
        is_processing: is_proc,
        target_app: app_name,
        target_title: app_title,
        duration_ms: duration,
    }
}

#[tauri::command]
pub async fn start_recording(
    meeting: Option<bool>,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<ForegroundWindowInfo, String> {
    let meeting = meeting.unwrap_or(false);
    if state.audio.is_recording() && state.meeting_mode.load(Ordering::SeqCst) {
        return Err("A meeting is being recorded. Finish it before starting a dictation.".to_string());
    }
    if state.is_processing.load(Ordering::SeqCst) {
        return Err("Still finishing the previous dictation. Try again in a moment.".to_string());
    }

    // If previous recording is still marked active, clear it first
    if state.audio.is_recording() {
        state.audio.cancel();
        *state.recording_start.lock() = None;
    }

    if let Some(fg) = input::get_foreground_window() {
        let main_focused = app_handle
            .get_webview_window("main")
            .and_then(|w| w.is_focused().ok())
            .unwrap_or(false);
        let is_amiyo = input::is_own_window(&fg);

        if !is_amiyo && fg.hwnd != 0 {
            *state.target_hwnd.lock() = fg.hwnd;
            *state.target_app_name.lock() = fg.process_name;
            *state.target_app_title.lock() = fg.title;
        } else if is_amiyo && main_focused {
            // Recording initiated directly from AMIYO FLOW main workspace (Live Studio / Dashboard):
            // clear any stale prior external target so we don't hijack focus back to an old window.
            *state.target_hwnd.lock() = 0;
            *state.target_app_name.lock() = "AMIYO FLOW".to_string();
            *state.target_app_title.lock() = fg.title;
        }
    }

    #[cfg(target_os = "macos")]
    if let Err(e) = tokio::task::spawn_blocking(audio::permission::ensure_microphone_access)
        .await
        .unwrap_or_else(|e| Err(e.to_string()))
    {
        report_start_failure(&app_handle, &e);
        return Err(e);
    }

    let settings = state.db.get_all_settings().unwrap_or_default();
    let stt_model_to_warm = settings
        .get("local_stt_model")
        .cloned()
        .unwrap_or_else(|| "base.en".to_string());

    // Pre-warm the on-device speech engine in the background while user speaks
    let custom_model_to_warm = settings.get("custom_stt_path").cloned();
    std::thread::spawn(move || {
        stt::warmup_engine(&stt_model_to_warm, custom_model_to_warm.as_deref());
        // Prepares the cleanup rules too, which otherwise slow down the first dictation
        let _ = ai::heuristic_cleanup("Okay, so this is a test.");
    });
    let vad_enabled = settings
        .get("vad_auto_stop")
        .or_else(|| settings.get("vad_enabled"))
        .map(|v| v != "false")
        .unwrap_or(true);
    let silence_cutoff_ms: u64 = settings
        .get("silence_cutoff_ms")
        .and_then(|v| v.parse().ok())
        .unwrap_or(2500);

    // Meetings have natural long pauses, so silence must never end them
    let vad_config = if vad_enabled && silence_cutoff_ms > 0 && !meeting {
        Some(crate::audio::vad::VadConfig {
            sample_rate: 16000,
            frame_size_ms: 30,
            energy_threshold_ratio: 4.0,
            zcr_speech_threshold: 0.08,
            silence_cutoff_ms,
        })
    } else {
        None
    };

    if let Err(e) = state.audio.start_recording_with_vad(app_handle.clone(), vad_config) {
        report_start_failure(&app_handle, &e);
        return Err(e);
    }
    state.session.fetch_add(1, Ordering::SeqCst);
    state.meeting_mode.store(meeting, Ordering::SeqCst);
    *state.pause_clock.lock() = Default::default();
    *state.recording_start.lock() = Some(Instant::now());

    let router_config = read_router_config(&state);
    if !meeting && router_config.improve_text && router_config.mode == ai::router::AiOperatingMode::Local {
        let provider = router_config.default_cloud_provider.clone();
        let custom = Some(provider.as_str())
            .filter(|p| *p == "custom")
            .and_then(|_| router_config.custom_endpoint.clone().or_else(|| state.db.get_setting("cloud_endpoint_custom")));
        tokio::spawn(async move { ai::providers::CloudAIClient::warm_up(&provider, custom.as_deref()).await });
    }

    // The pill's "Stop & Insert" makes no sense for meetings, which have their own controls
    if let Some(pill_window) = app_handle.get_webview_window("pill").filter(|_| !meeting) {
        let pill_w = 440.0;
        let pill_h = 78.0;
        let _ = pill_window.set_size(tauri::Size::Logical(tauri::LogicalSize {
            width: pill_w,
            height: pill_h,
        }));
        let is_visible = pill_window.is_visible().unwrap_or(false);
        if !is_visible {
            if let Ok(Some(monitor)) = pill_window.primary_monitor() {
                let screen_size = monitor.size();
                let scale_factor = monitor.scale_factor();
                let screen_w = screen_size.width as f64 / scale_factor;
                let screen_h = screen_size.height as f64 / scale_factor;
                let pos_x = (screen_w - pill_w) / 2.0;
                let pos_y = (screen_h - pill_h - 70.0).max(10.0);
                let _ = pill_window.set_position(tauri::Position::Logical(tauri::LogicalPosition {
                    x: pos_x,
                    y: pos_y,
                }));
            }
        }
        crate::show_pill(&pill_window);
    }

    let active_info = ForegroundWindowInfo {
        hwnd: *state.target_hwnd.lock(),
        process_name: state.target_app_name.lock().clone(),
        title: state.target_app_title.lock().clone(),
    };

    let _ = app_handle.emit("amiyo-recording-started", &active_info);

    Ok(active_info)
}

#[tauri::command]
pub fn pause_recording(app_handle: AppHandle, state: State<'_, AppState>) {
    state.audio.pause();
    if state.audio.is_paused() {
        state.pause_clock.lock().0.get_or_insert_with(Instant::now);
    }
    let _ = app_handle.emit("amiyo-recording-paused", ());
}

#[tauri::command]
pub fn resume_recording(app_handle: AppHandle, state: State<'_, AppState>) {
    state.audio.resume();
    {
        let mut clock = state.pause_clock.lock();
        if let Some(since) = clock.0.take() {
            clock.1 += since.elapsed();
        }
    }
    let _ = app_handle.emit("amiyo-recording-resumed", ());
}

#[tauri::command]
pub fn cancel_recording(app_handle: AppHandle, state: State<'_, AppState>) {
    state.audio.cancel();
    *state.recording_start.lock() = None;
    state.meeting_mode.store(false, Ordering::SeqCst);

    if let Some(pill_window) = app_handle.get_webview_window("pill") {
        let _ = pill_window.hide();
    }

    let _ = app_handle.emit("amiyo-recording-cancelled", ());
}

/// Clears the "processing" flag however finishing ends, so a failure can never block later dictations.
struct ProcessingGuard(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for ProcessingGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

async fn finalize_recording_internal(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    should_insert: bool,
) -> Result<DictationResult, String> {
    if should_insert && state.audio.is_recording() && state.meeting_mode.load(Ordering::SeqCst) {
        return Err("A meeting is being recorded. Finish it on the Meetings page.".to_string());
    }
    // Only one stop request may finish a recording. A second one (hotkey, button and silence can
    // coincide) must not disturb the first or overwrite its result with an empty one.
    if !state.audio.is_recording() || state.is_processing.swap(true, Ordering::SeqCst) {
        return Ok(DictationResult {
            success: true,
            raw_text: String::new(),
            cleaned_text: String::new(),
            duration_ms: 0,
            word_count: 0,
            target_app: state.target_app_name.lock().clone(),
            error: None,
            ignored: true,
        });
    }

    let _processing = ProcessingGuard(state.is_processing.clone());

    let duration_ms = active_duration_ms(&state);
    *state.recording_start.lock() = None;
    state.meeting_mode.store(false, Ordering::SeqCst);
    let _ = app_handle.emit("amiyo-processing-started", ());

    let (wav_bytes, _samples) = match state.audio.stop_recording() {
        Ok(res) => res,
        Err(e) => {
            let _ = app_handle.emit("amiyo-dictation-failed", &e);
            hide_pill_later(&app_handle, 6000);
            return Err(e);
        }
    };

    // If audio buffer was empty or shorter than 50ms of audio, finish cleanly without error
    if wav_bytes.is_empty() || _samples < 800 {
        let res = DictationResult {
            success: true,
            raw_text: String::new(),
            cleaned_text: String::new(),
            duration_ms,
            word_count: 0,
            target_app: state.target_app_name.lock().clone(),
            error: None,
            ignored: false,
        };
        let _ = app_handle.emit("amiyo-dictation-completed", &res);
        hide_pill_later(&app_handle, 2500); // long enough to read "No speech"
        return Ok(res);
    }

    let mut target_hwnd = *state.target_hwnd.lock();
    let mut target_app = state.target_app_name.lock().clone();
    let mut target_title = state.target_app_title.lock().clone();

    // Check if user is currently focused on an external application right now (e.g. Claude, Antigravity, etc.)
    let mut current_fg_is_amiyo = true;
    if let Some(fg) = input::get_foreground_window() {
        let is_amiyo = input::is_own_window(&fg);
        current_fg_is_amiyo = is_amiyo;
        if !is_amiyo && fg.hwnd != 0 {
            target_hwnd = fg.hwnd;
            target_app = fg.process_name;
            target_title = fg.title;
        }
    }

    let settings = state.db.get_all_settings().unwrap_or_default();
    let local_stt_model = settings.get("local_stt_model").cloned().unwrap_or_else(|| "base.en".to_string());
    let local_llm_model = settings.get("local_llm_model").cloned().unwrap_or_else(|| "heuristic-rule-engine".to_string());
    let custom_stt_path = settings.get("custom_stt_path").cloned();
    let custom_llm_path = settings.get("custom_llm_path").cloned();
    let style = settings.get("style").cloned().unwrap_or_else(|| "Professional".to_string());
    let language = settings.get("language").cloned().unwrap_or_else(|| "auto".to_string());
    let auto_insert = settings.get("auto_insert").map(|v| v == "true").unwrap_or(true);
    let use_clipboard = settings.get("use_clipboard").map(|v| v == "true").unwrap_or(false);
    let restore_delay_ms: u64 = settings
        .get("restore_clipboard_delay_ms")
        .and_then(|v| v.parse().ok())
        .unwrap_or(350);

    let dictionary = state.db.get_dictionary().unwrap_or_default();
    let snippets = state.db.get_snippets().unwrap_or_default();

    let mut dict_terms = stt::prompt_terms(&dictionary);

    // If target app or window title contains "opencode", inject OpenCode vocabulary into dict_prompt
    let target_lower = format!("{} {}", target_app, target_title).to_lowercase();
    if target_lower.contains("opencode") {
        dict_terms.push("OpenCode".to_string());
        dict_terms.push("keyboard interface".to_string());
    }

    let dict_prompt = stt::prompt_sentence(&dict_terms);

    let mut router_config = if let Some(json_str) = state.db.get_setting("ai_router_config") {
        serde_json::from_str::<ai::router::AiRouterConfig>(&json_str).unwrap_or_default()
    } else {
        ai::router::AiRouterConfig::default()
    };
    if router_config.custom_endpoint.as_deref().unwrap_or("").trim().is_empty() {
        if let Some(ep) = settings.get("cloud_endpoint_custom") {
            if !ep.trim().is_empty() {
                router_config.custom_endpoint = Some(ep.trim().to_string());
            }
        }
    }

    // Resolve routing rule before Speech Recognition so Hybrid mode respects local dictation privacy
    let stt_route = ai::router::AiRouter::resolve_route(&router_config, &style);
    let allow_cloud_stt = router_config.mode == ai::router::AiOperatingMode::Cloud
        || (router_config.mode == ai::router::AiOperatingMode::Hybrid && !stt_route.is_local);

    // Check if Cloud/Hybrid mode allows cloud speech transcription and a cloud speech key is configured
    let mut cloud_transcription: Option<String> = None;
    if allow_cloud_stt {
        let preferred = router_config.default_cloud_provider.to_lowercase();
        let provider_id = if (preferred == "openai" || preferred == "groq")
            && crate::security::CredentialManager::has_key(&preferred)
        {
            preferred.as_str()
        } else if crate::security::CredentialManager::has_key("groq") {
            "groq"
        } else if crate::security::CredentialManager::has_key("openai") {
            "openai"
        } else {
            ""
        };

        if !provider_id.is_empty() {
            if let Ok(Some(key)) = crate::security::CredentialManager::get_key(provider_id) {
                if !key.trim().is_empty() {
                    let start = Instant::now();
                    match ai::providers::CloudAIClient::transcribe_audio(
                        provider_id,
                        &key,
                        wav_bytes.clone(),
                        Some(&language),
                        Some(&dict_prompt),
                    ).await {
                        Ok(t) if !t.is_empty() => {
                            state.auditor.record_event(
                                &format!("Cloud Whisper ({})", provider_id),
                                false,
                                "Speech Recognition",
                                "Success",
                                start.elapsed().as_millis() as u64,
                                t.split_whitespace().count(),
                            );
                            cloud_transcription = Some(t);
                        }
                        Err(e) => {
                            state.auditor.record_event(
                                &format!("Cloud Whisper ({})", provider_id),
                                false,
                                "Speech Recognition",
                                &format!("Fallback to local: {}", e),
                                start.elapsed().as_millis() as u64,
                                0,
                            );
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    let raw_text = if let Some(ct) = cloud_transcription {
        ct
    } else {
        match stt::transcribe_audio(
            &local_stt_model,
            custom_stt_path.as_deref(),
            wav_bytes,
            Some(&language),
            Some(&dict_prompt),
        )
        .await
        {
            Ok(t) => t,
            Err(e) => {
                let _ = app_handle.emit("amiyo-dictation-failed", &e);
                hide_pill_later(&app_handle, 6000);
                return Err(format!("Local transcription failed: {}", e));
            }
        }
    };

    let remove_fillers = settings.get("remove_filler_words").map(|v| v != "false").unwrap_or(true);
    let remove_repeats = settings.get("remove_repeated_words").map(|v| v != "false").unwrap_or(true);
    let remove_corrections = settings.get("remove_self_corrections").map(|v| v != "false").unwrap_or(true);
    let clean_sentences = settings.get("clean_sentences").map(|v| v != "false").unwrap_or(true);
    let custom_fillers_str = settings.get("custom_filler_words").cloned().unwrap_or_default();
    let custom_fillers: Vec<String> = custom_fillers_str
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    // Check for spoken voice commands controlling style and format
    let (spoken_style_opt, _) = ai::extract_spoken_style_command(&raw_text);
    let effective_style = spoken_style_opt.clone().unwrap_or_else(|| style.clone());
    if let Some(ref new_style) = spoken_style_opt {
        // "as an email: ..." styles this one dictation; only "switch to ..." changes the setting
        let opening = raw_text.trim_start().to_lowercase();
        if ["switch", "set style", "change to"].iter().any(|p| opening.starts_with(p)) {
            let _ = state.db.set_setting("style", new_style);
            let _ = app_handle.emit("amiyo-style-changed", new_style);
        }
    }

    if !ai::router::AiRouter::resolve_route(&router_config, &effective_style).is_local {
        let _ = app_handle.emit("amiyo-improving-text", ());
    }
    let mut cleaned_text = match ai::clean_transcript_routed_full(
        &router_config,
        &raw_text,
        &effective_style,
        &format!("{} ({})", target_app, target_title),
        &dictionary,
        &snippets,
        &state.auditor,
        remove_fillers,
        remove_repeats,
        remove_corrections,
        clean_sentences,
        &custom_fillers,
    )
    .await
    {
        Ok(t) => t,
        Err(_) => raw_text.clone(),
    };

    if !effective_style.eq_ignore_ascii_case("raw")
        && router_config.mode == ai::router::AiOperatingMode::Local
        && !router_config.improve_text
        && router_config.default_local_model == "heuristic-rule-engine"
        && local_llm_model != "heuristic-rule-engine"
    {
        if let Some(gguf_refined) = ai::refine_with_local_gguf(
            &local_llm_model,
            custom_llm_path.as_deref(),
            &cleaned_text,
            &effective_style,
        )
        .await
        {
            cleaned_text = gguf_refined;
        }
    }

    let word_count = cleaned_text.split_whitespace().count();

    let continuation_enabled = settings
        .get("continuation_stitching")
        .map(|v| v != "false")
        .unwrap_or(true);

    let mut text_to_insert = cleaned_text.clone();
    let is_current_incomplete = ai::is_incomplete_sentence(&cleaned_text);

    if continuation_enabled && !cleaned_text.is_empty() {
        let mut prev_meta_guard = state.last_dictation_meta.lock();
        if let Some(prev_meta) = prev_meta_guard.as_ref() {
            // If the user remained in the same external application window and paused under 90 seconds
            if target_hwnd != 0 && prev_meta.hwnd == target_hwnd && prev_meta.timestamp.elapsed().as_secs() < 90 {
                let mut stitched = text_to_insert.trim().to_string();
                let first_word = stitched
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase();

                // If user repeated the trailing boundary word upon resuming (e.g. "... and" -> "and start this where it ends")
                if !first_word.is_empty() && first_word == prev_meta.last_token.to_lowercase() {
                    if let Some(idx) = stitched.find(' ') {
                        stitched = stitched[idx + 1..].trim().to_string();
                    } else {
                        stitched.clear();
                    }
                }

                // If starting with a continuation connector or continuing a clause, ensure lowercase
                if !stitched.is_empty() {
                    let first_token = stitched
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .trim_matches(|c: char| !c.is_alphanumeric())
                        .to_lowercase();

                    const LOWERCASE_CONTINUATIONS: &[&str] = &[
                        "and", "or", "but", "so", "because", "to", "for", "with", "that",
                        "which", "where", "as", "if", "when", "while", "then", "also", "including",
                    ];

                    if LOWERCASE_CONTINUATIONS.contains(&first_token.as_str()) {
                        let mut chars = stitched.chars();
                        if let Some(first_ch) = chars.next() {
                            stitched = format!("{}{}", first_ch.to_lowercase(), chars.as_str());
                        }
                    }

                    // Prepend space to stitch seamlessly onto the incomplete sentence at the external cursor
                    text_to_insert = format!(" {}", stitched);
                }
            }
        }

        // Update the last dictation metadata for subsequent continuation
        if is_current_incomplete && !cleaned_text.is_empty() {
            let last_w = cleaned_text
                .split_whitespace()
                .last()
                .unwrap_or("")
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_string();

            *prev_meta_guard = Some(crate::LastDictationMeta {
                hwnd: target_hwnd,
                last_token: last_w,
                timestamp: Instant::now(),
            });
        } else {
            *prev_meta_guard = None;
        }
    } else {
        *state.last_dictation_meta.lock() = None;
    }

    let mut insertion_error = None;
    if should_insert && auto_insert && !text_to_insert.is_empty() {
        if target_hwnd == 0 && current_fg_is_amiyo {
            // In-app dictation (e.g. Live Studio): return success cleanly without typing OS keystrokes into AMIYO FLOW
        } else {
            let _ = app_handle.emit("amiyo-inserting-text", &text_to_insert);
            let text = text_to_insert.clone();
            let inserted = tokio::task::spawn_blocking(move || {
                input::insert_text(target_hwnd, &text, use_clipboard, restore_delay_ms)
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
            if let Err(e) = inserted {
                eprintln!("Direct text insertion error: {}", e);
                insertion_error = Some(e);
            }
        }
    }

    if !cleaned_text.trim().is_empty() || !raw_text.trim().is_empty() {
        let hist_item = HistoryItem {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp: chrono::Utc::now().to_rfc3339(),
            duration_ms: duration_ms as i64,
            raw_text: raw_text.clone(),
            cleaned_text: cleaned_text.clone(),
            target_app: target_app.clone(),
            word_count: word_count as i64,
            style: effective_style.clone(),
            provider: local_stt_model.clone(),
        };
        let _ = state.db.add_history(hist_item);
    }


    let res = DictationResult {
        success: insertion_error.is_none(),
        raw_text,
        cleaned_text,
        duration_ms,
        word_count,
        target_app,
        error: insertion_error,
        ignored: false,
    };

    let _ = app_handle.emit("amiyo-dictation-completed", &res);

    // Leave failures on screen long enough to read
    let visible_ms = match (&res.error, res.cleaned_text.is_empty()) {
        (Some(_), _) => 6000,
        (None, true) => 2500, // "No speech"
        (None, false) => 1200,
    };
    hide_pill_later(&app_handle, visible_ms);

    Ok(res)
}

#[tauri::command]
pub async fn stop_recording_and_insert(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<DictationResult, String> {
    finalize_recording_internal(app_handle, state, true).await
}

#[tauri::command]
pub async fn stop_recording_only(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<DictationResult, String> {
    finalize_recording_internal(app_handle, state, false).await
}

/// Shows what the local cleanup would type for a sample sentence.
#[tauri::command]
pub async fn preview_cleanup(
    text: String,
    remove_fillers: bool,
    remove_repeats: bool,
    remove_corrections: bool,
    clean_sentences: bool,
    custom_fillers: Vec<String>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let dictionary = state.db.get_dictionary().map_err(|e| e.to_string())?;
    ai::clean_transcript_routed_full(
        &ai::router::AiRouterConfig::default(),
        &text,
        "Professional",
        "",
        &dictionary,
        &[],
        &crate::security::network_audit::NetworkAuditor::new(),
        remove_fillers,
        remove_repeats,
        remove_corrections,
        clean_sentences,
        &custom_fillers,
    )
    .await
}

#[tauri::command]
pub async fn test_insert_text(text: String, use_clipboard: bool, state: State<'_, AppState>) -> Result<(), String> {
    let fg = input::get_foreground_window();
    let target_hwnd = if let Some(ref info) = fg {
        if input::is_own_window(info) {
            let stored = *state.target_hwnd.lock();
            if stored != 0 {
                stored
            } else {
                return Err("Focus an external target window (or use Countdown Inject) before injecting text.".to_string());
            }
        } else {
            info.hwnd
        }
    } else {
        let stored = *state.target_hwnd.lock();
        if stored != 0 {
            stored
        } else {
            return Err("No active external target window detected.".to_string());
        }
    };
    let delay_ms: u64 = state
        .db
        .get_setting("restore_clipboard_delay_ms")
        .and_then(|v| v.parse().ok())
        .unwrap_or(350);
    tokio::task::spawn_blocking(move || input::insert_text(target_hwnd, &text, use_clipboard, delay_ms))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn transcribe_and_clean(
    raw_text: String,
    style: String,
    target_app: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let mut router_config = if let Some(json_str) = state.db.get_setting("ai_router_config") {
        serde_json::from_str::<ai::router::AiRouterConfig>(&json_str).unwrap_or_default()
    } else {
        ai::router::AiRouterConfig::default()
    };

    let dict = state.db.get_dictionary().unwrap_or_default();
    let snips = state.db.get_snippets().unwrap_or_default();

    let settings = state.db.get_all_settings().unwrap_or_default();
    if router_config.custom_endpoint.as_deref().unwrap_or("").trim().is_empty() {
        if let Some(ep) = settings.get("cloud_endpoint_custom") {
            if !ep.trim().is_empty() {
                router_config.custom_endpoint = Some(ep.trim().to_string());
            }
        }
    }
    let remove_fillers = settings.get("remove_filler_words").map(|v| v != "false").unwrap_or(true);
    let remove_repeats = settings.get("remove_repeated_words").map(|v| v != "false").unwrap_or(true);
    let remove_corrections = settings.get("remove_self_corrections").map(|v| v != "false").unwrap_or(true);
    let clean_sentences = settings.get("clean_sentences").map(|v| v != "false").unwrap_or(true);
    let custom_fillers_str = settings.get("custom_filler_words").cloned().unwrap_or_default();
    let custom_fillers: Vec<String> = custom_fillers_str
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let mut cleaned = ai::clean_transcript_routed_full(
        &router_config,
        &raw_text,
        &style,
        &target_app,
        &dict,
        &snips,
        &state.auditor,
        remove_fillers,
        remove_repeats,
        remove_corrections,
        clean_sentences,
        &custom_fillers,
    )
    .await?;

    let local_llm_model = settings
        .get("local_llm_model")
        .cloned()
        .unwrap_or_else(|| "heuristic-rule-engine".to_string());
    let custom_llm_path = settings.get("custom_llm_path").cloned();
    if !style.eq_ignore_ascii_case("raw")
        && router_config.mode == ai::router::AiOperatingMode::Local
        && !router_config.improve_text
        && router_config.default_local_model == "heuristic-rule-engine"
        && local_llm_model != "heuristic-rule-engine"
    {
        if let Some(gguf_refined) = ai::refine_with_local_gguf(
            &local_llm_model,
            custom_llm_path.as_deref(),
            &cleaned,
            &style,
        )
        .await
        {
            cleaned = gguf_refined;
        }
    }

    Ok(cleaned)
}

#[tauri::command]
pub fn get_history(limit: Option<i64>, state: State<'_, AppState>) -> Result<Vec<HistoryItem>, String> {
    state.db.get_history(limit.unwrap_or(100)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_history_item(id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.db.delete_history_item(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clear_all_history(state: State<'_, AppState>) -> Result<(), String> {
    state.db.clear_history().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_dictionary(state: State<'_, AppState>) -> Result<Vec<DictionaryItem>, String> {
    state.db.get_dictionary().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn add_dictionary_word(word: String, replacement: String, category: String, state: State<'_, AppState>) -> Result<DictionaryItem, String> {
    state.db.add_dictionary_word(&word, &replacement, &category).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_dictionary_word(id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.db.delete_dictionary_word(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_snippets(state: State<'_, AppState>) -> Result<Vec<SnippetItem>, String> {
    state.db.get_snippets().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn add_snippet(trigger: String, expansion: String, description: String, state: State<'_, AppState>) -> Result<SnippetItem, String> {
    state.db.add_snippet(&trigger, &expansion, &description).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_snippet(id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.db.delete_snippet(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<HashMap<String, String>, String> {
    state.db.get_all_settings().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_settings(app_handle: AppHandle, settings: HashMap<String, String>, state: State<'_, AppState>) -> Result<(), String> {
    let prev_hotkey = state.db.get_setting("hotkey");

    if let Some(new_hotkey) = settings.get("hotkey") {
        use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
        let shortcut = new_hotkey
            .parse::<Shortcut>()
            .map_err(|e| format!("Invalid hotkey '{}': {}", new_hotkey, e))?;

        let _ = app_handle.global_shortcut().unregister_all();
        if let Err(e) = app_handle.global_shortcut().register(shortcut) {
            if let Some(ref prev) = prev_hotkey {
                if let Ok(prev_sc) = prev.parse::<Shortcut>() {
                    let _ = app_handle.global_shortcut().register(prev_sc);
                }
            }
            let err_msg = format!("Failed to register hotkey '{}': {}", new_hotkey, e);
            *state.hotkey_error.lock() = Some(err_msg.clone());
            return Err(err_msg);
        }
        *state.hotkey_error.lock() = None;
    }

    for (k, v) in &settings {
        state.db.set_setting(k, v).map_err(|e| e.to_string())?;
    }
    if let Some(dev_name) = settings.get("audio_device") {
        if dev_name == "default" || dev_name.trim().is_empty() {
            state.audio.set_device(None);
        } else {
            state.audio.set_device(Some(dev_name.clone()));
        }
    }
    Ok(())
}

#[tauri::command]
pub fn get_analytics(state: State<'_, AppState>) -> Result<AnalyticsSummary, String> {
    state.db.get_analytics().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_meetings(state: State<'_, AppState>) -> Result<Vec<MeetingItem>, String> {
    state.db.get_meetings().map_err(|e| e.to_string())
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct OfflineSystemStatus {
    pub is_offline_ready: bool,
    pub active_stt_engine: String,
    pub active_llm_engine: String,
    pub vad_enabled: bool,
    pub memory_allocated_mb: u32,
    pub cpu_threads: usize,
    pub metal_or_cuda_available: bool,
    #[serde(default)]
    pub model_downloaded: bool,
    #[serde(default)]
    pub runtime_available: bool,
    #[serde(default)]
    pub hotkey_error: Option<String>,
}

#[tauri::command]
pub fn list_local_speech_models() -> Vec<stt::LocalSpeechModelInfo> {
    stt::list_local_speech_models()
}

#[tauri::command]
pub fn list_local_llm_models() -> Vec<ai::LocalLlmModelInfo> {
    ai::list_local_llm_models()
}

#[tauri::command]
pub async fn get_offline_system_status(
    refresh: Option<bool>,
    state: State<'_, AppState>,
) -> Result<OfflineSystemStatus, String> {
    let settings = state.db.get_all_settings().unwrap_or_default();
    let hotkey_error = state.hotkey_error.lock().clone();
    let should_refresh = refresh.unwrap_or(false);
    tokio::task::spawn_blocking(move || {
        if should_refresh {
            stt::invalidate_runtime_cache();
        }
        let stt = settings.get("local_stt_model").cloned().unwrap_or_else(|| "base.en".to_string());
        let llm = settings.get("local_llm_model").cloned().unwrap_or_else(|| "heuristic-rule-engine".to_string());
        let models = stt::list_local_speech_models();
        let custom_stt_ready = settings
            .get("custom_stt_path")
            .map(|p| !p.trim().is_empty() && std::path::Path::new(p.trim()).exists())
            .unwrap_or(false);
        let model_downloaded = custom_stt_ready || models.iter().any(|m| m.id == stt && m.is_downloaded);
        let runtime_ready = stt::is_local_stt_runtime_available();

        OfflineSystemStatus {
            is_offline_ready: model_downloaded && runtime_ready,
            active_stt_engine: format!("whisper.cpp ({})", stt),
            active_llm_engine: if llm == "heuristic-rule-engine" {
                "Zero-RAM Local Rule Engine".to_string()
            } else {
                format!("llama.cpp ({})", llm)
            },
            vad_enabled: settings.get("vad_auto_stop").map(|v| v != "false").unwrap_or(true),
            memory_allocated_mb: if llm == "heuristic-rule-engine" { 145 } else { 480 },
            cpu_threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4),
            metal_or_cuda_available: cfg!(target_os = "macos"),
            model_downloaded,
            runtime_available: runtime_ready,
            hotkey_error,
        }
    })
    .await
    .map_err(|e| format!("Failed to inspect offline system status: {}", e))
}

#[tauri::command]
pub async fn process_meeting_recording(
    title: String,
    transcript: String,
    duration_sec: i64,
    state: State<'_, AppState>,
) -> Result<MeetingItem, String> {
    let mut meeting = ai::generate_meeting_summary(&transcript).await?;
    meeting.title = title;
    meeting.duration_sec = duration_sec;

    state.db.add_meeting(meeting.clone()).map_err(|e| e.to_string())?;
    Ok(meeting)
}

#[tauri::command]
pub fn delete_meeting(id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.db.delete_meeting(&id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_meeting(meeting: MeetingItem, state: State<'_, AppState>) -> Result<(), String> {
    state.db.update_meeting(meeting).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn toggle_pill_window(app_handle: AppHandle) {
    if let Some(pill) = app_handle.get_webview_window("pill") {
        if pill.is_visible().unwrap_or(false) {
            let _ = pill.hide();
        } else {
            crate::show_pill(&pill);
        }
    }
}

#[tauri::command]
pub fn toggle_main_window(app_handle: AppHandle) {
    if let Some(main) = app_handle.get_webview_window("main") {
        if main.is_visible().unwrap_or(false) && !main.is_minimized().unwrap_or(false) {
            let _ = main.hide();
        } else {
            crate::restore_and_focus_window(&main);
        }
    }
}

#[tauri::command]
pub fn window_minimize(app_handle: AppHandle) {
    if let Some(main) = app_handle.get_webview_window("main") {
        let _ = main.minimize();
    }
}

#[tauri::command]
pub fn window_toggle_maximize(app_handle: AppHandle) -> bool {
    if let Some(main) = app_handle.get_webview_window("main") {
        if let Ok(is_max) = main.is_maximized() {
            if is_max {
                let _ = main.unmaximize();
                return false;
            } else {
                let _ = main.maximize();
                return true;
            }
        }
    }
    false
}

#[tauri::command]
pub fn window_close(app_handle: AppHandle) {
    if let Some(main) = app_handle.get_webview_window("main") {
        let _ = main.hide();
    }
}

#[tauri::command]
pub async fn check_ollama_status(endpoint: Option<String>) -> ai::ollama::OllamaStatus {
    let ep = endpoint.unwrap_or_else(|| "http://localhost:11434".to_string());
    ai::ollama::OllamaClient::check_status(&ep).await
}

#[tauri::command]
pub async fn list_ollama_models(endpoint: Option<String>) -> Result<Vec<ai::ollama::OllamaModelItem>, String> {
    let ep = endpoint.unwrap_or_else(|| "http://localhost:11434".to_string());
    ai::ollama::OllamaClient::list_installed_models(&ep).await
}

#[tauri::command]
pub fn list_cloud_providers() -> Vec<ai::providers::CloudProviderMeta> {
    ai::providers::list_supported_cloud_providers()
}

fn read_router_config(state: &AppState) -> ai::router::AiRouterConfig {
    state
        .db
        .get_setting("ai_router_config")
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

fn write_router_config(state: &AppState, config: &ai::router::AiRouterConfig) -> Result<(), String> {
    let json = serde_json::to_string(config).map_err(|e| e.to_string())?;
    state.db.set_setting("ai_router_config", &json).map_err(|e| e.to_string())
}

/// The model the user picked for a provider, or its default
fn chosen_model(state: &AppState, provider_id: &str) -> String {
    state
        .db
        .get_setting(&format!("cloud_model_{}", provider_id))
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| ai::providers::CloudAIClient::default_model(provider_id))
}

/// Saves the key, and starts improving dictated text with this provider.
/// In Hybrid mode the user's own rules stay in charge.
#[tauri::command]
pub fn set_cloud_api_key(provider_id: String, api_key: String, state: State<'_, AppState>) -> Result<ai::router::AiRouterConfig, String> {
    crate::security::CredentialManager::set_key(&provider_id, &api_key)?;
    let mut config = read_router_config(&state);
    if !api_key.trim().is_empty() && config.mode != ai::router::AiOperatingMode::Hybrid {
        config.default_cloud_model = chosen_model(&state, &provider_id);
        config.default_cloud_provider = provider_id;
        config.improve_text = true;
        write_router_config(&state, &config)?;
    }
    Ok(config)
}

/// Deletes the key. If it was in use, another saved key takes over, or AI improvement is turned off.
#[tauri::command]
pub fn delete_cloud_api_key(provider_id: String, state: State<'_, AppState>) -> Result<ai::router::AiRouterConfig, String> {
    crate::security::CredentialManager::delete_key(&provider_id)?;
    let mut config = read_router_config(&state);
    if config.improve_text && config.default_cloud_provider == provider_id {
        let other = ai::providers::list_supported_cloud_providers()
            .into_iter()
            .find(|p| p.requires_key && crate::security::CredentialManager::has_key(&p.id));
        match other {
            Some(p) => {
                config.default_cloud_model = chosen_model(&state, &p.id);
                config.default_cloud_provider = p.id;
            }
            None => config.improve_text = false,
        }
        write_router_config(&state, &config)?;
    }
    Ok(config)
}

/// Turns AI improvement on with one provider and model, or off. Speech stays on this computer either way.
#[tauri::command]
pub fn set_ai_improvement(
    enabled: bool,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, AppState>,
) -> Result<ai::router::AiRouterConfig, String> {
    let mut config = read_router_config(&state);
    if let Some(id) = provider_id {
        config.default_cloud_model = model.filter(|m| !m.trim().is_empty()).unwrap_or_else(|| chosen_model(&state, &id));
        config.default_cloud_provider = id;
    }
    config.improve_text = enabled;
    config.mode = ai::router::AiOperatingMode::Local;
    write_router_config(&state, &config)?;
    Ok(config)
}

/// The models a saved key can use right now. If the chosen one is gone, a similar one is chosen instead.
#[tauri::command]
pub async fn refresh_cloud_models(
    provider_id: String,
    custom_endpoint: Option<String>,
    state: State<'_, AppState>,
) -> Result<(Vec<String>, String), String> {
    let key = crate::security::CredentialManager::get_key(&provider_id)?.unwrap_or_else(|| "none".to_string());
    let models = ai::providers::CloudAIClient::list_models(&provider_id, &key, custom_endpoint.as_deref()).await?;
    let wanted = chosen_model(&state, &provider_id);
    let model = ai::providers::choose_model(&wanted, &models);
    if model != wanted {
        state.db.set_setting(&format!("cloud_model_{}", provider_id), &model).map_err(|e| e.to_string())?;
        let mut config = read_router_config(&state);
        if config.default_cloud_provider == provider_id {
            config.default_cloud_model = model.clone();
            write_router_config(&state, &config)?;
        }
    }
    Ok((models, model))
}

#[tauri::command]
pub fn has_cloud_api_key(provider_id: String) -> bool {
    crate::security::CredentialManager::has_key(&provider_id)
}

#[tauri::command]
pub async fn test_cloud_provider(
    provider_id: String,
    model: Option<String>,
    custom_endpoint: Option<String>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let api_key = match crate::security::CredentialManager::get_key(&provider_id)? {
        Some(k) if !k.trim().is_empty() => k,
        _ => {
            if provider_id == "custom" {
                "none".to_string()
            } else {
                return Err("No API key configured for this provider in OS secure keychain".to_string());
            }
        }
    };

    let start = Instant::now();
    let res = ai::providers::CloudAIClient::test_connection(
        &provider_id,
        &api_key,
        model.as_deref(),
        custom_endpoint.as_deref(),
    )
    .await;
    let latency = start.elapsed().as_millis() as u64;

    match &res {
        Ok(_) => {
            state.auditor.record_event(
                &format!("Cloud ({})", provider_id),
                false,
                "API Key Connection Test",
                "Success",
                latency,
                0,
            );
        }
        Err(err) => {
            state.auditor.record_event(
                &format!("Cloud ({})", provider_id),
                false,
                "API Key Connection Test",
                &format!("Error: {}", err),
                latency,
                0,
            );
        }
    }

    res
}

#[tauri::command]
pub fn get_ai_router_config(state: State<'_, AppState>) -> Result<ai::router::AiRouterConfig, String> {
    if let Some(json_str) = state.db.get_setting("ai_router_config") {
        if let Ok(cfg) = serde_json::from_str::<ai::router::AiRouterConfig>(&json_str) {
            return Ok(cfg);
        }
    }
    Ok(ai::router::AiRouterConfig::default())
}

#[tauri::command]
pub fn save_ai_router_config(config: ai::router::AiRouterConfig, state: State<'_, AppState>) -> Result<(), String> {
    let json_str = serde_json::to_string(&config).map_err(|e| e.to_string())?;
    state.db.set_setting("ai_router_config", &json_str).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn get_network_audit_events(limit: Option<usize>, state: State<'_, AppState>) -> Vec<crate::security::network_audit::NetworkAuditEvent> {
    state.auditor.get_recent_events(limit.unwrap_or(100))
}

#[tauri::command]
pub fn clear_network_audit_events(state: State<'_, AppState>) {
    state.auditor.clear_events();
}

#[tauri::command]
pub fn hide_pill_window(app_handle: AppHandle, state: State<'_, AppState>) {
    // Hiding the pill must not throw away a meeting in progress
    let was_recording = state.audio.is_recording() && !state.meeting_mode.load(Ordering::SeqCst);
    if was_recording {
        state.audio.cancel();
        *state.recording_start.lock() = None;
        state.meeting_mode.store(false, Ordering::SeqCst);
    }
    if let Some(pill) = app_handle.get_webview_window("pill") {
        let _ = pill.hide();
    }
    if was_recording {
        let _ = app_handle.emit("amiyo-recording-cancelled", ());
    }
}

#[tauri::command]
pub fn show_pill_window(app_handle: AppHandle) {
    if let Some(pill) = app_handle.get_webview_window("pill") {
        crate::show_pill(&pill);
    }
}

#[tauri::command]
pub fn reset_pill_position(app_handle: AppHandle) {
    if let Some(pill_window) = app_handle.get_webview_window("pill") {
        let pill_w = 440.0;
        let pill_h = 78.0;
        let _ = pill_window.set_size(tauri::Size::Logical(tauri::LogicalSize {
            width: pill_w,
            height: pill_h,
        }));
        if let Ok(Some(monitor)) = pill_window.primary_monitor() {
            let screen_size = monitor.size();
            let scale_factor = monitor.scale_factor();
            let screen_w = screen_size.width as f64 / scale_factor;
            let screen_h = screen_size.height as f64 / scale_factor;
            let pos_x = (screen_w - pill_w) / 2.0;
            let pos_y = (screen_h - pill_h - 70.0).max(10.0);
            let _ = pill_window.set_position(tauri::Position::Logical(tauri::LogicalPosition {
                x: pos_x,
                y: pos_y,
            }));
        }
    }
}

#[tauri::command]
pub async fn download_speech_model(model_id: String) -> Result<String, String> {
    stt::download_speech_model(&model_id).await
}
