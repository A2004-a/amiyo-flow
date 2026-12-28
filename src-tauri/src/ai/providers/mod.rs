// Cloud AI Provider Adapter Architecture
// Implements individual adapters for:
// OpenAI, DeepSeek, Anthropic, Google Gemini, Groq, OpenRouter, Mistral, Together AI, Fireworks AI, and Custom endpoints.

use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudProviderMeta {
    pub id: String,
    pub name: String,
    pub description: String,
    pub default_model: String,
    pub supported_models: Vec<String>,
    pub docs_url: String,
    pub endpoint: String,
    pub requires_custom_endpoint: bool,
    pub requires_key: bool,
}

pub fn list_supported_cloud_providers() -> Vec<CloudProviderMeta> {
    vec![
        CloudProviderMeta {
            id: "openai".to_string(),
            name: "OpenAI (ChatGPT)".to_string(),
            description: "The models behind ChatGPT. Needs an API key from platform.openai.com".to_string(),
            default_model: "gpt-6-luna".to_string(),
            supported_models: vec![
                "gpt-6-luna".to_string(),
                "gpt-6.1-terra".to_string(),
                "gpt-6.1-sol".to_string(),
                "gpt-4.1-nano".to_string(),
                "gpt-4.1".to_string(),
            ],
            docs_url: "https://platform.openai.com/docs/models".to_string(),
            endpoint: "https://api.openai.com/v1/chat/completions".to_string(),
            requires_custom_endpoint: false,
            requires_key: true,
        },
        CloudProviderMeta {
            id: "nvidia".to_string(),
            name: "NVIDIA".to_string(),
            description: "Open models hosted by NVIDIA, such as Gemma, Qwen and Nemotron".to_string(),
            default_model: "google/gemma-3-12b-it".to_string(),
            supported_models: vec![
                "google/gemma-3-12b-it".to_string(),
                "google/gemma-3-4b-it".to_string(),
                "qwen/qwen4-35b-a3b".to_string(),
                "nvidia/nemotron-3.5-lightning-30b-a3b".to_string(),
                "nvidia/nemotron-3-ultra-550b-a55b".to_string(),
            ],
            docs_url: "https://build.nvidia.com/models".to_string(),
            endpoint: "https://integrate.api.nvidia.com/v1/chat/completions".to_string(),
            requires_custom_endpoint: false,
            requires_key: true,
        },
        CloudProviderMeta {
            id: "deepseek".to_string(),
            name: "DeepSeek".to_string(),
            description: "Low-cost models from DeepSeek".to_string(),
            default_model: "deepseek-v4.1-flash".to_string(),
            supported_models: vec![
                "deepseek-v4.1-flash".to_string(),
                "deepseek-v4-pro".to_string(),
            ],
            docs_url: "https://platform.deepseek.com/docs".to_string(),
            endpoint: "https://api.deepseek.com/chat/completions".to_string(),
            requires_custom_endpoint: false,
            requires_key: true,
        },
        CloudProviderMeta {
            id: "anthropic".to_string(),
            name: "Anthropic Claude".to_string(),
            description: "State-of-the-art intelligent formatting, coding & analysis".to_string(),
            default_model: "claude-haiku-5-5".to_string(),
            supported_models: vec![
                "claude-haiku-5-5".to_string(),
                "claude-sonnet-5-6".to_string(),
                "claude-opus-5-6".to_string(),
            ],
            docs_url: "https://docs.anthropic.com/en/docs/about-claude/models".to_string(),
            endpoint: "https://api.anthropic.com/v1/messages".to_string(),
            requires_custom_endpoint: false,
            requires_key: true,
        },
        CloudProviderMeta {
            id: "gemini".to_string(),
            name: "Google Gemini".to_string(),
            description: "Fast models from Google".to_string(),
            default_model: "gemini-3.5-flash-lite".to_string(),
            supported_models: vec![
                "gemini-3.5-flash-lite".to_string(),
                "gemini-3.8-flash".to_string(),
                "gemini-2.5-flash-lite".to_string(),
            ],
            docs_url: "https://ai.google.dev/gemini-api/docs/models/gemini".to_string(),
            endpoint: "https://generativelanguage.googleapis.com/v1beta/models".to_string(),
            requires_custom_endpoint: false,
            requires_key: true,
        },
        CloudProviderMeta {
            id: "groq".to_string(),
            name: "Groq Cloud".to_string(),
            description: "Ultra-low latency LPU inference with 250+ tokens/sec".to_string(),
            default_model: "llama-3.3-70b-versatile".to_string(),
            supported_models: vec![
                "llama-3.3-70b-versatile".to_string(),
                "llama-3.1-8b-instant".to_string(),
                "llama-3.2-1b-preview".to_string(),
                "llama-3.2-3b-preview".to_string(),
                "deepseek-r1-distill-llama-70b".to_string(),
                "mixtral-8x7b-32768".to_string(),
                "gemma2-9b-it".to_string(),
                "whisper-large-v3-turbo".to_string(),
                "whisper-large-v3".to_string(),
            ],
            docs_url: "https://console.groq.com/docs/models".to_string(),
            endpoint: "https://api.groq.com/openai/v1/chat/completions".to_string(),
            requires_custom_endpoint: false,
            requires_key: true,
        },
        CloudProviderMeta {
            id: "openrouter".to_string(),
            name: "OpenRouter".to_string(),
            description: "Unified routing across 200+ frontier & open-source models".to_string(),
            default_model: "openai/gpt-6-luna".to_string(),
            supported_models: vec![
                "openai/gpt-6-luna".to_string(),
                "google/gemini-3.5-flash-lite".to_string(),
                "deepseek/deepseek-v4.1-flash".to_string(),
                "nvidia/nemotron-3.5-lightning".to_string(),
                "meta-llama/llama-3.3-70b-instruct".to_string(),
                "mistralai/mistral-small-2603".to_string(),
            ],
            docs_url: "https://openrouter.ai/models".to_string(),
            endpoint: "https://openrouter.ai/api/v1/chat/completions".to_string(),
            requires_custom_endpoint: false,
            requires_key: true,
        },
        CloudProviderMeta {
            id: "mistral".to_string(),
            name: "Mistral AI".to_string(),
            description: "Enterprise multilingual, code reasoning, and vision".to_string(),
            default_model: "mistral-small-latest".to_string(),
            supported_models: vec![
                "mistral-large-latest".to_string(),
                "mistral-small-latest".to_string(),
                "codestral-latest".to_string(),
                "ministral-8b-latest".to_string(),
                "ministral-3b-latest".to_string(),
                "pixtral-large-latest".to_string(),
                "open-mistral-nemo".to_string(),
            ],
            docs_url: "https://docs.mistral.ai/getting-started/models/".to_string(),
            endpoint: "https://api.mistral.ai/v1/chat/completions".to_string(),
            requires_custom_endpoint: false,
            requires_key: true,
        },
        CloudProviderMeta {
            id: "together".to_string(),
            name: "Together AI".to_string(),
            description: "Fast open-source model inference & fine-tuned hosting".to_string(),
            default_model: "meta-llama/Llama-3.3-70B-Instruct-Turbo".to_string(),
            supported_models: vec![
                "meta-llama/Llama-3.3-70B-Instruct-Turbo".to_string(),
                "meta-llama/Meta-Llama-3.1-8B-Instruct-Turbo".to_string(),
                "meta-llama/Meta-Llama-3.1-70B-Instruct-Turbo".to_string(),
                "deepseek-ai/DeepSeek-R1".to_string(),
                "deepseek-ai/DeepSeek-V3".to_string(),
                "Qwen/Qwen2.5-72B-Instruct-Turbo".to_string(),
                "mistralai/Mixtral-8x7B-Instruct-v0.1".to_string(),
            ],
            docs_url: "https://docs.together.ai/docs/inference-models".to_string(),
            endpoint: "https://api.together.xyz/v1/chat/completions".to_string(),
            requires_custom_endpoint: false,
            requires_key: true,
        },
        CloudProviderMeta {
            id: "fireworks".to_string(),
            name: "Fireworks AI".to_string(),
            description: "Sub-second generative inference for enterprise LLMs".to_string(),
            default_model: "accounts/fireworks/models/llama-v3p3-70b-instruct".to_string(),
            supported_models: vec![
                "accounts/fireworks/models/llama-v3p3-70b-instruct".to_string(),
                "accounts/fireworks/models/llama-v3p1-8b-instruct".to_string(),
                "accounts/fireworks/models/llama-v3p1-70b-instruct".to_string(),
                "accounts/fireworks/models/deepseek-r1".to_string(),
                "accounts/fireworks/models/deepseek-v3".to_string(),
                "accounts/fireworks/models/qwen2p5-72b-instruct".to_string(),
            ],
            docs_url: "https://docs.fireworks.ai/models".to_string(),
            endpoint: "https://api.fireworks.ai/inference/v1/chat/completions".to_string(),
            requires_custom_endpoint: false,
            requires_key: true,
        },
        CloudProviderMeta {
            id: "custom".to_string(),
            name: "Custom OpenAI-Compatible API".to_string(),
            description: "Local or private gateway (vLLM, LM Studio, Ollama, LocalAI)".to_string(),
            default_model: "default".to_string(),
            supported_models: vec![
                "default".to_string(),
                "llama3".to_string(),
                "mistral".to_string(),
                "qwen2.5".to_string(),
                "deepseek-r1".to_string(),
                "custom".to_string(),
            ],
            docs_url: "https://github.com/vllm-project/vllm".to_string(),
            endpoint: "http://localhost:1234/v1/chat/completions".to_string(),
            requires_custom_endpoint: true,
            requires_key: false,
        },
    ]
}

// Internal structures for OpenAI-compatible completions
#[derive(Serialize)]
struct ChatCompletionMessage {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatResponseMessage,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct ChatResponseMessage {
    content: Option<String>,
}

// Anthropic messages schema
#[derive(Serialize)]
struct AnthropicReq {
    model: String,
    max_tokens: u32,
    system: Option<String>,
    messages: Vec<AnthropicMsg>,
}

#[derive(Serialize)]
struct AnthropicMsg {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct AnthropicResp {
    content: Vec<AnthropicBlock>,
    #[serde(default)]
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicBlock {
    text: Option<String>,
}

// Gemini generateContent schema
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeminiReq {
    contents: Vec<GeminiContent>,
    generation_config: GeminiGenConfig,
}

#[derive(Serialize)]
struct GeminiGenConfig {
    temperature: f32,
}

#[derive(Serialize)]
struct GeminiContent {
    parts: Vec<GeminiPart>,
}

#[derive(Serialize)]
struct GeminiPart {
    text: String,
}

#[derive(Deserialize)]
struct GeminiResp {
    candidates: Option<Vec<GeminiCandidate>>,
}

#[derive(Deserialize)]
struct GeminiCandidate {
    #[serde(default, rename = "finishReason")]
    finish_reason: Option<String>,
    content: Option<GeminiContentOut>,
}

#[derive(Deserialize)]
struct GeminiContentOut {
    parts: Option<Vec<GeminiPartOut>>,
}

#[derive(Deserialize)]
struct GeminiPartOut {
    text: Option<String>,
}

/// Strips internal model reasoning/scratchpad blocks (e.g. DeepSeek R1 <think>...</think> or Claude <thinking>...</thinking>)
pub fn strip_reasoning_tags(text: &str) -> String {
    let re_think = regex::Regex::new(r"(?s)<think>.*?</think>").unwrap();
    let cleaned = re_think.replace_all(text, "").to_string();
    let re_thinking = regex::Regex::new(r"(?s)<thinking>.*?</thinking>").unwrap();
    let cleaned = re_thinking.replace_all(&cleaned, "").to_string();
    // Some servers leave out the opening tag
    let cleaned = cleaned.rsplit("</think>").next().unwrap_or_default();
    cleaned.trim().to_string()
}

const CUT_OFF: &str = "The reply was cut off";

/// Room for the whole text again, and for models that think before they answer
fn reply_limit(prompt: &str) -> u32 {
    (2048 + prompt.len() as u32).min(8192)
}

/// The part of a provider's error worth showing, without the raw JSON
fn error_message(body: &str) -> String {
    let parsed: Option<serde_json::Value> = serde_json::from_str(body).ok();
    let message = parsed.as_ref().and_then(|v| {
        let v = v.get(0).unwrap_or(v);
        v.pointer("/error/message").or(v.get("message")).or(v.get("detail")).or(v.get("error")).and_then(|m| m.as_str())
    });
    message.unwrap_or(body).trim().chars().take(200).collect()
}

/// OpenAI's o-series and GPT-5 or newer
fn is_openai_reasoning(model: &str) -> bool {
    let name = model.strip_prefix("openai/").unwrap_or(model);
    let mut rest = name.chars();
    match rest.next() {
        Some('o') => rest.next().is_some_and(|c| c.is_ascii_digit()),
        _ => name
            .strip_prefix("gpt-")
            .and_then(|v| v.split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|v| v >= 5),
    }
}

/// Model names from a provider's list, without the ones that cannot write text
fn text_models(json: &serde_json::Value) -> Vec<String> {
    const OTHER: &[&str] = &[
        "embed", "whisper", "tts", "audio", "image", "dall-e", "moderation", "guard", "rerank", "realtime", "transcribe",
        "sora", "video", "ocr", "safety", "topic-control", "retriever", "reward", "parse", "veo", "imagen", "lyria",
    ];
    let list = ["data", "models"].iter().find_map(|k| json.get(k)).unwrap_or(json);
    let mut names: Vec<String> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            m.get("supportedGenerationMethods")
                .and_then(|v| v.as_array())
                .is_none_or(|v| v.iter().any(|x| x == "generateContent"))
        })
        .filter_map(|m| m.get("id").or(m.get("name")).and_then(|v| v.as_str()))
        .map(|n| n.trim_start_matches("models/").to_string())
        .filter(|n| !OTHER.iter().any(|o| n.to_lowercase().contains(o)))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Keeps the wanted model if the provider still offers it, or picks the closest small, fast one.
pub fn choose_model(wanted: &str, offered: &[String]) -> String {
    if offered.is_empty() || offered.iter().any(|m| m == wanted) {
        return wanted.to_string();
    }
    for hint in ["luna", "flash-lite", "haiku", "small", "instant", "nano", "mini", "flash", "lightning", "8b", "12b", "instruct", "chat"] {
        if let Some(found) = offered.iter().rev().find(|m| m.to_lowercase().split(['-', '/', '.', '_', ':']).collect::<Vec<_>>().join("-").contains(hint)) {
            return found.clone();
        }
    }
    offered[0].clone()
}

pub struct CloudAIClient;

impl CloudAIClient {
    fn build_client(timeout_secs: u64) -> Result<Client, String> {
        Client::builder()
            .timeout(Duration::from_secs(timeout_secs))
            .build()
            .map_err(|e| format!("Failed to build HTTPS client: {}", e))
    }

    /// One client for all text requests, so an open connection is used again
    fn shared_client() -> Result<Client, String> {
        static CLIENT: std::sync::OnceLock<Client> = std::sync::OnceLock::new();
        if let Some(client) = CLIENT.get() {
            return Ok(client.clone());
        }
        let client = Self::build_client(60)?;
        Ok(CLIENT.get_or_init(|| client).clone())
    }

    /// Opens the connection while the user is still speaking. Sends no key and no text.
    pub async fn warm_up(provider_id: &str, custom_endpoint: Option<&str>) {
        let endpoint = custom_endpoint.map(str::to_string).unwrap_or_else(|| Self::default_endpoint(provider_id));
        if let (Ok(client), Ok(mut url)) = (Self::shared_client(), reqwest::Url::parse(&endpoint)) {
            url.set_path("/");
            if let Ok(resp) = client.head(url).timeout(Duration::from_secs(5)).send().await {
                let _ = resp.bytes().await;
            }
        }
    }

    /// Dispatches prompt to the specified authorized cloud AI provider
    pub async fn complete(
        provider_id: &str,
        api_key: &str,
        model: &str,
        prompt: &str,
        system_prompt: Option<&str>,
        custom_endpoint: Option<&str>,
        temperature: f32,
    ) -> Result<String, String> {
        let clean_key = api_key.trim();
        if clean_key.is_empty() {
            return Err(format!("No API key configured for {}", provider_id));
        }

        let client = Self::shared_client()?;

        match provider_id.to_lowercase().as_str() {
            "anthropic" => {
                let url = "https://api.anthropic.com/v1/messages";
                let req = AnthropicReq {
                    // Claude 3 models are retired, so settings saved with one move to the current default
                    model: if model.is_empty() || model.starts_with("claude-3") {
                        "claude-haiku-5-5".to_string()
                    } else {
                        model.to_string()
                    },
                    max_tokens: reply_limit(prompt),
                    system: system_prompt.map(|s| s.to_string()),
                    messages: vec![AnthropicMsg {
                        role: "user".to_string(),
                        content: prompt.to_string(),
                    }],
                };

                let resp = client
                    .post(url)
                    .header("x-api-key", clean_key)
                    .header("anthropic-version", "2023-06-01")
                    .json(&req)
                    .send()
                    .await
                    .map_err(|e| format!("Anthropic request failed: {}", e))?;

                if !resp.status().is_success() {
                    let status = resp.status();
                    let err = resp.text().await.unwrap_or_default();
                    return Err(format!("Anthropic API error ({}): {}", status, error_message(&err)));
                }

                let parsed: AnthropicResp = resp.json().await.map_err(|e| format!("Anthropic parse error: {}", e))?;
                if parsed.stop_reason.as_deref() == Some("max_tokens") {
                    return Err(CUT_OFF.to_string());
                }
                let text = parsed.content.into_iter().filter_map(|b| b.text).collect::<Vec<_>>().join("");
                Ok(strip_reasoning_tags(&text))
            }

            "gemini" => {
                let m = if model.is_empty() { "gemini-3.5-flash-lite" } else { model };
                let url = format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
                    m
                );

                let full_prompt = if let Some(sys) = system_prompt {
                    format!("{}\n\n{}", sys, prompt)
                } else {
                    prompt.to_string()
                };

                let req = GeminiReq {
                    contents: vec![GeminiContent {
                        parts: vec![GeminiPart { text: full_prompt }],
                    }],
                    generation_config: GeminiGenConfig { temperature },
                };

                let resp = client
                    .post(&url)
                    .header("x-goog-api-key", clean_key)
                    .json(&req)
                    .send()
                    .await
                    .map_err(|e| format!("Gemini request failed: {}", e))?;

                if !resp.status().is_success() {
                    let status = resp.status();
                    let err = resp.text().await.unwrap_or_default();
                    return Err(format!("Gemini API error ({}): {}", status, error_message(&err)));
                }

                let parsed: GeminiResp = resp.json().await.map_err(|e| format!("Gemini parse error: {}", e))?;
                let candidate = parsed.candidates.and_then(|c| c.into_iter().next());
                if candidate.as_ref().and_then(|c| c.finish_reason.as_deref()) == Some("MAX_TOKENS") {
                    return Err(CUT_OFF.to_string());
                }
                let text = candidate
                    .and_then(|c| c.content)
                    .and_then(|c| c.parts)
                    .map(|parts| parts.into_iter().filter_map(|p| p.text).collect::<String>())
                    .unwrap_or_default();

                Ok(strip_reasoning_tags(&text))
            }

            // OpenAI and standard OpenAI-compatible endpoints: DeepSeek, Groq, OpenRouter, Mistral, Together, Fireworks, Custom
            _ => {
                let endpoint = if let Some(cust) = custom_endpoint {
                    if !cust.trim().is_empty() { cust.trim().to_string() } else { Self::default_endpoint(provider_id) }
                } else {
                    Self::default_endpoint(provider_id)
                };

                let mut messages = Vec::new();
                if let Some(sys) = system_prompt {
                    messages.push(ChatCompletionMessage {
                        role: "system".to_string(),
                        content: sys.to_string(),
                    });
                }
                messages.push(ChatCompletionMessage {
                    role: "user".to_string(),
                    content: prompt.to_string(),
                });

                let resolved_model = if model.is_empty() {
                    Self::default_model(provider_id)
                } else {
                    model.to_string()
                };

                let limit = reply_limit(prompt);
                let mut body = serde_json::json!({ "model": resolved_model, "messages": messages });
                if is_openai_reasoning(&resolved_model) {
                    // These models refuse a temperature, and editing text needs little thinking
                    body["max_completion_tokens"] = limit.into();
                    body["reasoning_effort"] = "low".into();
                } else {
                    body["temperature"] = temperature.into();
                    body["max_tokens"] = limit.into();
                }

                let send = |body: serde_json::Value| {
                    let mut request = client.post(&endpoint).header("Authorization", format!("Bearer {}", clean_key)).json(&body);
                    if provider_id == "openrouter" {
                        request = request.header("X-Title", "AMIYO FLOW");
                    }
                    request.send()
                };

                let mut resp = send(body).await.map_err(|e| format!("Cloud request failed: {}", e))?;
                if matches!(resp.status().as_u16(), 400 | 422) {
                    // Some models refuse optional settings, so ask once more with only the essentials
                    resp = send(serde_json::json!({ "model": resolved_model, "messages": messages }))
                        .await
                        .map_err(|e| format!("Cloud request failed: {}", e))?;
                }

                if !resp.status().is_success() {
                    let status = resp.status();
                    let err = resp.text().await.unwrap_or_default();
                    return Err(format!("{} API error ({}): {}", provider_id, status, error_message(&err)));
                }

                let parsed: ChatCompletionResponse = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;
                let choice = parsed.choices.into_iter().next();
                if choice.as_ref().and_then(|c| c.finish_reason.as_deref()) == Some("length") {
                    return Err(CUT_OFF.to_string());
                }
                let text = choice.and_then(|c| c.message.content).unwrap_or_default();

                Ok(strip_reasoning_tags(&text))
            }
        }
    }

    fn default_endpoint(provider: &str) -> String {
        Self::meta(provider).map(|p| p.endpoint).unwrap_or_default()
    }

    pub fn default_model(provider: &str) -> String {
        Self::meta(provider).map(|p| p.default_model).unwrap_or_else(|| "default".to_string())
    }

    fn meta(provider: &str) -> Option<CloudProviderMeta> {
        list_supported_cloud_providers().into_iter().find(|p| p.id.eq_ignore_ascii_case(provider))
    }

    /// Asks the provider which text models this key can use right now
    pub async fn list_models(provider_id: &str, api_key: &str, custom_endpoint: Option<&str>) -> Result<Vec<String>, String> {
        let endpoint = custom_endpoint
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| Self::default_endpoint(provider_id));
        let client = Self::build_client(12)?;
        let request = match provider_id {
            "anthropic" => client
                .get("https://api.anthropic.com/v1/models?limit=100")
                .header("x-api-key", api_key.trim())
                .header("anthropic-version", "2023-06-01"),
            "gemini" => client.get(format!("{}?pageSize=200", endpoint)).header("x-goog-api-key", api_key.trim()),
            _ => {
                let base = endpoint.trim_end_matches('/').trim_end_matches("/chat/completions").to_string();
                client.get(format!("{}/models", base)).bearer_auth(api_key.trim())
            }
        };
        let resp = request.send().await.map_err(|e| format!("Could not load the models: {}", e))?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!("Could not load the models ({}): {}", status, error_message(&body)));
        }
        let json: serde_json::Value = serde_json::from_str(&body).map_err(|e| format!("Could not read the models: {}", e))?;
        Ok(text_models(&json))
    }

    /// Tests connection and authentication with the given provider and selected model
    pub async fn test_connection(
        provider_id: &str,
        api_key: &str,
        model: Option<&str>,
        custom_endpoint: Option<&str>,
    ) -> Result<String, String> {
        let test_model = model.unwrap_or("");
        let start = std::time::Instant::now();
        let request = Self::complete(
            provider_id,
            api_key,
            test_model,
            "Respond with 'OK'",
            Some("You are an automated connectivity verification agent. Return ONLY 'OK'."),
            custom_endpoint,
            0.0,
        );
        tokio::time::timeout(Duration::from_secs(25), request)
            .await
            .map_err(|_| "No reply within 25 seconds".to_string())??;
        let latency = start.elapsed().as_millis();
        let resolved_model = if test_model.is_empty() {
            Self::default_model(provider_id)
        } else {
            test_model.to_string()
        };
        Ok(format!("Connected to {} ({}) in {}ms", provider_id.to_uppercase(), resolved_model, latency))
    }

    /// Transcribes audio using cloud Whisper API (e.g. Groq Whisper Large V3 or OpenAI Whisper-1)
    pub async fn transcribe_audio(
        provider_id: &str,
        api_key: &str,
        wav_bytes: Vec<u8>,
        language: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<String, String> {
        let clean_key = api_key.trim();
        if clean_key.is_empty() {
            return Err("Missing API key for cloud audio transcription".to_string());
        }

        let (url, model) = match provider_id.to_lowercase().as_str() {
            "groq" => (
                "https://api.groq.com/openai/v1/audio/transcriptions",
                "whisper-large-v3-turbo",
            ),
            "openai" => (
                "https://api.openai.com/v1/audio/transcriptions",
                "whisper-1",
            ),
            _ => (
                "https://api.groq.com/openai/v1/audio/transcriptions",
                "whisper-large-v3-turbo",
            ),
        };

        let client = Self::build_client(30)?;

        let part = reqwest::multipart::Part::bytes(wav_bytes)
            .file_name("dictation.wav")
            .mime_str("audio/wav")
            .map_err(|e| format!("Mime error: {}", e))?;

        let mut form = reqwest::multipart::Form::new()
            .part("file", part)
            .text("model", model.to_string())
            .text("response_format", "json".to_string());

        if let Some(lang) = language {
            if lang != "auto" && !lang.is_empty() {
                form = form.text("language", lang.to_string());
            }
        }
        if let Some(p) = prompt {
            if !p.is_empty() {
                form = form.text("prompt", p.to_string());
            }
        }

        let res = client
            .post(url)
            .bearer_auth(clean_key)
            .multipart(form)
            .send()
            .await
            .map_err(|e| format!("Audio transcription request failed: {}", e))?;

        if !res.status().is_success() {
            let status = res.status();
            let err_body = res.text().await.unwrap_or_default();
            return Err(format!("Cloud transcription failed ({}): {}", status, err_body));
        }

        #[derive(Deserialize)]
        struct TranscriptionResp {
            text: Option<String>,
        }

        let body: TranscriptionResp = res
            .json()
            .await
            .map_err(|e| format!("Failed to parse transcription response: {}", e))?;

        Ok(body.text.unwrap_or_default().trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_reasoning_tags() {
        let input = "<think>\nThinking about grammar...\nFixing comma.\n</think>Hello world, this is a test.";
        let cleaned = strip_reasoning_tags(input);
        assert_eq!(cleaned, "Hello world, this is a test.");

        let input_thinking = "<thinking>Analyze punctuation</thinking>Deployment succeeded.";
        let cleaned2 = strip_reasoning_tags(input_thinking);
        assert_eq!(cleaned2, "Deployment succeeded.");

        let regular = "Regular output without thinking tags.";
        assert_eq!(strip_reasoning_tags(regular), regular);
        assert_eq!(strip_reasoning_tags("Some thinking</think>Done."), "Done.");
    }

    #[test]
    fn model_lists_keep_only_text_models() {
        let openai = serde_json::json!({"data": [{"id": "gpt-6-luna"}, {"id": "whisper-1"}, {"id": "text-embedding-3-small"}]});
        assert_eq!(text_models(&openai), ["gpt-6-luna"]);
        let gemini = serde_json::json!({"models": [
            {"name": "models/gemini-3.5-flash-lite", "supportedGenerationMethods": ["generateContent"]},
            {"name": "models/aqa", "supportedGenerationMethods": ["generateAnswer"]}]});
        assert_eq!(text_models(&gemini), ["gemini-3.5-flash-lite"]);
        assert_eq!(text_models(&serde_json::json!([{"id": "meta/llama"}])), ["meta/llama"]);
    }

    #[test]
    fn retired_models_are_replaced() {
        let offered: Vec<String> = ["big-pro", "new-flash-lite", "other"].map(String::from).to_vec();
        assert_eq!(choose_model("big-pro", &offered), "big-pro");
        assert_eq!(choose_model("gone", &offered), "new-flash-lite");
        assert_eq!(choose_model("kept", &[]), "kept");
    }

    #[test]
    fn newer_openai_models_are_recognised() {
        for m in ["o3-mini", "gpt-5-mini", "gpt-6.1-terra", "openai/gpt-6-luna"] {
            assert!(is_openai_reasoning(m), "{m}");
        }
        for m in ["gpt-4.1-nano", "gpt-4o", "openai/gpt-oss-20b", "qwen/qwen4", "open-mistral"] {
            assert!(!is_openai_reasoning(m), "{m}");
        }
    }

    #[test]
    fn errors_are_readable() {
        assert_eq!(error_message(r#"{"error":{"message":"Bad key"}}"#), "Bad key");
        assert_eq!(error_message(r#"{"status":401,"detail":"Not allowed"}"#), "Not allowed");
        assert_eq!(error_message("plain"), "plain");
    }
}
