//! Provider presets: pre-configured templates where the user only supplies
//! the API key (cc-switch parity).
//!
//! Data is ported from cc-switch's `src/config/*ProviderPresets.ts` — the
//! real base URLs and model ids vendors expect. Affiliate codes are stripped
//! from URLs; we keep the plain vendor sites.

use serde_json::{Map, Value};

use crate::tools::ToolId;

/// A preset provider template.
#[derive(Debug, Clone)]
pub struct ProviderPreset {
    pub name: &'static str,
    pub category: &'static str,
    /// Vendor website (affiliate codes stripped).
    pub website_url: &'static str,
    /// Which env field the user's key goes into (Claude presets).
    pub api_key_field: &'static str,
    /// Pre-built settings_config JSON for the tool.
    pub settings: Value,
    /// Extra key->value env entries applied over `settings` on select.
    pub extra_env: &'static [(&'static str, &'static str)],
}

impl ProviderPreset {
    /// Build the final settings JSON with the user's key injected.
    pub fn settings_with_key(&self, api_key: &str) -> Value {
        let mut out = self.settings.clone();
        if self.api_key_field.is_empty() {
            return out;
        }
        // Claude/Gemini presets inject into env.
        if let Some(env) = out.get_mut("env").and_then(Value::as_object_mut) {
            env.insert(
                self.api_key_field.to_string(),
                Value::String(api_key.to_string()),
            );
            for (k, v) in self.extra_env {
                env.insert(k.to_string(), Value::String(v.to_string()));
            }
            return out;
        }
        // Codex presets carry a TOML document. Replace the placeholder key,
        // or append api_key to the selected provider table.
        if let Some(toml) = out.get("toml").and_then(Value::as_str) {
            let mut text = toml.to_string();
            if text.contains("api_key = \"\"") {
                text = text.replace("api_key = \"\"", &format!("api_key = \"{api_key}\""));
            } else if !api_key.is_empty() {
                text.push_str(&format!("api_key = \"{api_key}\"\n"));
            }
            if let Some(obj) = out.as_object_mut() {
                obj.insert("toml".into(), Value::String(text));
            }
        }
        out
    }
}

/// Build `{ "env": { ... } }` for Claude-style presets.
fn s(env_pairs: &[(&str, &str)]) -> Value {
    let mut env = Map::new();
    for (k, v) in env_pairs {
        env.insert(k.to_string(), Value::String(v.to_string()));
    }
    serde_json::json!({ "env": Value::Object(env) })
}

/// Claude Code presets (cc-switch parity, top vendors).
pub fn claude_code_presets() -> Vec<ProviderPreset> {
    vec![
        ProviderPreset {
            name: "Claude 官方",
            category: "official",
            website_url: "https://claude.ai",
            api_key_field: "",
            settings: s(&[]),
            extra_env: &[],
        },
        ProviderPreset {
            name: "Kimi (Moonshot)",
            category: "custom",
            website_url: "https://platform.moonshot.cn",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[("ANTHROPIC_BASE_URL", "https://api.moonshot.cn/anthropic")]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "kimi-k2.7-code"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "kimi-k2.7-code"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "kimi-k2.7-code"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "kimi-k2.7-code"),
            ],
        },
        ProviderPreset {
            name: "Kimi For Coding",
            category: "custom",
            website_url: "https://www.kimi.com/code/",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[("ANTHROPIC_BASE_URL", "https://api.kimi.com/coding/")]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "kimi-for-coding"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "kimi-for-coding"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "kimi-for-coding"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "kimi-for-coding"),
                ("CLAUDE_CODE_MAX_CONTEXT_TOKENS", "262144"),
                ("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "262144"),
            ],
        },
        ProviderPreset {
            name: "PackyCode",
            category: "custom",
            website_url: "https://www.packyapi.ai",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[("ANTHROPIC_BASE_URL", "https://www.packyapi.ai")]),
            extra_env: &[],
        },
        ProviderPreset {
            name: "AnyRouter",
            category: "custom",
            website_url: "https://anyrouter.top",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[("ANTHROPIC_BASE_URL", "https://anyrouter.top")]),
            extra_env: &[],
        },
        ProviderPreset {
            name: "AgentRouter",
            category: "custom",
            website_url: "https://agentrouter.org",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[("ANTHROPIC_BASE_URL", "https://agentrouter.org")]),
            extra_env: &[],
        },
        ProviderPreset {
            name: "DeepSeek",
            category: "custom",
            website_url: "https://platform.deepseek.com",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[("ANTHROPIC_BASE_URL", "https://api.deepseek.com/anthropic")]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "deepseek-v4-pro"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "deepseek-v4-flash"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "deepseek-v4-pro"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "deepseek-v4-pro"),
            ],
        },
        ProviderPreset {
            name: "智谱 GLM",
            category: "custom",
            website_url: "https://open.bigmodel.cn",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[(
                "ANTHROPIC_BASE_URL",
                "https://open.bigmodel.cn/api/anthropic",
            )]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "glm-4.7"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "glm-4.7-flash"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "glm-4.7"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "glm-4.7"),
            ],
        },
        ProviderPreset {
            name: "智谱 Z.AI (国际版)",
            category: "custom",
            website_url: "https://z.ai",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[("ANTHROPIC_BASE_URL", "https://api.z.ai/api/anthropic")]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "glm-4.7"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "glm-4.7-flash"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "glm-4.7"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "glm-4.7"),
            ],
        },
        ProviderPreset {
            name: "百炼 (Qwen)",
            category: "custom",
            website_url: "https://www.aliyun.com/product/bailian",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[(
                "ANTHROPIC_BASE_URL",
                "https://dashscope.aliyuncs.com/api/v2/anthropic",
            )]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "qwen3-coder-plus"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "qwen3-coder-flash"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "qwen3-coder-plus"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "qwen3-coder-plus"),
            ],
        },
        ProviderPreset {
            name: "火山引擎 Agent Plan",
            category: "subscription",
            website_url: "https://www.volcengine.com/product/ark",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[(
                "ANTHROPIC_BASE_URL",
                "https://ark.cn-beijing.volces.com/api/plan",
            )]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "ark-code-latest"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "ark-code-latest"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "ark-code-latest"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "ark-code-latest"),
            ],
        },
        ProviderPreset {
            name: "火山引擎 Coding Plan",
            category: "subscription",
            website_url: "https://www.volcengine.com/product/ark",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[(
                "ANTHROPIC_BASE_URL",
                "https://ark.cn-beijing.volces.com/api/coding",
            )]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "ark-code-latest"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "ark-code-latest"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "ark-code-latest"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "ark-code-latest"),
            ],
        },
        ProviderPreset {
            name: "豆包 Seed",
            category: "custom",
            website_url: "https://console.volcengine.com/ark",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[
                (
                    "ANTHROPIC_BASE_URL",
                    "https://ark.cn-beijing.volces.com/api/compatible",
                ),
                ("API_TIMEOUT_MS", "3000000"),
            ]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "doubao-seed-2-1-pro-260628"),
                (
                    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                    "doubao-seed-2-1-pro-260628",
                ),
                (
                    "ANTHROPIC_DEFAULT_SONNET_MODEL",
                    "doubao-seed-2-1-pro-260628",
                ),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "doubao-seed-2-1-pro-260628"),
            ],
        },
        ProviderPreset {
            name: "SiliconFlow 硅基流动",
            category: "custom",
            website_url: "https://siliconflow.cn",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[("ANTHROPIC_BASE_URL", "https://api.siliconflow.cn")]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "Pro/MiniMaxAI/MiniMax-M2.5"),
                (
                    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                    "Pro/MiniMaxAI/MiniMax-M2.5",
                ),
                (
                    "ANTHROPIC_DEFAULT_SONNET_MODEL",
                    "Pro/MiniMaxAI/MiniMax-M2.5",
                ),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "Pro/MiniMaxAI/MiniMax-M2.5"),
            ],
        },
        ProviderPreset {
            name: "MiniMax",
            category: "custom",
            website_url: "https://platform.minimaxi.com",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[("ANTHROPIC_BASE_URL", "https://api.minimaxi.com/anthropic")]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "MiniMax-M2.5"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "MiniMax-M2.5"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "MiniMax-M2.5"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "MiniMax-M2.5"),
            ],
        },
        ProviderPreset {
            name: "OpenRouter",
            category: "custom",
            website_url: "https://openrouter.ai",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[("ANTHROPIC_BASE_URL", "https://openrouter.ai/api")]),
            extra_env: &[],
        },
        ProviderPreset {
            name: "ModelScope 魔搭",
            category: "custom",
            website_url: "https://modelscope.cn",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[(
                "ANTHROPIC_BASE_URL",
                "https://api-inference.modelscope.cn/v1/anthropic",
            )]),
            extra_env: &[],
        },
        ProviderPreset {
            name: "OpenCode Go",
            category: "custom",
            website_url: "https://opencode.ai/go",
            // Go gateway only accepts x-api-key — must use ANTHROPIC_API_KEY
            api_key_field: "ANTHROPIC_API_KEY",
            settings: s(&[("ANTHROPIC_BASE_URL", "https://opencode.ai/zen/go")]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "deepseek-v4-flash"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "deepseek-v4-flash"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "deepseek-v4-flash"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "deepseek-v4-flash"),
            ],
        },
        ProviderPreset {
            name: "Tencent Token Plan",
            category: "subscription",
            website_url: "https://cloud.tencent.com/product/tokenhub",
            api_key_field: "ANTHROPIC_AUTH_TOKEN",
            settings: s(&[(
                "ANTHROPIC_BASE_URL",
                "https://api.lkeap.cloud.tencent.com/plan/anthropic",
            )]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "tc-code-latest"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "tc-code-latest"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "tc-code-latest"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "tc-code-latest"),
            ],
        },
        ProviderPreset {
            name: "Gemini Native",
            category: "custom",
            website_url: "https://ai.google.dev/gemini-api",
            api_key_field: "ANTHROPIC_API_KEY",
            settings: s(&[(
                "ANTHROPIC_BASE_URL",
                "https://generativelanguage.googleapis.com",
            )]),
            extra_env: &[
                ("ANTHROPIC_MODEL", "gemini-3.6-flash"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "gemini-3.6-flash"),
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "gemini-3.6-flash"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "gemini-3.6-flash"),
            ],
        },
    ]
}

/// Codex presets (cc-switch parity).
pub fn codex_presets() -> Vec<ProviderPreset> {
    vec![
        ProviderPreset {
            name: "OpenAI 官方",
            category: "official",
            website_url: "https://platform.openai.com",
            api_key_field: "OPENAI_API_KEY",
            settings: serde_json::json!({
                "toml": ""
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "AnyRouter",
            category: "custom",
            website_url: "https://anyrouter.top",
            api_key_field: "OPENAI_API_KEY",
            settings: serde_json::json!({
                "toml": "model_provider = \"anyrouter\"\n\n[model_providers.anyrouter]\nname = \"AnyRouter\"\nbase_url = \"https://anyrouter.top/v1\"\nwire_api = \"responses\"\napi_key = \"\"\n"
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "AgentRouter",
            category: "custom",
            website_url: "https://agentrouter.org",
            api_key_field: "OPENAI_API_KEY",
            settings: serde_json::json!({
                "toml": "model_provider = \"agentrouter\"\n\n[model_providers.agentrouter]\nname = \"AgentRouter\"\nbase_url = \"https://agentrouter.org/v1\"\nwire_api = \"responses\"\napi_key = \"\"\n"
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "PackyCode",
            category: "custom",
            website_url: "https://www.packyapi.ai",
            api_key_field: "OPENAI_API_KEY",
            settings: serde_json::json!({
                "toml": "model_provider = \"packycode\"\n\n[model_providers.packycode]\nname = \"PackyCode\"\nbase_url = \"https://www.packyapi.ai/v1\"\nwire_api = \"chat\"\napi_key = \"\"\n"
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "AiHubMix",
            category: "custom",
            website_url: "https://aihubmix.com",
            api_key_field: "OPENAI_API_KEY",
            settings: serde_json::json!({
                "toml": "model_provider = \"aihubmix\"\n\n[model_providers.aihubmix]\nname = \"AiHubMix\"\nbase_url = \"https://aihubmix.com/v1\"\nwire_api = \"chat\"\napi_key = \"\"\n"
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "DeepSeek",
            category: "custom",
            website_url: "https://platform.deepseek.com",
            api_key_field: "OPENAI_API_KEY",
            settings: serde_json::json!({
                "toml": "model_provider = \"deepseek\"\nmodel = \"deepseek-chat\"\n\n[model_providers.deepseek]\nname = \"DeepSeek\"\nbase_url = \"https://api.deepseek.com/v1\"\nwire_api = \"chat\"\napi_key = \"\"\n"
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "智谱 GLM",
            category: "custom",
            website_url: "https://open.bigmodel.cn",
            api_key_field: "OPENAI_API_KEY",
            settings: serde_json::json!({
                "toml": "model_provider = \"zhipu\"\nmodel = \"glm-4.7\"\n\n[model_providers.zhipu]\nname = \"Zhipu\"\nbase_url = \"https://open.bigmodel.cn/api/coding/paas/v4\"\nwire_api = \"chat\"\napi_key = \"\"\n"
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "Kimi (Moonshot)",
            category: "custom",
            website_url: "https://platform.moonshot.cn",
            api_key_field: "OPENAI_API_KEY",
            settings: serde_json::json!({
                "toml": "model_provider = \"kimi\"\nmodel = \"kimi-k2.7\"\n\n[model_providers.kimi]\nname = \"Kimi\"\nbase_url = \"https://api.moonshot.cn/v1\"\nwire_api = \"chat\"\napi_key = \"\"\n"
            }),
            extra_env: &[],
        },
    ]
}

/// Pi / Oh My Pi presets (cc-switch parity).
pub fn pi_presets() -> Vec<ProviderPreset> {
    vec![
        ProviderPreset {
            name: "AnyRouter (Claude Code)",
            category: "custom",
            website_url: "https://anyrouter.top",
            api_key_field: "",
            settings: serde_json::json!({
                "_providerKey": "anyrouter-claude",
                "name": "AnyRouter (Claude Code)",
                "baseUrl": "https://anyrouter.top",
                "api": "anyrouter-claude",
                "apiKey": "",
                "models": []
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "AnyRouter (Codex)",
            category: "custom",
            website_url: "https://anyrouter.top",
            api_key_field: "",
            settings: serde_json::json!({
                "_providerKey": "anyrouter-codex",
                "name": "AnyRouter (Codex)",
                "baseUrl": "https://anyrouter.top/v1",
                "api": "anyrouter-codex",
                "apiKey": "",
                "models": []
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "AgentRouter (Claude Code)",
            category: "custom",
            website_url: "https://agentrouter.org",
            api_key_field: "",
            settings: serde_json::json!({
                "_providerKey": "agentrouter-claude",
                "name": "AgentRouter (Claude Code)",
                "baseUrl": "https://agentrouter.org",
                "api": "anthropic-messages",
                "apiKey": "",
                "headers": {
                    "User-Agent": "claude-cli/2.1.322 (external, cli)",
                    "anthropic-version": "2023-06-01"
                },
                "models": []
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "AgentRouter (Codex)",
            category: "custom",
            website_url: "https://agentrouter.org",
            api_key_field: "",
            settings: serde_json::json!({
                "_providerKey": "agentrouter-codex",
                "name": "AgentRouter (Codex)",
                "baseUrl": "https://agentrouter.org/v1",
                "api": "openai-responses",
                "apiKey": "",
                "headers": {
                    "User-Agent": "codex_exec/0.167.0 (Linux; x86_64) (codex_exec; 0.167.0)",
                    "originator": "codex_exec"
                },
                "models": []
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "DeepSeek (深度求索)",
            category: "custom",
            website_url: "https://platform.deepseek.com",
            api_key_field: "",
            settings: serde_json::json!({
                "name": "DeepSeek",
                "baseUrl": "https://api.deepseek.com/v1",
                "api": "openai-completions",
                "apiKey": "",
                "models": [
                    {
                        "id": "deepseek-chat",
                        "name": "DeepSeek V3",
                        "reasoning": false,
                        "input": ["text"],
                        "contextWindow": 65536,
                        "maxTokens": 8192
                    },
                    {
                        "id": "deepseek-reasoner",
                        "name": "DeepSeek R1",
                        "reasoning": true,
                        "input": ["text"],
                        "contextWindow": 65536,
                        "maxTokens": 8192
                    }
                ]
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "Kimi (Moonshot)",
            category: "custom",
            website_url: "https://platform.moonshot.cn",
            api_key_field: "",
            settings: serde_json::json!({
                "name": "Kimi",
                "baseUrl": "https://api.moonshot.cn/v1",
                "api": "openai-completions",
                "apiKey": "",
                "models": [
                    {
                        "id": "moonshot-v1-8k",
                        "name": "Moonshot v1 8K",
                        "reasoning": false,
                        "input": ["text"],
                        "contextWindow": 8192,
                        "maxTokens": 4096
                    },
                    {
                        "id": "moonshot-v1-32k",
                        "name": "Moonshot v1 32K",
                        "reasoning": false,
                        "input": ["text"],
                        "contextWindow": 32768,
                        "maxTokens": 4096
                    },
                    {
                        "id": "moonshot-v1-128k",
                        "name": "Moonshot v1 128K",
                        "reasoning": false,
                        "input": ["text"],
                        "contextWindow": 131072,
                        "maxTokens": 4096
                    }
                ]
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "智谱 GLM",
            category: "custom",
            website_url: "https://open.bigmodel.cn",
            api_key_field: "",
            settings: serde_json::json!({
                "name": "ZhiPu GLM",
                "baseUrl": "https://open.bigmodel.cn/api/paas/v4",
                "api": "openai-completions",
                "apiKey": "",
                "models": [
                    {
                        "id": "glm-4-plus",
                        "name": "GLM-4-Plus",
                        "reasoning": false,
                        "input": ["text"],
                        "contextWindow": 131072,
                        "maxTokens": 4096
                    },
                    {
                        "id": "glm-4-flash",
                        "name": "GLM-4-Flash",
                        "reasoning": false,
                        "input": ["text"],
                        "contextWindow": 131072,
                        "maxTokens": 4096
                    }
                ]
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "OpenAI 官方",
            category: "custom",
            website_url: "https://platform.openai.com",
            api_key_field: "",
            settings: serde_json::json!({
                "name": "OpenAI",
                "baseUrl": "https://api.openai.com/v1",
                "api": "openai-completions",
                "apiKey": "",
                "models": [
                    {
                        "id": "gpt-4o",
                        "name": "GPT-4o",
                        "reasoning": false,
                        "input": ["text", "image"],
                        "contextWindow": 128000,
                        "maxTokens": 4096
                    },
                    {
                        "id": "gpt-4o-mini",
                        "name": "GPT-4o mini",
                        "reasoning": false,
                        "input": ["text", "image"],
                        "contextWindow": 128000,
                        "maxTokens": 4096
                    },
                    {
                        "id": "o1-preview",
                        "name": "o1 Preview",
                        "reasoning": true,
                        "input": ["text"],
                        "contextWindow": 128000,
                        "maxTokens": 32768
                    }
                ]
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "Anthropic 官方",
            category: "custom",
            website_url: "https://console.anthropic.com",
            api_key_field: "",
            settings: serde_json::json!({
                "name": "Anthropic",
                "baseUrl": "https://api.anthropic.com",
                "api": "anthropic-messages",
                "apiKey": "",
                "models": [
                    {
                        "id": "claude-3-7-sonnet-20250219",
                        "name": "Claude 3.7 Sonnet",
                        "reasoning": true,
                        "input": ["text", "image"],
                        "contextWindow": 200000,
                        "maxTokens": 8192
                    },
                    {
                        "id": "claude-3-5-sonnet-20241022",
                        "name": "Claude 3.5 Sonnet",
                        "reasoning": false,
                        "input": ["text", "image"],
                        "contextWindow": 200000,
                        "maxTokens": 8192
                    },
                    {
                        "id": "claude-3-5-haiku-20241022",
                        "name": "Claude 3.5 Haiku",
                        "reasoning": false,
                        "input": ["text", "image"],
                        "contextWindow": 200000,
                        "maxTokens": 8192
                    }
                ]
            }),
            extra_env: &[],
        },
    ]
}

/// Curated MiniMax Code (`mcode`) presets aligned with cc-switch.
pub fn mcode_presets() -> Vec<ProviderPreset> {
    vec![
        ProviderPreset {
            name: "MiniMax (CN)",
            category: "custom",
            website_url: "https://platform.minimax.cn",
            api_key_field: "options.apiKey",
            settings: serde_json::json!({
                "api": "anthropic-messages",
                "options": {
                    "baseURL": "https://api.minimaxi.com/anthropic",
                    "apiKey": ""
                },
                "models": {
                    "MiniMax-M2": {"name": "MiniMax M2", "reasoning": true},
                    "MiniMax-M2.5": {"name": "MiniMax M2.5", "reasoning": true}
                }
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "MiniMax (Global)",
            category: "custom",
            website_url: "https://platform.minimax.io",
            api_key_field: "options.apiKey",
            settings: serde_json::json!({
                "api": "anthropic-messages",
                "options": {
                    "baseURL": "https://api.minimax.io/anthropic",
                    "apiKey": ""
                },
                "models": {
                    "MiniMax-M2": {"name": "MiniMax M2", "reasoning": true},
                    "MiniMax-M2.5": {"name": "MiniMax M2.5", "reasoning": true}
                }
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "DeepSeek",
            category: "custom",
            website_url: "https://platform.deepseek.com",
            api_key_field: "options.apiKey",
            settings: serde_json::json!({
                "api": "anthropic-messages",
                "options": {
                    "baseURL": "https://api.deepseek.com/anthropic",
                    "apiKey": ""
                },
                "models": {
                    "deepseek-chat": {"name": "DeepSeek Chat"},
                    "deepseek-reasoner": {"name": "DeepSeek Reasoner", "reasoning": true}
                }
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "OpenRouter",
            category: "custom",
            website_url: "https://openrouter.ai",
            api_key_field: "options.apiKey",
            settings: serde_json::json!({
                "api": "openai-completions",
                "options": {
                    "baseURL": "https://openrouter.ai/api/v1",
                    "apiKey": ""
                },
                "models": {
                    "anthropic/claude-sonnet-4": {"name": "Claude Sonnet 4", "reasoning": true}
                }
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "Zhipu GLM",
            category: "custom",
            website_url: "https://open.bigmodel.cn",
            api_key_field: "options.apiKey",
            settings: serde_json::json!({
                "api": "anthropic-messages",
                "options": {
                    "baseURL": "https://open.bigmodel.cn/api/anthropic",
                    "apiKey": ""
                },
                "models": {
                    "glm-5": {"name": "GLM-5", "reasoning": true}
                }
            }),
            extra_env: &[],
        },
        ProviderPreset {
            name: "Custom",
            category: "custom",
            website_url: "",
            api_key_field: "options.apiKey",
            settings: serde_json::json!({
                "api": "anthropic-messages",
                "options": {
                    "baseURL": "",
                    "apiKey": ""
                },
                "models": {
                    "custom-model": {"name": "Custom Model"}
                }
            }),
            extra_env: &[],
        },
    ]
}

/// All presets for a tool.
pub fn presets_for(tool: ToolId) -> Vec<ProviderPreset> {
    match tool {
        ToolId::ClaudeCode => claude_code_presets(),
        ToolId::Codex => codex_presets(),
        ToolId::Pi => pi_presets(),
        ToolId::Mcode => mcode_presets(),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_presets_have_valid_shapes() {
        let presets = claude_code_presets();
        assert!(presets.len() >= 15, "expected a cc-switch-sized list");
        for p in &presets {
            assert!(!p.name.is_empty());
            assert!(p.website_url.starts_with("https://"));
            assert!(p.settings.get("env").is_some(), "{} missing env", p.name);
            assert!(
                p.api_key_field.is_empty()
                    || p.api_key_field == "ANTHROPIC_AUTH_TOKEN"
                    || p.api_key_field == "ANTHROPIC_API_KEY",
                "{} bad key field",
                p.name
            );
        }
        // key vendors present with the right endpoints
        let kimi = presets
            .iter()
            .find(|p| p.name == "Kimi (Moonshot)")
            .unwrap();
        assert_eq!(
            kimi.settings["env"]["ANTHROPIC_BASE_URL"],
            "https://api.moonshot.cn/anthropic"
        );
        let opencode_go = presets.iter().find(|p| p.name == "OpenCode Go").unwrap();
        assert_eq!(opencode_go.api_key_field, "ANTHROPIC_API_KEY");
    }

    #[test]
    fn key_injection_and_model_envs() {
        let presets = claude_code_presets();
        let kimi = presets
            .iter()
            .find(|p| p.name == "Kimi For Coding")
            .unwrap();
        let with_key = kimi.settings_with_key("sk-user-key");
        assert_eq!(with_key["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-user-key");
        assert_eq!(with_key["env"]["ANTHROPIC_MODEL"], "kimi-for-coding");
        assert_eq!(with_key["env"]["CLAUDE_CODE_MAX_CONTEXT_TOKENS"], "262144");
    }

    #[test]
    fn codex_presets_are_toml_shaped() {
        let presets = codex_presets();
        for p in &presets {
            assert!(
                p.settings.get("toml").is_some(),
                "{} must carry TOML",
                p.name
            );
            let toml = p.settings["toml"].as_str().unwrap();
            if p.category == "official" {
                // Codex 0.148+ forbids [model_providers.openai]; official mode uses implicit default.
                assert!(
                    toml.trim().is_empty(),
                    "{} official preset should leave TOML empty, got: {toml}",
                    p.name
                );
                continue;
            }
            assert!(
                toml.contains("model_provider"),
                "{} missing selector",
                p.name
            );
            assert!(
                toml.contains("[model_providers."),
                "{} missing table",
                p.name
            );
        }
        let keyed = presets[1].settings_with_key("sk-live");
        assert!(
            keyed["toml"]
                .as_str()
                .unwrap()
                .contains("api_key = \"sk-live\"")
        );
    }

    #[test]
    fn presets_router() {
        assert!(!presets_for(ToolId::ClaudeCode).is_empty());
        assert!(!presets_for(ToolId::Codex).is_empty());
        assert!(!presets_for(ToolId::Pi).is_empty());
        assert!(!presets_for(ToolId::Mcode).is_empty());
    }
}
