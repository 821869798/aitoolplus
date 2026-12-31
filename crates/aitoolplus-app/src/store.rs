//! Application state store (Copy handle of reactive signals).
//! Gateway server handle and background tasks live here, decoupled from any window.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

static NEXT_ROW_UID: AtomicU64 = AtomicU64::new(1);

pub fn next_row_uid() -> u64 {
    NEXT_ROW_UID.fetch_add(1, Ordering::Relaxed)
}

use aitoolplus_core::ToolId;
use aitoolplus_core::adapters::{self, ApplyCtx};
use aitoolplus_core::antigravity::{
    AntigravityAccount, AntigravityStore, DeviceProfile, OAuthServerSession,
};
use aitoolplus_core::api_hub::{self, ConnectivityResult, FetchedModel};
use aitoolplus_core::config::MergeStrategy;
use aitoolplus_core::gateway::{
    self, GatewayCliKey, GatewayCliTakeoverStatus, GatewayRequestLogDetail,
    GatewayRequestLogSummary, GatewayServerHandle, GatewaySettings, GatewayStatus,
};
use aitoolplus_core::local_env::{self, ToolStatus};
use aitoolplus_core::mcp::McpServerType;
use aitoolplus_core::paths::Paths;
use aitoolplus_core::presets::ProviderPreset;
use aitoolplus_core::prompt;
use aitoolplus_core::providers::{
    self, CustomHeaderItem, ModelRewriteRule, ProviderMeta, ProviderRecord,
};
use aitoolplus_core::session::{SessionMessage, SessionMeta};
use aitoolplus_core::session_search::ContentHit;
use aitoolplus_core::settings::{AppSettings, Language, ThemeMode};
use aitoolplus_core::skills::{Skill, StoreSkillItem};
use aitoolplus_core::store::{Store, StoreHandle};
use aitoolplus_core::usage::{
    DailyStats, ModelPricingInfo, ModelStats, PaginatedLogs, ProviderStats, UsageSummary,
};
use nsh_core::platform::Appearance;
use nsh_core::prelude::*;
use serde_json::Value;

use crate::i18n;

/// Top-level pages shown in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Tool(ToolId),
    Antigravity,
    Gateway,
    Mcp,
    Skills,
    Usage,
    Apps,
    Settings,
}

impl Page {
    pub fn key(self) -> &'static str {
        match self {
            Page::Tool(t) => t.key(),
            Page::Antigravity => "antigravity",
            Page::Gateway => "gateway",
            Page::Mcp => "mcp",
            Page::Skills => "skills",
            Page::Usage => "usage",
            Page::Apps => "apps",
            Page::Settings => "settings",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "antigravity" => Page::Antigravity,
            "gateway" => Page::Gateway,
            "mcp" => Page::Mcp,
            "skills" => Page::Skills,
            "usage" => Page::Usage,
            "apps" => Page::Apps,
            "settings" => Page::Settings,
            other => ToolId::from_key(other)
                .map(Page::Tool)
                .unwrap_or(Page::Tool(ToolId::ClaudeCode)),
        }
    }
}

/// Tabs inside a tool page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolTab {
    #[default]
    Providers,
    Prompts,
    Runtime,
    Extensions,
    Common,
    Plugins,
    Marketplace,
    Addons,
    Sessions,
}

/// Tabs inside Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    DataImport,
    Usage,
    Backup,
    Advanced,
    AiAgent,
    LocalEnv,
    About,
}

/// Tabs inside Provider dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProviderDialogTab {
    #[default]
    Connection,
    Advanced,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToastMessage {
    pub id: u64,
    pub text: SharedString,
    pub is_error: bool,
}

#[derive(Debug, Clone)]
pub struct PiModelDraft {
    pub uid: u64,
    pub id: String,
    pub name: String,
    pub reasoning: bool,
    pub image_input: bool,
    pub force_adaptive_thinking: bool,
    pub raw_compat: Option<serde_json::Map<String, Value>>,
    pub raw_thinking_level_map: Option<serde_json::Map<String, Value>>,
    pub raw_model_json: Option<serde_json::Map<String, Value>>,
    pub is_thinking_map_expanded: bool,
    pub context_window: String,
    pub max_tokens: String,
    pub is_expanded: bool,
}

impl PiModelDraft {
    pub fn new_default(tool: ToolId) -> Self {
        let optional_limits = matches!(
            tool,
            ToolId::OpenCode | ToolId::Hermes | ToolId::Dsh | ToolId::Mcode
        );
        Self {
            uid: next_row_uid(),
            id: String::new(),
            name: String::new(),
            reasoning: false,
            image_input: false,
            force_adaptive_thinking: false,
            raw_compat: None,
            raw_thinking_level_map: None,
            raw_model_json: None,
            is_thinking_map_expanded: false,
            context_window: if optional_limits { String::new() } else { "1000000".into() },
            max_tokens: if optional_limits { String::new() } else { "128000".into() },
            is_expanded: !optional_limits && tool != ToolId::OpenClaw,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CodexCatalogModelDraft {
    pub uid: u64,
    pub display_name: String,
    pub model: String,
    pub context_window: String,
    pub reasoning_levels: String,
}

impl Default for CodexCatalogModelDraft {
    fn default() -> Self {
        Self::new_default()
    }
}

impl CodexCatalogModelDraft {
    pub fn new_default() -> Self {
        Self {
            uid: next_row_uid(),
            display_name: String::new(),
            model: String::new(),
            context_window: "128000".into(),
            reasoning_levels: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CustomHeaderDraft {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Default)]
pub struct ModelRewriteDraft {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone)]
pub struct ProviderDialogDraft {
    pub editing_id: Option<String>,
    pub tool: ToolId,
    pub tab: ProviderDialogTab,
    pub preset_index: Option<usize>,
    pub presets_expanded: bool,
    pub name: String,
    pub category: String,
    pub base_url: String,
    pub api_key: String,
    pub show_api_key: bool,
    pub api_format: String,
    pub model: String,
    // Claude 5-role mapping + display names + [1M] flags
    pub sonnet_model: String,
    pub sonnet_name: String,
    pub sonnet_1m: bool,
    pub opus_model: String,
    pub opus_name: String,
    pub opus_1m: bool,
    pub haiku_model: String,
    pub haiku_name: String,
    pub haiku_1m: bool,
    pub fable_model: String,
    pub fable_name: String,
    pub fable_1m: bool,
    pub subagent_model: String,
    pub subagent_1m: bool,
    pub claude_api_key_field: String,
    // Pi & multi-model tools
    pub pi_provider_key: String,
    pub pi_api_format: String,
    pub pi_auth_header: bool,
    pub pi_models: Vec<PiModelDraft>,
    // OpenCode specific
    pub opencode_timeout: String,
    // Codex specific
    pub codex_wire_api: String,
    pub codex_reasoning_effort: String,
    pub codex_catalog_models: Vec<CodexCatalogModelDraft>,
    // Meta & Tab 2 Advanced
    pub notes: String,
    pub website: String,
    pub custom_user_agent: String,
    pub custom_headers_list: Vec<CustomHeaderDraft>,
    pub cost_multiplier: String,
    pub pricing_model_source: String,
    pub billing_enabled: bool,
    pub model_rewrites: Vec<ModelRewriteDraft>,
    pub raw_settings: String,
    pub base_settings: Value,
    pub base_meta: ProviderMeta,
    // Upstream model discovery
    pub fetched_models: Vec<FetchedModel>,
    pub is_fetching_models: bool,
    pub fetch_error: Option<String>,
}

fn default_pi_api_format(tool: ToolId) -> &'static str {
    match tool {
        ToolId::OpenCode => "@ai-sdk/openai-compatible",
        ToolId::Hermes => "chat_completions",
        ToolId::Mcode => "anthropic-messages",
        _ => "openai-completions",
    }
}

fn strip_1m_suffix(raw: &str) -> (String, bool) {
    let trimmed = raw.trim();
    if let Some(base) = trimmed.strip_suffix("[1M]").or_else(|| trimmed.strip_suffix("[1m]")) {
        (base.trim().to_owned(), true)
    } else {
        (trimmed.to_owned(), false)
    }
}

fn apply_1m_suffix(raw: &str, is_1m: bool) -> String {
    let (base, _) = strip_1m_suffix(raw);
    if base.is_empty() {
        String::new()
    } else if is_1m {
        format!("{base}[1M]")
    } else {
        base
    }
}

pub(crate) fn provider_key_for(rec: &ProviderRecord) -> String {
    let settings = rec.settings();
    if let Some(k) = settings
        .get("_providerKey")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return k.to_owned();
    }
    rec.id.clone()
}

fn default_api_format_for_tool(tool: ToolId) -> &'static str {
    match tool {
        ToolId::Codex => "openai_responses",
        ToolId::ClaudeCode | ToolId::ClaudeDesktop => "anthropic",
        ToolId::Grok | ToolId::Kimi => "openai",
        _ => "",
    }
}

fn slugify_provider_key(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == ' ' || ch == '-' || ch == '.') && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches(|c| c == '-' || c == '_').to_owned();
    if trimmed.is_empty() { "custom".into() } else { trimmed }
}

fn parse_pi_models_from_settings(tool: ToolId, settings: &Value) -> Vec<PiModelDraft> {
    let mut out = Vec::new();
    let optional_limits = matches!(
        tool,
        ToolId::OpenCode | ToolId::Hermes | ToolId::Dsh | ToolId::Mcode
    );
    if let Some(arr) = settings.get("models").and_then(Value::as_array) {
        for item in arr {
            if let Some(s) = item.as_str() {
                let id = s.trim().to_owned();
                if id.is_empty() {
                    continue;
                }
                out.push(PiModelDraft {
                    uid: next_row_uid(),
                    id,
                    name: String::new(),
                    reasoning: false,
                    image_input: false,
                    force_adaptive_thinking: false,
                    raw_compat: None,
                    raw_thinking_level_map: None,
                    raw_model_json: None,
                    is_thinking_map_expanded: false,
                    context_window: String::new(),
                    max_tokens: String::new(),
                    is_expanded: false,
                });
                continue;
            }
            let Some(obj) = item.as_object() else { continue };
            let id = obj.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
            let name = obj.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
            let reasoning = obj.get("reasoning").and_then(Value::as_bool).unwrap_or(false);
            let image_input = obj
                .get("input")
                .and_then(Value::as_array)
                .is_some_and(|xs| xs.iter().any(|x| x.as_str() == Some("image")));
            let raw_compat = obj.get("compat").and_then(Value::as_object).cloned();
            let force_adaptive_thinking = raw_compat
                .as_ref()
                .and_then(|c| c.get("forceAdaptiveThinking"))
                .and_then(Value::as_bool)
                .or_else(|| obj.get("forceAdaptiveThinking").and_then(Value::as_bool))
                .unwrap_or(false);
            let raw_thinking_level_map = obj
                .get("thinkingLevelMap")
                .and_then(Value::as_object)
                .cloned();
            let context_window = obj
                .get("contextWindow")
                .or_else(|| obj.get("context_length"))
                .and_then(Value::as_u64)
                .map(|v| v.to_string())
                .unwrap_or_default();
            let max_tokens = obj
                .get("maxTokens")
                .or_else(|| obj.get("max_tokens"))
                .and_then(Value::as_u64)
                .map(|v| v.to_string())
                .unwrap_or_default();
            out.push(PiModelDraft {
                uid: next_row_uid(),
                id,
                name,
                reasoning,
                image_input,
                force_adaptive_thinking,
                raw_compat,
                raw_thinking_level_map,
                raw_model_json: Some(obj.clone()),
                is_thinking_map_expanded: false,
                context_window,
                max_tokens,
                is_expanded: false,
            });
        }
    } else if let Some(map) = settings.get("models").and_then(Value::as_object) {
        for (mid, mval) in map {
            let obj = mval.as_object();
            let name = obj
                .and_then(|o| o.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let reasoning = obj
                .and_then(|o| o.get("reasoning"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let image_input = obj
                .and_then(|o| o.get("modalities"))
                .and_then(|m| m.get("input"))
                .and_then(Value::as_array)
                .is_some_and(|xs| xs.iter().any(|x| x.as_str() == Some("image")))
                || obj
                    .and_then(|o| o.get("image_input"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            let context_window = obj
                .and_then(|o| o.get("limit"))
                .and_then(|l| l.get("context"))
                .and_then(Value::as_u64)
                .or_else(|| obj.and_then(|o| o.get("context_length")).and_then(Value::as_u64))
                .or_else(|| obj.and_then(|o| o.get("contextWindow")).and_then(Value::as_u64))
                .map(|v| v.to_string())
                .unwrap_or_default();
            let max_tokens = obj
                .and_then(|o| o.get("limit"))
                .and_then(|l| l.get("output"))
                .and_then(Value::as_u64)
                .or_else(|| obj.and_then(|o| o.get("max_tokens")).and_then(Value::as_u64))
                .or_else(|| obj.and_then(|o| o.get("maxTokens")).and_then(Value::as_u64))
                .map(|v| v.to_string())
                .unwrap_or_default();
            let raw_thinking_level_map = if tool == ToolId::OpenCode {
                obj.and_then(|o| o.get("variants"))
                    .and_then(Value::as_object)
                    .cloned()
            } else {
                None
            };
            out.push(PiModelDraft {
                uid: next_row_uid(),
                id: mid.clone(),
                name,
                reasoning,
                image_input,
                force_adaptive_thinking: false,
                raw_compat: None,
                raw_thinking_level_map,
                raw_model_json: obj.cloned(),
                is_thinking_map_expanded: false,
                context_window,
                max_tokens,
                is_expanded: false,
            });
            let _ = optional_limits;
        }
    }
    out
}

fn parse_headers_from_obj(
    headers_val: Option<&Value>,
) -> (String, Vec<CustomHeaderDraft>) {
    let mut ua = String::new();
    let mut list = Vec::new();
    if let Some(map) = headers_val.and_then(Value::as_object) {
        for (k, v) in map {
            let val = v.as_str().unwrap_or("").to_owned();
            if k.eq_ignore_ascii_case("user-agent") {
                ua = val;
            } else {
                list.push(CustomHeaderDraft {
                    key: k.clone(),
                    value: val,
                });
            }
        }
    }
    (ua, list)
}

impl ProviderDialogDraft {
    pub fn for_new(tool: ToolId) -> Self {
        let base_settings = providers::default_settings_for(tool);
        let raw_settings =
            serde_json::to_string_pretty(&base_settings).unwrap_or_else(|_| "{}".into());
        Self {
            editing_id: None,
            tool,
            tab: ProviderDialogTab::Connection,
            preset_index: None,
            presets_expanded: true,
            name: String::new(),
            category: "custom".into(),
            base_url: String::new(),
            api_key: String::new(),
            show_api_key: false,
            api_format: default_api_format_for_tool(tool).into(),
            model: String::new(),
            sonnet_model: String::new(),
            sonnet_name: String::new(),
            sonnet_1m: false,
            opus_model: String::new(),
            opus_name: String::new(),
            opus_1m: false,
            haiku_model: String::new(),
            haiku_name: String::new(),
            haiku_1m: false,
            fable_model: String::new(),
            fable_name: String::new(),
            fable_1m: false,
            subagent_model: String::new(),
            subagent_1m: false,
            claude_api_key_field: "ANTHROPIC_AUTH_TOKEN".into(),
            pi_provider_key: String::new(),
            pi_api_format: default_pi_api_format(tool).into(),
            pi_auth_header: false,
            pi_models: if matches!(
                tool,
                ToolId::Pi | ToolId::OpenCode | ToolId::OpenClaw | ToolId::Mcode | ToolId::Hermes | ToolId::Dsh
            ) {
                vec![PiModelDraft::new_default(tool)]
            } else {
                Vec::new()
            },
            opencode_timeout: String::new(),
            codex_wire_api: "responses".into(),
            codex_reasoning_effort: "default".into(),
            codex_catalog_models: Vec::new(),
            notes: String::new(),
            website: String::new(),
            custom_user_agent: String::new(),
            custom_headers_list: Vec::new(),
            cost_multiplier: "1.0".into(),
            pricing_model_source: "inherit".into(),
            billing_enabled: false,
            model_rewrites: Vec::new(),
            raw_settings,
            base_settings,
            base_meta: ProviderMeta::default(),
            fetched_models: Vec::new(),
            is_fetching_models: false,
            fetch_error: None,
        }
    }

    pub fn apply_preset(&mut self, p_idx: usize, preset: &ProviderPreset) {
        self.preset_index = Some(p_idx);
        self.name = preset.name.to_owned();
        self.category = preset.category.to_owned();
        self.website = preset.website_url.to_owned();

        let mut settings = preset.settings.clone();
        if let Some(env) = settings.get_mut("env").and_then(Value::as_object_mut) {
            for (k, v) in preset.extra_env {
                env.insert((*k).to_owned(), Value::String((*v).to_owned()));
            }
        }
        self.base_settings = settings.clone();
        self.raw_settings = serde_json::to_string_pretty(&settings).unwrap_or_else(|_| "{}".into());

        // Populate a temporary record to reuse core resolve helpers
        let mut tmp = ProviderRecord::new(preset.name, preset.category);
        tmp.set_settings(&settings);
        let (u, _) = tmp.resolve_credentials(self.tool);
        self.base_url = u;
        self.model = tmp.resolve_model(self.tool);

        if self.tool == ToolId::ClaudeCode {
            self.claude_api_key_field = if preset.api_key_field == "ANTHROPIC_API_KEY" {
                "ANTHROPIC_API_KEY".into()
            } else {
                "ANTHROPIC_AUTH_TOKEN".into()
            };
        }
        if let Some(env) = settings.get("env").and_then(Value::as_object) {
            let get_s = |k: &str| env.get(k).and_then(Value::as_str).unwrap_or("");
            let (s_m, s_1m) = strip_1m_suffix(get_s("ANTHROPIC_DEFAULT_SONNET_MODEL"));
            let (o_m, o_1m) = strip_1m_suffix(get_s("ANTHROPIC_DEFAULT_OPUS_MODEL"));
            let (h_m, h_1m) = strip_1m_suffix(get_s("ANTHROPIC_DEFAULT_HAIKU_MODEL"));
            let (f_m, f_1m) = strip_1m_suffix(get_s("ANTHROPIC_DEFAULT_FABLE_MODEL"));
            let (sub_m, sub_1m) = strip_1m_suffix(get_s("CLAUDE_CODE_SUBAGENT_MODEL"));
            self.sonnet_model = s_m;
            self.sonnet_1m = s_1m;
            self.sonnet_name = get_s("ANTHROPIC_DEFAULT_SONNET_MODEL_NAME").to_owned();
            self.opus_model = o_m;
            self.opus_1m = o_1m;
            self.opus_name = get_s("ANTHROPIC_DEFAULT_OPUS_MODEL_NAME").to_owned();
            self.haiku_model = h_m;
            self.haiku_1m = h_1m;
            self.haiku_name = get_s("ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME").to_owned();
            self.fable_model = f_m;
            self.fable_1m = f_1m;
            self.fable_name = get_s("ANTHROPIC_DEFAULT_FABLE_MODEL_NAME").to_owned();
            self.subagent_model = sub_m;
            self.subagent_1m = sub_1m;
        }

        match self.tool {
            ToolId::Pi | ToolId::OpenClaw | ToolId::Mcode | ToolId::OpenCode | ToolId::Hermes | ToolId::Dsh => {
                if self.editing_id.is_none() {
                    self.pi_provider_key = settings
                        .get("_providerKey")
                        .or_else(|| settings.get("providerKey"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| slugify_provider_key(preset.name));
                }
                if let Some(fmt) = settings
                    .get("api")
                    .or_else(|| settings.get("npm"))
                    .or_else(|| settings.get("api_mode"))
                    .and_then(Value::as_str)
                {
                    self.pi_api_format = fmt.to_owned();
                }
                self.pi_auth_header = settings
                    .get("authHeader")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if self.tool == ToolId::OpenCode {
                    self.opencode_timeout = settings
                        .get("options")
                        .and_then(|o| o.get("timeout"))
                        .and_then(|v| {
                            v.as_u64()
                                .map(|n| n.to_string())
                                .or_else(|| v.as_bool().map(|b| b.to_string()))
                                .or_else(|| v.as_str().map(str::to_owned))
                        })
                        .unwrap_or_default();
                }
                self.pi_models = parse_pi_models_from_settings(self.tool, &settings);
                if self.pi_models.is_empty() {
                    self.pi_models.push(PiModelDraft::new_default(self.tool));
                }
            }
            ToolId::Codex => {
                let mut wire_api = settings
                    .get("wire_api")
                    .and_then(Value::as_str)
                    .unwrap_or("responses")
                    .to_owned();
                let mut effort = settings
                    .get("reasoningEffort")
                    .or_else(|| settings.get("reasoning_effort"))
                    .and_then(Value::as_str)
                    .unwrap_or("default")
                    .to_owned();
                if let Some(toml_str) = settings
                    .get("toml")
                    .or_else(|| settings.get("config"))
                    .and_then(Value::as_str)
                    && let Ok(doc) = toml_str.parse::<toml_edit::DocumentMut>()
                {
                    if let Some(re) = doc.get("model_reasoning_effort").and_then(|v| v.as_str()) {
                        effort = re.to_owned();
                    }
                    if let Some(mp) = doc.get("model_providers").and_then(|v| v.as_table_like())
                        && let Some(tbl) = doc
                            .get("model_provider")
                            .and_then(|v| v.as_str())
                            .and_then(|sel| mp.get(sel))
                            .or_else(|| mp.iter().next().map(|(_, t)| t))
                        && let Some(wa) = tbl
                            .as_table_like()
                            .and_then(|t| t.get("wire_api"))
                            .and_then(|v| v.as_str())
                    {
                        wire_api = wa.to_owned();
                    }
                }
                self.codex_wire_api = match wire_api.trim() {
                    "chat" | "openai_chat" => "chat".to_owned(),
                    _ => "responses".to_owned(),
                };
                self.codex_reasoning_effort = effort;
                self.api_format = if self.codex_wire_api == "chat" {
                    "openai_chat".to_owned()
                } else {
                    "openai_responses".to_owned()
                };
            }
            _ => {}
        }

        let headers_val = settings
            .get("headers")
            .or_else(|| settings.get("options").and_then(|o| o.get("headers")));
        let (ua, hdrs) = parse_headers_from_obj(headers_val);
        self.custom_user_agent = ua;
        self.custom_headers_list = hdrs;
    }

    pub fn from_record(tool: ToolId, rec: &ProviderRecord) -> Self {
        let settings = rec.settings();
        let meta = rec.parsed_meta();
        let (base_url, api_key) = if tool == ToolId::ClaudeDesktop {
            let bu = settings
                .get("inferenceGatewayBaseUrl")
                .or_else(|| settings.get("baseUrl"))
                .or_else(|| settings.get("base_url"))
                .or_else(|| settings.get("env").and_then(|e| e.get("ANTHROPIC_BASE_URL")))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let ak = settings
                .get("inferenceGatewayApiKey")
                .or_else(|| settings.get("apiKey"))
                .or_else(|| settings.get("api_key"))
                .or_else(|| settings.get("env").and_then(|e| e.get("ANTHROPIC_AUTH_TOKEN")))
                .or_else(|| settings.get("env").and_then(|e| e.get("ANTHROPIC_API_KEY")))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            (bu, ak)
        } else {
            rec.resolve_credentials(tool)
        };
        let model = rec.resolve_model(tool);
        let raw_settings =
            serde_json::to_string_pretty(&settings).unwrap_or_else(|_| "{}".into());
        let env = settings.get("env").and_then(Value::as_object);
        let get_env = |k: &str| {
            env.and_then(|m| m.get(k))
                .and_then(Value::as_str)
                .unwrap_or("")
        };
        let (sonnet_model, sonnet_1m) = strip_1m_suffix(get_env("ANTHROPIC_DEFAULT_SONNET_MODEL"));
        let (opus_model, opus_1m) = strip_1m_suffix(get_env("ANTHROPIC_DEFAULT_OPUS_MODEL"));
        let (haiku_model, haiku_1m) = strip_1m_suffix(get_env("ANTHROPIC_DEFAULT_HAIKU_MODEL"));
        let (fable_model, fable_1m) = strip_1m_suffix(get_env("ANTHROPIC_DEFAULT_FABLE_MODEL"));
        let (subagent_model, subagent_1m) = strip_1m_suffix(get_env("CLAUDE_CODE_SUBAGENT_MODEL"));

        let pi_api_format = settings
            .get("api")
            .or_else(|| settings.get("npm"))
            .or_else(|| settings.get("api_mode"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| default_pi_api_format(tool))
            .to_owned();
        let pi_auth_header = settings
            .get("authHeader")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let pi_provider_key = settings
            .get("_providerKey")
            .or_else(|| settings.get("providerKey"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let prefix = format!("{}:", tool.key());
                rec.id
                    .strip_prefix(&prefix)
                    .unwrap_or(&rec.id)
                    .to_owned()
            });
        let mut pi_models = parse_pi_models_from_settings(tool, &settings);
        if pi_models.is_empty()
            && matches!(tool, ToolId::Pi | ToolId::OpenClaw | ToolId::Mcode)
        {
            let mut blank = PiModelDraft::new_default(tool);
            blank.is_expanded = false;
            pi_models.push(blank);
        }

        let opencode_timeout = settings
            .get("options")
            .and_then(|o| o.get("timeout"))
            .and_then(|v| {
                v.as_u64()
                    .map(|n| n.to_string())
                    .or_else(|| v.as_bool().map(|b| b.to_string()))
                    .or_else(|| v.as_str().map(str::to_owned))
            })
            .unwrap_or_default();

        // Codex TOML & catalog parsing
        let mut codex_wire_api = settings
            .get("wire_api")
            .and_then(Value::as_str)
            .unwrap_or("responses")
            .to_owned();
        let mut codex_reasoning_effort = settings
            .get("reasoningEffort")
            .or_else(|| settings.get("reasoning_effort"))
            .and_then(Value::as_str)
            .unwrap_or("default")
            .to_owned();
        if let Some(toml_str) = settings
            .get("toml")
            .or_else(|| settings.get("config"))
            .and_then(Value::as_str)
            && let Ok(doc) = toml_str.parse::<toml_edit::DocumentMut>()
        {
            if let Some(re) = doc.get("model_reasoning_effort").and_then(|v| v.as_str()) {
                codex_reasoning_effort = re.to_owned();
            }
            if let Some(mp) = doc.get("model_providers").and_then(|v| v.as_table_like())
                && let Some(tbl) = doc
                    .get("model_provider")
                    .and_then(|v| v.as_str())
                    .and_then(|sel| mp.get(sel))
                    .or_else(|| mp.iter().next().map(|(_, t)| t))
                && let Some(wa) = tbl
                    .as_table_like()
                    .and_then(|t| t.get("wire_api"))
                    .and_then(|v| v.as_str())
            {
                codex_wire_api = wa.to_owned();
            }
        }
        let mut codex_catalog_models = Vec::new();
        if let Some(arr) = settings
            .get("modelCatalog")
            .and_then(|c| c.get("models"))
            .and_then(Value::as_array)
        {
            for item in arr {
                let Some(o) = item.as_object() else { continue };
                let levels = o
                    .get("reasoningLevels")
                    .and_then(Value::as_array)
                    .map(|ls| {
                        ls.iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                codex_catalog_models.push(CodexCatalogModelDraft {
                    uid: next_row_uid(),
                    display_name: o.get("displayName").and_then(Value::as_str).unwrap_or("").to_owned(),
                    model: o.get("model").and_then(Value::as_str).unwrap_or("").to_owned(),
                    context_window: o
                        .get("contextWindow")
                        .and_then(Value::as_u64)
                        .map(|n| n.to_string())
                        .unwrap_or_default(),
                    reasoning_levels: levels,
                });
            }
        }

        let headers_val = settings
            .get("headers")
            .or_else(|| settings.get("options").and_then(|o| o.get("headers")));
        let (fallback_ua, fallback_hdrs) = parse_headers_from_obj(headers_val);
        let custom_user_agent = meta
            .custom_user_agent
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback_ua);
        let custom_headers_list = if let Some(ref ch) = meta.custom_headers {
            ch.iter()
                .map(|h| CustomHeaderDraft {
                    key: h.name.clone(),
                    value: h.value.clone(),
                })
                .collect()
        } else {
            fallback_hdrs
        };
        let model_rewrites = meta
            .model_rewrites
            .as_ref()
            .map(|list| {
                list.iter()
                    .map(|r| ModelRewriteDraft {
                        from: r.from.clone(),
                        to: r.to.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        Self {
            editing_id: Some(rec.id.clone()),
            tool,
            tab: ProviderDialogTab::Connection,
            preset_index: None,
            presets_expanded: false,
            name: rec.name.clone(),
            category: rec.category.clone(),
            base_url,
            api_key,
            show_api_key: false,
            api_format: meta
                .api_format
                .clone()
                .unwrap_or_else(|| default_api_format_for_tool(tool).into()),
            model,
            sonnet_model,
            sonnet_name: get_env("ANTHROPIC_DEFAULT_SONNET_MODEL_NAME").to_owned(),
            sonnet_1m,
            opus_model,
            opus_name: get_env("ANTHROPIC_DEFAULT_OPUS_MODEL_NAME").to_owned(),
            opus_1m,
            haiku_model,
            haiku_name: get_env("ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME").to_owned(),
            haiku_1m,
            fable_model,
            fable_name: get_env("ANTHROPIC_DEFAULT_FABLE_MODEL_NAME").to_owned(),
            fable_1m,
            subagent_model,
            subagent_1m,
            claude_api_key_field: {
                let has_auth_tok = !get_env("ANTHROPIC_AUTH_TOKEN").trim().is_empty();
                let has_api_k = !get_env("ANTHROPIC_API_KEY").trim().is_empty();
                if !has_auth_tok && has_api_k {
                    "ANTHROPIC_API_KEY".into()
                } else {
                    "ANTHROPIC_AUTH_TOKEN".into()
                }
            },
            pi_provider_key,
            pi_api_format,
            pi_auth_header,
            pi_models,
            opencode_timeout,
            codex_wire_api,
            codex_reasoning_effort,
            codex_catalog_models,
            notes: rec.notes.clone().unwrap_or_default(),
            website: rec.website_url.clone().unwrap_or_default(),
            custom_user_agent,
            custom_headers_list,
            cost_multiplier: meta.cost_multiplier.clone().unwrap_or_else(|| "1.0".into()),
            pricing_model_source: meta
                .pricing_model_source
                .clone()
                .unwrap_or_else(|| "inherit".into()),
            billing_enabled: meta.billing_enabled.unwrap_or_else(|| {
                meta.cost_multiplier.is_some()
                    || meta
                        .pricing_model_source
                        .as_deref()
                        .is_some_and(|s| s != "inherit")
            }),
            model_rewrites,
            raw_settings,
            base_settings: settings,
            base_meta: meta,
            fetched_models: Vec::new(),
            is_fetching_models: false,
            fetch_error: None,
        }
    }

    pub fn build_headers_map(&self) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        if !self.custom_user_agent.trim().is_empty() {
            map.insert("User-Agent".into(), self.custom_user_agent.trim().to_owned());
        }
        for h in &self.custom_headers_list {
            if !h.key.trim().is_empty() && !h.value.trim().is_empty() {
                map.insert(h.key.trim().to_owned(), h.value.trim().to_owned());
            }
        }
        map
    }

    pub fn into_settings_and_meta(&self) -> Result<(Value, ProviderMeta), String> {
        let mut settings = if !self.raw_settings.trim().is_empty() {
            serde_json::from_str::<Value>(&self.raw_settings)
                .map_err(|e| format!("Invalid JSON: {e}"))?
        } else {
            self.base_settings.clone()
        };
        if !settings.is_object() {
            settings = Value::Object(serde_json::Map::new());
        }
        let obj = settings.as_object_mut().expect("object");
        let hdrs_map = self.build_headers_map();

        match self.tool {
            ToolId::ClaudeCode => {
                let is_true_official = self
                    .editing_id
                    .as_deref()
                    .is_some_and(|id| providers::is_official_provider(ToolId::ClaudeCode, id))
                    || (self.category == "official" && self.base_url.trim().is_empty());
                let env_val = obj
                    .entry("env")
                    .or_insert_with(|| Value::Object(serde_json::Map::new()));
                if let Some(env) = env_val.as_object_mut() {
                    if is_true_official {
                        env.remove("ANTHROPIC_AUTH_TOKEN");
                        env.remove("ANTHROPIC_API_KEY");
                        env.remove("ANTHROPIC_BASE_URL");
                    } else {
                        set_or_remove_str(env, "ANTHROPIC_BASE_URL", &self.base_url);
                        let prefer_api_key = self.claude_api_key_field == "ANTHROPIC_API_KEY"
                            || (env
                                .get("ANTHROPIC_API_KEY")
                                .and_then(Value::as_str)
                                .is_some_and(|s| !s.trim().is_empty())
                                && !env
                                    .get("ANTHROPIC_AUTH_TOKEN")
                                    .and_then(Value::as_str)
                                    .is_some_and(|s| !s.trim().is_empty()));
                        if self.api_key.trim().is_empty() {
                            env.remove("ANTHROPIC_AUTH_TOKEN");
                            env.remove("ANTHROPIC_API_KEY");
                        } else if prefer_api_key {
                            env.insert(
                                "ANTHROPIC_API_KEY".into(),
                                Value::String(self.api_key.trim().into()),
                            );
                            env.remove("ANTHROPIC_AUTH_TOKEN");
                        } else {
                            env.insert(
                                "ANTHROPIC_AUTH_TOKEN".into(),
                                Value::String(self.api_key.trim().into()),
                            );
                            env.remove("ANTHROPIC_API_KEY");
                        }
                    }
                    set_or_remove_str(env, "ANTHROPIC_MODEL", &self.model);
                    set_or_remove_str(
                        env,
                        "ANTHROPIC_DEFAULT_SONNET_MODEL",
                        &apply_1m_suffix(&self.sonnet_model, self.sonnet_1m),
                    );
                    set_or_remove_str(env, "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME", &self.sonnet_name);
                    set_or_remove_str(
                        env,
                        "ANTHROPIC_DEFAULT_OPUS_MODEL",
                        &apply_1m_suffix(&self.opus_model, self.opus_1m),
                    );
                    set_or_remove_str(env, "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME", &self.opus_name);
                    set_or_remove_str(
                        env,
                        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                        &apply_1m_suffix(&self.haiku_model, self.haiku_1m),
                    );
                    set_or_remove_str(env, "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME", &self.haiku_name);
                    set_or_remove_str(
                        env,
                        "ANTHROPIC_DEFAULT_FABLE_MODEL",
                        &apply_1m_suffix(&self.fable_model, self.fable_1m),
                    );
                    set_or_remove_str(env, "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME", &self.fable_name);
                    set_or_remove_str(
                        env,
                        "CLAUDE_CODE_SUBAGENT_MODEL",
                        &apply_1m_suffix(&self.subagent_model, self.subagent_1m),
                    );
                    set_or_remove_str(env, "USER_AGENT", &self.custom_user_agent);
                    set_or_remove_str(env, "ANTHROPIC_USER_AGENT", &self.custom_user_agent);
                }
            }
            ToolId::ClaudeDesktop => {
                let is_true_official = self
                    .editing_id
                    .as_deref()
                    .is_some_and(|id| providers::is_official_provider(ToolId::ClaudeDesktop, id))
                    || (self.category == "official" && self.base_url.trim().is_empty());
                if is_true_official {
                    for k in [
                        "inferenceGatewayBaseUrl",
                        "inferenceGatewayApiKey",
                        "inferenceModels",
                        "env",
                    ] {
                        obj.remove(k);
                    }
                } else {
                    set_or_remove_str(obj, "inferenceGatewayBaseUrl", &self.base_url);
                    set_or_remove_str(obj, "inferenceGatewayApiKey", &self.api_key);
                    let mut models = Vec::new();
                    let mut seen = std::collections::HashSet::new();
                    for (raw_m, lbl, is_1m) in [
                        (&self.sonnet_model, &self.sonnet_name, self.sonnet_1m),
                        (&self.opus_model, &self.opus_name, self.opus_1m),
                        (&self.haiku_model, &self.haiku_name, self.haiku_1m),
                        (&self.fable_model, &self.fable_name, self.fable_1m),
                        (&self.model, &String::new(), false),
                    ] {
                        let m = raw_m.trim();
                        if m.is_empty() || !seen.insert(m.to_owned()) {
                            continue;
                        }
                        if !lbl.trim().is_empty() || is_1m {
                            let mut entry = serde_json::Map::new();
                            entry.insert("name".into(), Value::String(m.into()));
                            if !lbl.trim().is_empty() {
                                entry.insert("labelOverride".into(), Value::String(lbl.trim().into()));
                            }
                            if is_1m {
                                entry.insert("supports1m".into(), Value::Bool(true));
                                entry.insert("prefer1m".into(), Value::Bool(true));
                            }
                            models.push(Value::Object(entry));
                        } else {
                            models.push(Value::String(m.into()));
                        }
                    }
                    if !models.is_empty() {
                        obj.insert("inferenceModels".into(), Value::Array(models));
                    } else {
                        obj.remove("inferenceModels");
                    }
                    obj.remove("env");
                }
            }
            ToolId::Pi => {
                set_or_remove_str(obj, "_providerKey", &self.pi_provider_key);
                set_or_remove_str(obj, "name", &self.name);
                set_or_remove_str(obj, "baseUrl", &self.base_url);
                set_or_remove_str(obj, "apiKey", &self.api_key);
                if self.api_key.trim().is_empty()
                    && obj
                        .get("_auth")
                        .and_then(|a| a.get("type"))
                        .and_then(Value::as_str)
                        == Some("api_key")
                {
                    obj.remove("_auth");
                }
                set_or_remove_str(obj, "api", &self.pi_api_format);
                if self.pi_auth_header {
                    obj.insert("authHeader".into(), Value::Bool(true));
                } else {
                    obj.remove("authHeader");
                }
                if hdrs_map.is_empty() {
                    obj.remove("headers");
                } else {
                    obj.insert(
                        "headers".into(),
                        Value::Object(
                            hdrs_map
                                .into_iter()
                                .map(|(k, v)| (k, Value::String(v)))
                                .collect(),
                        ),
                    );
                }
                let models_arr: Vec<Value> = self
                    .pi_models
                    .iter()
                    .filter(|m| !m.id.trim().is_empty())
                    .map(|m| {
                        let mut mo = m.raw_model_json.clone().unwrap_or_default();
                        mo.insert("id".into(), Value::String(m.id.trim().into()));
                        if !m.name.trim().is_empty() {
                            mo.insert("name".into(), Value::String(m.name.trim().into()));
                        } else {
                            mo.remove("name");
                        }
                        mo.insert("reasoning".into(), Value::Bool(m.reasoning));
                        let mut inputs = vec![Value::String("text".into())];
                        if m.image_input {
                            inputs.push(Value::String("image".into()));
                        }
                        mo.insert("input".into(), Value::Array(inputs));
                        if let Ok(cw) = m.context_window.trim().parse::<u64>() {
                            mo.insert("contextWindow".into(), Value::Number(cw.into()));
                        }
                        if let Ok(mt) = m.max_tokens.trim().parse::<u64>() {
                            mo.insert("maxTokens".into(), Value::Number(mt.into()));
                        }
                        let mut compat = m
                            .raw_compat
                            .clone()
                            .or_else(|| mo.get("compat").and_then(Value::as_object).cloned())
                            .unwrap_or_default();
                        if m.force_adaptive_thinking {
                            compat.insert("forceAdaptiveThinking".into(), Value::Bool(true));
                        } else {
                            compat.remove("forceAdaptiveThinking");
                        }
                        if !compat.is_empty() {
                            mo.insert("compat".into(), Value::Object(compat));
                        } else {
                            mo.remove("compat");
                        }
                        if let Some(ref tm) = m.raw_thinking_level_map
                            && !tm.is_empty()
                        {
                            mo.insert("thinkingLevelMap".into(), Value::Object(tm.clone()));
                        }
                        Value::Object(mo)
                    })
                    .collect();
                obj.insert("models".into(), Value::Array(models_arr));
            }
            ToolId::OpenCode => {
                for legacy in ["base_url", "api_key", "baseUrl", "apiKey", "model", "headers"] {
                    obj.remove(legacy);
                }
                set_or_remove_str(obj, "_providerKey", &self.pi_provider_key);
                set_or_remove_str(obj, "npm", &self.pi_api_format);
                set_or_remove_str(obj, "name", &self.name);
                let mut opts = obj
                    .get("options")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                set_or_remove_str(&mut opts, "baseURL", &self.base_url);
                set_or_remove_str(&mut opts, "apiKey", &self.api_key);
                let t = self.opencode_timeout.trim();
                if t.is_empty() {
                    opts.remove("timeout");
                } else if t.eq_ignore_ascii_case("false") {
                    opts.insert("timeout".into(), Value::Bool(false));
                } else if let Ok(ms) = t.parse::<u64>() {
                    opts.insert("timeout".into(), Value::Number(ms.into()));
                } else {
                    return Err("OpenCode timeout must be milliseconds integer or 'false'".into());
                }
                if hdrs_map.is_empty() {
                    opts.remove("headers");
                } else {
                    opts.insert(
                        "headers".into(),
                        Value::Object(
                            hdrs_map
                                .into_iter()
                                .map(|(k, v)| (k, Value::String(v)))
                                .collect(),
                        ),
                    );
                }
                obj.insert("options".into(), Value::Object(opts));
                let is_anthropic_npm = self.pi_api_format.contains("anthropic");
                let mut models_map = serde_json::Map::new();
                for m in &self.pi_models {
                    let mid = m.id.trim();
                    if mid.is_empty() {
                        continue;
                    }
                    let mut mo = m.raw_model_json.clone().unwrap_or_default();
                    if !m.name.trim().is_empty() {
                        mo.insert("name".into(), Value::String(m.name.trim().into()));
                    }
                    if m.reasoning {
                        mo.insert("reasoning".into(), Value::Bool(true));
                    } else {
                        mo.remove("reasoning");
                    }
                    if m.image_input {
                        let mut mod_obj = mo
                            .get("modalities")
                            .and_then(Value::as_object)
                            .cloned()
                            .unwrap_or_default();
                        let mut inputs: Vec<Value> = mod_obj
                            .get("input")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_else(|| vec![Value::String("text".into())]);
                        if !inputs.iter().any(|x| x.as_str() == Some("image")) {
                            inputs.push(Value::String("image".into()));
                        }
                        mod_obj.insert("input".into(), Value::Array(inputs));
                        mod_obj
                            .entry("output")
                            .or_insert_with(|| serde_json::json!(["text"]));
                        mo.insert("modalities".into(), Value::Object(mod_obj));
                    }
                    if let Some(ref tm) = m.raw_thinking_level_map {
                        let mut vars = serde_json::Map::new();
                        for (k, v) in tm {
                            if v.is_object() {
                                vars.insert(k.clone(), v.clone());
                            } else if !v.is_null() {
                                let eff = v.as_str().unwrap_or(k.as_str());
                                if !eff.trim().is_empty() {
                                    let entry = if is_anthropic_npm {
                                        serde_json::json!({ "effort": eff })
                                    } else {
                                        serde_json::json!({ "reasoningEffort": eff })
                                    };
                                    vars.insert(k.clone(), entry);
                                }
                            }
                        }
                        if !vars.is_empty() {
                            mo.insert("variants".into(), Value::Object(vars));
                        } else {
                            mo.remove("variants");
                        }
                    }
                    let mut lim = mo
                        .get("limit")
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    if let Ok(cw) = m.context_window.trim().parse::<u64>() {
                        lim.insert("context".into(), Value::Number(cw.into()));
                    } else if m.context_window.trim().is_empty() {
                        lim.remove("context");
                    }
                    if let Ok(mt) = m.max_tokens.trim().parse::<u64>() {
                        lim.insert("output".into(), Value::Number(mt.into()));
                    } else if m.max_tokens.trim().is_empty() {
                        lim.remove("output");
                    }
                    if !lim.is_empty() {
                        mo.insert("limit".into(), Value::Object(lim));
                    } else {
                        mo.remove("limit");
                    }
                    models_map.insert(mid.to_owned(), Value::Object(mo));
                }
                obj.insert("models".into(), Value::Object(models_map));
            }
            ToolId::OpenClaw => {
                for legacy in ["base_url", "api_key", "model"] {
                    obj.remove(legacy);
                }
                set_or_remove_str(obj, "_providerKey", &self.pi_provider_key);
                set_or_remove_str(obj, "baseUrl", &self.base_url);
                set_or_remove_str(obj, "apiKey", &self.api_key);
                set_or_remove_str(obj, "api", &self.pi_api_format);
                if hdrs_map.is_empty() {
                    obj.remove("headers");
                } else {
                    obj.insert(
                        "headers".into(),
                        Value::Object(
                            hdrs_map
                                .into_iter()
                                .map(|(k, v)| (k, Value::String(v)))
                                .collect(),
                        ),
                    );
                }
                let arr: Vec<Value> = self
                    .pi_models
                    .iter()
                    .filter(|m| !m.id.trim().is_empty())
                    .map(|m| {
                        let mut mo = m.raw_model_json.clone().unwrap_or_default();
                        mo.insert("id".into(), Value::String(m.id.trim().into()));
                        if !m.name.trim().is_empty() {
                            mo.insert("name".into(), Value::String(m.name.trim().into()));
                        }
                        if m.reasoning {
                            mo.insert("reasoning".into(), Value::Bool(true));
                        } else {
                            mo.remove("reasoning");
                        }
                        let mut inputs = vec![Value::String("text".into())];
                        if m.image_input {
                            inputs.push(Value::String("image".into()));
                        }
                        mo.insert("input".into(), Value::Array(inputs));
                        if let Ok(cw) = m.context_window.trim().parse::<u64>() {
                            mo.insert("contextWindow".into(), Value::Number(cw.into()));
                        }
                        if let Ok(mt) = m.max_tokens.trim().parse::<u64>() {
                            mo.insert("maxTokens".into(), Value::Number(mt.into()));
                        }
                        Value::Object(mo)
                    })
                    .collect();
                obj.insert("models".into(), Value::Array(arr));
            }
            ToolId::Mcode => {
                obj.remove("headers");
                set_or_remove_str(obj, "_providerKey", &self.pi_provider_key);
                set_or_remove_str(obj, "name", &self.name);
                obj.insert("kind".into(), Value::String("custom".into()));
                if !obj.get("enabled").is_some_and(Value::is_boolean) {
                    obj.insert("enabled".into(), Value::Bool(true));
                }
                set_or_remove_str(obj, "api", &self.pi_api_format);
                let mut opts = obj
                    .get("options")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                set_or_remove_str(&mut opts, "baseURL", &self.base_url);
                set_or_remove_str(&mut opts, "apiKey", &self.api_key);
                if hdrs_map.is_empty() {
                    opts.remove("headers");
                } else {
                    opts.insert(
                        "headers".into(),
                        Value::Object(
                            hdrs_map
                                .into_iter()
                                .map(|(k, v)| (k, Value::String(v)))
                                .collect(),
                        ),
                    );
                }
                obj.insert("options".into(), Value::Object(opts));
                let mut models_map = serde_json::Map::new();
                for m in &self.pi_models {
                    let mid = m.id.trim();
                    if mid.is_empty() {
                        continue;
                    }
                    let mut mo = m.raw_model_json.clone().unwrap_or_default();
                    if !m.name.trim().is_empty() {
                        mo.insert("name".into(), Value::String(m.name.trim().into()));
                    }
                    if m.reasoning {
                        mo.insert("reasoning".into(), Value::Bool(true));
                    } else {
                        mo.remove("reasoning");
                    }
                    if m.image_input {
                        let mut mod_obj = mo
                            .get("modalities")
                            .and_then(Value::as_object)
                            .cloned()
                            .unwrap_or_default();
                        let mut inputs: Vec<Value> = mod_obj
                            .get("input")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_else(|| vec![Value::String("text".into())]);
                        if !inputs.iter().any(|x| x.as_str() == Some("image")) {
                            inputs.push(Value::String("image".into()));
                        }
                        mod_obj.insert("input".into(), Value::Array(inputs));
                        mod_obj
                            .entry("output")
                            .or_insert_with(|| serde_json::json!(["text"]));
                        mo.insert("modalities".into(), Value::Object(mod_obj));
                    }
                    let mut lim = mo
                        .get("limit")
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    if let Ok(cw) = m.context_window.trim().parse::<u64>() {
                        lim.insert("context".into(), Value::Number(cw.into()));
                    }
                    if let Ok(mt) = m.max_tokens.trim().parse::<u64>() {
                        lim.insert("output".into(), Value::Number(mt.into()));
                    }
                    if !lim.is_empty() {
                        mo.insert("limit".into(), Value::Object(lim));
                    }
                    models_map.insert(mid.to_owned(), Value::Object(mo));
                }
                obj.insert("models".into(), Value::Object(models_map));
            }
            ToolId::Hermes => {
                set_or_remove_str(obj, "_providerKey", &self.pi_provider_key);
                set_or_remove_str(obj, "name", &self.name);
                set_or_remove_str(obj, "base_url", &self.base_url);
                set_or_remove_str(obj, "api_key", &self.api_key);
                set_or_remove_str(obj, "api_mode", &self.pi_api_format);
                if hdrs_map.is_empty() {
                    obj.remove("headers");
                } else {
                    obj.insert(
                        "headers".into(),
                        Value::Object(
                            hdrs_map
                                .into_iter()
                                .map(|(k, v)| (k, Value::String(v)))
                                .collect(),
                        ),
                    );
                }
                if let Some(first) = self.pi_models.iter().find(|m| !m.id.trim().is_empty()) {
                    obj.insert("model".into(), Value::String(first.id.trim().into()));
                } else {
                    obj.remove("model");
                }
                let mut models_map = serde_json::Map::new();
                for m in &self.pi_models {
                    let mid = m.id.trim();
                    if mid.is_empty() {
                        continue;
                    }
                    let mut mo = m.raw_model_json.clone().unwrap_or_default();
                    if let Ok(cw) = m.context_window.trim().parse::<u64>() {
                        mo.insert("context_length".into(), Value::Number(cw.into()));
                    } else if m.context_window.trim().is_empty() {
                        mo.remove("context_length");
                    }
                    if let Ok(mt) = m.max_tokens.trim().parse::<u64>() {
                        mo.insert("max_tokens".into(), Value::Number(mt.into()));
                    } else if m.max_tokens.trim().is_empty() {
                        mo.remove("max_tokens");
                    }
                    if m.reasoning {
                        mo.insert("reasoning".into(), Value::Bool(true));
                    } else {
                        mo.remove("reasoning");
                    }
                    if m.image_input {
                        mo.insert("image_input".into(), Value::Bool(true));
                    } else {
                        mo.remove("image_input");
                    }
                    models_map.insert(mid.to_owned(), Value::Object(mo));
                }
                obj.insert("models".into(), Value::Object(models_map));
            }
            ToolId::Dsh => {
                set_or_remove_str(obj, "_providerKey", &self.pi_provider_key);
                obj.remove("name");
                obj.remove("options");
                obj.remove("baseUrl");
                obj.remove("base_url");
                obj.remove("api_key");
                set_or_remove_str(obj, "displayName", &self.name);
                let safe_api = match self.pi_api_format.trim() {
                    "openai-responses" => "openai-responses",
                    "anthropic-messages" => "anthropic-messages",
                    _ => "openai-completions",
                };
                obj.insert("api".into(), Value::String(safe_api.into()));
                set_or_remove_str(obj, "baseURL", &self.base_url);
                set_or_remove_str(obj, "apiKey", &self.api_key);
                if !self.api_key.trim().is_empty() {
                    let has_env = obj
                        .get("apiKeyEnv")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.trim().is_empty());
                    if !has_env {
                        let route_upper: String = self
                            .pi_provider_key
                            .chars()
                            .map(|c| {
                                if c.is_ascii_alphanumeric() {
                                    c.to_ascii_uppercase()
                                } else {
                                    '_'
                                }
                            })
                            .collect();
                        let ref_name = format!(
                            "DSH_{}_API_KEY",
                            if route_upper.trim_matches('_').is_empty() {
                                "CUSTOM"
                            } else {
                                route_upper.trim_matches('_')
                            }
                        );
                        obj.insert("apiKeyEnv".into(), Value::String(ref_name));
                    }
                }
                if hdrs_map.is_empty() {
                    obj.remove("headers");
                } else {
                    obj.insert(
                        "headers".into(),
                        Value::Object(
                            hdrs_map
                                .into_iter()
                                .map(|(k, v)| (k, Value::String(v)))
                                .collect(),
                        ),
                    );
                }
                if let Some(first) = self.pi_models.iter().find(|m| !m.id.trim().is_empty()) {
                    obj.insert("defaultModel".into(), Value::String(first.id.trim().into()));
                } else {
                    obj.remove("defaultModel");
                }
                if !self.codex_reasoning_effort.trim().is_empty()
                    && self.codex_reasoning_effort != "default"
                {
                    let eff = if self.codex_reasoning_effort == "none" {
                        "off"
                    } else {
                        self.codex_reasoning_effort.trim()
                    };
                    obj.insert("reasoningEffort".into(), Value::String(eff.into()));
                } else {
                    obj.remove("reasoningEffort");
                }
                let models_arr: Vec<Value> = self
                    .pi_models
                    .iter()
                    .filter(|m| !m.id.trim().is_empty())
                    .map(|m| {
                        let mut mo = m.raw_model_json.clone().unwrap_or_default();
                        mo.insert("id".into(), Value::String(m.id.trim().into()));
                        if !m.name.trim().is_empty() {
                            mo.insert("name".into(), Value::String(m.name.trim().into()));
                        }
                        if m.image_input {
                            mo.insert("input".into(), serde_json::json!(["text", "image"]));
                        } else {
                            mo.insert("input".into(), serde_json::json!(["text"]));
                        }
                        if let Ok(cw) = m.context_window.trim().parse::<u64>() {
                            mo.insert("contextWindow".into(), Value::Number(cw.into()));
                        }
                        if let Ok(mt) = m.max_tokens.trim().parse::<u64>() {
                            mo.insert("maxTokens".into(), Value::Number(mt.into()));
                        }
                        Value::Object(mo)
                    })
                    .collect();
                obj.insert("models".into(), Value::Array(models_arr));
            }
            ToolId::Codex => {
                set_or_remove_str(obj, "base_url", &self.base_url);
                set_or_remove_str(obj, "api_key", &self.api_key);
                set_or_remove_str(obj, "model", &self.model);
                set_or_remove_str(obj, "wire_api", &self.codex_wire_api);
                if !self.codex_reasoning_effort.trim().is_empty()
                    && self.codex_reasoning_effort != "default"
                {
                    obj.insert(
                        "reasoning_effort".into(),
                        Value::String(self.codex_reasoning_effort.trim().into()),
                    );
                } else {
                    obj.remove("reasoning_effort");
                }
                let is_true_official = self
                    .editing_id
                    .as_deref()
                    .is_some_and(|id| providers::is_official_provider(ToolId::Codex, id))
                    || (self.category == "official" && self.base_url.trim().is_empty());
                if is_true_official {
                    for k in ["toml", "config", "auth", "base_url", "api_key"] {
                        obj.remove(k);
                    }
                } else {
                    let mut doc = obj
                        .get("toml")
                        .or_else(|| obj.get("config"))
                        .and_then(Value::as_str)
                        .and_then(|s| s.parse::<toml_edit::DocumentMut>().ok())
                        .unwrap_or_default();
                    aitoolplus_core::adapters::codex::normalize_model_providers_tables(&mut doc);
                    let old_pkey = doc
                        .get("model_provider")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                    let reserved = aitoolplus_core::adapters::codex::RESERVED_CODEX_PROVIDER_IDS;
                    let pkey = if let Some(ref existing_k) = old_pkey
                        && !reserved.contains(&existing_k.as_str())
                    {
                        existing_k.clone()
                    } else {
                        let slug = slugify_provider_key(&self.name);
                        if reserved.contains(&slug.as_str()) {
                            format!("{slug}-custom")
                        } else {
                            slug
                        }
                    };
                    let display_name = if !self.name.trim().is_empty() {
                        self.name.trim()
                    } else {
                        pkey.as_str()
                    };
                    if !self.model.trim().is_empty() {
                        doc["model"] = toml_edit::value(self.model.trim());
                    } else {
                        doc.remove("model");
                    }
                    if !self.codex_reasoning_effort.trim().is_empty()
                        && self.codex_reasoning_effort != "default"
                    {
                        doc["model_reasoning_effort"] =
                            toml_edit::value(self.codex_reasoning_effort.trim());
                    } else {
                        doc.remove("model_reasoning_effort");
                    }
                    doc["model_provider"] = toml_edit::value(pkey.as_str());
                    if doc.get("model_providers").is_none() {
                        let mut parent = toml_edit::Table::new();
                        parent.set_implicit(true);
                        doc.as_table_mut()
                            .insert("model_providers", toml_edit::Item::Table(parent));
                    }
                    if let Some(providers) =
                        doc.get_mut("model_providers").and_then(|v| v.as_table_mut())
                    {
                        let migrated_old = old_pkey
                            .as_deref()
                            .filter(|old_k| *old_k != pkey)
                            .and_then(|old_k| providers.remove(old_k));
                        if !providers.contains_key(pkey.as_str()) {
                            let new_tbl = migrated_old
                                .and_then(|item| match item {
                                    toml_edit::Item::Table(t) => Some(t),
                                    toml_edit::Item::Value(toml_edit::Value::InlineTable(it)) => {
                                        Some(it.into_table())
                                    }
                                    _ => None,
                                })
                                .unwrap_or_default();
                            providers.insert(pkey.as_str(), toml_edit::Item::Table(new_tbl));
                        }
                        if let Some(provider_tbl) =
                            providers.get_mut(pkey.as_str()).and_then(|v| v.as_table_mut())
                        {
                            provider_tbl.insert("name", toml_edit::value(display_name));
                            if !self.base_url.trim().is_empty() {
                                provider_tbl.insert("base_url", toml_edit::value(self.base_url.trim()));
                            }
                            let safe_wire = match self.codex_wire_api.trim() {
                                "chat" | "openai_chat" => "chat",
                                _ => "responses",
                            };
                            provider_tbl.insert("wire_api", toml_edit::value(safe_wire));
                            if !self.api_key.trim().is_empty() {
                                if provider_tbl.contains_key("experimental_bearer_token") {
                                    provider_tbl.insert(
                                        "experimental_bearer_token",
                                        toml_edit::value(self.api_key.trim()),
                                    );
                                }
                            } else {
                                provider_tbl.remove("experimental_bearer_token");
                                provider_tbl.remove("api_key");
                            }
                        }
                    }
                    aitoolplus_core::adapters::codex::ensure_model_provider_names(
                        &mut doc,
                        Some(display_name),
                    );
                    let rendered = doc.to_string();
                    obj.insert("toml".into(), Value::String(rendered.clone()));
                    obj.insert("config".into(), Value::String(rendered));
                    if !self.api_key.trim().is_empty() {
                        obj.insert(
                            "auth".into(),
                            serde_json::json!({ "OPENAI_API_KEY": self.api_key.trim() }),
                        );
                    } else {
                        obj.remove("auth");
                    }
                }
                let cat_arr: Vec<Value> = self
                    .codex_catalog_models
                    .iter()
                    .filter(|m| !m.model.trim().is_empty())
                    .map(|m| {
                        let mut mo = serde_json::Map::new();
                        if !m.display_name.trim().is_empty() {
                            mo.insert("displayName".into(), Value::String(m.display_name.trim().into()));
                        }
                        mo.insert("model".into(), Value::String(m.model.trim().into()));
                        if let Ok(cw) = m.context_window.trim().parse::<u64>() {
                            mo.insert("contextWindow".into(), Value::Number(cw.into()));
                        }
                        let lvls: Vec<Value> = m
                            .reasoning_levels
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|s| Value::String(s.to_owned()))
                            .collect();
                        if !lvls.is_empty() {
                            mo.insert("reasoningLevels".into(), Value::Array(lvls));
                        }
                        Value::Object(mo)
                    })
                    .collect();
                if !cat_arr.is_empty() {
                    obj.insert(
                        "modelCatalog".into(),
                        serde_json::json!({ "models": cat_arr }),
                    );
                } else {
                    obj.remove("modelCatalog");
                }
            }
            ToolId::Grok => {
                let is_true_official = self
                    .editing_id
                    .as_deref()
                    .is_some_and(|id| providers::is_official_provider(ToolId::Grok, id))
                    || (self.category == "official" && self.base_url.trim().is_empty());
                if is_true_official {
                    for k in ["base_url", "api_key", "model", "config", "toml", "modelCatalog"] {
                        obj.remove(k);
                    }
                } else {
                    set_or_remove_str(obj, "base_url", &self.base_url);
                    set_or_remove_str(obj, "api_key", &self.api_key);
                    set_or_remove_str(obj, "model", &self.model);
                    if let Some(arr) = obj.get_mut("modelCatalog").and_then(Value::as_array_mut)
                        && let Some(first) = arr.first_mut().and_then(Value::as_object_mut)
                    {
                        if !self.name.trim().is_empty() {
                            first.insert("name".into(), Value::String(self.name.trim().into()));
                        }
                        if !self.model.trim().is_empty() {
                            first.insert("key".into(), Value::String(self.model.trim().into()));
                            first.insert("model".into(), Value::String(self.model.trim().into()));
                        }
                        set_or_remove_str(first, "base_url", &self.base_url);
                        set_or_remove_str(first, "api_key", &self.api_key);
                        if !hdrs_map.is_empty() {
                            first.insert(
                                "extra_headers".into(),
                                Value::Object(
                                    hdrs_map
                                        .iter()
                                        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                                        .collect(),
                                ),
                            );
                        }
                    }
                    if let Some(cfg_str) = obj
                        .get("config")
                        .or_else(|| obj.get("toml"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        && let Ok(mut doc) = cfg_str.parse::<toml_edit::DocumentMut>()
                    {
                        let has_model_entries = doc
                            .get("model")
                            .and_then(|v| v.as_table_like())
                            .is_some_and(|t| !t.is_empty());
                        if has_model_entries {
                            let target_key = doc
                                .get("models")
                                .and_then(|v| v.as_table_like())
                                .and_then(|t| t.get("default"))
                                .and_then(|v| v.as_str())
                                .map(str::trim)
                                .filter(|s| {
                                    !s.is_empty()
                                        && doc
                                            .get("model")
                                            .and_then(|v| v.as_table_like())
                                            .is_some_and(|m| m.contains_key(s))
                                })
                                .map(str::to_owned)
                                .or_else(|| {
                                    doc.get("model")
                                        .and_then(|v| v.as_table_like())
                                        .and_then(|m| m.iter().next().map(|(k, _)| k.to_owned()))
                                });
                            if let Some(tk) = target_key {
                                if let Some(model_tbl) =
                                    doc.get_mut("model").and_then(|v| v.as_table_like_mut())
                                    && let Some(entry_tbl) =
                                        model_tbl.get_mut(&tk).and_then(|v| v.as_table_like_mut())
                                {
                                    let display = if !self.name.trim().is_empty() {
                                        self.name.trim()
                                    } else {
                                        tk.as_str()
                                    };
                                    entry_tbl.insert("name", toml_edit::value(display));
                                    if !self.base_url.trim().is_empty() {
                                        entry_tbl.insert(
                                            "base_url",
                                            toml_edit::value(self.base_url.trim()),
                                        );
                                    } else {
                                        entry_tbl.remove("base_url");
                                    }
                                    if !self.api_key.trim().is_empty() {
                                        entry_tbl
                                            .insert("api_key", toml_edit::value(self.api_key.trim()));
                                    } else {
                                        entry_tbl.remove("api_key");
                                    }
                                    if !self.model.trim().is_empty() {
                                        entry_tbl
                                            .insert("model", toml_edit::value(self.model.trim()));
                                    } else {
                                        entry_tbl.remove("model");
                                    }
                                    if !hdrs_map.is_empty() {
                                        let mut ht = toml_edit::Table::new();
                                        for (hk, hv) in &hdrs_map {
                                            ht.insert(hk, toml_edit::value(hv.as_str()));
                                        }
                                        entry_tbl.insert("extra_headers", toml_edit::Item::Table(ht));
                                    }
                                }
                                let has_default = doc
                                    .get("models")
                                    .and_then(|v| v.as_table_like())
                                    .and_then(|t| t.get("default"))
                                    .and_then(|v| v.as_str())
                                    .is_some_and(|s| !s.trim().is_empty());
                                if !has_default {
                                    if doc.get("models").is_none() {
                                        doc.as_table_mut().insert(
                                            "models",
                                            toml_edit::Item::Table(toml_edit::Table::new()),
                                        );
                                    }
                                    if let Some(models_tbl) =
                                        doc.get_mut("models").and_then(|v| v.as_table_like_mut())
                                    {
                                        models_tbl.insert("default", toml_edit::value(tk.as_str()));
                                    }
                                }
                            }
                        }
                        doc.remove("base_url");
                        doc.remove("api_key");
                        if doc.get("model").is_some_and(|v| !v.is_table_like()) {
                            doc.remove("model");
                        }
                        obj.insert("config".into(), Value::String(doc.to_string()));
                    }
                }
            }
            ToolId::Kimi => {
                set_or_remove_str(obj, "base_url", &self.base_url);
                set_or_remove_str(obj, "api_key", &self.api_key);
                set_or_remove_str(obj, "model", &self.model);
                if let Some(arr) = obj.get_mut("modelCatalog").and_then(Value::as_array_mut) {
                    if let Some(first) = arr.first_mut().and_then(Value::as_object_mut) {
                        if !self.model.trim().is_empty() {
                            first.insert("key".into(), Value::String(self.model.trim().into()));
                            first.insert("model".into(), Value::String(self.model.trim().into()));
                        }
                        if !self.name.trim().is_empty() {
                            first.insert(
                                "display_name".into(),
                                Value::String(self.name.trim().into()),
                            );
                        }
                        set_or_remove_str(first, "base_url", &self.base_url);
                        set_or_remove_str(first, "api_key", &self.api_key);
                    }
                } else if let Some(cat) = obj.get_mut("modelCatalog").and_then(Value::as_object_mut)
                    && let Some(provs) = cat.get_mut("providers").and_then(Value::as_object_mut)
                {
                    for (_, pv) in provs.iter_mut() {
                        if let Some(po) = pv.as_object_mut() {
                            set_or_remove_str(po, "base_url", &self.base_url);
                            set_or_remove_str(po, "api_key", &self.api_key);
                        }
                    }
                }
            }
            _ => {
                set_or_remove_str(obj, "base_url", &self.base_url);
                set_or_remove_str(obj, "api_key", &self.api_key);
                set_or_remove_str(obj, "model", &self.model);
            }
        }

        let mut meta = self.base_meta.clone();
        meta.api_format = if self.tool == ToolId::Codex && self.api_format != "anthropic" {
            Some(
                match self.codex_wire_api.trim() {
                    "chat" | "openai_chat" => "openai_chat",
                    _ => "openai_responses",
                }
                .to_owned(),
            )
        } else {
            opt_string(&self.api_format)
        };
        meta.custom_user_agent = opt_string(&self.custom_user_agent);
        let ch: Vec<CustomHeaderItem> = self
            .custom_headers_list
            .iter()
            .filter(|h| !h.key.trim().is_empty() && !h.value.trim().is_empty())
            .map(|h| CustomHeaderItem {
                name: h.key.trim().to_owned(),
                value: h.value.trim().to_owned(),
            })
            .collect();
        meta.custom_headers = if ch.is_empty() { None } else { Some(ch) };
        meta.billing_enabled = if self.billing_enabled { Some(true) } else { None };
        meta.cost_multiplier = opt_string(&self.cost_multiplier);
        meta.pricing_model_source = if self.pricing_model_source != "inherit"
            && !self.pricing_model_source.trim().is_empty()
        {
            Some(self.pricing_model_source.trim().to_owned())
        } else {
            None
        };
        let rw: Vec<ModelRewriteRule> = self
            .model_rewrites
            .iter()
            .filter(|r| !r.from.trim().is_empty() && !r.to.trim().is_empty())
            .map(|r| ModelRewriteRule {
                from: r.from.trim().to_owned(),
                to: r.to.trim().to_owned(),
            })
            .collect();
        meta.model_rewrites = if rw.is_empty() { None } else { Some(rw) };
        Ok((settings, meta))
    }
}

fn opt_string(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_owned())
    }
}

fn set_or_remove_str(map: &mut serde_json::Map<String, Value>, key: &str, val: &str) {
    let t = val.trim();
    if t.is_empty() {
        map.remove(key);
    } else {
        map.insert(key.into(), Value::String(t.into()));
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PromptDialogDraft {
    pub editing_id: Option<String>,
    pub tool: ToolId,
    pub name: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeEditDraft {
    pub label: String,
    pub path: PathBuf,
    pub content: String,
    pub file_size_bytes: u64,
    pub too_large: bool,
}

const MAX_INLINE_RUNTIME_EDIT_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    DeleteProvider(ToolId, String),
    DeletePrompt(ToolId, String),
    DeleteAntigravityAccount(String),
    DeleteMcpServer(String),
    DeleteSkill(String),
    DeleteSession(SessionMeta),
    DeletePricing(String),
    RebuildCodexUsage,
    DeleteBackupFile(PathBuf),
    RestoreBackup(PathBuf),
    RestoreSkillsToPlain,
    BatchDeleteSkills(Vec<String>),
    OverwriteGitSkills {
        cloned: aitoolplus_core::skill_git::ClonedGitSkillRepo,
        selected_subpaths: Vec<String>,
    },
    OverwriteImportSkillDir(PathBuf),
    OverwriteInstallSkillZip(PathBuf),
    UninstallPlugin(aitoolplus_core::plugin_manager::PluginApp, String, String),
    RemovePluginMarketplace(aitoolplus_core::plugin_manager::PluginApp, String),
}

// --- Phase 2 & 3 view enums / drafts ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntigravityPageTab {
    #[default]
    Accounts,
    Plugins,
    Sessions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntigravityTierFilter {
    #[default]
    All,
    Pro,
    Plus,
    Ultra,
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntigravityQuotaWindow {
    #[default]
    FiveHours,
    Weekly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionScope {
    Tool(ToolId),
    Antigravity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionSourceFilter {
    pub value: Option<&'static str>,
    pub label_zh: &'static str,
    pub label_en: &'static str,
    pub icon: Option<&'static str>,
}

impl SessionScope {
    pub fn tool_id(self) -> Option<ToolId> {
        match self {
            Self::Tool(t) => Some(t),
            Self::Antigravity => None,
        }
    }

    pub fn search_scopes(self) -> Vec<String> {
        match self {
            Self::Tool(t) => vec![t.key().to_owned()],
            Self::Antigravity => vec!["antigravity:cli".to_owned(), "antigravity:app".to_owned()],
        }
    }

    pub fn source_filters(self) -> &'static [SessionSourceFilter] {
        match self {
            Self::Antigravity => &[
                SessionSourceFilter {
                    value: None,
                    label_zh: "全部",
                    label_en: "All",
                    icon: None,
                },
                SessionSourceFilter {
                    value: Some("antigravity:cli"),
                    label_zh: "终端 CLI",
                    label_en: "Terminal CLI",
                    icon: Some(crate::ui::icons::TERMINAL_SVG),
                },
                SessionSourceFilter {
                    value: Some("antigravity:app"),
                    label_zh: "桌面应用 App",
                    label_en: "Desktop App",
                    icon: Some(crate::ui::icons::CODE_SVG),
                },
            ],
            Self::Tool(_) => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntigravityAddTab {
    #[default]
    OAuth,
    Token,
    Import,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AntigravityAddDraft {
    pub tab: AntigravityAddTab,
    pub refresh_token: String,
    pub label: String,
    pub oauth_url: Option<String>,
    pub oauth_manual_input: String,
    pub oauth_status: Option<String>,
    pub oauth_copied: bool,
    pub busy: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageRangeSelection {
    #[default]
    Today,
    Hours24,
    Days7,
    Days14,
    Days30,
    All,
    Custom {
        start_ts: i64,
        end_ts: i64,
    },
}

impl UsageRangeSelection {
    pub fn is_all(self) -> bool {
        matches!(self, Self::All)
    }

    pub fn timestamps(self) -> (Option<i64>, Option<i64>) {
        let now = chrono::Local::now();
        let end_ts = now.timestamp();
        match self {
            Self::Today => {
                let start = now
                    .date_naive()
                    .and_hms_opt(0, 0, 0)
                    .and_then(|n| chrono::TimeZone::from_local_datetime(&chrono::Local, &n).earliest())
                    .map(|dt| dt.timestamp())
                    .unwrap_or(end_ts - 86_400);
                (Some(start), Some(end_ts))
            }
            Self::Hours24 => (Some(end_ts - 86_400), Some(end_ts)),
            Self::Days7 => (Some(end_ts - 7 * 86_400), Some(end_ts)),
            Self::Days14 => (Some(end_ts - 14 * 86_400), Some(end_ts)),
            Self::Days30 => (Some(end_ts - 30 * 86_400), Some(end_ts)),
            Self::All => (None, None),
            Self::Custom { start_ts, end_ts } => (Some(start_ts), Some(end_ts)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageSubTab {
    #[default]
    Logs,
    Providers,
    Models,
    Pricing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageChartMetric {
    Cost,
    Requests,
    #[default]
    Tokens,
    HitRate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageChartType {
    Area,
    #[default]
    Bar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageStatsSortKey {
    Name,
    #[default]
    Requests,
    Cost,
    Tokens,
    HitRate,
    SuccessRate,
    Speed,
    FirstToken,
    AvgCost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortDir {
    Asc,
    #[default]
    Desc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GatewayTab {
    #[default]
    Overview,
    Failover,
    Requests,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SkillsPageTab {
    #[default]
    Installed,
    Store,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SkillStoreSource {
    #[default]
    SkillsSh,
    Repos,
}

#[derive(Debug, Clone, PartialEq)]
pub struct McpDialogDraft {
    pub editing_id: Option<String>,
    pub name: String,
    pub server_type: McpServerType,
    pub command: String,
    pub args: String,
    pub url: String,
    pub env_json: String,
    pub headers_json: String,
    pub group: String,
    pub enabled_tools: Vec<ToolId>,
}

#[derive(Debug, Clone)]
pub struct SkillMultiSelectItem {
    pub key: String,
    pub name: String,
    pub subtitle: String,
    pub description: Option<String>,
    pub badge: Option<String>,
}

#[derive(Debug, Clone)]
pub enum SkillMultiSelectMode {
    BatchDelete,
    InstallFromGit {
        cloned: aitoolplus_core::skill_git::ClonedGitSkillRepo,
    },
}

#[derive(Debug, Clone)]
pub struct SkillMultiSelectModalState {
    pub title: String,
    pub subtitle: String,
    pub mode: SkillMultiSelectMode,
    pub items: Vec<SkillMultiSelectItem>,
    pub busy: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SkillMetadataDraft {
    pub skill_id: String,
    pub group: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SkillAddTagDraft {
    pub skill_id: String,
    pub tag: String,
}

#[derive(Debug, Clone)]
pub struct SkillDetailDraft {
    pub skill: Skill,
    pub docs: Vec<(String, String)>,
    pub active_doc: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BackupFileEntry {
    pub name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub modified_ts: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    Ready,
    Installing,
    Failed,
}

#[derive(Debug, Clone)]
pub struct ConfirmModal {
    pub title: SharedString,
    pub message: SharedString,
    pub action: ConfirmAction,
}

/// Convert `ThemeMode` to NSH's native `Appearance`.
pub fn mode_to_appearance(mode: ThemeMode) -> Appearance {
    match mode {
        ThemeMode::Dark => Appearance::Dark,
        ThemeMode::Light => Appearance::Light,
        ThemeMode::System => Appearance::System,
    }
}

/// App-level state handle (`Copy`), provided via context at the root component.
#[derive(Clone, Copy)]
pub struct AppStore {
    root_owner: Owner,
    paths: Stored<Arc<Paths>>,
    store: Signal<Store>,
    settings: Signal<AppSettings>,
    language: Signal<Language>,
    pub visible_tools: Signal<Vec<String>>,
    pub proxy_active: Signal<bool>,
    pub usage_currency_rate: Signal<(String, u64)>,
    pub usage_log_columns: Signal<std::collections::BTreeMap<String, bool>>,
    pub usage_sidebar_today_items: Signal<Vec<String>>,
    pub usage_today_summary: Signal<Option<UsageSummary>>,
    pub usage_pricing_source: Signal<String>,
    pub usage_pricing_include_common: Signal<bool>,
    pub usage_pricing_selected_models: Signal<Vec<String>>,
    store_write_lock: Stored<Arc<std::sync::Mutex<()>>>,
    store_write_seq: Stored<Arc<AtomicU64>>,
    settings_write_lock: Stored<Arc<std::sync::Mutex<()>>>,
    settings_write_seq: Stored<Arc<AtomicU64>>,
    page: Signal<Page>,
    tool_tab: Signal<ToolTab>,
    settings_tab: Signal<SettingsTab>,
    window_open: Signal<bool>,
    main_window_ref: Stored<Option<nsh_core::element::desktop::WindowRef>>,
    toast: Signal<Option<ToastMessage>>,
    toast_seq: Stored<u64>,
    toast_task: Stored<Option<Spawned<()>>>,
    pub provider_dialog: Signal<Option<ProviderDialogDraft>>,
    pub provider_raw_json: Signal<String>,
    pub prompt_dialog: Signal<Option<PromptDialogDraft>>,
    pub runtime_edit: Signal<Option<RuntimeEditDraft>>,
    pub runtime_rev: Signal<u64>,
    pub sidebar_collapsed: Signal<bool>,
    pub confirm_modal: Signal<Option<ConfirmModal>>,
    pub prompt_search: Signal<String>,
    pub provider_test_results: Signal<BTreeMap<String, ConnectivityResult>>,
    pub provider_testing: Signal<bool>,
    pub provider_testing_ids: Signal<HashSet<String>>,
    pub provider_fetching_ids: Signal<HashSet<String>>,
    pub usage_backfilling: Signal<bool>,
    pub ag_import_busy: Signal<Option<&'static str>>,
    pub pi_model_settings: Signal<aitoolplus_core::pi_pages::PiModelSettings>,
    pub local_env_tools: Signal<Vec<ToolStatus>>,
    pub local_env_loading: Signal<bool>,
    pub local_env_loaded: Signal<bool>,
    pub local_env_busy: Signal<Option<String>>,
    pub update_checking: Signal<bool>,
    pub update_status: Signal<Option<String>>,
    pub update_source: Signal<Option<String>>,
    pub update_info: Signal<Option<aitoolplus_core::updater::UpdateInfo>>,
    pub update_phase: Signal<UpdatePhase>,
    pub update_progress: Signal<Option<(u64, Option<u64>)>>,
    pub update_downloaded_path: Signal<Option<PathBuf>>,
    pub update_error: Signal<Option<String>>,
    update_cancel: Stored<Option<Arc<AtomicBool>>>,
    update_silent_in_flight: Stored<bool>,
    update_nsh_asset: Stored<Option<crate::nsh_update::NshSignedAsset>>,
    last_runtime_write_ms: Stored<Arc<AtomicU64>>,
    pub(crate) gateway_handle: Stored<Option<Arc<GatewayServerHandle>>>,

    // Phase 2A: Antigravity
    pub ag_store: Signal<Option<AntigravityStore>>,
    pub ag_loaded: Signal<bool>,
    pub ag_loading: Signal<bool>,
    pub ag_tab: Signal<AntigravityPageTab>,
    pub ag_tier_filter: Signal<AntigravityTierFilter>,
    pub ag_quota_window: Signal<AntigravityQuotaWindow>,
    pub ag_search: Signal<String>,
    pub ag_refreshing_all: Signal<bool>,
    pub ag_refreshing_ids: Signal<HashSet<String>>,
    pub ag_add_dialog: Signal<Option<AntigravityAddDraft>>,
    pub(crate) ag_oauth_session: Stored<Option<Arc<OAuthServerSession>>>,
    pub ag_details_account: Signal<Option<AntigravityAccount>>,
    pub ag_device_modal: Signal<Option<(AntigravityAccount, DeviceProfile)>>,
    pub ag_label_modal: Signal<Option<(String, String)>>,

    // Phase 2B: Usage Analytics (cc-switch v4 parity)
    pub usage_range: Signal<UsageRangeSelection>,
    pub usage_app_filter: Signal<Option<String>>,
    pub usage_provider_filter: Signal<Option<String>>,
    pub usage_model_filter: Signal<Option<String>>,
    pub usage_subtab: Signal<UsageSubTab>,
    pub usage_chart_metric: Signal<UsageChartMetric>,
    pub usage_chart_type: Signal<UsageChartType>,
    pub usage_page_num: Signal<u32>,
    pub usage_status_filter: Signal<Option<u16>>,
    pub usage_loaded: Signal<bool>,
    pub usage_refreshing: Signal<bool>,
    pub usage_syncing: Signal<bool>,
    pub usage_summary: Signal<Option<UsageSummary>>,
    pub usage_trends: Signal<Vec<DailyStats>>,
    pub usage_provider_stats: Signal<Vec<ProviderStats>>,
    pub usage_provider_options: Signal<Vec<ProviderStats>>,
    pub usage_model_stats: Signal<Vec<ModelStats>>,
    pub usage_model_options: Signal<Vec<ModelStats>>,
    pub usage_logs: Signal<PaginatedLogs>,
    pub usage_pricing: Signal<Vec<ModelPricingInfo>>,
    pub usage_app_pricing: Signal<Vec<aitoolplus_core::usage::AppPricingConfig>>,
    pub usage_unpriced_models: Signal<Vec<String>>,
    pub usage_refresh_interval_secs: Signal<u64>,
    pub usage_models_dev_syncing: Signal<bool>,
    pub usage_load_failed: Signal<bool>,
    pub usage_load_error: Signal<Option<String>>,
    pub usage_hero_more_open: Signal<bool>,
    pub usage_settings_open: Signal<bool>,
    pub usage_detail_log: Signal<Option<aitoolplus_core::usage::RequestLogDetail>>,
    pub usage_last_sync_epoch: Signal<Option<i64>>,
    pub usage_heatmap_days: Signal<Vec<DailyStats>>,
    pub usage_first_date: Signal<Option<String>>,
    pub usage_heatmap_show_earlier: Signal<bool>,
    pub usage_heatmap_range_mode: Signal<bool>,
    pub usage_heatmap_selection: Signal<Option<(chrono::NaiveDate, chrono::NaiveDate)>>,
    pub usage_heatmap_drawer_trends: Signal<Vec<DailyStats>>,
    pub usage_heatmap_drawer_loading: Signal<bool>,
    pub usage_provider_sort: Signal<(UsageStatsSortKey, SortDir)>,
    pub usage_model_sort: Signal<(UsageStatsSortKey, SortDir)>,
    pub usage_provider_page: Signal<u32>,
    pub usage_model_page: Signal<u32>,
    pub usage_rebuilding_codex: Signal<bool>,
    pub usage_rates_fetching: Signal<bool>,
    pub(crate) usage_db: Stored<Option<aitoolplus_core::usage::UsageDb>>,
    pub(crate) usage_auto_refresh_task: Stored<Option<Spawned<()>>>,
    pub(crate) usage_startup_sync_started: Stored<bool>,
    pub(crate) usage_last_sync_at: Stored<Option<std::time::Instant>>,
    pub(crate) usage_last_refresh_at: Stored<Option<std::time::Instant>>,
    pub(crate) usage_today_last_refresh_at: Stored<Option<std::time::Instant>>,
    pub(crate) usage_refresh_gen: Stored<u64>,
    pub(crate) usage_refresh_pending: Stored<bool>,
    pub(crate) usage_hm_drawer_gen: Stored<u64>,
    pub usage_pricing_search: Signal<String>,
    pub usage_pricing_dialog: Signal<Option<ModelPricingInfo>>,
    pub usage_pricing_catalog: Signal<Vec<aitoolplus_core::usage::ModelsDevEntry>>,
    pub usage_pricing_catalog_loading: Signal<bool>,
    pub usage_pricing_catalog_source_loaded: Signal<Option<String>>,
    pub usage_pricing_picker_open: Signal<bool>,
    pub usage_pricing_sync_picker_open: Signal<bool>,
    pub usage_billing_defaults_open: Signal<bool>,
    pub usage_hovered_idx: Signal<Option<usize>>,

    // Phase 2C: Sessions & Detail
    pub tool_sessions: Signal<Option<(SessionScope, Vec<SessionMeta>)>>,
    pub tool_sessions_loading: Signal<bool>,
    pub(crate) tool_sessions_gen: Stored<u64>,
    pub session_source_filter: Signal<Option<String>>,
    pub session_search_query: Signal<String>,
    pub(crate) session_search_seq: Stored<u64>,
    pub session_content_hits: Signal<HashMap<String, ContentHit>>,
    pub open_session: Signal<Option<(Option<ToolId>, SessionMeta)>>,
    pub session_messages: Signal<Vec<SessionMessage>>,
    pub session_messages_loading: Signal<bool>,
    pub(crate) session_detail_seq: Stored<u64>,
    pub session_role_filter: Signal<Option<String>>,
    pub session_expanded_blocks: Signal<HashSet<String>>,
    pub session_rename_modal: Signal<Option<(SessionMeta, String)>>,
    pub session_cleanup_modal: Signal<Option<String>>,
    pub session_cleanup_candidates: Signal<Option<(SessionScope, Vec<SessionMeta>)>>,
    pub session_cleanup_scanning: Signal<bool>,
    pub(crate) session_cleanup_gen: Stored<u64>,

    // Phase 3A: Local Gateway
    pub gw_tab: Signal<GatewayTab>,
    pub gw_status: Signal<Option<GatewayStatus>>,
    pub gw_takeovers: Signal<Vec<GatewayCliTakeoverStatus>>,
    pub gw_requests: Signal<Vec<GatewayRequestLogSummary>>,
    pub gw_selected_request: Signal<Option<GatewayRequestLogDetail>>,
    pub gw_settings: Signal<GatewaySettings>,
    pub gw_busy: Signal<bool>,

    // Phase 3B: MCP & Skills
    pub mcp_search: Signal<String>,
    pub mcp_dialog: Signal<Option<McpDialogDraft>>,
    pub mcp_import_json_modal: Signal<Option<String>>,
    pub skills_tab: Signal<SkillsPageTab>,
    pub skill_search: Signal<String>,
    pub skills_tool_filter: Signal<Option<ToolId>>,
    pub skill_git_modal: Signal<Option<String>>,
    pub skill_detail_modal: Signal<Option<SkillDetailDraft>>,
    pub skill_multi_select_modal: Signal<Option<SkillMultiSelectModalState>>,
    pub skill_multi_select_search: Signal<String>,
    pub skill_multi_select_selected: Signal<std::collections::HashSet<String>>,
    pub skill_metadata_modal: Signal<Option<SkillMetadataDraft>>,
    pub skill_add_tag_modal: Signal<Option<SkillAddTagDraft>>,
    pub skill_store_source: Signal<SkillStoreSource>,
    pub skill_store_search: Signal<String>,
    pub skill_store_query: Signal<String>,
    pub skill_store_error: Signal<Option<String>>,
    pub skill_store_repos_search: Signal<String>,
    pub skill_store_repo_filter: Signal<String>,
    pub skill_store_status_filter: Signal<String>,
    pub skill_store_sort: Signal<aitoolplus_core::skills::StoreSkillSort>,
    pub skill_store_meta_loading: Signal<bool>,
    pub(crate) skill_store_meta_gen: Stored<u64>,
    pub skill_store_meta_rev: Signal<u64>,
    pub skill_store_results: Signal<Vec<StoreSkillItem>>,
    pub skill_store_loading: Signal<bool>,
    pub skill_store_installing: Signal<Option<String>>,
    pub skill_repo_manager_open: Signal<bool>,
    pub skill_new_repo_url: Signal<String>,
    pub skill_new_repo_branch: Signal<String>,
    pub skills_busy: Signal<bool>,
    pub skills_busy_action: Signal<Option<&'static str>>,
    pub skills_update_progress: Signal<Option<(usize, usize)>>,

    // Phase 3C: Extensions, Plugins, Addons, Backup & Import
    pub pi_extensions: Signal<Option<Result<aitoolplus_core::pi_extensions::PiExtensionListResult, String>>>,
    pub pi_extensions_loading: Signal<bool>,
    pub pi_ext_installing: Signal<bool>,
    pub pi_ext_input: Signal<String>,
    pub pi_other_json: Signal<String>,
    pub pi_other_loaded: Signal<bool>,
    pub plugin_search: Signal<String>,
    pub plugin_discover_page: Signal<usize>,
    pub plugin_market_page: Signal<usize>,
    pub pm_installed: Signal<BTreeMap<aitoolplus_core::plugin_manager::PluginApp, Result<Vec<aitoolplus_core::plugin_manager::PluginEntry>, String>>>,
    pub pm_installed_loading: Signal<HashSet<aitoolplus_core::plugin_manager::PluginApp>>,
    pub pm_catalog: Signal<BTreeMap<aitoolplus_core::plugin_manager::PluginApp, Result<Vec<aitoolplus_core::plugin_manager::PluginEntry>, String>>>,
    pub pm_catalog_loading: Signal<HashSet<aitoolplus_core::plugin_manager::PluginApp>>,
    pub pm_marketplaces: Signal<BTreeMap<aitoolplus_core::plugin_manager::PluginApp, Result<Vec<aitoolplus_core::plugin_manager::PluginMarketplace>, String>>>,
    pub pm_marketplaces_loading: Signal<HashSet<aitoolplus_core::plugin_manager::PluginApp>>,
    pub pm_busy_keys: Signal<HashSet<String>>,
    pub pm_add_market_modal: Signal<Option<(aitoolplus_core::plugin_manager::PluginApp, String)>>,
    pub pm_confirm_install: Signal<Option<(aitoolplus_core::plugin_manager::PluginApp, aitoolplus_core::plugin_manager::PluginEntry)>>,
    pub claude_marketplace_input: Signal<String>,
    pub addon_draft_name: Signal<String>,
    pub addon_draft_json: Signal<String>,
    pub backup_files: Signal<Vec<BackupFileEntry>>,
    pub backup_busy: Signal<bool>,
    pub backup_busy_action: Signal<Option<&'static str>>,
    pub webdav_cfg: Signal<aitoolplus_core::settings::WebDavConfig>,
    pub s3_cfg: Signal<aitoolplus_core::settings::S3Config>,
    pub cc_switch_path: Signal<String>,
    pub cc_switch_busy: Signal<bool>,
    pub cc_switch_busy_action: Signal<Option<&'static str>>,

    // Phase 4: Local AI HTTP API + Managed Skill
    pub agent_api_status: Signal<crate::agent_api::AgentApiStatus>,
    pub agent_api_history_open: Signal<bool>,
    pub agent_api_custom_skill_dir: Signal<String>,
}

impl AppStore {
    /// Load store and settings from `Paths::system()` (honoring `AITOOLPLUS_HOME` / `AITOOLPLUS_APPDATA`).
    pub fn load() -> Self {
        let mut paths = Paths::system();
        let _ = std::fs::create_dir_all(&paths.app_data);
        let settings = AppSettings::load(&paths.settings_file());
        aitoolplus_core::settings::apply_proxy_env(&settings);
        for (key, value) in &settings.tool_root_overrides {
            if let Some(tool) = ToolId::from_key(key)
                && !value.trim().is_empty()
            {
                paths.tool_roots.insert(tool, PathBuf::from(value));
            }
        }
        let store_data = StoreHandle::open(&paths)
            .map(|h| h.store().clone())
            .unwrap_or_default();
        let initial_page = if settings.last_page.trim().is_empty() {
            Page::Tool(ToolId::ClaudeCode)
        } else {
            Page::from_key(&settings.last_page)
        };
        let pi_ms = aitoolplus_core::pi_pages::read_model_settings(&paths).unwrap_or_default();
        let gw_settings = GatewaySettings::load(&paths);
        let cc_default = aitoolplus_core::cc_switch_import::detect_cc_switch_db(&paths)
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let webdav_cfg = settings.webdav.clone();
        let s3_cfg = settings.s3.clone();
        let initial_lang = settings.language;
        let initial_window_open = !(os().is_desktop() && settings.start_minimized);
        let initial_visible_tools = settings.visible_tools.clone();
        let initial_proxy_active =
            settings.proxy_mode == aitoolplus_core::settings::ProxyMode::Custom
                && !settings.proxy_url.trim().is_empty();
        let (init_cur_meta, init_cur_rate) =
            crate::pages::usage_page::format::resolve_currency_rate(&settings);
        let initial_usage_currency_rate = (init_cur_meta.code.to_string(), init_cur_rate.to_bits());
        let initial_usage_log_columns = settings.usage_log_columns.clone();
        let initial_usage_sidebar_today_items = settings.usage_sidebar_today_items.clone();
        let initial_usage_pricing_source = settings.usage_pricing_source.clone();
        let initial_usage_pricing_include_common = settings.usage_pricing_include_common;
        let initial_usage_pricing_selected_models = settings.usage_pricing_selected_models.clone();
        let initial_usage_refresh_secs = settings.usage_refresh_interval_secs;
        let initial_usage_chart_type = if settings.usage_chart_type == "area" {
            UsageChartType::Area
        } else {
            UsageChartType::Bar
        };

        Self {
            root_owner: Owner::current(),
            paths: stored(Arc::new(paths)),
            store: signal_with(store_data, SignalEquals::Never),
            settings: signal_with(settings, SignalEquals::Never),
            language: signal(initial_lang),
            visible_tools: signal(initial_visible_tools),
            proxy_active: signal(initial_proxy_active),
            usage_currency_rate: signal(initial_usage_currency_rate),
            usage_log_columns: signal(initial_usage_log_columns),
            usage_sidebar_today_items: signal(initial_usage_sidebar_today_items),
            usage_today_summary: signal_with(None, SignalEquals::Never),
            usage_pricing_source: signal(initial_usage_pricing_source),
            usage_pricing_include_common: signal(initial_usage_pricing_include_common),
            usage_pricing_selected_models: signal(initial_usage_pricing_selected_models),
            store_write_lock: stored(Arc::new(std::sync::Mutex::new(()))),
            store_write_seq: stored(Arc::new(AtomicU64::new(0))),
            settings_write_lock: stored(Arc::new(std::sync::Mutex::new(()))),
            settings_write_seq: stored(Arc::new(AtomicU64::new(0))),
            page: signal(initial_page),
            tool_tab: signal(ToolTab::Providers),
            settings_tab: signal(SettingsTab::General),
            window_open: signal(initial_window_open),
            main_window_ref: stored(None),
            toast: signal(None),
            toast_seq: stored(0),
            toast_task: stored(None),
            provider_dialog: signal_with(None, SignalEquals::Never),
            provider_raw_json: signal(String::new()),
            prompt_dialog: signal(None),
            runtime_edit: signal(None),
            runtime_rev: signal(0),
            sidebar_collapsed: signal(false),
            confirm_modal: signal_with(None, SignalEquals::Never),
            prompt_search: signal(String::new()),
            provider_test_results: signal_with(BTreeMap::new(), SignalEquals::Never),
            provider_testing: signal(false),
            provider_testing_ids: signal(HashSet::new()),
            provider_fetching_ids: signal(HashSet::new()),
            usage_backfilling: signal(false),
            ag_import_busy: signal(None),
            pi_model_settings: signal(pi_ms),
            local_env_tools: signal_with(Vec::new(), SignalEquals::Never),
            local_env_loading: signal(false),
            local_env_loaded: signal(false),
            local_env_busy: signal(None),
            update_checking: signal(false),
            update_status: signal(None),
            update_source: signal(None),
            update_info: signal_with(None, SignalEquals::Never),
            update_phase: signal(UpdatePhase::Idle),
            update_progress: signal(None),
            update_downloaded_path: signal(None),
            update_error: signal(None),
            update_cancel: stored(None),
            update_silent_in_flight: stored(false),
            update_nsh_asset: stored(None),
            last_runtime_write_ms: stored(Arc::new(AtomicU64::new(0))),
            gateway_handle: stored(None),

            ag_store: signal_with(None, SignalEquals::Never),
            ag_loaded: signal(false),
            ag_loading: signal(false),
            ag_tab: signal(AntigravityPageTab::Accounts),
            ag_tier_filter: signal(AntigravityTierFilter::All),
            ag_quota_window: signal(AntigravityQuotaWindow::FiveHours),
            ag_search: signal(String::new()),
            ag_refreshing_all: signal(false),
            ag_refreshing_ids: signal_with(HashSet::new(), SignalEquals::Never),
            ag_add_dialog: signal(None),
            ag_oauth_session: stored(None),
            ag_details_account: signal_with(None, SignalEquals::Never),
            ag_device_modal: signal_with(None, SignalEquals::Never),
            ag_label_modal: signal(None),

            usage_range: signal(UsageRangeSelection::Today),
            usage_app_filter: signal(None),
            usage_provider_filter: signal(None),
            usage_model_filter: signal(None),
            usage_subtab: signal(UsageSubTab::Logs),
            usage_chart_metric: signal(UsageChartMetric::Tokens),
            usage_chart_type: signal(initial_usage_chart_type),
            usage_page_num: signal(0),
            usage_status_filter: signal(None),
            usage_loaded: signal(false),
            usage_refreshing: signal(false),
            usage_syncing: signal(false),
            usage_summary: signal_with(None, SignalEquals::Never),
            usage_trends: signal_with(Vec::new(), SignalEquals::Never),
            usage_provider_stats: signal_with(Vec::new(), SignalEquals::Never),
            usage_provider_options: signal_with(Vec::new(), SignalEquals::Never),
            usage_model_stats: signal_with(Vec::new(), SignalEquals::Never),
            usage_model_options: signal_with(Vec::new(), SignalEquals::Never),
            usage_logs: signal_with(PaginatedLogs::default(), SignalEquals::Never),
            usage_pricing: signal_with(Vec::new(), SignalEquals::Never),
            usage_app_pricing: signal_with(Vec::new(), SignalEquals::Never),
            usage_unpriced_models: signal_with(Vec::new(), SignalEquals::Never),
            usage_refresh_interval_secs: signal(initial_usage_refresh_secs),
            usage_models_dev_syncing: signal(false),
            usage_load_failed: signal(false),
            usage_load_error: signal(None),
            usage_hero_more_open: signal(false),
            usage_settings_open: signal(false),
            usage_detail_log: signal_with(None, SignalEquals::Never),
            usage_last_sync_epoch: signal(None),
            usage_heatmap_days: signal_with(Vec::new(), SignalEquals::Never),
            usage_first_date: signal(None),
            usage_heatmap_show_earlier: signal(false),
            usage_heatmap_range_mode: signal(false),
            usage_heatmap_selection: signal(None),
            usage_heatmap_drawer_trends: signal_with(Vec::new(), SignalEquals::Never),
            usage_heatmap_drawer_loading: signal(false),
            usage_provider_sort: signal((UsageStatsSortKey::Requests, SortDir::Desc)),
            usage_model_sort: signal((UsageStatsSortKey::Requests, SortDir::Desc)),
            usage_provider_page: signal(0),
            usage_model_page: signal(0),
            usage_rebuilding_codex: signal(false),
            usage_rates_fetching: signal(false),
            usage_db: stored(None),
            usage_auto_refresh_task: stored(None),
            usage_startup_sync_started: stored(false),
            usage_last_sync_at: stored(None),
            usage_last_refresh_at: stored(None),
            usage_today_last_refresh_at: stored(None),
            usage_refresh_gen: stored(0),
            usage_refresh_pending: stored(false),
            usage_hm_drawer_gen: stored(0),
            usage_pricing_search: signal(String::new()),
            usage_pricing_dialog: signal(None),
            usage_pricing_catalog: signal_with(Vec::new(), SignalEquals::Never),
            usage_pricing_catalog_loading: signal(false),
            usage_pricing_catalog_source_loaded: signal(None),
            usage_pricing_picker_open: signal(false),
            usage_pricing_sync_picker_open: signal(false),
            usage_billing_defaults_open: signal(false),
            usage_hovered_idx: signal(None),

            tool_sessions: signal_with(None, SignalEquals::Never),
            tool_sessions_loading: signal(false),
            tool_sessions_gen: stored(0),
            session_source_filter: signal(None),
            session_search_query: signal(String::new()),
            session_search_seq: stored(0),
            session_content_hits: signal_with(HashMap::new(), SignalEquals::Never),
            open_session: signal_with(None, SignalEquals::Never),
            session_messages: signal_with(Vec::new(), SignalEquals::Never),
            session_messages_loading: signal(false),
            session_detail_seq: stored(0),
            session_role_filter: signal(None),
            session_expanded_blocks: signal_with(HashSet::new(), SignalEquals::Never),
            session_rename_modal: signal_with(None, SignalEquals::Never),
            session_cleanup_modal: signal(None),
            session_cleanup_candidates: signal_with(None, SignalEquals::Never),
            session_cleanup_scanning: signal(false),
            session_cleanup_gen: stored(0),

            gw_tab: signal(GatewayTab::Overview),
            gw_status: signal_with(None, SignalEquals::Never),
            gw_takeovers: signal_with(Vec::new(), SignalEquals::Never),
            gw_requests: signal_with(Vec::new(), SignalEquals::Never),
            gw_selected_request: signal_with(None, SignalEquals::Never),
            gw_settings: signal_with(gw_settings, SignalEquals::Never),
            gw_busy: signal(false),

            mcp_search: signal(String::new()),
            mcp_dialog: signal(None),
            mcp_import_json_modal: signal(None),
            skills_tab: signal(SkillsPageTab::Installed),
            skill_search: signal(String::new()),
            skills_tool_filter: signal(None),
            skill_git_modal: signal(None),
            skill_detail_modal: signal_with(None, SignalEquals::Never),
            skill_multi_select_modal: signal_with(None, SignalEquals::Never),
            skill_multi_select_search: signal(String::new()),
            skill_multi_select_selected: signal_with(
                std::collections::HashSet::new(),
                SignalEquals::Never,
            ),
            skill_metadata_modal: signal_with(None, SignalEquals::Never),
            skill_add_tag_modal: signal_with(None, SignalEquals::Never),
            skill_store_source: signal(SkillStoreSource::SkillsSh),
            skill_store_search: signal(String::new()),
            skill_store_query: signal(String::new()),
            skill_store_error: signal(None),
            skill_store_repos_search: signal(String::new()),
            skill_store_repo_filter: signal(String::from("all")),
            skill_store_status_filter: signal(String::from("all")),
            skill_store_sort: signal(aitoolplus_core::skills::StoreSkillSort::Default),
            skill_store_meta_loading: signal(false),
            skill_store_meta_gen: stored(0),
            skill_store_meta_rev: signal(0),
            skill_store_results: signal_with(Vec::new(), SignalEquals::Never),
            skill_store_loading: signal(false),
            skill_store_installing: signal(None),
            skill_repo_manager_open: signal(false),
            skill_new_repo_url: signal(String::new()),
            skill_new_repo_branch: signal(String::from("main")),
            skills_busy: signal(false),
            skills_busy_action: signal(None),
            skills_update_progress: signal(None),

            pi_extensions: signal_with(None, SignalEquals::Never),
            pi_extensions_loading: signal(false),
            pi_ext_installing: signal(false),
            pi_ext_input: signal(String::new()),
            pi_other_json: signal(String::new()),
            pi_other_loaded: signal(false),
            plugin_search: signal(String::new()),
            plugin_discover_page: signal(0),
            plugin_market_page: signal(0),
            pm_installed: signal_with(BTreeMap::new(), SignalEquals::Never),
            pm_installed_loading: signal_with(HashSet::new(), SignalEquals::Never),
            pm_catalog: signal_with(BTreeMap::new(), SignalEquals::Never),
            pm_catalog_loading: signal_with(HashSet::new(), SignalEquals::Never),
            pm_marketplaces: signal_with(BTreeMap::new(), SignalEquals::Never),
            pm_marketplaces_loading: signal_with(HashSet::new(), SignalEquals::Never),
            pm_busy_keys: signal_with(HashSet::new(), SignalEquals::Never),
            pm_add_market_modal: signal_with(None, SignalEquals::Never),
            pm_confirm_install: signal_with(None, SignalEquals::Never),
            claude_marketplace_input: signal(String::new()),
            addon_draft_name: signal(String::new()),
            addon_draft_json: signal(String::from("{}")),
            backup_files: signal_with(Vec::new(), SignalEquals::Never),
            backup_busy: signal(false),
            backup_busy_action: signal(None),
            webdav_cfg: signal_with(webdav_cfg, SignalEquals::Never),
            s3_cfg: signal_with(s3_cfg, SignalEquals::Never),
            cc_switch_path: signal(cc_default),
            cc_switch_busy: signal(false),
            cc_switch_busy_action: signal(None),
            agent_api_status: signal_with(
                crate::agent_api::initial_disabled_status(),
                SignalEquals::Never,
            ),
            agent_api_history_open: signal(false),
            agent_api_custom_skill_dir: signal(String::new()),
        }
    }

    pub fn paths(&self) -> Arc<Paths> {
        self.paths.with(|p| Arc::clone(p))
    }

    pub fn window_open(&self) -> Signal<bool> {
        self.window_open
    }

    pub fn set_window_open(&self, open: bool) {
        self.window_open.set(open);
    }

    pub fn set_main_window_ref(&self, wr: Option<nsh_core::element::desktop::WindowRef>) {
        self.main_window_ref.replace(wr);
    }

    /// Reopen the main window and bring it to the front even if it was already
    /// open (e.g. minimized or behind another window).
    pub fn show_main_window(&self) {
        if os() == nsh_core::platform::Os::MacOs {
            crate::desktop::set_macos_dock_visible(true);
        }
        self.window_open.set(true);
        self.main_window_ref.with(|slot| {
            if let Some(wr) = slot.as_ref() {
                wr.show();
                wr.focus();
            }
        });
    }

    pub fn page(&self) -> Page {
        self.page.get()
    }

    pub fn tool_tab(&self) -> ToolTab {
        self.tool_tab.get()
    }

    pub fn set_tool_tab(&self, tab: ToolTab) {
        self.tool_tab.set(tab);
    }

    pub fn settings_tab(&self) -> SettingsTab {
        self.settings_tab.get()
    }

    pub fn set_settings_tab(&self, tab: SettingsTab) {
        self.settings_tab.set(tab);
    }

    pub fn language(&self) -> Language {
        self.language.get()
    }

    pub fn tr(&self, key: &str) -> SharedString {
        i18n::tr(self.language(), key)
    }

    pub fn raw(&self, zh: &str, en: &str) -> SharedString {
        i18n::raw(self.language(), zh, en)
    }

    pub fn tool_name(&self, tool: ToolId) -> SharedString {
        self.raw(tool.name_zh(), tool.name_en())
    }

    pub fn settings_snapshot(&self) -> AppSettings {
        self.settings.with_untracked(Clone::clone)
    }

    pub fn with_settings<R>(&self, f: impl FnOnce(&AppSettings) -> R) -> R {
        self.settings.with(f)
    }

    pub fn with_store<R>(&self, f: impl FnOnce(&Store) -> R) -> R {
        self.store.with(f)
    }

    pub fn store_snapshot(&self) -> Store {
        self.store.with_untracked(Clone::clone)
    }

    pub fn navigate(&self, next: Page) {
        self.close_session_detail();
        if self.page.get_untracked() != next {
            self.release_hidden_transient_buffers();
            self.page.set(next);
            if os().is_desktop() {
                self.spawn_app(async move {
                    let _ = blocking(crate::desktop::release_unused_heap_pages).await;
                });
            }
            if let Page::Tool(tool) = next {
                let cur_tab = self.tool_tab.get_untracked();
                let valid = match cur_tab {
                    ToolTab::Providers | ToolTab::Prompts | ToolTab::Runtime | ToolTab::Sessions => true,
                    ToolTab::Extensions | ToolTab::Common => tool == ToolId::Pi,
                    ToolTab::Plugins => matches!(
                        tool,
                        ToolId::ClaudeCode
                            | ToolId::Codex
                            | ToolId::Grok
                            | ToolId::Kimi
                            | ToolId::Mcode
                            | ToolId::OpenClaw
                    ),
                    ToolTab::Marketplace => {
                        aitoolplus_core::plugin_manager::PluginApp::from_tool_id(tool).is_some()
                    }
                    ToolTab::Addons => tool == ToolId::OpenCode,
                };
                if !valid {
                    self.tool_tab.set(ToolTab::Providers);
                }
            } else {
                self.tool_tab.set(ToolTab::Providers);
            }
            self.update_settings(|s| s.last_page = next.key().to_owned());
        }
        match next {
            Page::Apps if !self.local_env_loaded.get_untracked() => self.refresh_local_env(),
            Page::Antigravity => self.catch_up_antigravity_if_due(),
            Page::Skills => self.ensure_default_skill_repos(),
            Page::Usage => self.catch_up_usage_if_due(true),
            Page::Gateway => self.refresh_gateway_state(),
            Page::Settings => self.refresh_backup_files(),
            Page::Tool(ToolId::ClaudeCode | ToolId::Codex) => self.refresh_gateway_state(),
            Page::Tool(ToolId::Pi) => {
                let paths = self.paths();
                if os().is_desktop() {
                    let pi_sig = self.pi_model_settings;
                    self.spawn_app(async move {
                        if let Ok(Ok(ms)) =
                            blocking(move || aitoolplus_core::pi_pages::read_model_settings(&paths))
                                .await
                        {
                            pi_sig.set(ms);
                        }
                    });
                } else if let Ok(ms) = aitoolplus_core::pi_pages::read_model_settings(&paths) {
                    self.pi_model_settings.set(ms);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn update_store_mem(&self, f: impl FnOnce(&mut Store)) {
        self.store.update(f);
    }

    pub(crate) fn mutate_store(&self, f: impl FnOnce(&mut Store)) {
        self.store.update(f);
        self.persist_store();
    }

    fn sync_derived_settings(&self, s: &AppSettings) {
        if self.language.get_untracked() != s.language {
            self.language.set(s.language);
        }
        let visible_changed = self.visible_tools.with_untracked(|cur| cur != &s.visible_tools);
        if visible_changed {
            self.visible_tools.set(s.visible_tools.clone());
        }
        let next_proxy = s.proxy_mode == aitoolplus_core::settings::ProxyMode::Custom
            && !s.proxy_url.trim().is_empty();
        if self.proxy_active.get_untracked() != next_proxy {
            self.proxy_active.set(next_proxy);
        }
        let (cur_meta, cur_rate) = crate::pages::usage_page::format::resolve_currency_rate(s);
        let next_cur = (cur_meta.code.to_string(), cur_rate.to_bits());
        if self.usage_currency_rate.with_untracked(|cur| cur != &next_cur) {
            self.usage_currency_rate.set(next_cur);
        }
        if self.usage_log_columns.with_untracked(|cur| cur != &s.usage_log_columns) {
            self.usage_log_columns.set(s.usage_log_columns.clone());
        }
        if self
            .usage_sidebar_today_items
            .with_untracked(|cur| cur != &s.usage_sidebar_today_items)
        {
            self.usage_sidebar_today_items
                .set(s.usage_sidebar_today_items.clone());
        }
        if self
            .usage_pricing_source
            .with_untracked(|cur| cur != &s.usage_pricing_source)
        {
            self.usage_pricing_source.set(s.usage_pricing_source.clone());
        }
        if self.usage_pricing_include_common.get_untracked() != s.usage_pricing_include_common {
            self.usage_pricing_include_common
                .set(s.usage_pricing_include_common);
        }
        if self
            .usage_pricing_selected_models
            .with_untracked(|cur| cur != &s.usage_pricing_selected_models)
        {
            self.usage_pricing_selected_models
                .set(s.usage_pricing_selected_models.clone());
        }
    }

    pub fn update_settings(&self, f: impl FnOnce(&mut AppSettings)) {
        self.settings.update(f);
        let paths = self.paths();
        let snap = self.settings.with_untracked(Clone::clone);
        self.sync_derived_settings(&snap);
        if !os().is_desktop() {
            if let Err(e) = snap.save(&paths.settings_file()) {
                log::warn!("failed to save settings: {e}");
            }
            return;
        }
        let lock = self.settings_write_lock.with(|x| Arc::clone(x));
        let seq = self.settings_write_seq.with(|x| Arc::clone(x));
        let my_seq = seq.fetch_add(1, Ordering::AcqRel) + 1;
        let settings_file = paths.settings_file();
        self.spawn_app(async move {
            let _ = blocking(move || {
                let Ok(_guard) = lock.lock() else { return };
                if seq.load(Ordering::Acquire) != my_seq {
                    return;
                }
                if let Err(e) = snap.save(&settings_file) {
                    log::warn!("failed to save settings: {e}");
                }
            })
            .await;
        });
    }

    pub fn set_theme_mode(&self, mode: ThemeMode) {
        set_color_scheme(mode_to_appearance(mode));
        self.update_settings(|s| s.theme_mode = mode);
    }

    pub(crate) fn replace_loaded_state(&self, store: Store, settings: AppSettings) {
        set_color_scheme(mode_to_appearance(settings.theme_mode));
        aitoolplus_core::settings::apply_proxy_env(&settings);
        self.sync_derived_settings(&settings);
        self.webdav_cfg.set(settings.webdav.clone());
        self.s3_cfg.set(settings.s3.clone());
        self.store.set(store);
        self.settings.set(settings);
    }

    pub fn set_language(&self, lang: Language) {
        self.update_settings(|s| s.language = lang);
    }

    pub fn mark_runtime_write(&self) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        self.last_runtime_write_ms.with(|cell| {
            cell.store(now, Ordering::Relaxed);
        });
    }

    pub fn is_recent_runtime_write(&self, window_ms: u64) -> bool {
        let last = self.last_runtime_write_ms.with(|cell| cell.load(Ordering::Relaxed));
        if last == 0 {
            return false;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        now.saturating_sub(last) <= window_ms
    }

    pub fn persist_store(&self) {
        self.mark_runtime_write();
        let paths = self.paths();
        let snap = self.store.with_untracked(Clone::clone);
        let store_file = paths.store_file();
        if !os().is_desktop() {
            if let Err(e) = aitoolplus_core::store::save_json_atomic(&store_file, &snap) {
                log::warn!("failed to save store: {e}");
            }
            return;
        }
        let lock = self.store_write_lock.with(|x| Arc::clone(x));
        let seq = self.store_write_seq.with(|x| Arc::clone(x));
        let my_seq = seq.fetch_add(1, Ordering::AcqRel) + 1;
        self.spawn_app(async move {
            let _ = blocking(move || {
                let Ok(_guard) = lock.lock() else { return };
                if seq.load(Ordering::Acquire) != my_seq {
                    return;
                }
                if let Err(e) = aitoolplus_core::store::save_json_atomic(&store_file, &snap) {
                    log::warn!("failed to save store: {e}");
                }
            })
            .await;
        });
    }

    pub(crate) fn flush_pending_saves(&self) {
        let paths = self.paths();
        let store_lock = self.store_write_lock.with(|x| Arc::clone(x));
        if let Ok(_guard) = store_lock.lock() {
            let snap = self.store.with_untracked(Clone::clone);
            if let Err(e) = aitoolplus_core::store::save_json_atomic(&paths.store_file(), &snap) {
                log::warn!("failed to flush store on exit: {e}");
            }
        }
        let settings_lock = self.settings_write_lock.with(|x| Arc::clone(x));
        if let Ok(_guard) = settings_lock.lock() {
            let snap = self.settings.with_untracked(Clone::clone);
            if let Err(e) = snap.save(&paths.settings_file()) {
                log::warn!("failed to flush settings on exit: {e}");
            }
        }
    }

    pub fn set_start_with_system(&self, enabled: bool) {
        self.update_settings(|s| s.start_with_system = enabled);
        if !os().is_desktop() {
            return;
        }
        let app = *self;
        self.spawn_app(async move {
            if let Err(e) = nsh_core::element::desktop::set_launch_at_login(enabled).await
                && !matches!(e, nsh_core::desktop::LaunchAtLoginError::Unavailable)
            {
                app.update_settings(|s| s.start_with_system = !enabled);
                app.show_toast(
                    app.raw(
                        &format!("设置开机自启动失败: {e}"),
                        &format!("Failed to update launch at login: {e}"),
                    ),
                    true,
                );
            }
        });
    }

    pub fn is_supported_deep_link(url: &str) -> bool {
        let lower = url.trim().to_ascii_lowercase();
        lower.starts_with("aitoolplus://")
            || lower.starts_with("aitoolbox://")
            || lower.starts_with("ccswitch://")
    }

    pub fn handle_deep_link(&self, url: &str) -> bool {
        let trimmed = url.trim();
        if !Self::is_supported_deep_link(trimmed) {
            return false;
        }
        let mut import_res: Option<Result<(ToolId, String), String>> = None;
        self.store.update(|store| {
            import_res = Some(aitoolplus_core::deeplink::import_into_store(trimmed, store));
        });
        match import_res.unwrap_or_else(|| Err("deep-link import skipped".to_owned())) {
            Ok((tool, name)) => {
                self.persist_store();
                self.navigate(Page::Tool(tool));
                self.show_main_window();
                self.show_toast(
                    self.raw(
                        &format!("已导入供应商 {name}"),
                        &format!("Imported provider {name}"),
                    ),
                    false,
                );
            }
            Err(err) => {
                self.show_main_window();
                self.show_toast(err, true);
            }
        }
        true
    }

    /// Spawn an async task tied to the app root owner so child `dynamic`/`when`/modal
    /// re-renders can NEVER cancel an in-flight async operation.
    pub fn spawn_app<T: 'static>(
        &self,
        future: impl std::future::Future<Output = T> + 'static,
    ) -> Spawned<T> {
        self.root_owner.run(|| spawn(future))
    }

    pub fn show_toast(&self, msg: impl Into<SharedString>, is_error: bool) {
        let id = self.toast_seq.with(|n| {
            *n += 1;
            *n
        });
        if let Some(prev) = self.toast_task.replace(None) {
            prev.cancel();
        }
        self.toast.set(Some(ToastMessage {
            id,
            text: msg.into(),
            is_error,
        }));
        let toast_sig = self.toast;
        let task = self.spawn_app(async move {
            timer(Duration::from_millis(3500)).await;
            toast_sig.update(|curr| {
                if curr.as_ref().is_some_and(|t| t.id == id) {
                    *curr = None;
                }
            });
        });
        self.toast_task.replace(Some(task));
    }

    pub fn dismiss_toast(&self) {
        if let Some(prev) = self.toast_task.replace(None) {
            prev.cancel();
        }
        self.toast.set(None);
    }

    pub fn toast_message(&self) -> Option<ToastMessage> {
        self.toast.get()
    }

    // --- Providers ---

    pub fn tool_providers(&self, tool: ToolId) -> Vec<ProviderRecord> {
        self.store
            .with(|s| providers::list(&s.tool(tool).providers))
    }

    pub fn open_new_provider(&self, tool: ToolId) {
        let draft = ProviderDialogDraft::for_new(tool);
        self.provider_raw_json.set(draft.raw_settings.clone());
        self.provider_dialog.set(Some(draft));
    }

    pub fn open_edit_provider(&self, tool: ToolId, id: &str) {
        let rec = self.store.with_untracked(|s| {
            s.tool(tool)
                .providers
                .iter()
                .find(|p| p.id == id)
                .cloned()
        });
        if let Some(rec) = rec {
            let draft = ProviderDialogDraft::from_record(tool, &rec);
            self.provider_raw_json.set(draft.raw_settings.clone());
            self.provider_dialog.set(Some(draft));
        }
    }

    pub fn save_provider_draft(&self) {
        let Some(mut draft) = self.provider_dialog.get_untracked() else {
            return;
        };
        draft.raw_settings = self.provider_raw_json.get_untracked();
        let name = draft.name.trim().to_owned();
        if name.is_empty() {
            let msg = self.raw("请输入供应商名称", "Please enter a provider name");
            self.show_toast(msg, true);
            return;
        }
        let tool = draft.tool;
        let is_new = draft.editing_id.is_none();
        let is_additive = crate::pages::tool_page::is_additive_tool(tool);

        // Pre-disambiguate key for new keyed providers BEFORE calling into_settings_and_meta()
        // so `_providerKey` always matches the `rec.id` suffix.
        let mut new_rec_id: Option<String> = None;
        if is_new && (is_additive || tool == ToolId::ClaudeDesktop) {
            let prefix = match tool {
                ToolId::Pi => "pi:",
                ToolId::OpenCode => "opencode:",
                ToolId::OpenClaw => "openclaw:",
                ToolId::Mcode => "mcode:",
                ToolId::Hermes => "hermes:",
                ToolId::Dsh => "dsh:",
                ToolId::ClaudeDesktop => "cd:",
                _ => "",
            };
            let raw_base = if !draft.pi_provider_key.trim().is_empty() {
                draft.pi_provider_key.clone()
            } else {
                name.clone()
            };
            let base = slugify_provider_key(&raw_base);
            let final_key = self.store.with_untracked(|s| {
                let list = &s.tool(tool).providers;
                let mut key = base.clone();
                let mut n = 2usize;
                while list.iter().any(|p| {
                    p.id == format!("{prefix}{key}") || provider_key_for(p) == key
                }) {
                    key = format!("{base}-{n}");
                    n += 1;
                }
                key
            });
            draft.pi_provider_key = final_key.clone();
            new_rec_id = Some(format!("{prefix}{final_key}"));
        }

        let (settings, meta) = match draft.into_settings_and_meta() {
            Ok(res) => res,
            Err(err) => {
                self.show_toast(err, true);
                return;
            }
        };

        let candidate_rec = if let Some(ref editing_id) = draft.editing_id {
            let mut existing = self.store.with_untracked(|s| {
                s.tool(tool)
                    .providers
                    .iter()
                    .find(|p| &p.id == editing_id)
                    .cloned()
            });
            if let Some(ref mut rec) = existing {
                rec.name = name.clone();
                rec.category = draft.category.clone();
                rec.notes = opt_string(&draft.notes);
                rec.website_url = opt_string(&draft.website);
                rec.set_settings(&settings);
                rec.set_meta(&meta);
            }
            existing
        } else {
            let mut rec = ProviderRecord::new(name.clone(), draft.category.clone());
            if let Some(rid) = new_rec_id {
                rec.id = rid;
            }
            rec.notes = opt_string(&draft.notes);
            rec.website_url = opt_string(&draft.website);
            rec.set_settings(&settings);
            rec.set_meta(&meta);
            rec.sort_index = self.store.with_untracked(|s| s.tool(tool).providers.len() as i32);
            Some(rec)
        };

        let paths = self.paths();
        // For additive tools, sync to live config BEFORE committing store.json so failed
        // validation/locks never leave store.json diverged from disk.
        if is_additive
            && let Some(ref rec) = candidate_rec
            && !rec.is_disabled
            && (is_new || rec.is_applied)
        {
            let sync_res = match tool {
                ToolId::Pi => aitoolplus_core::pi_runtime::set_provider_enabled(&paths, rec, true).map(|_| ()),
                ToolId::OpenCode => aitoolplus_core::adapters::opencode::set_provider_enabled(&paths, rec, true).map(|_| ()),
                ToolId::OpenClaw => aitoolplus_core::adapters::openclaw::set_provider_enabled(&paths, rec, true).map(|_| ()),
                ToolId::Mcode => aitoolplus_core::adapters::mcode::set_provider_enabled(&paths, rec, true).map(|_| ()),
                ToolId::Hermes => {
                    let h = aitoolplus_core::hermes::HermesRuntimePaths::from_paths(&paths);
                    aitoolplus_core::hermes::set_provider_enabled(&h, rec, true).map(|_| ())
                }
                ToolId::Dsh => {
                    let d = aitoolplus_core::dsh::DshRuntimePaths::from_paths(&paths);
                    aitoolplus_core::dsh::set_provider_enabled(&d, rec, true).map(|_| ())
                }
                _ => Ok(()),
            };
            if let Err(e) = sync_res {
                self.show_toast(e, true);
                return;
            }
        }

        let mut saved_rec: Option<ProviderRecord> = None;
        self.store.update(|store| {
            let section = store.tool_mut(tool);
            if let Some(ref editing_id) = draft.editing_id {
                providers::update(&mut section.providers, editing_id, |rec| {
                    rec.name = name.clone();
                    rec.category = draft.category.clone();
                    rec.notes = opt_string(&draft.notes);
                    rec.website_url = opt_string(&draft.website);
                    rec.set_settings(&settings);
                    rec.set_meta(&meta);
                    saved_rec = Some(rec.clone());
                });
            } else if let Some(mut rec) = candidate_rec {
                if is_additive && !rec.is_disabled {
                    rec.is_applied = true;
                }
                saved_rec = Some(rec.clone());
                section.providers.push(rec);
            }
        });
        self.persist_store();

        // Sync saved provider to live runtime config when active/applied/enabled or first provider.
        let mut live_err: Option<String> = None;
        if let Some(rec) = saved_rec {
            if is_additive {
                if tool == ToolId::Pi
                    && let Ok(ms) = aitoolplus_core::pi_pages::read_model_settings(&paths)
                {
                    self.pi_model_settings.set(ms);
                }
            } else {
                let is_only = self.store.with_untracked(|s| s.tool(tool).providers.len() == 1);
                let cli_key = match tool {
                    ToolId::ClaudeCode => Some(GatewayCliKey::Claude),
                    ToolId::Codex => Some(GatewayCliKey::Codex),
                    _ => None,
                };
                let manifest = cli_key.and_then(|cli| gateway::CliProxyManifest::read(&paths, cli));
                if let Some(cli) = cli_key
                    && let Some(manifest) = manifest
                    && manifest.enabled
                {
                    let common_config = self.store.with_untracked(|s| s.tool(tool).common_config.clone());
                    if manifest.primary_provider_id == rec.id || rec.is_applied || is_only {
                        let _ = gateway::update_live_backup_from_provider(&paths, cli, &rec, &common_config);
                    }
                    if manifest.primary_provider_id == rec.id || manifest.mode == gateway::GatewayProxyMode::Aggregate {
                        live_err = self.refresh_gateway_proxy_if_needed(tool);
                    }
                } else if rec.is_applied || is_only {
                    let common_config = self.store.with_untracked(|s| s.tool(tool).common_config.clone());
                    let adapter = adapters::adapter_for(tool);
                    let ctx = ApplyCtx {
                        paths: &paths,
                        common_config: &common_config,
                        provider: &rec,
                        strategy: MergeStrategy::default(),
                        provider_optional: false,
                    };
                    if let Err(e) = adapter.apply(&ctx) {
                        live_err = Some(e.to_string());
                    }
                }
            }
        }

        self.runtime_rev.update(|r| *r = r.wrapping_add(1));
        self.provider_raw_json.set(String::new());
        self.provider_dialog.set(None);
        if let Some(err) = live_err {
            self.show_toast(
                self.raw(
                    &format!("已保存，但同步到实时配置失败：{err}"),
                    &format!("Saved, but failed to sync live config: {err}"),
                ),
                true,
            );
        } else {
            let msg = self.raw("供应商已保存", "Provider saved");
            self.show_toast(msg, false);
        }
    }

    pub fn fetch_dialog_upstream_models(&self) {
        let Some(draft) = self.provider_dialog.get_untracked() else {
            return;
        };
        if draft.is_fetching_models {
            return;
        }
        let base_url = draft.base_url.trim().to_owned();
        if base_url.is_empty() {
            let msg = self
                .raw("请先填写接口地址 (Base URL)", "Please enter Base URL first")
                .to_string();
            self.provider_dialog.update(|d| {
                if let Some(x) = d.as_mut() {
                    x.fetch_error = Some(msg.clone());
                }
            });
            self.show_toast(msg, true);
            return;
        }
        let api_key = draft.api_key.trim().to_owned();
        let norm_fmt = crate::pages::tool_page::model_helpers::normalize_api_format_for_fetch(
            draft.tool,
            &draft.api_format,
            &draft.pi_api_format,
            &draft.codex_wire_api,
        );
        let headers = draft.build_headers_map();
        self.provider_dialog.update(|d| {
            if let Some(x) = d.as_mut() {
                x.is_fetching_models = true;
                x.fetch_error = None;
            }
        });
        let dlg_sig = self.provider_dialog;
        let lang = self.language();
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let hdrs_ref = if headers.is_empty() { None } else { Some(&headers) };
                api_hub::fetch_models_advanced(
                    &base_url,
                    &api_key,
                    Some(norm_fmt),
                    hdrs_ref,
                    None,
                )
            })
            .await;
            match res {
                Ok(Ok(fetched)) => {
                    let count = fetched.models.len();
                    dlg_sig.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.is_fetching_models = false;
                            x.fetched_models = fetched.models;
                        }
                    });
                    app.show_toast(
                        i18n::raw(
                            lang,
                            &format!("成功获取到 {count} 个可用模型，可点击下拉按钮选择"),
                            &format!("Fetched {count} model(s) — open any model dropdown to pick"),
                        ),
                        false,
                    );
                }
                Ok(Err(err)) => {
                    let msg =
                        crate::pages::tool_page::model_helpers::format_models_fetch_error(lang, &err);
                    dlg_sig.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.is_fetching_models = false;
                            x.fetched_models.clear();
                            x.fetch_error = Some(msg.clone());
                        }
                    });
                    app.show_toast(msg, true);
                }
                Err(e) => {
                    let msg = format!("{e}");
                    dlg_sig.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.is_fetching_models = false;
                            x.fetched_models.clear();
                            x.fetch_error = Some(msg.clone());
                        }
                    });
                    app.show_toast(msg, true);
                }
            }
        });
    }

    fn refresh_gateway_proxy_if_needed(&self, tool: ToolId) -> Option<String> {
        let cli = match tool {
            ToolId::ClaudeCode => GatewayCliKey::Claude,
            ToolId::Codex => GatewayCliKey::Codex,
            _ => return None,
        };
        let paths = self.paths();
        let manifest = gateway::CliProxyManifest::read(&paths, cli)?;
        if !manifest.enabled {
            return None;
        }
        let port = self
            .gateway_handle
            .with(|h| h.as_ref().map(|x| x.status().port))
            .unwrap_or_else(|| self.gw_settings.with_untracked(|s| s.port));

        let (primary_alive, next_rec, common_config) = self.store.with_untracked(|s| {
            let sec = s.tool(tool);
            let alive = sec
                .providers
                .iter()
                .find(|p| p.id == manifest.primary_provider_id && !p.is_disabled)
                .cloned();
            let next = sec
                .providers
                .iter()
                .find(|p| !p.is_disabled)
                .cloned();
            (alive, next, sec.common_config.clone())
        });

        let err = if let Some(primary) = primary_alive {
            gateway::engage_cli_proxy(
                &paths,
                cli,
                port,
                manifest.mode,
                Some(primary.id),
                Some(primary.name),
            )
            .err()
        } else if let Some(next_p) = next_rec {
            let nid = next_p.id.clone();
            self.store.update(|store| {
                providers::select(&mut store.tool_mut(tool).providers, &nid);
            });
            self.persist_store();
            let _ = gateway::update_live_backup_from_provider(&paths, cli, &next_p, &common_config);
            gateway::engage_cli_proxy(
                &paths,
                cli,
                port,
                manifest.mode,
                Some(next_p.id),
                Some(next_p.name),
            )
            .err()
        } else {
            gateway::restore_cli_direct(&paths, cli).err()
        };
        self.refresh_gateway_state();
        err
    }

    pub fn apply_provider(&self, tool: ToolId, id: &str) {
        let paths = self.paths();
        let (provider, common_config) = self.store.with_untracked(|s| {
            let sec = s.tool(tool);
            let p = sec.providers.iter().find(|p| p.id == id).cloned();
            (p, sec.common_config.clone())
        });
        let Some(provider) = provider else {
            return;
        };

        // Preserve active Gateway takeover instead of overwriting live proxy config!
        let cli_key = match tool {
            ToolId::ClaudeCode => Some(GatewayCliKey::Claude),
            ToolId::Codex => Some(GatewayCliKey::Codex),
            _ => None,
        };
        if let Some(cli) = cli_key
            && let Some(manifest) = gateway::CliProxyManifest::read(&paths, cli)
            && manifest.enabled
        {
            let _ = gateway::update_live_backup_from_provider(&paths, cli, &provider, &common_config);
            let port = self
                .gateway_handle
                .with(|h| h.as_ref().map(|x| x.status().port))
                .unwrap_or_else(|| self.gw_settings.with_untracked(|s| s.port));
            let res = gateway::engage_cli_proxy(
                &paths,
                cli,
                port,
                manifest.mode,
                Some(provider.id.clone()),
                Some(provider.name.clone()),
            );
            match res {
                Ok(_) => {
                    self.store.update(|store| {
                        let section = store.tool_mut(tool);
                        providers::select(&mut section.providers, id);
                    });
                    self.persist_store();
                    self.refresh_gateway_state();
                    let name = provider.name;
                    let msg = self.raw(
                        &format!("已切换接管主站点：{name}"),
                        &format!("Switched gateway primary: {name}"),
                    );
                    self.show_toast(msg, false);
                }
                Err(e) => self.show_toast(e, true),
            }
            return;
        }

        let adapter = adapters::adapter_for(tool);
        let ctx = ApplyCtx {
            paths: &paths,
            common_config: &common_config,
            provider: &provider,
            strategy: MergeStrategy::default(),
            provider_optional: false,
        };
        match adapter.apply(&ctx) {
            Ok(_) => {
                self.store.update(|store| {
                    let section = store.tool_mut(tool);
                    providers::select(&mut section.providers, id);
                });
                self.persist_store();
                let name = provider.name;
                let msg = self.raw(&format!("已切换：{name}"), &format!("Applied: {name}"));
                self.show_toast(msg, false);
            }
            Err(e) => {
                self.show_toast(format!("{e}"), true);
            }
        }
    }

    pub fn duplicate_provider(&self, tool: ToolId, id: &str) {
        self.store.update(|store| {
            let section = store.tool_mut(tool);
            if let Some(orig) = section.providers.iter().find(|p| p.id == id).cloned() {
                let copy_cat = if orig.category == "official" {
                    "custom".to_owned()
                } else {
                    orig.category.clone()
                };
                let mut copy = ProviderRecord::new(format!("{} (Copy)", orig.name), copy_cat);
                copy.settings_config = orig.settings_config.clone();
                let prefix = match tool {
                    ToolId::Pi => Some("pi:"),
                    ToolId::OpenCode => Some("opencode:"),
                    ToolId::OpenClaw => Some("openclaw:"),
                    ToolId::Mcode => Some("mcode:"),
                    ToolId::Hermes => Some("hermes:"),
                    ToolId::Dsh => Some("dsh:"),
                    ToolId::ClaudeDesktop => Some("cd:"),
                    _ => None,
                };
                if let Some(pfx) = prefix {
                    let base_key = provider_key_for(&orig);
                    let base_slug = slugify_provider_key(base_key.strip_prefix(pfx).unwrap_or(&base_key));
                    let mut new_key = format!("{base_slug}-copy");
                    let mut n = 2usize;
                    while section.providers.iter().any(|p| {
                        p.id == format!("{pfx}{new_key}") || provider_key_for(p) == new_key
                    }) {
                        new_key = format!("{base_slug}-copy-{n}");
                        n += 1;
                    }
                    copy.id = format!("{pfx}{new_key}");
                    if let Ok(mut val) = serde_json::from_str::<Value>(&copy.settings_config)
                        && let Some(obj) = val.as_object_mut()
                    {
                        obj.insert("_providerKey".into(), Value::String(new_key));
                        if obj.contains_key("name") {
                            obj.insert("name".into(), Value::String(copy.name.clone()));
                        }
                        if obj.contains_key("displayName") {
                            obj.insert("displayName".into(), Value::String(copy.name.clone()));
                        }
                        copy.settings_config =
                            serde_json::to_string_pretty(&val).unwrap_or(copy.settings_config);
                    }
                }
                copy.meta = orig.meta;
                copy.notes = orig.notes;
                copy.website_url = orig.website_url;
                copy.sort_index = section.providers.len() as i32;
                section.providers.push(copy);
            }
        });
        self.persist_store();
        let msg = self.raw("已复制供应商", "Provider duplicated");
        self.show_toast(msg, false);
    }

    pub fn reorder_provider(&self, tool: ToolId, from_idx: usize, to_idx: usize) {
        if from_idx == to_idx {
            return;
        }
        let mut changed = false;
        self.store.update(|store| {
            let list = &mut store.tool_mut(tool).providers;
            list.sort_by_key(|p| p.sort_index);
            if from_idx < list.len() && to_idx < list.len() {
                let item = list.remove(from_idx);
                list.insert(to_idx, item);
                for (i, p) in list.iter_mut().enumerate() {
                    p.sort_index = i as i32;
                }
                changed = true;
            }
        });
        if changed {
            self.persist_store();
            self.refresh_gateway_proxy_if_needed(tool);
            self.refresh_gateway_state();
            self.show_toast(self.raw("已调整供应商顺序", "Provider order updated"), false);
        }
    }

    pub fn reorder_provider_subset(
        &self,
        tool: ToolId,
        subset_ids: &[String],
        from_idx: usize,
        to_idx: usize,
    ) {
        if from_idx == to_idx || from_idx >= subset_ids.len() || to_idx >= subset_ids.len() {
            return;
        }
        let mut changed = false;
        self.store.update(|store| {
            let list = &mut store.tool_mut(tool).providers;
            changed = reorder_subset_in_place(list, subset_ids, from_idx, to_idx);
        });
        if changed {
            self.persist_store();
            self.refresh_gateway_proxy_if_needed(tool);
            self.refresh_gateway_state();
            self.show_toast(self.raw("已调整供应商顺序", "Provider order updated"), false);
        }
    }

    pub fn toggle_provider_disabled(&self, tool: ToolId, id: &str) {
        self.store.update(|store| {
            let section = store.tool_mut(tool);
            providers::toggle_disabled(&mut section.providers, id);
        });
        self.persist_store();
        self.refresh_gateway_proxy_if_needed(tool);
    }

    /// Toggle an additive tool provider (`Pi`, `OpenCode`, `OpenClaw`, `Mcode`, `Hermes`, `Dsh`)
    /// matching GPUI `set_*_provider_enabled`: writes/removes live runtime files and updates `is_applied`.
    pub fn set_additive_provider_enabled(&self, tool: ToolId, provider_id: &str, enabled: bool) {
        let provider = self.store.with_untracked(|store| {
            store
                .tool(tool)
                .providers
                .iter()
                .find(|p| p.id == provider_id)
                .cloned()
        });
        let Some(provider) = provider else {
            self.show_toast(self.raw("未找到供应商", "Provider not found"), true);
            return;
        };
        let paths = self.paths();
        let res: Result<Vec<PathBuf>, String> = match tool {
            ToolId::Pi => aitoolplus_core::pi_runtime::set_provider_enabled(&paths, &provider, enabled)
                .map_err(|e| e.to_string()),
            ToolId::OpenCode => {
                aitoolplus_core::adapters::opencode::set_provider_enabled(&paths, &provider, enabled)
                    .map_err(|e| e.to_string())
            }
            ToolId::OpenClaw => {
                aitoolplus_core::adapters::openclaw::set_provider_enabled(&paths, &provider, enabled)
                    .map_err(|e| e.to_string())
            }
            ToolId::Mcode => {
                aitoolplus_core::adapters::mcode::set_provider_enabled(&paths, &provider, enabled)
                    .map_err(|e| e.to_string())
            }
            ToolId::Hermes => {
                let h = aitoolplus_core::hermes::HermesRuntimePaths::from_paths(&paths);
                aitoolplus_core::hermes::set_provider_enabled(&h, &provider, enabled)
                    .map_err(|e| e.to_string())
            }
            ToolId::Dsh => {
                let d = aitoolplus_core::dsh::DshRuntimePaths::from_paths(&paths);
                aitoolplus_core::dsh::set_provider_enabled(&d, &provider, enabled)
                    .map_err(|e| e.to_string())
            }
            _ => return,
        };
        match res {
            Ok(_) => {
                self.store.update(|store| {
                    if let Some(p) = store
                        .tool_mut(tool)
                        .providers
                        .iter_mut()
                        .find(|p| p.id == provider_id)
                    {
                        p.is_applied = enabled;
                    }
                });
                self.persist_store();
                self.runtime_rev.update(|r| *r = r.wrapping_add(1));
                if tool == ToolId::Pi {
                    if let Ok(ms) = aitoolplus_core::pi_pages::read_model_settings(&paths) {
                        self.pi_model_settings.set(ms);
                    }
                }
                let msg = if enabled {
                    self.raw("供应商已启用", "Provider enabled")
                } else {
                    self.raw("供应商已停用", "Provider disabled")
                };
                self.show_toast(msg, false);
            }
            Err(e) => self.show_toast(e, true),
        }
    }

    pub fn request_delete_provider(&self, tool: ToolId, id: String, name: String) {
        let title = self.raw("删除供应商", "Delete Provider");
        let message = self.raw(
            &format!("确定要删除供应商「{name}」吗？此操作无法撤销。"),
            &format!("Delete provider \"{name}\"? This cannot be undone."),
        );
        self.confirm_modal.set(Some(ConfirmModal {
            title,
            message,
            action: ConfirmAction::DeleteProvider(tool, id),
        }));
    }

    pub fn test_single_provider(&self, tool: ToolId, id: String) {
        if self.provider_testing_ids.with_untracked(|s| s.contains(&id)) {
            return;
        }
        let Some(prov) = self.store.with_untracked(|s| {
            s.tool(tool).providers.iter().find(|p| p.id == id).cloned()
        }) else {
            return;
        };
        let settings = prov.settings();
        let name = prov.name;
        let id_flag = id.clone();
        self.provider_testing_ids.update(|s| {
            s.insert(id_flag.clone());
        });
        let testing_ids_sig = self.provider_testing_ids;
        let results_sig = self.provider_test_results;
        let lang = self.language();
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || api_hub::test_connectivity(&settings)).await;
            testing_ids_sig.update(|s| {
                s.remove(&id);
            });
            if let Ok(outcome) = res {
                let ok = outcome.ok;
                let ms = outcome.latency_ms;
                let err_txt = outcome.message.clone();
                results_sig.update(|map| {
                    map.insert(id_flag, outcome);
                });
                if ok {
                    app.show_toast(
                        i18n::raw(
                            lang,
                            &format!("「{name}」测速成功 ({ms}ms)"),
                            &format!("\"{name}\" reachable ({ms}ms)"),
                        ),
                        false,
                    );
                } else {
                    app.show_toast(
                        i18n::raw(
                            lang,
                            &format!("「{name}」连接失败：{err_txt}"),
                            &format!("\"{name}\" failed: {err_txt}"),
                        ),
                        true,
                    );
                }
            }
        });
    }

    pub fn fetch_provider_models(&self, tool: ToolId, id: String) {
        if self.provider_fetching_ids.with_untracked(|s| s.contains(&id)) {
            return;
        }
        let Some(prov) = self.store.with_untracked(|s| {
            s.tool(tool).providers.iter().find(|p| p.id == id).cloned()
        }) else {
            return;
        };
        let (base_url, api_key) = prov.resolve_credentials(tool);
        if base_url.trim().is_empty() {
            self.show_toast(self.raw("请先配置接口地址 (Base URL)", "Base URL is empty"), true);
            return;
        }
        let settings = prov.settings();
        let meta = prov.parsed_meta();
        let draft = ProviderDialogDraft::from_record(tool, &prov);
        let norm_fmt = crate::pages::tool_page::model_helpers::normalize_api_format_for_fetch(
            tool,
            &draft.api_format,
            &draft.pi_api_format,
            &draft.codex_wire_api,
        );
        let mut headers = draft.build_headers_map();
        if let Some(ua) = meta.custom_user_agent.filter(|s| !s.trim().is_empty()) {
            headers.insert("User-Agent".into(), ua);
        }
        let name = prov.name;
        let _ = settings;
        let id_flag = id.clone();
        self.provider_fetching_ids.update(|s| {
            s.insert(id_flag.clone());
        });
        let fetching_ids_sig = self.provider_fetching_ids;
        let results_sig = self.provider_test_results;
        let lang = self.language();
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let hdrs_ref = if headers.is_empty() { None } else { Some(&headers) };
                api_hub::fetch_models_advanced(&base_url, &api_key, Some(norm_fmt), hdrs_ref, None)
            })
            .await;
            fetching_ids_sig.update(|s| {
                s.remove(&id_flag);
            });
            match res {
                Ok(Ok(fetched)) => {
                    let count = fetched.models.len();
                    let sample: Vec<String> = fetched
                        .models
                        .iter()
                        .take(8)
                        .map(|m| m.id.clone())
                        .collect();
                    results_sig.update(|map| {
                        let entry = map.entry(id).or_insert(ConnectivityResult {
                            ok: true,
                            latency_ms: 0,
                            status: None,
                            message: String::new(),
                            models_count: 0,
                        });
                        entry.ok = true;
                        entry.models_count = count;
                    });
                    app.show_toast(
                        i18n::raw(
                            lang,
                            &format!("「{name}」获取到 {count} 个模型：{}", sample.join(", ")),
                            &format!("\"{name}\" fetched {count} model(s): {}", sample.join(", ")),
                        ),
                        false,
                    );
                }
                Ok(Err(err)) => {
                    let msg =
                        crate::pages::tool_page::model_helpers::format_models_fetch_error(lang, &err);
                    app.show_toast(format!("「{name}」{msg}"), true);
                }
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn test_all_providers(&self, tool: ToolId) {
        if self.provider_testing.get_untracked() {
            return;
        }
        let items: Vec<(String, Value)> = self
            .tool_providers(tool)
            .into_iter()
            .filter(|p| !p.is_disabled)
            .map(|p| (p.id.clone(), p.settings()))
            .collect();
        if items.is_empty() {
            self.show_toast(self.raw("当前没有可测试的供应商", "No enabled providers to test"), true);
            return;
        }
        self.provider_testing.set(true);
        let results_sig = self.provider_test_results;
        let testing_sig = self.provider_testing;
        let lang = self.language();
        let toast_store = *self;
        self.spawn_app(async move {
            #[cfg(not(target_arch = "wasm32"))]
            let outcomes = blocking(move || {
                items
                    .into_iter()
                    .map(|(id, settings)| (id, api_hub::test_connectivity(&settings)))
                    .collect::<Vec<_>>()
            })
            .await;
            #[cfg(target_arch = "wasm32")]
            let outcomes: Result<Vec<(String, ConnectivityResult)>, _> = Ok(Vec::new());
            if let Ok(list) = outcomes {
                let ok_count = list.iter().filter(|(_, r)| r.ok).count();
                let total = list.len();
                results_sig.update(|map| {
                    for (id, res) in list {
                        map.insert(id, res);
                    }
                });
                let msg = i18n::raw(
                    lang,
                    &format!("测速完成：{ok_count}/{total} 可用"),
                    &format!("Test finished: {ok_count}/{total} reachable"),
                );
                toast_store.show_toast(msg, ok_count != total);
            }
            testing_sig.set(false);
        });
    }

    // --- Pi model settings ---

    pub fn save_pi_model_settings(&self, next: aitoolplus_core::pi_pages::PiModelSettings) {
        let paths = self.paths();
        let cat = aitoolplus_core::pi_pages::models_catalog(&paths).unwrap_or_default();
        if let Err(err) = aitoolplus_core::pi_pages::validate_model_settings(&cat, &next) {
            self.show_toast(err, true);
            return;
        }
        match aitoolplus_core::pi_pages::write_model_settings(&paths, &next) {
            Ok(_) => {
                self.pi_model_settings.set(next);
                self.runtime_rev.update(|r| *r = r.wrapping_add(1));
                let msg = self.raw("Pi 模型设置已保存", "Pi model settings saved");
                self.show_toast(msg, false);
            }
            Err(e) => self.show_toast(e, true),
        }
    }

    // --- Prompts ---

    pub fn tool_prompts(&self, tool: ToolId) -> Vec<prompt::PromptRecord> {
        self.store
            .with(|s| prompt::list(&s.tool(tool).prompts))
    }

    pub fn open_new_prompt(&self, tool: ToolId) {
        self.prompt_dialog.set(Some(PromptDialogDraft {
            editing_id: None,
            tool,
            name: String::new(),
            content: String::new(),
        }));
    }

    pub fn open_edit_prompt(&self, tool: ToolId, rec: &prompt::PromptRecord) {
        self.prompt_dialog.set(Some(PromptDialogDraft {
            editing_id: Some(rec.id.clone()),
            tool,
            name: rec.name.clone(),
            content: rec.content.clone(),
        }));
    }

    pub fn save_prompt_draft(&self) {
        let Some(draft) = self.prompt_dialog.get_untracked() else {
            return;
        };
        let name = draft.name.trim().to_owned();
        if name.is_empty() {
            let msg = self.raw("请输入提示词名称", "Please enter a prompt name");
            self.show_toast(msg, true);
            return;
        }
        let mut applied_rec: Option<prompt::PromptRecord> = None;
        self.store.update(|store| {
            let section = store.tool_mut(draft.tool);
            if let Some(ref editing_id) = draft.editing_id {
                prompt::update(&mut section.prompts, editing_id, |p| {
                    p.name = name.clone();
                    p.content = draft.content.clone();
                    if p.is_applied {
                        applied_rec = Some(p.clone());
                    }
                });
            } else {
                prompt::create(&mut section.prompts, &name, &draft.content);
            }
        });
        self.persist_store();
        let mut live_err: Option<String> = None;
        if let Some(rec) = applied_rec {
            let paths = self.paths();
            let adapter = adapters::adapter_for(draft.tool);
            if let Some(file) = adapter.prompt_file(&paths) {
                if let Some(parent) = file.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(e) = adapters::write_atomic(&file, &rec.content) {
                    live_err = Some(e.to_string());
                }
            }
            self.runtime_rev.update(|r| *r = r.wrapping_add(1));
        }
        self.prompt_dialog.set(None);
        if let Some(err) = live_err {
            self.show_toast(
                self.raw(
                    &format!("已保存，但写入实时提示词失败：{err}"),
                    &format!("Saved, but failed to write live prompt: {err}"),
                ),
                true,
            );
        } else {
            let msg = self.raw("提示词已保存", "Prompt saved");
            self.show_toast(msg, false);
        }
    }

    pub fn activate_prompt(&self, tool: ToolId, id: &str) {
        let paths = self.paths();
        let selected = {
            let mut sel = None;
            self.store.update(|store| {
                let section = store.tool_mut(tool);
                sel = prompt::select(&mut section.prompts, id);
            });
            sel
        };
        if let Some(rec) = selected {
            let adapter = adapters::adapter_for(tool);
            let mut write_err: Option<String> = None;
            if let Some(file) = adapter.prompt_file(&paths) {
                if let Some(parent) = file.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(e) = adapters::write_atomic(&file, &rec.content) {
                    write_err = Some(e.to_string());
                }
            }
            self.persist_store();
            self.runtime_rev.update(|r| *r = r.wrapping_add(1));
            if let Some(err) = write_err {
                self.show_toast(
                    self.raw(
                        &format!("写入提示词文件失败：{err}"),
                        &format!("Failed to write prompt file: {err}"),
                    ),
                    true,
                );
            } else {
                let msg = self.raw("已应用提示词", "Prompt activated");
                self.show_toast(msg, false);
            }
        }
    }

    pub fn reorder_prompt(&self, tool: ToolId, from_idx: usize, to_idx: usize) {
        if from_idx == to_idx {
            return;
        }
        let mut changed = false;
        self.store.update(|store| {
            let list = &mut store.tool_mut(tool).prompts;
            if from_idx < list.len() && to_idx < list.len() {
                prompt::reorder(list, from_idx, to_idx);
                changed = true;
            }
        });
        if changed {
            self.persist_store();
            self.show_toast(self.raw("已调整提示词顺序", "Prompt order updated"), false);
        }
    }

    pub fn unapply_prompt(&self, tool: ToolId, id: &str) {
        let paths = self.paths();
        let adapter = adapters::adapter_for(tool);
        if let Some(file) = adapter.prompt_file(&paths) {
            if file.exists() {
                let _ = std::fs::remove_file(&file);
            }
        }
        self.store.update(|store| {
            for p in &mut store.tool_mut(tool).prompts {
                if p.id == id {
                    p.is_applied = false;
                }
            }
        });
        self.persist_store();
        self.runtime_rev.update(|r| *r = r.wrapping_add(1));
        self.show_toast(self.raw("已停用提示词", "Prompt disabled"), false);
    }

    pub fn request_delete_prompt(&self, tool: ToolId, id: String, name: String) {
        let title = self.raw("删除提示词", "Delete Prompt");
        let message = self.raw(
            &format!("确定要删除提示词「{name}」吗？"),
            &format!("Delete prompt \"{name}\"?"),
        );
        self.confirm_modal.set(Some(ConfirmModal {
            title,
            message,
            action: ConfirmAction::DeletePrompt(tool, id),
        }));
    }

    // --- Runtime files ---

    pub fn open_runtime_file(&self, label: String, path: PathBuf) {
        let file_size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let too_large = file_size_bytes > MAX_INLINE_RUNTIME_EDIT_BYTES;
        let content = if too_large {
            String::new()
        } else {
            std::fs::read_to_string(&path).unwrap_or_default()
        };
        self.runtime_edit.set(Some(RuntimeEditDraft {
            label,
            path,
            content,
            file_size_bytes,
            too_large,
        }));
    }

    pub fn save_runtime_edit(&self) {
        let Some(draft) = self.runtime_edit.get_untracked() else {
            return;
        };
        if let Some(parent) = draft.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match adapters::write_atomic(&draft.path, &draft.content) {
            Ok(()) => {
                self.runtime_edit.set(None);
                self.runtime_rev.update(|r| *r = r.wrapping_add(1));
                let paths = self.paths();
                if let Ok(ms) = aitoolplus_core::pi_pages::read_model_settings(&paths) {
                    self.pi_model_settings.set(ms);
                }
                let msg = self.raw("配置文件已保存", "Runtime file saved");
                self.show_toast(msg, false);
            }
            Err(e) => self.show_toast(format!("{e}"), true),
        }
    }

    // --- Confirm modal ---

    pub fn dismiss_confirm_modal(&self) {
        if let Some(modal) = self.confirm_modal.get_untracked() {
            self.confirm_modal.set(None);
            if let ConfirmAction::OverwriteGitSkills { cloned, .. } = modal.action {
                aitoolplus_core::skill_git::cleanup_cloned_repo(&cloned.temp_dir);
            }
        }
    }

    pub fn execute_confirm(&self) {
        let Some(modal) = self.confirm_modal.get_untracked() else {
            return;
        };
        self.confirm_modal.set(None);
        match modal.action {
            ConfirmAction::DeleteProvider(tool, id) => {
                let deleted_rec = self.store.with_untracked(|s| {
                    s.tool(tool)
                        .providers
                        .iter()
                        .find(|p| p.id == id)
                        .cloned()
                });
                let deleted_name = deleted_rec
                    .as_ref()
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                let remove_key = deleted_rec
                    .as_ref()
                    .map(provider_key_for)
                    .unwrap_or_else(|| id.clone());
                let paths = self.paths();
                // For MCode, remove from config.yaml FIRST so defaultModel guard / lock errors
                // abort cleanly without desyncing store.json from disk.
                if tool == ToolId::Mcode
                    && let Err(e) = aitoolplus_core::adapters::mcode::remove_provider(&paths, &remove_key)
                {
                    self.show_toast(e, true);
                    return;
                }
                self.store.update(|store| {
                    providers::delete(&mut store.tool_mut(tool).providers, &id);
                });
                self.persist_store();
                self.runtime_rev.update(|r| *r = r.wrapping_add(1));

                match tool {
                    ToolId::Pi => {
                        let _ = aitoolplus_core::pi_runtime::remove_provider(&paths, &remove_key);
                        if remove_key != id {
                            let _ = aitoolplus_core::pi_runtime::remove_provider(&paths, &id);
                        }
                        if let Ok(ms) = aitoolplus_core::pi_pages::read_model_settings(&paths) {
                            self.pi_model_settings.set(ms);
                        }
                    }
                    ToolId::Mcode => {}
                    ToolId::OpenCode => {
                        let _ = aitoolplus_core::adapters::opencode::remove_provider(&paths, &remove_key);
                        if remove_key != id {
                            let _ = aitoolplus_core::adapters::opencode::remove_provider(&paths, &id);
                        }
                    }
                    ToolId::OpenClaw => {
                        let _ = aitoolplus_core::adapters::openclaw::remove_provider(&paths, &remove_key);
                        if remove_key != id {
                            let _ = aitoolplus_core::adapters::openclaw::remove_provider(&paths, &id);
                        }
                    }
                    ToolId::Hermes => {
                        let h = aitoolplus_core::hermes::HermesRuntimePaths::from_paths(&paths);
                        let _ = aitoolplus_core::hermes::remove_provider(&h, &remove_key);
                        let _ = aitoolplus_core::hermes::remove_provider(&h, &id);
                        let id_tail = id.strip_prefix("hermes:").unwrap_or(&id);
                        if !deleted_name.is_empty()
                            && aitoolplus_core::hermes::slug_key(&deleted_name)
                                != aitoolplus_core::hermes::slug_key(id_tail)
                        {
                            let _ = aitoolplus_core::hermes::remove_provider(&h, &deleted_name);
                        }
                    }
                    ToolId::Dsh => {
                        let d = aitoolplus_core::dsh::DshRuntimePaths::from_paths(&paths);
                        let _ = aitoolplus_core::dsh::remove_provider(&d, &remove_key);
                        if remove_key != id {
                            let _ = aitoolplus_core::dsh::remove_provider(&d, &id);
                        }
                    }
                    ToolId::ClaudeDesktop => {
                        let cd = aitoolplus_core::claude_desktop::ClaudeDesktopPaths::from_paths(&paths);
                        let cd_key = deleted_rec
                            .as_ref()
                            .map(aitoolplus_core::claude_desktop::profile_key_for)
                            .unwrap_or(remove_key);
                        let _ = aitoolplus_core::claude_desktop::remove_provider(&cd, &cd_key);
                    }
                    _ => {}
                }

                let _ = self.refresh_gateway_proxy_if_needed(tool);
                self.refresh_gateway_state();
                let msg = self.raw("已删除供应商", "Provider deleted");
                self.show_toast(msg, false);
            }
            ConfirmAction::DeletePrompt(tool, id) => {
                let was_applied = self.store.with_untracked(|s| {
                    s.tool(tool)
                        .prompts
                        .iter()
                        .any(|p| p.id == id && p.is_applied)
                });
                self.store.update(|store| {
                    prompt::delete(&mut store.tool_mut(tool).prompts, &id);
                });
                self.persist_store();
                if was_applied {
                    let paths = self.paths();
                    let adapter = adapters::adapter_for(tool);
                    if let Some(file) = adapter.prompt_file(&paths)
                        && file.exists()
                    {
                        let _ = std::fs::remove_file(&file);
                    }
                    self.runtime_rev.update(|r| *r = r.wrapping_add(1));
                }
                let msg = self.raw("已删除提示词", "Prompt deleted");
                self.show_toast(msg, false);
            }
            ConfirmAction::DeleteAntigravityAccount(id) => self.delete_antigravity_account(&id),
            ConfirmAction::DeleteMcpServer(id) => self.delete_mcp_server(&id),
            ConfirmAction::DeleteSkill(id) => self.delete_skill(&id),
            ConfirmAction::BatchDeleteSkills(ids) => self.batch_delete_skills(ids),
            ConfirmAction::OverwriteGitSkills {
                cloned,
                selected_subpaths,
            } => self.execute_install_git_candidates(cloned, selected_subpaths),
            ConfirmAction::DeleteSession(meta) => self.delete_session(meta),
            ConfirmAction::DeletePricing(model_id) => self.delete_model_pricing(&model_id),
            ConfirmAction::RebuildCodexUsage => self.rebuild_codex_usage(),
            ConfirmAction::DeleteBackupFile(path) => self.delete_backup_file(path),
            ConfirmAction::RestoreBackup(path) => self.restore_local_backup(path),
            ConfirmAction::RestoreSkillsToPlain => self.restore_skills_to_plain(),
            ConfirmAction::UninstallPlugin(papp, id, _label) => {
                self.uninstall_plugin_entry(papp, id);
            }
            ConfirmAction::RemovePluginMarketplace(papp, name) => {
                self.remove_plugin_marketplace(papp, name);
            }
            ConfirmAction::OverwriteImportSkillDir(path) => self.run_import_skill_dir(path, true),
            ConfirmAction::OverwriteInstallSkillZip(zip_path) => {
                self.run_install_skill_zip(zip_path, true)
            }
        }
    }

    // --- Local Env / Apps ---

    pub fn refresh_local_env(&self) {
        if self.local_env_loading.get_untracked() {
            return;
        }
        self.local_env_loading.set(true);
        let tools_sig = self.local_env_tools;
        let loading_sig = self.local_env_loading;
        let loaded_sig = self.local_env_loaded;
        self.spawn_app(async move {
            #[cfg(not(target_arch = "wasm32"))]
            let result = blocking(local_env::check_all).await;
            #[cfg(target_arch = "wasm32")]
            let result: Result<Vec<ToolStatus>, _> = Ok(Vec::new());
            if let Ok(statuses) = result {
                tools_sig.set(statuses);
                loaded_sig.set(true);
            }
            loading_sig.set(false);
        });
    }

    pub fn is_tool_visible(&self, key: &str) -> bool {
        self.visible_tools.with(|list| {
            list.is_empty() || list.iter().any(|k| k == key)
        })
    }

    pub fn toggle_tool_visibility(&self, key: &str) {
        let key_owned = key.to_owned();
        let mut blocked = false;
        self.update_settings(|s| {
            if s.visible_tools.is_empty() {
                s.visible_tools = ToolId::ALL
                    .iter()
                    .map(|t| t.key().to_owned())
                    .chain(std::iter::once("antigravity".to_owned()))
                    .collect();
            }
            if let Some(pos) = s.visible_tools.iter().position(|k| k == &key_owned) {
                if s.visible_tools.len() <= 1 {
                    blocked = true;
                } else {
                    s.visible_tools.remove(pos);
                }
            } else {
                s.visible_tools.push(key_owned);
            }
        });
        if blocked {
            self.show_toast(
                self.raw("至少保留一个可见工具", "Keep at least one visible tool"),
                true,
            );
        } else if let Some(usage_key) = aitoolplus_core::usage::sidebar_key_to_usage_app_type(key)
            && self.usage_app_filter.with_untracked(|f| f.as_deref() == Some(usage_key))
            && !self.is_tool_visible(key)
        {
            self.usage_app_filter.set(None);
            self.refresh_usage();
        }
    }

    // --- Updates ---

    pub fn can_run_silent_auto_update_untracked(&self) -> bool {
        let enabled = self.settings.with_untracked(|s| s.auto_update_check_enabled);
        let phase = self.update_phase.get_untracked();
        let checking = self.update_checking.get_untracked();
        let silent_in_flight = self.update_silent_in_flight.with(|v| *v);
        let already_available = self
            .update_info
            .with_untracked(|info| info.as_ref().is_some_and(|i| i.update_available));
        should_run_silent_auto_update_base(
            enabled,
            phase,
            checking,
            silent_in_flight,
            already_available,
        )
    }

    pub fn is_auto_update_due_for_interval(&self, interval: chrono::Duration) -> bool {
        let (enabled, last_check) = self
            .settings
            .with_untracked(|s| (s.auto_update_check_enabled, s.last_update_check_time.clone()));
        let phase = self.update_phase.get_untracked();
        let checking = self.update_checking.get_untracked();
        let silent_in_flight = self.update_silent_in_flight.with(|v| *v);
        let already_available = self
            .update_info
            .with_untracked(|info| info.as_ref().is_some_and(|i| i.update_available));
        should_run_silent_auto_update(
            enabled,
            last_check.as_deref(),
            chrono::Utc::now(),
            interval,
            phase,
            checking,
            silent_in_flight,
            already_available,
        )
    }

    pub fn is_auto_update_due_untracked(&self) -> bool {
        self.is_auto_update_due_for_interval(
            aitoolplus_core::updater::AutoUpdateSchedule::production().check_interval,
        )
    }

    pub async fn check_updates_silent(&self) -> aitoolplus_core::updater::AutoUpdateStep {
        self.check_updates_silent_with_options(false).await
    }

    pub async fn check_updates_silent_startup(&self) -> aitoolplus_core::updater::AutoUpdateStep {
        self.check_updates_silent_with_options(true).await
    }

    async fn check_updates_silent_with_options(
        &self,
        ignore_cooldown: bool,
    ) -> aitoolplus_core::updater::AutoUpdateStep {
        use aitoolplus_core::updater::AutoUpdateStep;

        let allowed = if ignore_cooldown {
            self.can_run_silent_auto_update_untracked()
        } else {
            self.is_auto_update_due_untracked()
        };
        if !allowed {
            return AutoUpdateStep::Handled;
        }
        struct SilentCheckGuard(Stored<bool>);
        impl Drop for SilentCheckGuard {
            fn drop(&mut self) {
                self.0.replace(false);
            }
        }
        self.update_silent_in_flight.replace(true);
        let _guard = SilentCheckGuard(self.update_silent_in_flight);

        let (mirror, custom_mirror, lang) = self.settings.with_untracked(|s| {
            (s.update_mirror, s.custom_update_mirror_url.clone(), s.language)
        });
        #[cfg(not(target_arch = "wasm32"))]
        let res = blocking(move || {
            crate::nsh_update::check_latest_with_nsh_or_fallback(
                env!("CARGO_PKG_VERSION"),
                mirror,
                &custom_mirror,
            )
        })
        .await;
        #[cfg(target_arch = "wasm32")]
        let res: Result<Result<crate::nsh_update::CheckedUpdate, _>, _> = Err(String::new());

        match res {
            Ok(Ok(checked)) => {
                self.update_settings(|s| {
                    s.last_update_check_time = Some(chrono::Utc::now().to_rfc3339());
                });
                if checked.info.update_available
                    && !matches!(
                        self.update_phase.get_untracked(),
                        UpdatePhase::Checking
                            | UpdatePhase::Downloading
                            | UpdatePhase::Ready
                            | UpdatePhase::Installing
                    )
                {
                    let v = checked.info.latest_version.clone();
                    self.update_source.set(checked.source);
                    self.update_nsh_asset.replace(checked.nsh_signed);
                    self.update_info.set(Some(checked.info));
                    self.update_phase.set(UpdatePhase::Available);
                    self.update_status.set(Some(format!(
                        "{}: v{v}",
                        i18n::raw(lang, "发现新版本", "Update available")
                    )));
                }
                AutoUpdateStep::Handled
            }
            Ok(Err(_)) | Err(_) => AutoUpdateStep::RetryableFailure,
        }
    }

    pub fn check_updates(&self) {
        if self.update_checking.get_untracked()
            || matches!(
                self.update_phase.get_untracked(),
                UpdatePhase::Downloading | UpdatePhase::Installing
            )
        {
            return;
        }
        self.update_checking.set(true);
        self.update_phase.set(UpdatePhase::Checking);
        self.update_error.set(None);
        self.update_source.set(None);
        self.update_progress.set(None);
        self.update_downloaded_path.set(None);
        self.update_nsh_asset.replace(None);
        let checking_sig = self.update_checking;
        let phase_sig = self.update_phase;
        let error_sig = self.update_error;
        let status_sig = self.update_status;
        let source_sig = self.update_source;
        let info_sig = self.update_info;
        let nsh_asset_slot = self.update_nsh_asset;
        let (mirror, custom_mirror) = self.with_settings(|s| {
            (
                s.update_mirror,
                s.custom_update_mirror_url.clone(),
            )
        });
        let lang = self.language();
        let app = *self;
        self.spawn_app(async move {
            #[cfg(not(target_arch = "wasm32"))]
            let res = blocking(move || {
                crate::nsh_update::check_latest_with_nsh_or_fallback(
                    env!("CARGO_PKG_VERSION"),
                    mirror,
                    &custom_mirror,
                )
            })
            .await;
            #[cfg(target_arch = "wasm32")]
            let res: Result<Result<crate::nsh_update::CheckedUpdate, _>, _> = Err(String::new());
            match res {
                Ok(Ok(checked)) if checked.info.update_available => {
                    app.update_settings(|s| {
                        s.last_update_check_time = Some(chrono::Utc::now().to_rfc3339());
                    });
                    let v = checked.info.latest_version.clone();
                    source_sig.set(checked.source);
                    nsh_asset_slot.replace(checked.nsh_signed);
                    info_sig.set(Some(checked.info));
                    phase_sig.set(UpdatePhase::Available);
                    status_sig.set(Some(format!(
                        "{}: v{v}",
                        i18n::raw(lang, "发现新版本", "Update available")
                    )));
                }
                Ok(Ok(checked)) => {
                    app.update_settings(|s| {
                        s.last_update_check_time = Some(chrono::Utc::now().to_rfc3339());
                    });
                    source_sig.set(checked.source);
                    nsh_asset_slot.replace(None);
                    info_sig.set(Some(checked.info));
                    phase_sig.set(UpdatePhase::Current);
                    status_sig.set(Some(
                        i18n::raw(lang, "当前已是最新版本", "Already up to date").to_string(),
                    ));
                }
                Ok(Err(e)) => {
                    nsh_asset_slot.replace(None);
                    info_sig.set(None);
                    error_sig.set(Some(e.clone()));
                    phase_sig.set(UpdatePhase::Failed);
                    status_sig.set(Some(format!(
                        "{}: {e}",
                        i18n::raw(lang, "检查失败", "Check failed")
                    )));
                }
                Err(_) => {
                    let msg = i18n::raw(lang, "检查任务失败", "Update check failed").to_string();
                    nsh_asset_slot.replace(None);
                    info_sig.set(None);
                    error_sig.set(Some(msg.clone()));
                    phase_sig.set(UpdatePhase::Failed);
                    status_sig.set(Some(msg));
                }
            }
            checking_sig.set(false);
        });
    }

    pub fn download_update(&self) {
        if matches!(
            self.update_phase.get_untracked(),
            UpdatePhase::Downloading | UpdatePhase::Installing
        ) {
            return;
        }
        let Some(info) = self.update_info.get_untracked().filter(|i| i.update_available) else {
            return;
        };
        if !aitoolplus_core::updater::supports_in_app_update() {
            return;
        }
        let signed_asset = self.update_nsh_asset.with(|s| s.clone());
        let (mirror, custom_mirror) = self.with_settings(|s| {
            (s.update_mirror, s.custom_update_mirror_url.clone())
        });
        let (asset_name, asset_size, canonical_url, mandatory_sha256) =
            if let Some(signed) = signed_asset {
                (
                    signed.filename,
                    signed.size.unwrap_or(0),
                    signed.canonical_url,
                    Some(signed.sha256),
                )
            } else {
                let Some(asset) = aitoolplus_core::updater::best_asset(&info).cloned() else {
                    let msg = self
                        .raw("未找到当前平台的更新包", "No update package found for this platform")
                        .to_string();
                    self.update_error.set(Some(msg.clone()));
                    self.update_phase.set(UpdatePhase::Failed);
                    self.show_toast(msg, true);
                    return;
                };
                (asset.name, asset.size, asset.download_url, None)
            };

        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.update_cancel.replace(Some(Arc::clone(&cancel_flag)));
        self.update_error.set(None);
        self.update_downloaded_path.set(None);
        self.update_progress.set(Some((0, (asset_size > 0).then_some(asset_size))));
        self.update_phase.set(UpdatePhase::Downloading);

        let progress_recv = Arc::new(AtomicU64::new(0));
        let progress_total = Arc::new(AtomicU64::new(asset_size));
        let done_flag = Arc::new(AtomicBool::new(false));
        let prog_sig = self.update_progress;
        let recv_poll = Arc::clone(&progress_recv);
        let total_poll = Arc::clone(&progress_total);
        let done_poll = Arc::clone(&done_flag);
        self.spawn_app(async move {
            while !done_poll.load(Ordering::Acquire) {
                let r = recv_poll.load(Ordering::Relaxed);
                let t = total_poll.load(Ordering::Relaxed);
                prog_sig.set(Some((r, (t > 0).then_some(t))));
                timer(Duration::from_millis(100)).await;
            }
        });

        let app = *self;
        let phase_sig = self.update_phase;
        let status_sig = self.update_status;
        let source_sig = self.update_source;
        let error_sig = self.update_error;
        let path_sig = self.update_downloaded_path;
        let cancel_slot = self.update_cancel;
        let cancel_worker = Arc::clone(&cancel_flag);
        let recv_worker = Arc::clone(&progress_recv);
        let total_worker = Arc::clone(&progress_total);
        let done_worker = Arc::clone(&done_flag);
        self.spawn_app(async move {
            #[cfg(not(target_arch = "wasm32"))]
            let res: Result<Result<(PathBuf, String), String>, _> = blocking(move || {
                let target_dir = std::env::temp_dir().join("aitoolplus-updates");
                let output = target_dir.join(&asset_name);
                let (downloaded, route_label) = aitoolplus_core::updater::download_with_fallback(
                    &canonical_url,
                    mirror,
                    &custom_mirror,
                    asset_size,
                    &output,
                    |p| {
                        recv_worker.store(p.downloaded, Ordering::Relaxed);
                        if p.total > 0 {
                            total_worker.store(p.total, Ordering::Relaxed);
                        }
                        !cancel_worker.load(Ordering::Acquire)
                    },
                )?;
                if cancel_worker.load(Ordering::Acquire) {
                    let _ = std::fs::remove_file(&downloaded);
                    return Err("__cancelled__".to_owned());
                }
                if let Some(expected_sha) = mandatory_sha256 {
                    let ok = aitoolplus_core::updater::verify_asset_sha256(
                        &downloaded,
                        &expected_sha,
                    )?;
                    if !ok {
                        let _ = std::fs::remove_file(&downloaded);
                        return Err("SHA-256 checksum mismatch".to_owned());
                    }
                } else {
                    let legacy_asset = aitoolplus_core::updater::UpdateAsset {
                        name: asset_name,
                        download_url: canonical_url,
                        size: asset_size,
                    };
                    if let Some(expected_sha) = aitoolplus_core::updater::fetch_expected_sha256(
                        &info,
                        &legacy_asset,
                        &mirror,
                        &custom_mirror,
                    ) {
                        let ok = aitoolplus_core::updater::verify_asset_sha256(
                            &downloaded,
                            &expected_sha,
                        )?;
                        if !ok {
                            let _ = std::fs::remove_file(&downloaded);
                            return Err("SHA-256 checksum mismatch".to_owned());
                        }
                    }
                }
                Ok((downloaded, route_label))
            })
            .await;
            #[cfg(target_arch = "wasm32")]
            let res: Result<Result<(PathBuf, String), String>, _> = Err("unsupported".to_owned());

            done_worker.store(true, Ordering::Release);
            cancel_slot.replace(None);
            match res {
                Ok(Ok((path, route_label))) => {
                    prog_sig.set(None);
                    source_sig.set(Some(route_label));
                    path_sig.set(Some(path));
                    status_sig.set(Some(
                        app.raw(
                            "更新已验证，重启后生效",
                            "Verified and ready to install",
                        )
                        .to_string(),
                    ));
                    phase_sig.set(UpdatePhase::Ready);
                    app.show_toast(
                        app.raw(
                            "更新已下载并验证，重启后生效",
                            "Update downloaded and verified; ready to install",
                        ),
                        false,
                    );
                }
                Ok(Err(e)) if e == "__cancelled__" || e.to_lowercase().contains("abort") => {
                    prog_sig.set(None);
                    phase_sig.set(UpdatePhase::Available);
                }
                Ok(Err(e)) => {
                    prog_sig.set(None);
                    error_sig.set(Some(e.clone()));
                    phase_sig.set(UpdatePhase::Failed);
                    app.show_toast(
                        app.raw(&format!("下载更新失败: {e}"), &format!("Download failed: {e}")),
                        true,
                    );
                }
                Err(e) => {
                    let msg = e.to_string();
                    prog_sig.set(None);
                    error_sig.set(Some(msg.clone()));
                    phase_sig.set(UpdatePhase::Failed);
                    app.show_toast(msg, true);
                }
            }
        });
    }

    pub fn cancel_update_download(&self) {
        self.update_cancel.with(|slot| {
            if let Some(flag) = slot {
                flag.store(true, Ordering::Release);
            }
        });
    }

    pub fn install_downloaded_update(&self) {
        if self.update_phase.get_untracked() == UpdatePhase::Installing {
            return;
        }
        let Some(path) = self.update_downloaded_path.get_untracked() else {
            return;
        };
        let use_nsh = self.update_nsh_asset.with(|s| s.is_some())
            && crate::nsh_update::can_install_via_nsh();
        self.update_phase.set(UpdatePhase::Installing);
        self.update_error.set(None);
        let app = *self;
        let phase_sig = self.update_phase;
        let error_sig = self.update_error;
        self.spawn_app(async move {
            #[cfg(not(target_arch = "wasm32"))]
            let res = blocking(move || {
                if use_nsh {
                    crate::nsh_update::install_nsh_archive(&path)
                } else {
                    aitoolplus_core::updater::install_update_and_restart(&path)
                }
            })
            .await;
            #[cfg(target_arch = "wasm32")]
            let res: Result<Result<(), String>, _> = Ok(Err("unsupported".to_owned()));
            match res {
                Ok(Ok(())) if use_nsh => app.cleanup_and_restart(),
                Ok(Ok(())) => app.cleanup_and_quit(),
                Ok(Err(e)) => {
                    error_sig.set(Some(e.clone()));
                    phase_sig.set(UpdatePhase::Failed);
                    app.show_toast(
                        app.raw(&format!("安装更新失败: {e}"), &format!("Install failed: {e}")),
                        true,
                    );
                }
                Err(e) => {
                    let msg = e.to_string();
                    error_sig.set(Some(msg.clone()));
                    phase_sig.set(UpdatePhase::Failed);
                    app.show_toast(msg, true);
                }
            }
        });
    }

    // --- Window / Gateway lifecycle ---

    pub fn handle_window_close_press(&self) {
        if self.settings.with_untracked(|s| s.minimize_to_tray_on_close) {
            self.window_open.set(false);
        } else {
            self.cleanup_and_quit();
        }
    }

    pub fn toggle_sidebar(&self) {
        self.sidebar_collapsed.update(|v| *v = !*v);
    }

    pub fn refresh_current_page(&self) {
        match self.page() {
            Page::Antigravity => match self.ag_tab.get_untracked() {
                AntigravityPageTab::Sessions => self.load_antigravity_sessions(),
                AntigravityPageTab::Plugins => {
                    self.load_plugins_installed(
                        aitoolplus_core::plugin_manager::PluginApp::Antigravity,
                        true,
                    );
                    self.load_plugins_catalog(
                        aitoolplus_core::plugin_manager::PluginApp::Antigravity,
                        true,
                    );
                }
                AntigravityPageTab::Accounts => self.refresh_all_antigravity(),
            },
            Page::Usage => self.refresh_usage(),
            Page::Apps => self.refresh_local_env(),
            Page::Skills => self.scan_and_sync_skills(),
            Page::Settings => self.refresh_backup_files(),
            Page::Gateway => self.refresh_gateway_state(),
            Page::Tool(tool) => match self.tool_tab() {
                ToolTab::Sessions => self.load_tool_sessions(tool),
                ToolTab::Extensions => {
                    self.load_pi_extensions();
                    self.load_plugins_installed(
                        aitoolplus_core::plugin_manager::PluginApp::Pi,
                        true,
                    );
                    self.load_plugins_catalog(
                        aitoolplus_core::plugin_manager::PluginApp::Pi,
                        true,
                    );
                }
                ToolTab::Plugins | ToolTab::Marketplace => {
                    if let Some(papp) = aitoolplus_core::plugin_manager::PluginApp::from_tool_id(tool) {
                        self.load_plugins_installed(papp, true);
                        self.load_plugins_catalog(papp, true);
                        if papp.features().marketplaces {
                            self.load_plugin_marketplaces(papp, true);
                        }
                    }
                }
                _ => self.test_all_providers(tool),
            },
            Page::Mcp => {}
        }
    }

    // --- Local AI HTTP API + Managed Skill lifecycle ---

    pub fn init_agent_api_on_startup(&self) {
        if !os().is_desktop() {
            return;
        }
        let enabled = self.settings.with_untracked(|s| s.ai_api_enabled);
        if !enabled {
            return;
        }
        let res = crate::agent_api::set_enabled(true);
        self.agent_api_status.set(res.status.clone());
        if res.status.running {
            crate::agent_api::dispatch::start_dispatcher(*self);
        }
    }

    pub fn set_agent_api_enabled(&self, enabled: bool) {
        self.update_settings(|s| s.ai_api_enabled = enabled);
        let res = crate::agent_api::set_enabled(enabled);
        self.agent_api_status.set(res.status.clone());
        if res.status.running {
            crate::agent_api::dispatch::start_dispatcher(*self);
        }
        if res.ok {
            let msg = if enabled {
                self.raw(
                    &format!("本地 AI API 已启动：{}", res.status.base_url),
                    &format!("Local AI API started: {}", res.status.base_url),
                )
            } else {
                self.raw("本地 AI API 已停止", "Local AI API stopped")
            };
            self.show_toast(msg, false);
        } else {
            self.show_toast(res.message, true);
        }
    }

    pub fn sync_agent_api_history_counts(&self) {
        let (count, seq) = crate::agent_api::history_counters();
        let changed = self
            .agent_api_status
            .with_untracked(|cur| cur.history_count != count || cur.history_seq != seq);
        if changed {
            self.agent_api_status.update(|st| {
                st.history_count = count;
                st.history_seq = seq;
            });
        }
    }

    pub fn refresh_agent_api_status(&self) {
        let status_sig = self.agent_api_status;
        self.spawn_app(async move {
            if let Ok(st) = blocking(crate::agent_api::current_status).await {
                status_sig.set(st);
            }
        });
    }

    pub fn install_agent_skill_target(&self, target_id: String) {
        let app = *self;
        let status_sig = self.agent_api_status;
        self.spawn_app(async move {
            if let Ok(res) = blocking(move || crate::agent_api::install_skill_target(&target_id)).await {
                status_sig.set(res.status);
                app.show_toast(res.message, !res.ok);
            }
        });
    }

    pub fn uninstall_agent_skill_target(&self, target_id: String) {
        let app = *self;
        let status_sig = self.agent_api_status;
        self.spawn_app(async move {
            if let Ok(res) = blocking(move || crate::agent_api::uninstall_skill_target(&target_id)).await {
                status_sig.set(res.status);
                app.show_toast(res.message, !res.ok);
            }
        });
    }

    pub fn install_agent_skill_custom(&self, dir: String) {
        let app = *self;
        let status_sig = self.agent_api_status;
        self.spawn_app(async move {
            if let Ok(res) = blocking(move || crate::agent_api::install_skill_to_custom_dir(&dir)).await {
                status_sig.set(res.status);
                app.show_toast(res.message, !res.ok);
            }
        });
    }

    pub fn pick_agent_skill_custom_dir(&self) {
        let app = *self;
        let dir_sig = self.agent_api_custom_skill_dir;
        self.spawn_app(async move {
            let title = app
                .raw("选择 Skill 安装目录", "Select Skill directory")
                .to_string();
            let dialog = rfd::AsyncFileDialog::new().set_title(&title);
            if let Some(folder) = dialog.pick_folder().await {
                let p = folder.path().to_string_lossy().into_owned();
                dir_sig.set(p);
            }
        });
    }

    pub fn open_agent_skill_dir(&self, dir: String) {
        let app = *self;
        let status_sig = self.agent_api_status;
        self.spawn_app(async move {
            if let Ok(res) = blocking(move || crate::agent_api::open_skill_dir(&dir)).await {
                status_sig.set(res.status);
                if !res.ok {
                    app.show_toast(res.message, true);
                }
            }
        });
    }

    pub fn clear_agent_api_history(&self) {
        let status = crate::agent_api::clear_history();
        self.agent_api_status.set(status);
        self.show_toast(self.raw("已清空调用历史", "API history cleared"), false);
    }

    fn cleanup_before_exit(&self) {
        self.flush_pending_saves();
        let _ = crate::agent_api::stop_server();
        let paths = self.paths();
        for cli in [GatewayCliKey::Claude, GatewayCliKey::Codex] {
            let manifest_exists = gateway::CliProxyManifest::read(&paths, cli).is_some();
            let status = gateway::get_cli_takeover_status(&paths, cli);
            if manifest_exists || status.enabled {
                let _ = gateway::restore_cli_direct(&paths, cli);
            }
        }
        self.gateway_handle.replace(None);
    }

    pub fn cleanup_and_quit(&self) {
        self.cleanup_before_exit();
        nsh_core::element::desktop::quit();
    }

    pub fn cleanup_and_restart(&self) {
        self.cleanup_before_exit();
        nsh_core::element::desktop::restart();
    }
}

fn reorder_subset_in_place(
    list: &mut Vec<ProviderRecord>,
    subset_ids: &[String],
    from_idx: usize,
    to_idx: usize,
) -> bool {
    if from_idx == to_idx || from_idx >= subset_ids.len() || to_idx >= subset_ids.len() {
        return false;
    }
    let mut reordered = subset_ids.to_vec();
    let moved = reordered.remove(from_idx);
    reordered.insert(to_idx, moved);

    list.sort_by_key(|p| p.sort_index);
    let subset_set: std::collections::HashSet<&str> =
        reordered.iter().map(String::as_str).collect();
    let mut slots: Vec<usize> = Vec::with_capacity(reordered.len());
    let mut extracted: std::collections::HashMap<String, ProviderRecord> =
        std::collections::HashMap::with_capacity(reordered.len());

    let mut original = std::mem::take(list);
    let mut kept: Vec<Option<ProviderRecord>> = Vec::with_capacity(original.len());
    for (idx, rec) in original.drain(..).enumerate() {
        if subset_set.contains(rec.id.as_str()) {
            slots.push(idx);
            extracted.insert(rec.id.clone(), rec);
            kept.push(None);
        } else {
            kept.push(Some(rec));
        }
    }
    if slots.is_empty() {
        *list = kept.into_iter().flatten().collect();
        return false;
    }

    let mut ordered_subset: Vec<ProviderRecord> = Vec::with_capacity(extracted.len());
    for id in &reordered {
        if let Some(rec) = extracted.remove(id) {
            ordered_subset.push(rec);
        }
    }
    for (_, rec) in extracted {
        ordered_subset.push(rec);
    }

    let mut subset_iter = ordered_subset.into_iter();
    for slot in slots {
        if let Some(rec) = subset_iter.next() {
            kept[slot] = Some(rec);
        }
    }
    *list = kept.into_iter().flatten().chain(subset_iter).collect();
    for (i, p) in list.iter_mut().enumerate() {
        p.sort_index = i as i32;
    }
    true
}

fn should_run_silent_auto_update_base(
    enabled: bool,
    phase: UpdatePhase,
    checking: bool,
    silent_in_flight: bool,
    already_available: bool,
) -> bool {
    if !enabled || checking || silent_in_flight || already_available {
        return false;
    }
    !matches!(
        phase,
        UpdatePhase::Checking
            | UpdatePhase::Available
            | UpdatePhase::Downloading
            | UpdatePhase::Ready
            | UpdatePhase::Installing
    )
}

#[allow(clippy::too_many_arguments)]
fn should_run_silent_auto_update(
    enabled: bool,
    last_check_rfc3339: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
    interval: chrono::Duration,
    phase: UpdatePhase,
    checking: bool,
    silent_in_flight: bool,
    already_available: bool,
) -> bool {
    should_run_silent_auto_update_base(
        enabled,
        phase,
        checking,
        silent_in_flight,
        already_available,
    ) && aitoolplus_core::updater::is_auto_update_check_due_duration(
        last_check_rfc3339,
        now,
        interval,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reorder_provider_subset_reorders_only_subset_and_preserves_others() {
        let mk = |id: &str, sort_index: i32, applied: bool| ProviderRecord {
            id: id.into(),
            name: id.into(),
            category: "custom".into(),
            settings_config: "{}".into(),
            is_applied: applied,
            is_disabled: false,
            sort_index,
            notes: None,
            website_url: None,
            meta: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let mut list = vec![
            mk("A", 0, false),
            mk("B", 1, true),
            mk("C", 2, false),
            mk("D", 3, true),
            mk("E", 4, true),
        ];
        let subset = vec!["B".to_string(), "D".to_string(), "E".to_string()];
        assert!(reorder_subset_in_place(&mut list, &subset, 0, 2));
        let ids: Vec<&str> = list.iter().map(|p| p.id.as_str()).collect();
        let idxs: Vec<i32> = list.iter().map(|p| p.sort_index).collect();
        assert_eq!(ids, vec!["A", "D", "C", "E", "B"]);
        assert_eq!(idxs, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn provider_key_for_prefers_settings_key_and_preserves_additive_fields() {
        let mut draft = ProviderDialogDraft::for_new(ToolId::OpenCode);
        draft.name = "My OC".into();
        draft.pi_provider_key = "custom-oc".into();
        draft.base_url = "https://api.example.com/v1".into();
        draft.api_key = "sk-test".into();
        draft.model = "gpt-5".into();
        let (settings, _meta) = draft.into_settings_and_meta().expect("valid draft");
        assert_eq!(
            settings.get("_providerKey").and_then(Value::as_str),
            Some("custom-oc")
        );
        let rec = ProviderRecord {
            id: "opencode-rec-1".into(),
            name: "My OC".into(),
            category: "custom".into(),
            settings_config: serde_json::to_string(&settings).unwrap(),
            is_applied: false,
            is_disabled: false,
            sort_index: 0,
            notes: None,
            website_url: None,
            meta: None,
            created_at: String::new(),
            updated_at: String::new(),
        };
        assert_eq!(provider_key_for(&rec), "custom-oc");
    }

    #[test]
    fn is_supported_deep_link_accepts_all_schemes() {
        assert!(AppStore::is_supported_deep_link("aitoolplus://v1/import?x=1"));
        assert!(AppStore::is_supported_deep_link("AITOOLBOX://v1/import?x=1"));
        assert!(AppStore::is_supported_deep_link("  ccswitch://v1/import?x=1 "));
        assert!(!AppStore::is_supported_deep_link("https://example.com"));
        assert!(!AppStore::is_supported_deep_link(""));
    }

    #[test]
    fn update_phase_defaults_to_idle() {
        assert_eq!(UpdatePhase::default(), UpdatePhase::Idle);
    }

    #[test]
    fn silent_auto_update_respects_enabled_flags_and_active_phases() {
        let now = chrono::Utc::now();
        let interval = chrono::Duration::hours(4);

        assert!(!should_run_silent_auto_update(
            false,
            None,
            now,
            interval,
            UpdatePhase::Idle,
            false,
            false,
            false,
        ));
        assert!(!should_run_silent_auto_update(
            true,
            None,
            now,
            interval,
            UpdatePhase::Idle,
            true,
            false,
            false,
        ));
        assert!(!should_run_silent_auto_update(
            true,
            None,
            now,
            interval,
            UpdatePhase::Idle,
            false,
            true,
            false,
        ));
        assert!(!should_run_silent_auto_update(
            true,
            None,
            now,
            interval,
            UpdatePhase::Idle,
            false,
            false,
            true,
        ));

        for active_phase in [
            UpdatePhase::Checking,
            UpdatePhase::Available,
            UpdatePhase::Downloading,
            UpdatePhase::Ready,
            UpdatePhase::Installing,
        ] {
            assert!(
                !should_run_silent_auto_update(
                    true,
                    None,
                    now,
                    interval,
                    active_phase,
                    false,
                    false,
                    false,
                ),
                "expected active phase {active_phase:?} to skip silent check"
            );
        }
    }

    #[test]
    fn silent_auto_update_respects_cooldown_interval() {
        let now = chrono::Utc::now();
        let interval = chrono::Duration::hours(4);
        let recent = (now - chrono::Duration::hours(3)).to_rfc3339();
        let stale = (now - chrono::Duration::hours(4)).to_rfc3339();

        assert!(should_run_silent_auto_update(
            true,
            None,
            now,
            interval,
            UpdatePhase::Idle,
            false,
            false,
            false,
        ));
        assert!(!should_run_silent_auto_update(
            true,
            Some(&recent),
            now,
            interval,
            UpdatePhase::Current,
            false,
            false,
            false,
        ));
        assert!(should_run_silent_auto_update(
            true,
            Some(&stale),
            now,
            interval,
            UpdatePhase::Failed,
            false,
            false,
            false,
        ));
    }

    #[test]
    fn silent_auto_update_startup_ignores_cooldown_but_respects_enabled_and_active_phases() {
        let now = chrono::Utc::now();
        let interval = chrono::Duration::hours(4);
        let very_recent = (now - chrono::Duration::seconds(30)).to_rfc3339();

        // Background/tray check is skipped during cooldown...
        assert!(!should_run_silent_auto_update(
            true,
            Some(&very_recent),
            now,
            interval,
            UpdatePhase::Idle,
            false,
            false,
            false,
        ));
        // ...while cold startup base check still runs and refreshes last_update_check_time.
        assert!(should_run_silent_auto_update_base(
            true,
            UpdatePhase::Idle,
            false,
            false,
            false,
        ));
        assert!(should_run_silent_auto_update_base(
            true,
            UpdatePhase::Current,
            false,
            false,
            false,
        ));
        assert!(should_run_silent_auto_update_base(
            true,
            UpdatePhase::Failed,
            false,
            false,
            false,
        ));
        // Still respects disabled / in-flight / already-available / active phases.
        assert!(!should_run_silent_auto_update_base(
            false,
            UpdatePhase::Idle,
            false,
            false,
            false,
        ));
        assert!(!should_run_silent_auto_update_base(
            true,
            UpdatePhase::Idle,
            true,
            false,
            false,
        ));
        assert!(!should_run_silent_auto_update_base(
            true,
            UpdatePhase::Idle,
            false,
            true,
            false,
        ));
        assert!(!should_run_silent_auto_update_base(
            true,
            UpdatePhase::Idle,
            false,
            false,
            true,
        ));
        for active_phase in [
            UpdatePhase::Checking,
            UpdatePhase::Available,
            UpdatePhase::Downloading,
            UpdatePhase::Ready,
            UpdatePhase::Installing,
        ] {
            assert!(!should_run_silent_auto_update_base(
                true,
                active_phase,
                false,
                false,
                false,
            ));
        }
    }

    #[test]
    fn codex_dialog_draft_writes_standard_named_table_and_migrates_custom_key() {
        // Brand-new provider named gt-token
        let mut draft = ProviderDialogDraft::for_new(ToolId::Codex);
        draft.name = "gt-token".into();
        draft.base_url = "https://gt-token.example/v1".into();
        draft.api_key = "sk-new".into();
        draft.model = "gpt-5.4".into();
        draft.codex_wire_api = "responses".into();

        let (settings, _) = draft.into_settings_and_meta().unwrap();
        let rendered = settings["config"].as_str().unwrap();
        assert!(
            rendered.contains("[model_providers.gt-token]"),
            "expected standard table header: {rendered}"
        );
        assert!(
            !rendered.contains("model_providers = {"),
            "must not emit inline table: {rendered}"
        );
        let doc = rendered.parse::<toml_edit::DocumentMut>().unwrap();
        assert_eq!(doc["model_provider"].as_str(), Some("gt-token"));
        assert_eq!(doc["model_providers"]["gt-token"]["name"].as_str(), Some("gt-token"));
        assert_eq!(
            doc["model_providers"]["gt-token"]["base_url"].as_str(),
            Some("https://gt-token.example/v1")
        );
        assert_eq!(
            doc["model_providers"]["gt-token"]["wire_api"].as_str(),
            Some("responses")
        );

        // Editing an existing `[model_providers.custom]` record named `gt-token`
        // preserves `model_provider = "custom"` (Codex 0.168+ session continuity)
        // while updating name, base_url, requires_openai_auth, and experimental_bearer_token.
        let mut rec = ProviderRecord::new("gt-token", "custom");
        rec.settings_config = serde_json::json!({
            "auth": { "OPENAI_API_KEY": "sk-old" },
            "config": "model_provider = \"custom\"\nmodel = \"gpt-5.3\"\n\n[model_providers.custom]\nname = \"gt-token\"\nbase_url = \"https://old.example/v1\"\nwire_api = \"responses\"\nrequires_openai_auth = true\nexperimental_bearer_token = \"sk-old\"\n"
        })
        .to_string();

        let mut edit_draft = ProviderDialogDraft::from_record(ToolId::Codex, &rec);
        edit_draft.base_url = "https://new.example/v1".into();
        edit_draft.api_key = "sk-updated".into();
        let (edit_settings, _) = edit_draft.into_settings_and_meta().unwrap();
        let edit_rendered = edit_settings["config"].as_str().unwrap();
        assert!(
            edit_rendered.contains("[model_providers.custom]"),
            "expected preserved [model_providers.custom] table: {edit_rendered}"
        );
        let edit_doc = edit_rendered.parse::<toml_edit::DocumentMut>().unwrap();
        assert_eq!(edit_doc["model_provider"].as_str(), Some("custom"));
        assert_eq!(edit_doc["model_providers"]["custom"]["name"].as_str(), Some("gt-token"));
        assert_eq!(
            edit_doc["model_providers"]["custom"]["requires_openai_auth"].as_bool(),
            Some(true)
        );
        assert_eq!(
            edit_doc["model_providers"]["custom"]["experimental_bearer_token"].as_str(),
            Some("sk-updated")
        );
        assert_eq!(
            edit_doc["model_providers"]["custom"]["base_url"].as_str(),
            Some("https://new.example/v1")
        );

        // Verify reserved IDs (`openai`, `ollama`, `lmstudio`) are suffixed `-custom`.
        let mut reserved_draft = ProviderDialogDraft::for_new(ToolId::Codex);
        reserved_draft.name = "openai".into();
        reserved_draft.base_url = "https://relay.example/v1".into();
        reserved_draft.api_key = "sk-res".into();
        let (res_settings, res_meta) = reserved_draft.into_settings_and_meta().unwrap();
        assert_eq!(res_meta.api_format.as_deref(), Some("openai_responses"));
        let res_doc = res_settings["config"].as_str().unwrap().parse::<toml_edit::DocumentMut>().unwrap();
        assert_eq!(res_doc["model_provider"].as_str(), Some("openai-custom"));
        assert!(res_doc["model_providers"].get("openai").is_none());

        // Verify CodexAdapter::apply accepts the serialized record cleanly
        let tmp_root = std::env::temp_dir().join(format!(
            "aitoolplus-codex-dialog-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = aitoolplus_core::paths::Paths::new(tmp_root.join("home"), tmp_root.join("data"));
        let mut applied_rec = ProviderRecord::new("gt-token", "custom");
        applied_rec.set_settings(&edit_settings);
        let adapter = aitoolplus_core::adapters::adapter_for(ToolId::Codex);
        let ctx = aitoolplus_core::adapters::ApplyCtx {
            paths: &paths,
            common_config: "",
            provider: &applied_rec,
            strategy: aitoolplus_core::config::MergeStrategy::default(),
            provider_optional: false,
        };
        adapter.apply(&ctx).unwrap();
        let disk_toml = std::fs::read_to_string(paths.primary_config(ToolId::Codex)).unwrap();
        let disk_doc = disk_toml.parse::<toml_edit::DocumentMut>().unwrap();
        assert_eq!(disk_doc["model_providers"]["custom"]["name"].as_str(), Some("gt-token"));
        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn grok_dialog_draft_updates_model_table_instead_of_root_scalars() {
        let mut rec = ProviderRecord::new("My Grok", "custom");
        rec.settings_config = serde_json::json!({
            "config": "[models]\ndefault = \"grok-4\"\n\n[model.grok-4]\nname = \"My Grok\"\nmodel = \"grok-4\"\nbase_url = \"https://old.grok.example/v1\"\napi_key = \"gk-old\"\napi_backend = \"responses\"\n"
        })
        .to_string();

        let mut draft = ProviderDialogDraft::from_record(ToolId::Grok, &rec);
        draft.base_url = "https://new.grok.example/v1".into();
        draft.api_key = "gk-new".into();
        draft.model = "grok-4.1".into();

        let (settings, _) = draft.into_settings_and_meta().unwrap();
        let rendered = settings["config"].as_str().unwrap();
        let doc = rendered.parse::<toml_edit::DocumentMut>().unwrap();
        assert!(doc.get("base_url").is_none());
        assert!(doc.get("api_key").is_none());
        assert!(doc.get("model").is_some_and(|v| v.is_table_like()));
        assert_eq!(
            doc["model"]["grok-4"]["base_url"].as_str(),
            Some("https://new.grok.example/v1")
        );
        assert_eq!(doc["model"]["grok-4"]["api_key"].as_str(), Some("gk-new"));
        assert_eq!(doc["model"]["grok-4"]["model"].as_str(), Some("grok-4.1"));
    }

    #[test]
    fn all_agents_dialog_roundtrip_preserves_critical_fields() {
        // 1. Cross-cutting: vendor API presets must NOT be tagged "official"
        for tool in [ToolId::ClaudeCode, ToolId::Codex, ToolId::Pi, ToolId::Mcode] {
            for preset in aitoolplus_core::presets::presets_for(tool) {
                if !preset.name.contains("Claude 官方") && preset.name != "OpenAI 官方" {
                    assert_ne!(
                        preset.category, "official",
                        "preset '{}' for {tool} must not be tagged official",
                        preset.name
                    );
                } else if tool == ToolId::Pi {
                    assert_ne!(preset.category, "official", "Pi preset '{}' must be editable", preset.name);
                }
            }
        }

        // 2. Claude Code: subagent, User-Agent, and x-api-key preserved
        let mut cc_rec = ProviderRecord::new("Go", "custom");
        cc_rec.settings_config = serde_json::json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://opencode.ai/zen/go",
                "ANTHROPIC_API_KEY": "sk-xapikey"
            }
        })
        .to_string();
        let mut cc_draft = ProviderDialogDraft::from_record(ToolId::ClaudeCode, &cc_rec);
        cc_draft.subagent_model = "claude-haiku-5-5".into();
        cc_draft.custom_user_agent = "custom-ua/1.0".into();
        let (cc_settings, _) = cc_draft.into_settings_and_meta().unwrap();
        assert_eq!(cc_settings["env"]["ANTHROPIC_API_KEY"], "sk-xapikey");
        assert!(cc_settings["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
        assert_eq!(cc_settings["env"]["CLAUDE_CODE_SUBAGENT_MODEL"], "claude-haiku-5-5");
        assert_eq!(cc_settings["env"]["USER_AGENT"], "custom-ua/1.0");

        // 3. Claude Desktop: dialog fields persist directly to inferenceGateway* & inferenceModels
        let mut cd_draft = ProviderDialogDraft::for_new(ToolId::ClaudeDesktop);
        cd_draft.name = "My Desktop".into();
        cd_draft.base_url = "https://desktop.example/anthropic".into();
        cd_draft.api_key = "sk-desk".into();
        cd_draft.sonnet_model = "claude-sonnet-4".into();
        cd_draft.sonnet_1m = true;
        let (cd_settings, _) = cd_draft.into_settings_and_meta().unwrap();
        assert_eq!(cd_settings["inferenceGatewayBaseUrl"], "https://desktop.example/anthropic");
        assert_eq!(cd_settings["inferenceGatewayApiKey"], "sk-desk");
        assert_eq!(cd_settings["inferenceModels"][0]["prefer1m"], true);
        assert!(cd_settings.get("env").is_none());

        // 4. OpenCode: preserves cost and Anthropic thinking variant objects verbatim
        let mut oc_rec = ProviderRecord::new("Anthro OC", "custom");
        oc_rec.id = "opencode:anthro".into();
        oc_rec.settings_config = serde_json::json!({
            "_providerKey": "anthro",
            "npm": "@ai-sdk/anthropic",
            "name": "Anthro OC",
            "options": { "baseURL": "https://oc.example", "apiKey": "sk-oc" },
            "models": {
                "claude-sonnet-4": {
                    "name": "Sonnet 4",
                    "cost": { "input": 3.0, "output": 15.0 },
                    "variants": { "think": { "thinking": { "type": "enabled", "budgetTokens": 8000 } } }
                }
            }
        })
        .to_string();
        let oc_draft = ProviderDialogDraft::from_record(ToolId::OpenCode, &oc_rec);
        let (oc_settings, _) = oc_draft.into_settings_and_meta().unwrap();
        assert_eq!(oc_settings["models"]["claude-sonnet-4"]["cost"]["input"], 3.0);
        assert_eq!(
            oc_settings["models"]["claude-sonnet-4"]["variants"]["think"]["thinking"]["budgetTokens"],
            8000
        );

        // 5. MCode: preserves options.*, compat, and enabled: false
        let mut mc_rec = ProviderRecord::new("MC", "custom");
        mc_rec.id = "mcode:mc".into();
        mc_rec.settings_config = serde_json::json!({
            "_providerKey": "mc",
            "name": "MC",
            "kind": "custom",
            "enabled": false,
            "api": "openai-completions",
            "options": { "baseURL": "https://mc.example/v1", "apiKey": "sk-mc", "customOpt": 42 },
            "models": { "m1": { "name": "M1", "compat": { "supportsStore": false } } }
        })
        .to_string();
        let mc_draft = ProviderDialogDraft::from_record(ToolId::Mcode, &mc_rec);
        let (mc_settings, _) = mc_draft.into_settings_and_meta().unwrap();
        assert_eq!(mc_settings["enabled"], false);
        assert_eq!(mc_settings["options"]["customOpt"], 42);
        assert_eq!(mc_settings["models"]["m1"]["compat"]["supportsStore"], false);

        // 6. Hermes: max_tokens & image_input round-trip cleanly without loss
        let mut h_draft = ProviderDialogDraft::for_new(ToolId::Hermes);
        h_draft.name = "Hermes Relay".into();
        h_draft.pi_provider_key = "hrelay".into();
        h_draft.base_url = "https://h.example/v1".into();
        h_draft.api_key = "sk-h".into();
        let mut hm = PiModelDraft::new_default(ToolId::Hermes);
        hm.id = "m1".into();
        hm.max_tokens = "16384".into();
        hm.image_input = true;
        h_draft.pi_models = vec![hm];
        let (h_settings, _) = h_draft.into_settings_and_meta().unwrap();
        let mut h_rec = ProviderRecord::new("Hermes Relay", "custom");
        h_rec.set_settings(&h_settings);
        let h_reopened = ProviderDialogDraft::from_record(ToolId::Hermes, &h_rec);
        assert_eq!(h_reopened.pi_models[0].max_tokens, "16384");
        assert!(h_reopened.pi_models[0].image_input);

        // 7. DSH: real schema (displayName, baseURL, apiKeyEnv, models array, reasoningEffort)
        let mut d_draft = ProviderDialogDraft::for_new(ToolId::Dsh);
        d_draft.name = "DSH Test".into();
        d_draft.pi_provider_key = "dsh-test".into();
        d_draft.base_url = "https://dsh.example/v1".into();
        d_draft.api_key = "sk-dsh".into();
        d_draft.codex_reasoning_effort = "high".into();
        let mut dm = PiModelDraft::new_default(ToolId::Dsh);
        dm.id = "deepseek-chat".into();
        dm.context_window = "64000".into();
        d_draft.pi_models = vec![dm];
        let (d_settings, _) = d_draft.into_settings_and_meta().unwrap();
        assert_eq!(d_settings["displayName"], "DSH Test");
        assert_eq!(d_settings["baseURL"], "https://dsh.example/v1");
        assert_eq!(d_settings["apiKeyEnv"], "DSH_DSH_TEST_API_KEY");
        assert!(d_settings["models"].is_array());
        assert!(d_settings.get("options").is_none());
        let mut d_rec = ProviderRecord::new("DSH Test", "custom");
        d_rec.set_settings(&d_settings);
        let d_reopened = ProviderDialogDraft::from_record(ToolId::Dsh, &d_rec);
        assert_eq!(d_reopened.codex_reasoning_effort, "high");
    }
}
