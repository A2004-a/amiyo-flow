// Intelligent AI Routing Engine
// Enforces user-controlled routing across Local AI (Ollama), Cloud AI, and Hybrid modes.
// Strictly blocks unauthorized cloud calls and records all routing decisions in the audit log.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "PascalCase")]
pub enum AiOperatingMode {
    #[serde(alias = "local")]
    #[default]
    Local,
    #[serde(alias = "cloud")]
    Cloud,
    #[serde(alias = "hybrid")]
    Hybrid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRoutingRule {
    pub engine_type: String, // "local" or "cloud"
    pub provider_id: String, // "ollama", "openai", "deepseek", "groq", "anthropic", etc.
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiRouterConfig {
    pub mode: AiOperatingMode,
    pub default_local_model: String,
    pub default_cloud_provider: String,
    pub default_cloud_model: String,
    pub ollama_endpoint: String,
    pub custom_endpoint: Option<String>,
    pub task_rules: HashMap<String, TaskRoutingRule>,
    pub allow_cloud_fallback: bool,
    /// Speech stays on this computer, and the text is improved by the default cloud provider.
    #[serde(default)]
    pub improve_text: bool,
}

impl Default for AiRouterConfig {
    fn default() -> Self {
        let mut rules = HashMap::new();
        rules.insert(
            "dictation".to_string(),
            TaskRoutingRule {
                engine_type: "local".to_string(),
                provider_id: "ollama".to_string(),
                model: "smollm2:360m".to_string(),
            },
        );
        rules.insert(
            "academic".to_string(),
            TaskRoutingRule {
                engine_type: "cloud".to_string(),
                provider_id: "openai".to_string(),
                model: "gpt-4o-mini".to_string(),
            },
        );
        rules.insert(
            "developer".to_string(),
            TaskRoutingRule {
                engine_type: "cloud".to_string(),
                provider_id: "deepseek".to_string(),
                model: "deepseek-chat".to_string(),
            },
        );

        Self {
            mode: AiOperatingMode::Local,
            default_local_model: "heuristic-rule-engine".to_string(),
            default_cloud_provider: "openai".to_string(),
            default_cloud_model: "gpt-4o-mini".to_string(),
            ollama_endpoint: "http://localhost:11434".to_string(),
            custom_endpoint: None,
            task_rules: rules,
            allow_cloud_fallback: false, // Strictly false by default
            improve_text: false,         // Turned on by the user, by adding an API key
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteDecision {
    pub engine_type: String, // "local" or "cloud"
    pub provider_id: String,
    pub model: String,
    pub is_local: bool,
    pub reason: String,
}

pub struct AiRouter;

impl AiRouter {
    /// Resolves the exact engine, provider, and model for a given task according to user rules.
    pub fn resolve_route(config: &AiRouterConfig, task_type: &str) -> RouteDecision {
        match config.mode {
            AiOperatingMode::Local if config.improve_text => RouteDecision {
                engine_type: "cloud".to_string(),
                provider_id: config.default_cloud_provider.clone(),
                model: config.default_cloud_model.clone(),
                is_local: false,
                reason: "Local speech, with text improved by the chosen AI provider".to_string(),
            },

            AiOperatingMode::Local => RouteDecision {
                engine_type: "local".to_string(),
                provider_id: "ollama".to_string(),
                model: config.default_local_model.clone(),
                is_local: true,
                reason: "Enforced by Local AI Mode (Zero Cloud Transmission)".to_string(),
            },

            AiOperatingMode::Cloud => RouteDecision {
                engine_type: "cloud".to_string(),
                provider_id: config.default_cloud_provider.clone(),
                model: config.default_cloud_model.clone(),
                is_local: false,
                reason: "Enforced by Cloud AI Mode".to_string(),
            },

            AiOperatingMode::Hybrid => {
                let clean_task = task_type.trim().to_lowercase();
                let matched_rule = config.task_rules.get(&clean_task).or_else(|| {
                    const DICTATION_STYLES: &[&str] = &[
                        "professional", "business", "casual", "general", "grammar",
                        "email", "bullet points", "list", "ai prompt", "raw",
                    ];
                    if DICTATION_STYLES.contains(&clean_task.as_str()) {
                        config
                            .task_rules
                            .get("dictation")
                            .or_else(|| config.task_rules.get("grammar"))
                    } else {
                        None
                    }
                });

                if let Some(rule) = matched_rule {
                    let is_local = rule.engine_type.eq_ignore_ascii_case("local")
                        || rule.provider_id.eq_ignore_ascii_case("heuristic");
                    let resolved_provider = if rule.provider_id.eq_ignore_ascii_case("heuristic") {
                        "ollama".to_string()
                    } else {
                        rule.provider_id.clone()
                    };
                    let resolved_model = if rule.provider_id.eq_ignore_ascii_case("heuristic") {
                        "heuristic-rule-engine".to_string()
                    } else {
                        rule.model.clone()
                    };
                    RouteDecision {
                        engine_type: if is_local { "local".to_string() } else { "cloud".to_string() },
                        provider_id: resolved_provider,
                        model: resolved_model,
                        is_local,
                        reason: format!("User-defined task rule for '{}'", task_type),
                    }
                } else {
                    // Fall back to default local model in Hybrid mode to preserve privacy
                    RouteDecision {
                        engine_type: "local".to_string(),
                        provider_id: "ollama".to_string(),
                        model: config.default_local_model.clone(),
                        is_local: true,
                        reason: "Default hybrid baseline (Local Privacy First)".to_string(),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_router_local_mode_enforces_local() {
        let config = AiRouterConfig {
            mode: AiOperatingMode::Local,
            ..Default::default()
        };

        let route = AiRouter::resolve_route(&config, "academic");
        assert!(route.is_local);
        assert_eq!(route.engine_type, "local");
    }

    #[test]
    fn test_router_cloud_mode_enforces_cloud() {
        let config = AiRouterConfig {
            mode: AiOperatingMode::Cloud,
            default_cloud_provider: "deepseek".to_string(),
            default_cloud_model: "deepseek-chat".to_string(),
            ..Default::default()
        };

        let route = AiRouter::resolve_route(&config, "general");
        assert!(!route.is_local);
        assert_eq!(route.provider_id, "deepseek");
    }

    #[test]
    fn test_router_hybrid_mode_routes_by_task() {
        let config = AiRouterConfig {
            mode: AiOperatingMode::Hybrid,
            ..Default::default()
        };

        let grammar_route = AiRouter::resolve_route(&config, "grammar");
        assert!(grammar_route.is_local);
        assert_eq!(grammar_route.provider_id, "ollama");

        let dev_route = AiRouter::resolve_route(&config, "developer");
        assert!(!dev_route.is_local);
        assert_eq!(dev_route.provider_id, "deepseek");
    }
}
