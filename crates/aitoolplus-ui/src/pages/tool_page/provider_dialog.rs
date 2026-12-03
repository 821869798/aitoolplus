use aitoolplus_core::providers::CATEGORIES;
use aitoolplus_core::tools::ToolId;
use gpui::{Context, IntoElement, deferred, div, prelude::*, px};
use gpui_kit::base::{Align, ElementExt as _, Placement, Positioner, POPUP_PRIORITY};
use serde_json::Value;

use crate::components::{
    ButtonVariant, button_l, button_with_icon_l,
    button_with_icon_loading_l, input_container, textarea_container,
};
use crate::text_area::TextArea;
use crate::text_input::TextInput;
use crate::workspace::Workspace;

use crate::pages::{ProviderDialogState, modal_scaffold_custom};

use super::common::open_in_browser;

pub(super) fn strip_1m(model: &str) -> (String, bool) {
    if let Some(stripped) = model.strip_suffix("[1M]") {
        (stripped.trim().to_string(), true)
    } else {
        (model.trim().to_string(), false)
    }
}

pub const PI_THINKING_LEVEL_DEFS: &[(&str, &str, &str)] = &[
    ("off", "关闭 (off)", "none"),
    ("minimal", "Minimal", "minimal"),
    ("low", "Low", "low"),
    ("medium", "Medium", "medium"),
    ("high", "High", "high"),
    ("xhigh", "XHigh", "xhigh"),
    ("max", "Max", "max"),
];

pub fn build_pi_thinking_level_inputs(
    raw_map: Option<&serde_json::Map<String, Value>>,
    cx: &mut Context<Workspace>,
) -> Vec<(String, gpui::Entity<TextInput>)> {
    PI_THINKING_LEVEL_DEFS
        .iter()
        .map(|&(lvl, _label, default_val)| {
            let init_val = raw_map
                .and_then(|m| m.get(lvl))
                .and_then(Value::as_str)
                .unwrap_or(default_val)
                .to_string();
            let ent = cx.new(|cx| {
                let mut inp = TextInput::new(default_val, cx);
                inp.set_text_silent(init_val, cx);
                inp
            });
            (lvl.to_string(), ent)
        })
        .collect()
}

pub fn sync_pi_thinking_level_inputs(
    inputs: &[(String, gpui::Entity<TextInput>)],
    raw_map: Option<&serde_json::Map<String, Value>>,
    cx: &mut Context<Workspace>,
) {
    for &(lvl, _label, default_val) in PI_THINKING_LEVEL_DEFS {
        if let Some((_, ent)) = inputs.iter().find(|(k, _)| k == lvl) {
            let val = raw_map
                .and_then(|m| m.get(lvl))
                .and_then(Value::as_str)
                .unwrap_or(default_val)
                .to_string();
            ent.update(cx, |inp, cx| inp.set_text_silent(val, cx));
        }
    }
}

pub fn infer_pi_thinking_profile(
    model_id: &str,
    api_format: &str,
) -> Option<(serde_json::Map<String, Value>, bool)> {
    let id = model_id.trim().to_ascii_lowercase();
    if id.is_empty() {
        return None;
    }
    let is_anthropic = api_format.is_empty()
        || api_format == "anthropic-messages"
        || api_format == "anyrouter-claude"
        || api_format == "bedrock-converse-stream";
    let is_openai = api_format.is_empty()
        || api_format == "openai-completions"
        || api_format == "openai-responses"
        || api_format == "anyrouter-codex";
    let is_gemini = api_format.is_empty() || api_format == "google-generative-ai";

    let mut map = serde_json::Map::new();
    if is_anthropic {
        if id.contains("claude-opus-5-5")
            || id.contains("claude-opus-5.5")
            || id.contains("claude-fable-5")
        {
            map.insert("off".into(), Value::Null);
            map.insert("xhigh".into(), Value::String("xhigh".into()));
            map.insert("max".into(), Value::String("max".into()));
            return Some((map, true));
        }
        if id.contains("claude-opus-4-7")
            || id.contains("claude-opus-4.7")
            || id.contains("claude-opus-4-8")
            || id.contains("claude-opus-4.8")
            || id.contains("claude-opus-5")
            || id.contains("claude-sonnet-5")
        {
            map.insert("xhigh".into(), Value::String("xhigh".into()));
            map.insert("max".into(), Value::String("max".into()));
            return Some((map, true));
        }
        if id.contains("claude-opus-4-6") || id.contains("claude-opus-4.6") {
            map.insert("max".into(), Value::String("max".into()));
            return Some((map, true));
        }
    }

    if is_openai {
        if id.contains("deepseek-v4") {
            map.insert("minimal".into(), Value::Null);
            map.insert("low".into(), Value::Null);
            map.insert("medium".into(), Value::Null);
            map.insert("high".into(), Value::String("high".into()));
            map.insert("max".into(), Value::String("max".into()));
            return Some((map, false));
        }
        if id.contains("kimi-k3") {
            map.insert("off".into(), Value::Null);
            map.insert("minimal".into(), Value::Null);
            map.insert("low".into(), Value::String("low".into()));
            map.insert("medium".into(), Value::Null);
            map.insert("high".into(), Value::String("high".into()));
            map.insert("xhigh".into(), Value::Null);
            map.insert("max".into(), Value::String("max".into()));
            return Some((map, false));
        }
        if id.contains("glm-5.2") || id.contains("glm-5-2") {
            map.insert("off".into(), Value::Null);
            map.insert("minimal".into(), Value::Null);
            map.insert("low".into(), Value::Null);
            map.insert("medium".into(), Value::Null);
            map.insert("high".into(), Value::String("high".into()));
            map.insert("xhigh".into(), Value::Null);
            map.insert("max".into(), Value::String("max".into()));
            return Some((map, false));
        }
        if id.contains("gpt-5.6")
            || id.contains("gpt-5-6")
            || id.contains("gpt-6-sol")
            || id.contains("gpt-6-luna")
        {
            map.insert("off".into(), Value::String("none".into()));
            map.insert("minimal".into(), Value::Null);
            map.insert("low".into(), Value::String("low".into()));
            map.insert("medium".into(), Value::String("medium".into()));
            map.insert("high".into(), Value::String("high".into()));
            map.insert("xhigh".into(), Value::String("xhigh".into()));
            map.insert("max".into(), Value::String("max".into()));
            return Some((map, false));
        }
        if id.contains("gpt-6-astra") {
            map.insert("off".into(), Value::Null);
            map.insert("minimal".into(), Value::Null);
            map.insert("low".into(), Value::String("low".into()));
            map.insert("medium".into(), Value::String("medium".into()));
            map.insert("high".into(), Value::String("high".into()));
            map.insert("xhigh".into(), Value::String("xhigh".into()));
            map.insert("max".into(), Value::String("max".into()));
            return Some((map, false));
        }
        if id.contains("gpt-5.2")
            || id.contains("gpt-5-2")
            || id.contains("gpt-5.3")
            || id.contains("gpt-5-3")
            || id.contains("gpt-5.4")
            || id.contains("gpt-5-4")
            || id.contains("gpt-5.5")
            || id.contains("gpt-5-5")
        {
            map.insert("off".into(), Value::String("none".into()));
            map.insert("minimal".into(), Value::Null);
            map.insert("low".into(), Value::String("low".into()));
            map.insert("medium".into(), Value::String("medium".into()));
            map.insert("high".into(), Value::String("high".into()));
            map.insert("xhigh".into(), Value::String("xhigh".into()));
            map.insert("max".into(), Value::Null);
            return Some((map, false));
        }
        if id.contains("gpt-5.1") || id.contains("gpt-5-1") {
            map.insert("off".into(), Value::String("none".into()));
            map.insert("minimal".into(), Value::Null);
            map.insert("low".into(), Value::String("low".into()));
            map.insert("medium".into(), Value::String("medium".into()));
            map.insert("high".into(), Value::String("high".into()));
            map.insert("xhigh".into(), Value::Null);
            map.insert("max".into(), Value::Null);
            return Some((map, false));
        }
        if id.contains("gpt-5") && !id.contains("chat") {
            map.insert("off".into(), Value::Null);
            map.insert("minimal".into(), Value::String("minimal".into()));
            map.insert("low".into(), Value::String("low".into()));
            map.insert("medium".into(), Value::String("medium".into()));
            map.insert("high".into(), Value::String("high".into()));
            map.insert("xhigh".into(), Value::Null);
            map.insert("max".into(), Value::Null);
            return Some((map, false));
        }
        if id == "o3"
            || id.starts_with("o3-")
            || id == "o4-mini"
            || id.starts_with("o4-mini-")
            || id.contains("grok-4.5")
            || id.contains("grok-4-5")
        {
            map.insert("off".into(), Value::Null);
            map.insert("minimal".into(), Value::Null);
            map.insert("low".into(), Value::String("low".into()));
            map.insert("medium".into(), Value::String("medium".into()));
            map.insert("high".into(), Value::String("high".into()));
            map.insert("xhigh".into(), Value::Null);
            map.insert("max".into(), Value::Null);
            return Some((map, false));
        }
    }

    if is_gemini && (id.contains("gemini-3.1-pro") || id.contains("gemini-3-1-pro")) {
        map.insert("off".into(), Value::Null);
        map.insert("minimal".into(), Value::Null);
        map.insert("low".into(), Value::String("LOW".into()));
        map.insert("medium".into(), Value::Null);
        map.insert("high".into(), Value::String("HIGH".into()));
        return Some((map, false));
    }

    None
}

pub(super) struct ExtractedProviderConfig {
    base_url: String,
    api_key: String,
    api_format: String,
    model: String,
    sonnet_model: String,
    sonnet_name: String,
    opus_model: String,
    opus_name: String,
    haiku_model: String,
    haiku_name: String,
    fable_model: String,
    fable_name: String,
    subagent_model: String,
    sonnet_1m: bool,
    opus_1m: bool,
    haiku_1m: bool,
    fable_1m: bool,
    subagent_1m: bool,
    codex_wire_api: String,
    codex_reasoning_effort: String,
    custom_headers: String,
}

pub(super) fn extract_provider_config(tool: ToolId, raw_json: &str) -> ExtractedProviderConfig {
    let val: Value = serde_json::from_str(raw_json).unwrap_or(Value::Object(Default::default()));
    let default_api_format = match tool {
        ToolId::ClaudeCode | ToolId::ClaudeDesktop => "anthropic",
        ToolId::Codex => "openai_responses",
        ToolId::OpenCode => "openai",
        ToolId::GeminiCli => "gemini",
        ToolId::Pi | ToolId::OhMyPi => "openai-completions",
        _ => "openai",
    };
    let mut cfg = ExtractedProviderConfig {
        base_url: String::new(),
        api_key: String::new(),
        api_format: default_api_format.to_string(),
        model: String::new(),
        sonnet_model: String::new(),
        sonnet_name: String::new(),
        opus_model: String::new(),
        opus_name: String::new(),
        haiku_model: String::new(),
        haiku_name: String::new(),
        fable_model: String::new(),
        fable_name: String::new(),
        subagent_model: String::new(),
        sonnet_1m: false,
        opus_1m: false,
        haiku_1m: false,
        fable_1m: false,
        subagent_1m: false,
        codex_wire_api: "responses".to_string(),
        codex_reasoning_effort: "default".to_string(),
        custom_headers: String::new(),
    };

    match tool {
        ToolId::ClaudeCode | ToolId::ClaudeDesktop => {
            if let Some(env) = val.get("env").and_then(Value::as_object) {
                if let Some(v) = env.get("ANTHROPIC_BASE_URL").and_then(Value::as_str) {
                    cfg.base_url = v.to_string();
                }
                if let Some(v) = env.get("ANTHROPIC_AUTH_TOKEN").and_then(Value::as_str) {
                    cfg.api_key = v.to_string();
                } else if let Some(v) = env.get("ANTHROPIC_API_KEY").and_then(Value::as_str) {
                    cfg.api_key = v.to_string();
                }
                if let Some(v) = env.get("ANTHROPIC_MODEL").and_then(Value::as_str) {
                    cfg.model = v.to_string();
                }
                if let Some(v) = env.get("ANTHROPIC_DEFAULT_SONNET_MODEL").and_then(Value::as_str) {
                    let (m, is_1m) = strip_1m(v);
                    cfg.sonnet_model = m;
                    cfg.sonnet_1m = is_1m;
                }
                if let Some(v) = env.get("ANTHROPIC_DEFAULT_SONNET_MODEL_NAME").and_then(Value::as_str) {
                    cfg.sonnet_name = v.to_string();
                }
                if let Some(v) = env.get("ANTHROPIC_DEFAULT_OPUS_MODEL").and_then(Value::as_str) {
                    let (m, is_1m) = strip_1m(v);
                    cfg.opus_model = m;
                    cfg.opus_1m = is_1m;
                }
                if let Some(v) = env.get("ANTHROPIC_DEFAULT_OPUS_MODEL_NAME").and_then(Value::as_str) {
                    cfg.opus_name = v.to_string();
                }
                if let Some(v) = env.get("ANTHROPIC_DEFAULT_HAIKU_MODEL").and_then(Value::as_str) {
                    let (m, is_1m) = strip_1m(v);
                    cfg.haiku_model = m;
                    cfg.haiku_1m = is_1m;
                }
                if let Some(v) = env.get("ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME").and_then(Value::as_str) {
                    cfg.haiku_name = v.to_string();
                }
                if let Some(v) = env.get("ANTHROPIC_DEFAULT_FABLE_MODEL").and_then(Value::as_str) {
                    let (m, is_1m) = strip_1m(v);
                    cfg.fable_model = m;
                    cfg.fable_1m = is_1m;
                }
                if let Some(v) = env.get("ANTHROPIC_DEFAULT_FABLE_MODEL_NAME").and_then(Value::as_str) {
                    cfg.fable_name = v.to_string();
                }
                if let Some(v) = env.get("CLAUDE_CODE_SUBAGENT_MODEL").and_then(Value::as_str) {
                    let (m, is_1m) = strip_1m(v);
                    cfg.subagent_model = m;
                    cfg.subagent_1m = is_1m;
                }
                if let Some(v) = env.get("API_FORMAT").and_then(Value::as_str) {
                    cfg.api_format = v.to_string();
                }
                if let Some(v) = env.get("CUSTOM_HEADERS").and_then(Value::as_str) {
                    cfg.custom_headers = v.to_string();
                }
            }
            if cfg.base_url.is_empty() {
                if let Some(v) = val.get("baseUrl").or_else(|| val.get("base_url")).or_else(|| val.get("ANTHROPIC_BASE_URL")).and_then(Value::as_str) {
                    cfg.base_url = v.to_string();
                }
            }
            if cfg.api_key.is_empty() {
                if let Some(v) = val.get("apiKey").or_else(|| val.get("api_key")).or_else(|| val.get("ANTHROPIC_AUTH_TOKEN")).or_else(|| val.get("ANTHROPIC_API_KEY")).and_then(Value::as_str) {
                    cfg.api_key = v.to_string();
                }
            }
        }
        ToolId::Codex => {
            let toml_text = val.get("config").or_else(|| val.get("toml")).and_then(Value::as_str).unwrap_or(raw_json);
            if let Ok(doc) = toml_text.parse::<toml_edit::DocumentMut>() {
                if let Some(m) = doc.get("model").and_then(|v| v.as_str()) {
                    cfg.model = m.to_string();
                }
                if let Some(m) = doc.get("model_reasoning_effort").and_then(|v| v.as_str()) {
                    cfg.codex_reasoning_effort = m.to_string();
                }
                if let Some(m) = doc.get("wire_api").and_then(|v| v.as_str()) {
                    cfg.codex_wire_api = m.to_string();
                }
                if let Some(mp) = doc.get("model_providers").and_then(|v| v.as_table()) {
                    for (_k, tbl) in mp.iter() {
                        if let Some(tbl) = tbl.as_table() {
                            if let Some(u) = tbl.get("base_url").and_then(|v| v.as_str()) {
                                cfg.base_url = u.to_string();
                            }
                            if let Some(k) = tbl
                                .get("experimental_bearer_token")
                                .or_else(|| tbl.get("api_key"))
                                .and_then(|v| v.as_str())
                            {
                                cfg.api_key = k.to_string();
                            }
                            if let Some(w) = tbl.get("wire_api").and_then(|v| v.as_str()) {
                                cfg.codex_wire_api = w.to_string();
                            }
                        }
                    }
                }
            }
            if cfg.api_key.is_empty() {
                if let Some(auth) = val.get("auth").and_then(Value::as_object) {
                    if let Some(k) = auth.get("OPENAI_API_KEY").or_else(|| auth.get("api_key")).or_else(|| auth.get("token")).and_then(Value::as_str) {
                        cfg.api_key = k.trim().to_string();
                    }
                }
            }
            if cfg.base_url.is_empty() {
                if let Some(v) = val.get("baseUrl").or_else(|| val.get("base_url")).and_then(Value::as_str) {
                    cfg.base_url = v.trim().to_string();
                }
            }
            if cfg.api_key.is_empty() {
                if let Some(v) = val.get("apiKey").or_else(|| val.get("api_key")).and_then(Value::as_str) {
                    cfg.api_key = v.trim().to_string();
                }
            }
            if cfg.model.is_empty() {
                if let Some(first_m) = val.get("modelCatalog")
                    .and_then(|mc| mc.get("models"))
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                    .and_then(|v| v.get("model"))
                    .and_then(Value::as_str)
                {
                    cfg.model = first_m.to_string();
                }
            }
        }
        ToolId::GeminiCli => {
            if let Some(env) = val.get("env").and_then(Value::as_object) {
                if let Some(v) = env
                    .get("GEMINI_API_KEY")
                    .or_else(|| env.get("GOOGLE_API_KEY"))
                    .and_then(Value::as_str)
                {
                    cfg.api_key = v.to_string();
                }
                if let Some(v) = env
                    .get("GOOGLE_GEMINI_BASE_URL")
                    .or_else(|| env.get("GEMINI_BASE_URL"))
                    .and_then(Value::as_str)
                {
                    cfg.base_url = v.to_string();
                }
                if let Some(v) = env.get("GEMINI_MODEL").and_then(Value::as_str) {
                    cfg.model = v.to_string();
                }
            }
            if cfg.api_key.is_empty() {
                if let Some(v) = val.get("apiKey").or_else(|| val.get("api_key")).and_then(Value::as_str) {
                    cfg.api_key = v.to_string();
                }
            }
            if cfg.base_url.is_empty() {
                if let Some(v) = val.get("baseUrl").or_else(|| val.get("base_url")).and_then(Value::as_str) {
                    cfg.base_url = v.to_string();
                }
            }
        }
        ToolId::Grok => {
            if let Some(toml_str) = val
                .get("config")
                .or_else(|| val.get("toml"))
                .and_then(Value::as_str)
            {
                if let Ok(doc) = toml_str.parse::<toml_edit::DocumentMut>() {
                    let default_key = doc
                        .get("models")
                        .and_then(|v| v.as_table())
                        .and_then(|t| t.get("default"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    if let Some(m_tbl) = doc.get("model").and_then(|v| v.as_table()) {
                        let entry = default_key
                            .and_then(|k| m_tbl.get(k))
                            .or_else(|| m_tbl.iter().next().map(|(_, item)| item))
                            .and_then(|item| item.as_table());
                        if let Some(tbl) = entry {
                            if let Some(u) = tbl.get("base_url").and_then(|v| v.as_str()) {
                                cfg.base_url = u.to_string();
                            }
                            if let Some(k) = tbl.get("api_key").and_then(|v| v.as_str()) {
                                cfg.api_key = k.to_string();
                            }
                            if let Some(m) = tbl.get("model").and_then(|v| v.as_str()) {
                                cfg.model = m.to_string();
                            }
                        }
                    }
                }
            }
            if cfg.base_url.is_empty() {
                if let Some(v) = val.get("baseUrl").or_else(|| val.get("base_url")).and_then(Value::as_str) {
                    cfg.base_url = v.to_string();
                }
            }
            if cfg.api_key.is_empty() {
                if let Some(v) = val.get("apiKey").or_else(|| val.get("api_key")).and_then(Value::as_str) {
                    cfg.api_key = v.to_string();
                }
            }
            if cfg.model.is_empty() {
                if let Some(v) = val.get("model").and_then(Value::as_str) {
                    cfg.model = v.to_string();
                } else if let Some(first_m) = val
                    .get("modelCatalog")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                    .and_then(|e| e.get("model").or_else(|| e.get("key")))
                    .and_then(Value::as_str)
                {
                    cfg.model = first_m.to_string();
                }
            }
        }
        _ => {
            if let Some(v) = val
                .get("baseUrl")
                .or_else(|| val.get("base_url"))
                .and_then(Value::as_str)
            {
                cfg.base_url = v.to_string();
            } else if let Some(v) = val
                .get("options")
                .and_then(|o| o.get("baseURL"))
                .and_then(Value::as_str)
            {
                cfg.base_url = v.to_string();
            }
            if let Some(v) = val
                .get("apiKey")
                .or_else(|| val.get("api_key"))
                .or_else(|| val.get("_auth").and_then(|a| a.get("key")))
                .and_then(Value::as_str)
            {
                cfg.api_key = v.to_string();
            } else if let Some(v) = val
                .get("options")
                .and_then(|o| o.get("apiKey"))
                .and_then(Value::as_str)
            {
                cfg.api_key = v.to_string();
            }
            if let Some(v) = val
                .get("model")
                .or_else(|| val.get("defaultModel"))
                .and_then(Value::as_str)
            {
                cfg.model = v.to_string();
            } else if let Some(first_m) = val
                .get("modelCatalog")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(|e| e.get("model").or_else(|| e.get("key")))
                .and_then(Value::as_str)
            {
                cfg.model = first_m.to_string();
            } else if let Some(first_m) = val.get("models").and_then(Value::as_object).and_then(|m| m.keys().next()) {
                cfg.model = first_m.clone();
            }
        }
    }
    let dummy = aitoolplus_core::providers::ProviderRecord {
        id: String::new(),
        name: String::new(),
        category: "custom".to_string(),
        settings_config: raw_json.to_string(),
        is_applied: false,
        is_disabled: false,
        sort_index: 0,
        notes: None,
        website_url: None,
        meta: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    let (res_url, res_key) = dummy.resolve_credentials(tool);
    if cfg.base_url.is_empty() {
        cfg.base_url = res_url;
    }
    if cfg.api_key.is_empty() {
        cfg.api_key = res_key;
    }
    if cfg.model.is_empty() {
        cfg.model = dummy.resolve_model(tool);
    }
    cfg
}

pub fn open_provider_dialog(
    editing_id: Option<String>,
    tool: ToolId,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) {
    let i = ws.i18n;
    let existing = editing_id.as_ref().and_then(|id| {
        ws.store
            .store()
            .tool(tool)
            .providers
            .iter()
            .find(|p| p.id == *id)
            .cloned()
    });

    let raw_config = existing
        .as_ref()
        .map(|p| p.settings_config.clone())
        .unwrap_or_else(|| {
            serde_json::to_string_pretty(&aitoolplus_core::providers::default_settings_for(tool))
                .unwrap_or_default()
        });

    let mut extracted = extract_provider_config(tool, &raw_config);
    if let Some(p) = &existing {
        if let Some(fmt) = &p.parsed_meta().api_format {
            extracted.api_format = fmt.clone();
        }
    }
    if existing.is_none() {
        extracted.base_url = String::new();
        extracted.api_key = String::new();
    }

    let name = cx.new(|cx| {
        let mut input = TextInput::new(i.t("tool_dialog.name"), cx);
        if let Some(p) = &existing {
            input.set_text_silent(p.name.clone(), cx);
        }
        input
    });

    let base_url = cx.new(|cx| {
        let mut input = TextInput::new(
            i.t("tool_dialog.https_api_anthropic_com"),
            cx,
        );
        input.set_text_silent(extracted.base_url, cx);
        input
    });

    let api_key = cx.new(|cx| {
        let mut input = TextInput::new(i.t("tool_dialog.api_key_token"), cx);
        input.set_secret(true, cx);
        input.set_text_silent(extracted.api_key, cx);
        input
    });

    let model = cx.new(|cx| {
        let mut input = TextInput::new("", cx);
        input.set_text_silent(extracted.model, cx);
        input
    });

    let sonnet_model = cx.new(|cx| {
        let mut input = TextInput::new("", cx);
        input.set_text_silent(extracted.sonnet_model, cx);
        input
    });

    let sonnet_name = cx.new(|cx| {
        let mut input = TextInput::new(
            i.t("tool_dialog.e_g_deepseek_v4"),
            cx,
        );
        input.set_text_silent(extracted.sonnet_name, cx);
        input
    });

    let opus_model = cx.new(|cx| {
        let mut input = TextInput::new("", cx);
        input.set_text_silent(extracted.opus_model, cx);
        input
    });

    let opus_name = cx.new(|cx| {
        let mut input = TextInput::new(
            i.t("tool_dialog.e_g_claude_3_3"),
            cx,
        );
        input.set_text_silent(extracted.opus_name, cx);
        input
    });

    let haiku_model = cx.new(|cx| {
        let mut input = TextInput::new("", cx);
        input.set_text_silent(extracted.haiku_model, cx);
        input
    });

    let haiku_name = cx.new(|cx| {
        let mut input = TextInput::new(
            i.t("tool_dialog.e_g_claude_3_2"),
            cx,
        );
        input.set_text_silent(extracted.haiku_name, cx);
        input
    });

    let fable_model = cx.new(|cx| {
        let mut input = TextInput::new("", cx);
        input.set_text_silent(extracted.fable_model, cx);
        input
    });

    let fable_name = cx.new(|cx| {
        let mut input = TextInput::new(
            i.t("tool_dialog.e_g_claude_3"),
            cx,
        );
        input.set_text_silent(extracted.fable_name, cx);
        input
    });

    let subagent_model = cx.new(|cx| {
        let mut input = TextInput::new("", cx);
        input.set_text_silent(extracted.subagent_model, cx);
        input
    });

    let custom_headers = cx.new(|cx| {
        let mut input = TextInput::new(
            i.t("tool_dialog.custom_headers_e_g"),
            cx,
        );
        input.set_text_silent(extracted.custom_headers, cx);
        input
    });

    let notes = cx.new(|cx| {
        let mut input = TextInput::new(i.t("tool_dialog.notes_optional"), cx);
        if let Some(p) = &existing {
            input.set_text_silent(p.notes.clone().unwrap_or_default(), cx);
        }
        input
    });

    let website = cx.new(|cx| {
        let mut input = TextInput::new(i.t("tool_dialog.website_optional_2"), cx);
        if let Some(p) = &existing {
            input.set_text_silent(p.website_url.clone().unwrap_or_default(), cx);
        }
        input
    });

    let settings = cx.new(|cx| {
        let mut ta = TextArea::new("{}", cx);
        ta.set_text_silent(&raw_config, cx);
        ta
    });

    let category = existing
        .as_ref()
        .map(|p| p.category.clone())
        .unwrap_or_else(|| "custom".to_string());

    let pi_key_val = if let Some(p) = &existing {
        let v: Value = serde_json::from_str(&raw_config).unwrap_or(Value::Object(Default::default()));
        if let Some(pk) = v.get("_providerKey").and_then(Value::as_str) {
            pk.to_string()
        } else if let Some(stripped) = p.id.strip_prefix("pi:").or_else(|| p.id.strip_prefix("omp:")) {
            stripped.to_string()
        } else {
            p.id.clone()
        }
    } else {
        String::new()
    };
    let is_edit = existing.is_some();
    let pi_provider_key = cx.new(|cx| {
        let mut input = TextInput::new(i.t("tool_dialog.provider_key_e_g"), cx);
        input.set_text_silent(pi_key_val, cx);
        if is_edit {
            input.set_read_only(true, cx);
        }
        input
    });

    let raw_val: Value = serde_json::from_str(&raw_config).unwrap_or(Value::Object(Default::default()));
    let pi_api_format = raw_val
        .get("api")
        .and_then(Value::as_str)
        .unwrap_or("openai-completions")
        .to_string();

    let mut pi_models: Vec<crate::pages::PiModelDraft> = Vec::new();
    if let Some(models_arr) = raw_val.get("models").and_then(Value::as_array) {
        for (idx, item) in models_arr.iter().enumerate() {
            let m_id = item.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
            let m_name = item.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
            let reasoning = item.get("reasoning").and_then(Value::as_bool).unwrap_or(false);
            let image_input = item
                .get("input")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().any(|v| v.as_str() == Some("image")))
                .unwrap_or(false);
            let cw_str = item.get("contextWindow").map(|v| v.to_string()).unwrap_or_else(|| "1000000".into());
            let mt_str = item.get("maxTokens").map(|v| v.to_string()).unwrap_or_else(|| "128000".into());
            let raw_compat = item.get("compat").and_then(Value::as_object).cloned();
            let raw_thinking_level_map = item.get("thinkingLevelMap").and_then(Value::as_object).cloned();
            let force_adaptive_thinking = raw_compat
                .as_ref()
                .and_then(|c| c.get("forceAdaptiveThinking"))
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let id_ent = cx.new(|cx| {
                let mut inp = TextInput::new(i.t("tool_dialog.model_id_2"), cx);
                inp.set_text_silent(m_id, cx);
                inp
            });
            let name_ent = cx.new(|cx| {
                let mut inp = TextInput::new(i.t("tool_dialog.display_name_2"), cx);
                inp.set_text_silent(m_name, cx);
                inp
            });
            let cw_ent = cx.new(|cx| {
                let mut inp = TextInput::new(i.t("tool_dialog.context_window_2"), cx);
                inp.set_text_silent(cw_str, cx);
                inp
            });
            let mt_ent = cx.new(|cx| {
                let mut inp = TextInput::new(i.t("tool_dialog.max_tokens"), cx);
                inp.set_text_silent(mt_str, cx);
                inp
            });
            let thinking_level_inputs = build_pi_thinking_level_inputs(raw_thinking_level_map.as_ref(), cx);
            pi_models.push(crate::pages::PiModelDraft {
                key: format!("pi_model_{idx}"),
                id: id_ent,
                name: name_ent,
                reasoning,
                image_input,
                force_adaptive_thinking,
                raw_compat,
                raw_thinking_level_map,
                thinking_level_inputs,
                is_thinking_map_expanded: false,
                context_window: cw_ent,
                max_tokens: mt_ent,
                is_expanded: false,
            });
        }
    }
    if pi_models.is_empty() && matches!(tool, ToolId::Pi | ToolId::OhMyPi) {
        let id_ent = cx.new(|cx| TextInput::new(i.t("tool_dialog.model_id_2"), cx));
        let name_ent = cx.new(|cx| TextInput::new(i.t("tool_dialog.display_name_2"), cx));
        let cw_ent = cx.new(|cx| {
            let mut inp = TextInput::new(i.t("tool_dialog.context_window_2"), cx);
            inp.set_text_silent("1000000", cx);
            inp
        });
        let mt_ent = cx.new(|cx| {
            let mut inp = TextInput::new(i.t("tool_dialog.max_tokens"), cx);
            inp.set_text_silent("128000", cx);
            inp
        });
        let thinking_level_inputs = build_pi_thinking_level_inputs(None, cx);
        pi_models.push(crate::pages::PiModelDraft {
            key: "pi_model_0".to_string(),
            id: id_ent,
            name: name_ent,
            reasoning: false,
            image_input: false,
            force_adaptive_thinking: false,
            raw_compat: None,
            raw_thinking_level_map: None,
            thinking_level_inputs,
            is_thinking_map_expanded: false,
            context_window: cw_ent,
            max_tokens: mt_ent,
            is_expanded: true,
        });
    }

    let model_search = cx.new(|cx| {
        let mut inp = TextInput::new(
            i.t("tool_dialog.search_models_by_id"),
            cx,
        );
        inp.set_borderless(true);
        inp
    });
    cx.subscribe(&model_search, |this, _emitter, event: &crate::text_input::TextInputEvent, cx| {
        match event {
            crate::text_input::TextInputEvent::Change(_) => {
                if let Some(d) = this.ui.provider_dialog.as_mut() {
                    d.model_dropdown_active_index = Some(0);
                }
                cx.notify();
            }
            crate::text_input::TextInputEvent::Up => {
                this.step_provider_model_dropdown(-1, cx);
            }
            crate::text_input::TextInputEvent::Down => {
                this.step_provider_model_dropdown(1, cx);
            }
            crate::text_input::TextInputEvent::Enter => {
                this.confirm_provider_model_dropdown(cx);
            }
            crate::text_input::TextInputEvent::Escape => {
                if let Some(d) = this.ui.provider_dialog.as_mut() {
                    d.active_model_dropdown = None;
                    d.model_dropdown_active_index = None;
                }
                cx.notify();
            }
        }
    }).detach();

    let meta = existing.as_ref().map(|p| p.parsed_meta()).unwrap_or_default();

    let mut initial_custom_ua = meta.custom_user_agent.clone();
    let mut initial_headers = meta.custom_headers.clone().unwrap_or_default();

    // If meta did not store custom User-Agent or custom headers, inspect raw_val.headers (e.g. from models.json or raw config)
    if let Some(headers_obj) = raw_val.get("headers").and_then(Value::as_object) {
        if initial_custom_ua.as_ref().map(|s| s.trim().is_empty()).unwrap_or(true) {
            if let Some(ua) = headers_obj.get("User-Agent").or_else(|| headers_obj.get("user-agent")).and_then(Value::as_str) {
                if !ua.trim().is_empty() {
                    initial_custom_ua = Some(ua.to_string());
                }
            }
        }
        if initial_headers.is_empty() {
            for (hk, hv) in headers_obj {
                if !hk.eq_ignore_ascii_case("user-agent") {
                    if let Some(hv_str) = hv.as_str() {
                        if !hk.trim().is_empty() && !hv_str.trim().is_empty() {
                            initial_headers.push(aitoolplus_core::providers::CustomHeaderItem {
                                name: hk.clone(),
                                value: hv_str.to_string(),
                            });
                        }
                    }
                }
            }
        }
    }

    let custom_user_agent = cx.new(|cx| {
        let mut input = TextInput::new(
            i.t("tool_dialog.e_g_claude_cli"),
            cx,
        );
        if let Some(ua) = &initial_custom_ua {
            input.set_text_silent(ua.clone(), cx);
        }
        input
    });

    let mut custom_headers_list = Vec::new();
    for h in &initial_headers {
        let key = cx.new(|cx| {
            let mut input = TextInput::new(i.t("tool_dialog.header_name"), cx);
            input.set_text_silent(h.name.clone(), cx);
            input
        });
        let value = cx.new(|cx| {
            let mut input = TextInput::new(i.t("tool_dialog.header_value"), cx);
            input.set_text_silent(h.value.clone(), cx);
            input
        });
        custom_headers_list.push(crate::pages::CustomHeaderDraft { key, value });
    }

    let billing_enabled = meta.billing_enabled.unwrap_or_else(|| {
        meta.cost_multiplier.is_some()
            || (meta.pricing_model_source.as_deref().unwrap_or("inherit") != "inherit")
    });
    let cost_multiplier = cx.new(|cx| {
        let mut input = TextInput::new(i.t("tool_dialog.k_1_0_default"), cx);
        if let Some(cm) = &meta.cost_multiplier {
            input.set_text_silent(cm.clone(), cx);
        }
        input
    });
    let pricing_model_source = meta.pricing_model_source.unwrap_or_else(|| "inherit".to_string());

    let mut model_rewrites = Vec::new();
    if let Some(rewrites) = &meta.model_rewrites {
        for r in rewrites {
            let from = cx.new(|cx| {
                let mut input = TextInput::new(i.t("tool_dialog.request_model_2"), cx);
                input.set_text_silent(r.from.clone(), cx);
                input
            });
            let to = cx.new(|cx| {
                let mut input = TextInput::new(i.t("tool_dialog.forward_model"), cx);
                input.set_text_silent(r.to.clone(), cx);
                input
            });
            model_rewrites.push(crate::pages::ModelRewriteDraft { from, to });
        }
    }

    let mut codex_catalog_models = Vec::new();
    if tool == ToolId::Codex {
        if let Ok(val) = serde_json::from_str::<Value>(&raw_config) {
            if let Some(models) = val
                .get("modelCatalog")
                .and_then(|mc| mc.get("models"))
                .and_then(Value::as_array)
            {
                for (idx, m) in models.iter().enumerate() {
                    let d_name = m.get("displayName").and_then(Value::as_str).unwrap_or("");
                    let m_name = m.get("model").and_then(Value::as_str).unwrap_or("");
                    let cw = m
                        .get("contextWindow")
                        .map(|v| {
                            if let Some(s) = v.as_str() {
                                s.to_string()
                            } else if let Some(n) = v.as_i64() {
                                n.to_string()
                            } else {
                                String::new()
                            }
                        })
                        .unwrap_or_default();
                    let reasoning = if let Some(arr) = m.get("reasoningLevels").and_then(Value::as_array) {
                        arr.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(",")
                    } else if let Some(s) = m.get("reasoningLevels").and_then(Value::as_str) {
                        s.to_string()
                    } else {
                        String::new()
                    };

                    let display_name = cx.new(|cx| {
                        let mut inp = TextInput::new(i.t("tool_dialog.e_g_deepseek_v3"), cx);
                        inp.set_text_silent(d_name.to_string(), cx);
                        inp
                    });
                    let model_ent = cx.new(|cx| {
                        let mut inp = TextInput::new(i.t("tool_dialog.model_name_e_g"), cx);
                        inp.set_text_silent(m_name.to_string(), cx);
                        inp
                    });
                    let cw_ent = cx.new(|cx| {
                        let mut inp = TextInput::new(i.t("tool_dialog.e_g_128000"), cx);
                        inp.set_text_silent(cw, cx);
                        inp
                    });
                    codex_catalog_models.push(crate::pages::CodexCatalogModelDraft {
                        key: format!("codex_cat_{idx}"),
                        display_name,
                        model: model_ent,
                        context_window: cw_ent,
                        reasoning_levels: reasoning,
                    });
                }
            }
        }
    }

    let has_advanced = !custom_headers_list.is_empty()
        || initial_custom_ua.as_ref().map(|s| !s.trim().is_empty()).unwrap_or(false)
        || billing_enabled
        || !model_rewrites.is_empty()
        || meta.cost_multiplier.as_ref().map(|s| !s.trim().is_empty()).unwrap_or(false)
        || (pricing_model_source != "inherit");

    ws.ui.provider_dialog = Some(ProviderDialogState {
        editing_id,
        tool,
        active_tab: crate::pages::ProviderDialogTab::Connection,
        name,
        category,
        base_url,
        api_key,
        show_api_key: false,
        api_format: extracted.api_format,
        model,
        sonnet_model,
        sonnet_name,
        opus_model,
        opus_name,
        haiku_model,
        haiku_name,
        fable_model,
        fable_name,
        subagent_model,
        sonnet_1m: extracted.sonnet_1m,
        opus_1m: extracted.opus_1m,
        haiku_1m: extracted.haiku_1m,
        fable_1m: extracted.fable_1m,
        subagent_1m: extracted.subagent_1m,
        pi_provider_key,
        pi_api_format,
        pi_models,
        codex_wire_api: extracted.codex_wire_api,
        codex_reasoning_effort: extracted.codex_reasoning_effort,
        codex_catalog_models,
        notes,
        website,
        preset_index: None,
        advanced_expanded: has_advanced,
        custom_user_agent,
        custom_headers_list,
        billing_enabled,
        cost_multiplier,
        pricing_model_source,
        model_rewrites,
        custom_headers,
        settings,
        fetched_models: Vec::new(),
        is_fetching_models: false,
        fetch_error: None,
        active_model_dropdown: None,
        model_dropdown_active_index: None,
        model_dropdown_pressed_while_open: false,
        model_search,
        model_bounds: std::collections::BTreeMap::new(),
    });
    cx.notify();
}

pub fn fetch_upstream_models_for_dialog(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let Some(dialog) = ws.ui.provider_dialog.as_mut() else { return; };
    let base_url = dialog.base_url.read(cx).text().trim().to_string();
    let api_key = dialog.api_key.read(cx).text().trim().to_string();
    let api_format = match dialog.tool {
        ToolId::Pi | ToolId::OhMyPi => {
            match dialog.pi_api_format.as_str() {
                "anyrouter-claude" | "anthropic-messages" => "anthropic".to_string(),
                "anyrouter-codex" | "openai-responses" => "openai_responses".to_string(),
                "openai-completions" => "openai".to_string(),
                "google-generative-ai" => "gemini".to_string(),
                _ => dialog.pi_api_format.clone(),
            }
        }
        ToolId::Codex => {
            match dialog.codex_wire_api.as_str() {
                "responses" => "openai_responses".to_string(),
                "anthropic" => "anthropic".to_string(),
                _ => "openai".to_string(),
            }
        }
        ToolId::ClaudeCode | ToolId::ClaudeDesktop => "anthropic".to_string(),
        _ => dialog.api_format.clone(),
    };
    let custom_headers_raw = dialog.custom_headers.read(cx).text().trim().to_string();

    if base_url.is_empty() {
        let msg = ws.i18n.t("tool_dialog.please_enter_base_url").to_string();
        ws.ui.toast(msg, true);
        cx.notify();
        return;
    }

    dialog.is_fetching_models = true;
    dialog.fetch_error = None;
    dialog.active_model_dropdown = None;
    cx.notify();

    let mut custom_headers = aitoolplus_core::api_hub::parse_custom_headers(&custom_headers_raw);
    let ua = dialog.custom_user_agent.read(cx).text().trim().to_string();
    if !ua.is_empty() {
        custom_headers.insert("User-Agent".to_string(), ua);
    }
    for draft in &dialog.custom_headers_list {
        let k = draft.key.read(cx).text().trim().to_string();
        let v = draft.value.read(cx).text().trim().to_string();
        if !k.is_empty() && !v.is_empty() {
            custom_headers.insert(k, v);
        }
    }
    let weak = cx.entity().downgrade();

    cx.spawn(async move |_this, cx| {
        let res = cx.background_spawn(async move {
            aitoolplus_core::api_hub::fetch_models_advanced(
                &base_url,
                &api_key,
                Some(&api_format),
                if custom_headers.is_empty() { None } else { Some(&custom_headers) },
                None,
            )
        }).await;

        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            let i = ws.i18n;
            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                d.is_fetching_models = false;
                match res {
                    Ok(fetch_res) => {
                        let count = fetch_res.models.len();
                        d.fetched_models = fetch_res.models;
                        d.active_model_dropdown = None;
                        d.fetch_error = None;
                        let msg = i.raw(
                            &format!("成功获取到 {count} 个可用模型，可点击下拉按钮选择"),
                            &format!("Successfully fetched {count} models, click dropdown to select"),
                        ).to_string();
                        ws.ui.toast(msg, false);
                    }
                    Err(err) => {
                        d.fetched_models.clear();
                        d.active_model_dropdown = None;
                        let err_msg = match err {
                            aitoolplus_core::api_hub::ModelsFetchError::Auth => {
                                i.t("tool_dialog.authentication_failed_401_403").to_string()
                            }
                            aitoolplus_core::api_hub::ModelsFetchError::Network(s) => {
                                format!("{}: {s}", i.t("tool_dialog.network_error"))
                            }
                            aitoolplus_core::api_hub::ModelsFetchError::Parse(s) => {
                                format!("{}: {s}", i.t("tool_dialog.parse_error"))
                            }
                            aitoolplus_core::api_hub::ModelsFetchError::Unsupported(s) => {
                                format!("{}: {s}", i.t("tool_dialog.no_models_returned"))
                            }
                        };
                        d.fetch_error = Some(err_msg.clone());
                        ws.ui.toast(format!("{}: {err_msg}", i.t("tool_dialog.fetch_models_failed")), true);
                    }
                }
            }
            cx.notify();
        });
    })
    .detach();
}

pub fn render_provider_dialog(
    state: ProviderDialogState,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let ProviderDialogState {
        editing_id,
        tool,
        active_tab,
        name,
        category,
        base_url,
        api_key,
        show_api_key,
        api_format: _,
        model,
        sonnet_model,
        sonnet_name,
        opus_model,
        opus_name,
        haiku_model,
        haiku_name,
        fable_model,
        fable_name,
        subagent_model,
        sonnet_1m,
        opus_1m,
        haiku_1m,
        fable_1m,
        subagent_1m,
        pi_provider_key,
        pi_api_format,
        pi_models,
        codex_wire_api,
        codex_reasoning_effort,
        codex_catalog_models,
        notes,
        website,
        preset_index,
        advanced_expanded: _,
        custom_user_agent,
        custom_headers_list,
        billing_enabled,
        cost_multiplier,
        pricing_model_source,
        model_rewrites,
        custom_headers: _,
        settings,
        fetched_models,
        is_fetching_models,
        fetch_error,
        active_model_dropdown,
        model_dropdown_active_index,
        model_dropdown_pressed_while_open: _,
        model_search,
        model_bounds,
    } = state;

    let title = if editing_id.is_some() {
        format!("{} · {}", i.t("tool_dialog.edit_provider"), tool.name_zh())
    } else {
        format!("{} · {}", i.t("tool_dialog.add_provider"), tool.name_zh())
    };

    let field_label = |label: gpui::SharedString| -> gpui::AnyElement {
        div()
            .text_size(px(12.0))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(t.text_secondary)
            .child(label)
            .into_any_element()
    };

    let section_card = |title_text: gpui::SharedString| {
        div()
            .p(px(12.0))
            .rounded(px(8.0))
            .bg(t.sidebar_bg)
            .border_1()
            .border_color(t.card_border)
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .child(title_text),
                    ),
            )
    };

    let enabled_builtin_exts = ws.settings.enabled_builtin_extensions.clone();
    let presets: Vec<aitoolplus_core::presets::ProviderPreset> =
        aitoolplus_core::presets::presets_for(tool)
            .into_iter()
            .filter(|p| {
                tool != ToolId::Pi
                    || aitoolplus_core::pi_runtime::is_pi_preset_allowed(
                        p.name,
                        &enabled_builtin_exts,
                    )
            })
            .collect();
    let preset_names: Vec<gpui::SharedString> =
        std::iter::once(i.t("tool_dialog.blank_custom"))
            .chain(presets.iter().map(|p| gpui::SharedString::from(p.name)))
            .collect();

    // 1. Presets Header (if available)
    let mut preset_bar = div().flex().flex_col().gap(px(6.0));
    if !presets.is_empty() {
        preset_bar = preset_bar
            .child(field_label(i.t("tool_dialog.quick_presets_auto_fills")))
            .child(div().flex().flex_wrap().gap(px(5.0)).children(
                preset_names.iter().enumerate().map(|(idx, label)| {
                    let is_on = match preset_index {
                        None => idx == 0,
                        Some(p) => idx == p + 1,
                    };
                    let lbl = label.to_string();
                    button_l(
                        gpui::SharedString::from(format!("preset-pill-{idx}")),
                        lbl,
                        if is_on {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        &t,
                        cx,
                        move |ws, _ev, _w, cx| {
                            let enabled_exts = ws.settings.enabled_builtin_extensions.clone();
                            if let Some(dialog) = ws.ui.provider_dialog.as_mut() {
                                let p_idx = if idx == 0 { None } else { Some(idx - 1) };
                                dialog.preset_index = p_idx;
                                if let Some(p_idx) = p_idx {
                                    let presets: Vec<aitoolplus_core::presets::ProviderPreset> =
                                        aitoolplus_core::presets::presets_for(dialog.tool)
                                            .into_iter()
                                            .filter(|p| {
                                                dialog.tool != ToolId::Pi
                                                    || aitoolplus_core::pi_runtime::is_pi_preset_allowed(
                                                        p.name,
                                                        &enabled_exts,
                                                    )
                                            })
                                            .collect();
                                    if let Some(preset) = presets.get(p_idx) {
                                        dialog.name.update(cx, |inp, cx| {
                                            inp.set_text_silent(preset.name, cx)
                                        });
                                        dialog.category = preset.category.to_string();
                                        dialog.website.update(cx, |inp, cx| {
                                            inp.set_text_silent(preset.website_url, cx)
                                        });

                                        let raw = serde_json::to_string(&preset.settings).unwrap_or_default();
                                        let mut extracted = extract_provider_config(dialog.tool, &raw);

                                        for (k, v) in preset.extra_env {
                                            match *k {
                                                "ANTHROPIC_MODEL" => extracted.model = v.to_string(),
                                                "ANTHROPIC_DEFAULT_SONNET_MODEL" => {
                                                    let (m, is_1m) = strip_1m(v);
                                                    extracted.sonnet_model = m;
                                                    extracted.sonnet_1m = is_1m;
                                                }
                                                "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME" => {
                                                    extracted.sonnet_name = v.to_string();
                                                }
                                                "ANTHROPIC_DEFAULT_OPUS_MODEL" => {
                                                    let (m, is_1m) = strip_1m(v);
                                                    extracted.opus_model = m;
                                                    extracted.opus_1m = is_1m;
                                                }
                                                "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME" => {
                                                    extracted.opus_name = v.to_string();
                                                }
                                                "ANTHROPIC_DEFAULT_HAIKU_MODEL" => {
                                                    let (m, is_1m) = strip_1m(v);
                                                    extracted.haiku_model = m;
                                                    extracted.haiku_1m = is_1m;
                                                }
                                                "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME" => {
                                                    extracted.haiku_name = v.to_string();
                                                }
                                                "ANTHROPIC_DEFAULT_FABLE_MODEL" => {
                                                    let (m, is_1m) = strip_1m(v);
                                                    extracted.fable_model = m;
                                                    extracted.fable_1m = is_1m;
                                                }
                                                "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME" => {
                                                    extracted.fable_name = v.to_string();
                                                }
                                                "CLAUDE_CODE_SUBAGENT_MODEL" => {
                                                    let (m, is_1m) = strip_1m(v);
                                                    extracted.subagent_model = m;
                                                    extracted.subagent_1m = is_1m;
                                                }
                                                _ => {}
                                            }
                                        }

                                        dialog.base_url.update(cx, |inp, cx| {
                                            inp.set_text_silent(extracted.base_url, cx)
                                        });
                                        dialog.model.update(cx, |inp, cx| {
                                            inp.set_text_silent(extracted.model, cx)
                                        });
                                        dialog.sonnet_model.update(cx, |inp, cx| {
                                            inp.set_text_silent(extracted.sonnet_model, cx)
                                        });
                                        dialog.sonnet_name.update(cx, |inp, cx| {
                                            inp.set_text_silent(extracted.sonnet_name, cx)
                                        });
                                        dialog.opus_model.update(cx, |inp, cx| {
                                            inp.set_text_silent(extracted.opus_model, cx)
                                        });
                                        dialog.opus_name.update(cx, |inp, cx| {
                                            inp.set_text_silent(extracted.opus_name, cx)
                                        });
                                        dialog.haiku_model.update(cx, |inp, cx| {
                                            inp.set_text_silent(extracted.haiku_model, cx)
                                        });
                                        dialog.haiku_name.update(cx, |inp, cx| {
                                            inp.set_text_silent(extracted.haiku_name, cx)
                                        });
                                        dialog.fable_model.update(cx, |inp, cx| {
                                            inp.set_text_silent(extracted.fable_model, cx)
                                        });
                                        dialog.fable_name.update(cx, |inp, cx| {
                                            inp.set_text_silent(extracted.fable_name, cx)
                                        });
                                        dialog.subagent_model.update(cx, |inp, cx| {
                                            inp.set_text_silent(extracted.subagent_model, cx)
                                        });
                                        dialog.sonnet_1m = extracted.sonnet_1m;
                                        dialog.opus_1m = extracted.opus_1m;
                                        dialog.haiku_1m = extracted.haiku_1m;
                                        dialog.fable_1m = extracted.fable_1m;
                                        dialog.subagent_1m = extracted.subagent_1m;

                                        dialog.settings.update(cx, |ta, cx| {
                                            ta.set_text_silent(
                                                serde_json::to_string_pretty(&preset.settings)
                                                    .unwrap_or_default(),
                                                cx,
                                            );
                                        });

                                        if matches!(dialog.tool, ToolId::Pi | ToolId::OhMyPi) {
                                            if dialog.editing_id.is_none() {
                                                if let Some(pk) = preset.settings.get("_providerKey").and_then(Value::as_str) {
                                                    dialog.pi_provider_key.update(cx, |inp, cx| inp.set_text_silent(pk, cx));
                                                } else {
                                                    let pk_default = preset.name.to_lowercase().replace(' ', "-");
                                                    dialog.pi_provider_key.update(cx, |inp, cx| inp.set_text_silent(&pk_default, cx));
                                                }
                                            }
                                            if let Some(fmt) = preset.settings.get("api").and_then(Value::as_str) {
                                                dialog.pi_api_format = fmt.to_string();
                                            }
                                            if let Some(arr) = preset.settings.get("models").and_then(Value::as_array) {
                                                dialog.pi_models.clear();
                                                for (m_i, item) in arr.iter().enumerate() {
                                                    let m_id = item.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
                                                    let m_name = item.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
                                                    let reasoning = item.get("reasoning").and_then(Value::as_bool).unwrap_or(false);
                                                    let image_input = item
                                                        .get("input")
                                                        .and_then(Value::as_array)
                                                        .map(|inputs| inputs.iter().any(|v| v.as_str() == Some("image")))
                                                        .unwrap_or(false);
                                                    let cw_str = item.get("contextWindow").map(|v| v.to_string()).unwrap_or_default();
                                                    let mt_str = item.get("maxTokens").map(|v| v.to_string()).unwrap_or_default();
                                                    let raw_compat = item.get("compat").and_then(Value::as_object).cloned();
                                                    let raw_thinking_level_map = item.get("thinkingLevelMap").and_then(Value::as_object).cloned();
                                                    let is_anthropic = dialog.pi_api_format == "anthropic-messages" || dialog.pi_api_format == "anyrouter-claude" || dialog.pi_api_format == "bedrock-converse-stream";
                                                    let force_adaptive_thinking = raw_compat
                                                        .as_ref()
                                                        .and_then(|c| c.get("forceAdaptiveThinking"))
                                                        .and_then(Value::as_bool)
                                                        .unwrap_or_else(|| {
                                                            is_anthropic && (m_id.contains("opus-5") || m_id.contains("sonnet-5") || m_id.contains("haiku-5"))
                                                        });
                                                    let id_ent = cx.new(|cx| {
                                                        let mut inp = TextInput::new("模型 ID", cx);
                                                        inp.set_text_silent(m_id, cx);
                                                        inp
                                                    });
                                                    let name_ent = cx.new(|cx| {
                                                        let mut inp = TextInput::new("显示名称", cx);
                                                        inp.set_text_silent(m_name, cx);
                                                        inp
                                                    });
                                                    let cw_ent = cx.new(|cx| {
                                                        let mut inp = TextInput::new("上下文窗口", cx);
                                                        inp.set_text_silent(cw_str, cx);
                                                        inp
                                                    });
                                                    let mt_ent = cx.new(|cx| {
                                                        let mut inp = TextInput::new("最大输出", cx);
                                                        inp.set_text_silent(mt_str, cx);
                                                        inp
                                                    });
                                                    let thinking_level_inputs = build_pi_thinking_level_inputs(raw_thinking_level_map.as_ref(), cx);
                                                    dialog.pi_models.push(crate::pages::PiModelDraft {
                                                        key: format!("pi_model_{m_i}"),
                                                        id: id_ent,
                                                        name: name_ent,
                                                        reasoning,
                                                        image_input,
                                                        force_adaptive_thinking,
                                                        raw_compat,
                                                        raw_thinking_level_map,
                                                        thinking_level_inputs,
                                                        is_thinking_map_expanded: false,
                                                        context_window: cw_ent,
                                                        max_tokens: mt_ent,
                                                        is_expanded: false,
                                                    });
                                                }
                                                if dialog.pi_models.is_empty() {
                                                    let id_ent = cx.new(|cx| TextInput::new("模型 ID", cx));
                                                    let name_ent = cx.new(|cx| TextInput::new("显示名称", cx));
                                                    let cw_ent = cx.new(|cx| {
                                                        let mut inp = TextInput::new("上下文窗口", cx);
                                                        inp.set_text_silent("1000000", cx);
                                                        inp
                                                    });
                                                    let mt_ent = cx.new(|cx| {
                                                        let mut inp = TextInput::new("最大输出", cx);
                                                        inp.set_text_silent("128000", cx);
                                                        inp
                                                    });
                                                    let thinking_level_inputs = build_pi_thinking_level_inputs(None, cx);
                                                    dialog.pi_models.push(crate::pages::PiModelDraft {
                                                        key: "pi_model_0".to_string(),
                                                        id: id_ent,
                                                        name: name_ent,
                                                        reasoning: true,
                                                        image_input: true,
                                                        force_adaptive_thinking: false,
                                                        raw_compat: None,
                                                        raw_thinking_level_map: None,
                                                        thinking_level_inputs,
                                                        is_thinking_map_expanded: false,
                                                        context_window: cw_ent,
                                                        max_tokens: mt_ent,
                                                        is_expanded: true,
                                                    });
                                                }
                                            }
                                        }

                                        if let Some(headers_obj) = preset.settings.get("headers").and_then(Value::as_object) {
                                            dialog.custom_headers_list.clear();
                                            let mut found_ua = false;
                                            for (hk, hv) in headers_obj {
                                                if let Some(hv_str) = hv.as_str() {
                                                    if hk.eq_ignore_ascii_case("user-agent") {
                                                        dialog.custom_user_agent.update(cx, |inp, cx| inp.set_text_silent(hv_str, cx));
                                                        found_ua = true;
                                                    } else {
                                                        let key = cx.new(|cx| {
                                                            let mut inp = TextInput::new("Header 名称", cx);
                                                            inp.set_text_silent(hk.clone(), cx);
                                                            inp
                                                        });
                                                        let value = cx.new(|cx| {
                                                            let mut inp = TextInput::new("Header 对应值", cx);
                                                            inp.set_text_silent(hv_str.to_string(), cx);
                                                            inp
                                                        });
                                                        dialog.custom_headers_list.push(crate::pages::CustomHeaderDraft { key, value });
                                                    }
                                                }
                                            }
                                            if !found_ua {
                                                dialog.custom_user_agent.update(cx, |inp, cx| inp.set_text_silent("", cx));
                                            }
                                            dialog.advanced_expanded = true;
                                        } else {
                                            dialog.custom_user_agent.update(cx, |inp, cx| inp.set_text_silent("", cx));
                                            dialog.custom_headers_list.clear();
                                        }
                                    }
                                }
                            }
                        },
                    )
                }),
            ));
    }

    // 2. Section: 基础信息 (Basic Info)
    let is_pi_tool = matches!(tool, ToolId::Pi | ToolId::OhMyPi);
    let category_picker = {
        let mut category_row = div().flex().gap(px(4.0)).flex_wrap();
        for cat in CATEGORIES {
            let is_current = cat == category;
            let label: gpui::SharedString = match cat {
                "official" => i.t("tool_dialog.official"),
                "custom" => i.t("tool_dialog.custom"),
                "proxy" => i.t("tool_dialog.proxy"),
                "subscription" => i.t("tool_dialog.subscription"),
                _ => i.t("tool_dialog.other"),
            };
            let cat2 = cat.to_string();
            category_row = category_row.child(button_l(
                gpui::SharedString::from(format!("cat-sel-{cat}")),
                label,
                if is_current {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                },
                &t,
                cx,
                move |this, _ev, _w, cx| {
                    if let Some(dialog) = this.ui.provider_dialog.as_mut() {
                        dialog.category = cat2.clone();
                    }
                    cx.notify();
                },
            ));
        }
        category_row
    };

    let website_field = div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(field_label(i.t("tool_dialog.website_optional")))
                .child({
                    let web_txt = website.read(cx).text().to_string();
                    let has_url = !web_txt.trim().is_empty();
                    if has_url {
                        div()
                            .id("open-website-link")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .text_size(px(11.0))
                            .text_color(t.accent)
                            .hover(|h| h.underline())
                            .on_click(cx.listener(move |_ws, _ev, _w, _cx| {
                                open_in_browser(&web_txt);
                            }))
                            .child(gpui::svg().data(crate::icons::EXTERNAL_LINK_SVG).size(px(11.0)).text_color(t.accent))
                            .child(i.t("tool_dialog.open"))
                            .into_any_element()
                    } else {
                        div().into_any_element()
                    }
                }),
        )
        .child(input_container(&t, website.clone()));

    let notes_field = div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(field_label(i.t("tool_dialog.notes_optional")))
        .child(input_container(&t, notes.clone()));

    let mut basic_section = section_card(i.t("tool_dialog.basic_information"));

    if is_pi_tool {
        basic_section = basic_section
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(field_label(i.t("tool_dialog.provider_name")))
                            .child(input_container(&t, name.clone())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(field_label(if editing_id.is_some() {
                                i.raw(
                                    "Provider Key (配置标识 · 已锁定)",
                                    "Provider Key (Locked)",
                                )
                            } else {
                                i.t("tool_dialog.provider_key")
                            }))
                            .child(input_container(&t, pi_provider_key.clone())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(field_label(i.t("tool_dialog.category")))
                            .child(category_picker),
                    )
                    .child(website_field),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .child(notes_field),
            );
    } else {
        basic_section = basic_section
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(field_label(i.t("tool_dialog.provider_name")))
                            .child(input_container(&t, name.clone())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(field_label(i.t("tool_dialog.category")))
                            .child(category_picker),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .child(website_field)
                    .child(notes_field),
            );
    }

    // 3. Section: 接口与凭据 (Connection & Credentials)
    let is_official = category == "official";
    let mut connection_section = section_card(i.t("tool_dialog.connection_credentials"));

    if is_official {
        connection_section = connection_section.child(
            div()
                .p(px(10.0))
                .rounded(px(6.0))
                .bg(t.accent_subtle)
                .border_1()
                .border_color(t.accent)
                .text_size(px(12.0))
                .text_color(t.text_primary)
                .child(i.t("tool_dialog.using_official_direct_connecti")),
        );
    } else {
        // Base URL
        connection_section = connection_section.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(field_label(i.t("tool_dialog.base_url")))
                .child(input_container(&t, base_url.clone()))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted)
                        .child(i.t("tool_dialog.e_g_https_api")),
                ),
        );

        let web_url_for_key = website.read(cx).text().to_string();
        connection_section = connection_section.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(field_label(i.t("tool_dialog.api_key_token")))
                        .child({
                            let has_web = !web_url_for_key.trim().is_empty();
                            if has_web {
                                div()
                                    .id("get-api-key-link")
                                    .cursor_pointer()
                                    .text_size(px(11.0))
                                    .text_color(t.accent)
                                    .hover(|h| h.underline())
                                    .on_click(cx.listener(move |_ws, _ev, _w, _cx| {
                                        open_in_browser(&web_url_for_key);
                                    }))
                                    .child(i.t("tool_dialog.get_api_key"))
                                    .into_any_element()
                            } else {
                                div().into_any_element()
                            }
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().flex_1().child(input_container(&t, api_key.clone())))
                        .child(crate::components::icon_button_svg(
                            "toggle-api-key-visibility",
                            if show_api_key {
                                crate::icons::EYE_OFF_SVG
                            } else {
                                crate::icons::EYE_SVG
                            },
                            if show_api_key {
                                i.t("tool_dialog.hide_api_key")
                            } else {
                                i.t("tool_dialog.show_api_key")
                            },
                            false,
                            &t,
                            cx,
                            |ws, _ev, _w, cx| {
                                if let Some(dialog) = ws.ui.provider_dialog.as_mut() {
                                    dialog.show_api_key = !dialog.show_api_key;
                                    let secret = !dialog.show_api_key;
                                    dialog.api_key.update(cx, |inp, cx| inp.set_secret(secret, cx));
                                }
                                cx.notify();
                            },
                        )),
                ),
        );

        // API Format (for Pi / Oh My Pi)
        if matches!(tool, ToolId::Pi | ToolId::OhMyPi) {
            let is_anyrouter_claude = pi_api_format == "anyrouter-claude";
            let is_anyrouter_codex = pi_api_format == "anyrouter-codex";
            connection_section = connection_section.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(field_label(i.t("tool_dialog.api_format")))
                    .child({
                        let formats = [
                            ("openai-completions", "OpenAI Chat Completions"),
                            ("openai-responses", "OpenAI Responses"),
                            ("anthropic-messages", "Anthropic Messages"),
                            ("anyrouter-claude", "AnyRouter Claude Code"),
                            ("anyrouter-codex", "AnyRouter Codex"),
                            ("google-generative-ai", "Google Generative AI"),
                            ("bedrock-converse-stream", "Amazon Bedrock"),
                        ];
                        let mut fmt_row = div().flex().gap(px(6.0)).flex_wrap();
                        for (f_val, f_lbl) in formats {
                            let is_curr = pi_api_format == f_val;
                            let allowed = if tool == ToolId::Pi {
                                aitoolplus_core::pi_runtime::is_pi_api_format_allowed(
                                    f_val,
                                    &enabled_builtin_exts,
                                )
                            } else {
                                aitoolplus_core::pi_runtime::is_pi_api_format_allowed(f_val, &[])
                            };
                            if !is_curr && !allowed {
                                continue;
                            }
                            let f_val2 = f_val.to_string();
                            fmt_row = fmt_row.child(button_l(
                                gpui::SharedString::from(format!("pi-api-fmt-{f_val}")),
                                f_lbl,
                                if is_curr {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Secondary
                                },
                                &t,
                                cx,
                                move |ws, _ev, _w, cx| {
                                    if let Some(dialog) = ws.ui.provider_dialog.as_mut() {
                                        dialog.pi_api_format = f_val2.clone();
                                        dialog.api_format = match f_val2.as_str() {
                                            "anyrouter-claude" | "anthropic-messages" => "anthropic".to_string(),
                                            "anyrouter-codex" | "openai-responses" => "openai_responses".to_string(),
                                            "openai-completions" => "openai".to_string(),
                                            "google-generative-ai" => "gemini".to_string(),
                                            _ => f_val2.clone(),
                                        };
                                        if f_val2 == "anyrouter-claude" {
                                            let cur_b = dialog.base_url.read(cx).text().trim().to_string();
                                            if cur_b.is_empty() || cur_b == "https://anyrouter.top/v1" {
                                                dialog.base_url.update(cx, |inp, cx| inp.set_text_silent("https://anyrouter.top", cx));
                                            }
                                            let cur_w = dialog.website.read(cx).text().trim().to_string();
                                            if cur_w.is_empty() {
                                                dialog.website.update(cx, |inp, cx| inp.set_text_silent("https://anyrouter.top", cx));
                                            }
                                        } else if f_val2 == "anyrouter-codex" {
                                            let cur_b = dialog.base_url.read(cx).text().trim().to_string();
                                            if cur_b.is_empty() || cur_b == "https://anyrouter.top" {
                                                dialog.base_url.update(cx, |inp, cx| inp.set_text_silent("https://anyrouter.top/v1", cx));
                                            }
                                            let cur_w = dialog.website.read(cx).text().trim().to_string();
                                            if cur_w.is_empty() {
                                                dialog.website.update(cx, |inp, cx| inp.set_text_silent("https://anyrouter.top", cx));
                                            }
                                        }
                                    }
                                    cx.notify();
                                },
                            ));
                        }
                        fmt_row
                    })
                    .when(is_anyrouter_claude || is_anyrouter_codex, |col| {
                        col.child(
                            div()
                                .mt(px(2.0))
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(5.0))
                                .bg(t.accent_subtle)
                                .border_1()
                                .border_color(t.accent.opacity(0.4))
                                .text_size(px(11.0))
                                .text_color(t.text_primary)
                                .child(if is_anyrouter_claude {
                                    i.raw(
                                        "✓ 已选 AnyRouter Claude Code 协议（请求路径 /v1/messages?beta=true，自动注入 Claude Code 2.1.x 指纹与 PascalCase 工具名映射；模型可在下方手动填写或点击「获取模型」选择）",
                                        "✓ AnyRouter Claude Code protocol selected (/v1/messages?beta=true with Claude Code 2.1.x fingerprint & PascalCase tool mapping; enter models manually or click Fetch Models)",
                                    )
                                } else {
                                    i.raw(
                                        "✓ 已选 AnyRouter Codex 协议（请求路径 /v1/responses，自动注入 Codex 最新版请求指纹；模型可在下方手动填写或点击「获取模型」选择）",
                                        "✓ AnyRouter Codex protocol selected (/v1/responses with latest Codex fingerprint; enter models manually or click Fetch Models)",
                                    )
                                }),
                        )
                    }),
            );
        }
        if tool == ToolId::Codex && category != "official" {
            connection_section = connection_section.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(field_label(i.t("tool_dialog.upstream_format")))
                    .child({
                        let formats = [
                            ("responses", "Responses (原生直连)"),
                            ("openai_chat", "Chat Completions (需开启路由)"),
                            ("anthropic", "Anthropic Messages (需开启路由)"),
                        ];
                        let mut fmt_row = div().flex().gap(px(6.0)).flex_wrap();
                        for (f_val, f_lbl) in formats {
                            let is_curr = if codex_wire_api.is_empty() {
                                f_val == "responses"
                            } else {
                                codex_wire_api == f_val
                            };
                            let f_val2 = f_val.to_string();
                            fmt_row = fmt_row.child(button_l(
                                gpui::SharedString::from(format!("codex-fmt-{f_val}")),
                                f_lbl,
                                if is_curr {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Secondary
                                },
                                &t,
                                cx,
                                move |ws, _ev, _w, cx| {
                                    if let Some(dialog) = ws.ui.provider_dialog.as_mut() {
                                        dialog.codex_wire_api = f_val2.clone();
                                    }
                                    cx.notify();
                                },
                            ));
                        }
                        fmt_row
                    }),
            );

            connection_section = connection_section.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(field_label(i.t("tool_dialog.reasoning_effort_2")))
                    .child({
                        let efforts = [
                            ("default", "默认 (Default)"),
                            ("none", "none"),
                            ("low", "low"),
                            ("medium", "medium"),
                            ("high", "high"),
                            ("xhigh", "xhigh"),
                        ];
                        let mut eff_row = div().flex().gap(px(6.0)).flex_wrap();
                        for (e_val, e_lbl) in efforts {
                            let is_curr = if codex_reasoning_effort.is_empty() {
                                e_val == "default"
                            } else {
                                codex_reasoning_effort == e_val
                            };
                            let e_val2 = e_val.to_string();
                            eff_row = eff_row.child(button_l(
                                gpui::SharedString::from(format!("codex-eff-{e_val}")),
                                e_lbl,
                                if is_curr {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Secondary
                                },
                                &t,
                                cx,
                                move |ws, _ev, _w, cx| {
                                    if let Some(dialog) = ws.ui.provider_dialog.as_mut() {
                                        dialog.codex_reasoning_effort = e_val2.clone();
                                    }
                                    cx.notify();
                                },
                            ));
                        }
                        eff_row
                    }),
            );
        }
    }

    // 4. Section: 模型配置 (Model Configuration)
    let model_section = {
        let has_models = !fetched_models.is_empty();
        let active_target = active_model_dropdown.clone();
        let query = model_search.read(cx).text().trim().to_string();
        let (vendor_order, grouped_models, flat_models) =
            Workspace::get_ranked_provider_models(&fetched_models, &query);

        // Universal Model Input with Dropdown Component
        let render_model_input_with_fetch = {
            let t = t.clone();
            let i = i;
            let is_fetching = is_fetching_models;
            let has_models = has_models;
            let active_target = active_target.clone();
            let filtered_len = flat_models.len();
            let total_models_len = fetched_models.len();
            let model_search = model_search.clone();
            let model_bounds = model_bounds.clone();
            let active_dropdown_index = model_dropdown_active_index;
            let vendor_order = vendor_order.clone();
            let grouped_models = grouped_models.clone();

            move |target_id: String,
                  model_ent: gpui::Entity<TextInput>,
                  _display_name_ent: Option<gpui::Entity<TextInput>>,
                  cx: &mut Context<Workspace>| -> gpui::AnyElement {
                let is_open = active_target.as_deref() == Some(&target_id);
                let target_str = target_id.clone();
                let target_str_close = target_id.clone();
                let t2 = t.clone();

                let mut input_row = div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .w_full()
                    .child(div().flex_1().min_w(px(0.0)).child(input_container(&t2, model_ent.clone())))
                    .on_prepaint({
                        let target_id = target_id.clone();
                        let entity = cx.entity().clone();
                        move |bounds, window, cx| {
                            let should_notify = entity.update(cx, |ws, cx| {
                                if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                    let old = d.model_bounds.insert(target_id.clone(), bounds);
                                    if old.is_none() && d.active_model_dropdown.as_deref() == Some(&target_id) {
                                        cx.notify();
                                        return true;
                                    }
                                }
                                false
                            });
                            if should_notify {
                                window.request_animation_frame();
                            }
                        }
                    });

                if is_fetching {
                    input_row = input_row.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(28.0))
                            .child(gpui_kit::component::spinner::Spinner::new().color(t2.accent.into()))
                    );
                } else if has_models {
                    let ts = target_str.clone();
                    let ts_cap = target_str.clone();
                    let search_ent_for_toggle = model_search.clone();
                    input_row = input_row.child(
                        div()
                            .id(gpui::SharedString::from(format!("btn-drop-{target_id}")))
                            .cursor_pointer()
                            .p(px(6.0))
                            .rounded(px(5.0))
                            .hover(|h| h.bg(t2.row_hover))
                            .capture_any_mouse_down(cx.listener({
                                let ts_cap = ts_cap.clone();
                                move |ws, _ev: &gpui::MouseDownEvent, _window, _cx| {
                                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                        d.model_dropdown_pressed_while_open =
                                            d.active_model_dropdown.as_deref() == Some(&ts_cap);
                                    }
                                }
                            }))
                            .on_mouse_down(
                                gpui::MouseButton::Left,
                                cx.listener({
                                    let ts = ts.clone();
                                    let search_ent = search_ent_for_toggle.clone();
                                    move |ws, _ev: &gpui::MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                            let was_open = std::mem::take(&mut d.model_dropdown_pressed_while_open);
                                            if was_open {
                                                d.active_model_dropdown = None;
                                                d.model_dropdown_active_index = None;
                                            } else {
                                                search_ent.update(cx, |inp, cx| {
                                                    inp.clear(cx);
                                                    inp.focus_handle.focus(window, cx);
                                                    inp.start_blink(cx);
                                                });
                                                d.active_model_dropdown = Some(ts.clone());
                                                d.model_dropdown_active_index = Some(0);
                                            }
                                        }
                                        cx.notify();
                                    }
                                }),
                            )
                            .child(
                                gpui::svg()
                                    .data(if is_open { crate::icons::CHEVRON_UP_SVG } else { crate::icons::CHEVRON_DOWN_SVG })
                                    .size(px(14.0))
                                    .text_color(if is_open { t2.accent } else { t2.text_muted })
                            )
                    );
                }

                let mut col = div().flex().flex_col().gap(px(4.0)).flex_1().min_w(px(0.0));
                col = col.child(input_row);

                if is_open && has_models {
                    let mut panel = div()
                        .id(gpui::SharedString::from(format!("dropdown-popover-{target_id}")))
                        .occlude()
                        .p(px(8.0))
                        .rounded(px(10.0))
                        .bg(t2.card_bg)
                        .border_1()
                        .border_color(t2.card_border)
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .on_mouse_down_out({
                            let entity = cx.entity().clone();
                            move |_ev, window, cx| {
                                let entity = entity.clone();
                                window.defer(cx, move |window, cx| {
                                    let _ = entity.update(cx, |ws, cx| {
                                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                            d.active_model_dropdown = None;
                                            d.model_dropdown_active_index = None;
                                        }
                                        cx.notify();
                                    });
                                    window.refresh();
                                });
                            }
                        });

                    panel = panel.child(
                        div()
                            .id(gpui::SharedString::from(format!("model-search-row-{target_id}")))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(t2.input_bg)
                            .border_1()
                            .border_color(t2.input_border)
                            .child(
                                gpui::svg()
                                    .data(crate::icons::SEARCH_SVG)
                                    .size(px(13.0))
                                    .text_color(t2.text_muted)
                                    .flex_none(),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .child(model_search.clone())
                            )
                            .child(
                                crate::components::icon_button_svg(
                                    format!("btn-close-pop-{target_str_close}"),
                                    crate::icons::X_SVG,
                                    i.t("tool_dialog.close"),
                                    false,
                                    &t2,
                                    cx,
                                    |ws, _, _, cx| {
                                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                            d.active_model_dropdown = None;
                                            d.model_dropdown_active_index = None;
                                        }
                                        cx.notify();
                                    },
                                )
                            )
                    );

                    panel = panel.child(
                        div()
                            .px(px(2.0))
                            .text_size(px(10.5))
                            .text_color(t2.text_muted)
                            .child(format!(
                                "{} {} / {} {}",
                                i.t("tool_dialog.matched"),
                                filtered_len,
                                total_models_len,
                                i.t("tool_dialog.models_click_to_select")
                            ))
                    );

                    let mut list_container = div()
                        .id(gpui::SharedString::from(format!("list-scroll-{target_id}")))
                        .max_h(px(220.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(3.0));

                    if filtered_len == 0 {
                        list_container = list_container.child(
                            div()
                                .py(px(14.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.5))
                                .text_color(t2.text_muted)
                                .child(i.t("tool_dialog.no_matching_models_found"))
                        );
                    } else {
                        let mut flat_idx = 0;
                        for vendor in &vendor_order {
                            if let Some(m_list) = grouped_models.get(vendor) {
                                list_container = list_container.child(
                                    div()
                                        .px(px(6.0))
                                        .pt(px(4.0))
                                        .pb(px(1.0))
                                        .text_size(px(10.0))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t2.accent)
                                        .child(vendor.to_uppercase())
                                );

                                for m in m_list {
                                    let cur_idx = flat_idx;
                                    flat_idx += 1;

                                    let m_id = m.id.clone();
                                    let m_disp = m.display_name.clone();
                                    let current_text = model_ent.read(cx).text().trim().to_string();
                                    let is_selected = current_text == m.id;
                                    let is_active = active_dropdown_index == Some(cur_idx);
                                    let t3 = t2.clone();
                                    let ts_for_click = target_str.clone();

                                    let mut row_el = div()
                                        .id(gpui::SharedString::from(format!("opt-{}-{target_id}", m_id)))
                                        .cursor_pointer()
                                        .px(px(8.0))
                                        .py(px(5.0))
                                        .rounded(px(5.0))
                                        .bg(if is_active {
                                            t3.row_hover
                                        } else if is_selected {
                                            t3.accent_subtle
                                        } else {
                                            t3.input_bg
                                        })
                                        .border_1()
                                        .border_color(if is_active || is_selected {
                                            t3.accent
                                        } else {
                                            t3.input_border
                                        })
                                        .hover(|h| h.bg(t3.row_hover).border_color(t3.accent))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(6.0))
                                        .on_mouse_move(cx.listener(move |ws, _, _, cx| {
                                            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                                d.model_dropdown_active_index = Some(cur_idx);
                                            }
                                            cx.notify();
                                        }))
                                        .on_click(cx.listener({
                                            let m_id_c = m_id.clone();
                                            let m_disp_c = m_disp.clone();
                                            let ts_c = ts_for_click.clone();
                                            move |ws, _ev, _window, cx| {
                                                ws.apply_provider_model_selection(
                                                    &ts_c,
                                                    &m_id_c,
                                                    m_disp_c.as_deref(),
                                                    cx,
                                                );
                                            }
                                        }));

                                    let mut left_col = div().flex_1().flex().items_center().gap(px(6.0)).min_w(px(0.0));

                                    if is_selected {
                                        left_col = left_col.child(
                                            gpui::svg()
                                                .data(crate::icons::CHECK_SVG)
                                                .size(px(12.0))
                                                .text_color(t3.accent)
                                                .flex_none(),
                                        );
                                    }

                                    left_col = left_col.child(
                                        div()
                                            .text_size(px(11.5))
                                            .font_weight(if is_selected { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::MEDIUM })
                                            .text_color(if is_selected { t3.accent } else { t3.text_primary })
                                            .child(m.id.clone())
                                    );

                                    if let Some(dn) = &m.display_name {
                                        if dn != &m.id {
                                            left_col = left_col.child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(t3.text_muted)
                                                    .child(format!("({dn})"))
                                            );
                                        }
                                    }

                                    if let Some(ctx_len) = m.context_length {
                                        let k_len = ctx_len / 1000;
                                        left_col = left_col.child(
                                            div()
                                                .px(px(4.0))
                                                .py(px(1.0))
                                                .rounded(px(3.0))
                                                .bg(t3.sidebar_bg)
                                                .text_size(px(9.5))
                                                .text_color(t3.text_muted)
                                                .child(format!("{k_len}k"))
                                        );
                                    }

                                    row_el = row_el.child(left_col);
                                    row_el = row_el.child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .bg(if is_selected { t3.accent } else { t3.accent_subtle })
                                            .border_1()
                                            .border_color(t3.accent)
                                            .text_size(px(10.0))
                                            .text_color(if is_selected { crate::rgba_const(0xffffffff) } else { t3.accent })
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .child(if is_selected { i.raw("已选择", "Selected") } else { i.t("tool_dialog.select") })
                                    );

                                    list_container = list_container.child(row_el);
                                }
                            }
                        }
                    }

                    panel = panel.child(list_container);

                    if let Some(&bounds) = model_bounds.get(&target_id) {
                        let align = if target_id.starts_with("pi_") {
                            Align::Start
                        } else {
                            Align::End
                        };
                        let floating_overlay = deferred(
                            Positioner::side(bounds)
                                .placement(Placement::Bottom)
                                .align(align)
                                .offset(px(4.0))
                                .margin(px(8.0))
                                .occlude()
                                .child(
                                    panel.w(bounds.size.width.max(px(380.0)))
                                )
                        )
                        .with_priority(POPUP_PRIORITY);

                        col = col.child(floating_overlay);
                    }
                }

                col.into_any_element()
            }
        };

        if matches!(tool, ToolId::Pi | ToolId::OhMyPi) {
            let mut pi_sec = div()
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(t.sidebar_bg)
                .border_1()
                .border_color(t.card_border)
                .flex()
                .flex_col()
                .gap(px(10.0));

            // Pi Header
            pi_sec = pi_sec.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child(i.t("tool_dialog.models_configuration")),
                            )
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(t.accent_subtle)
                                    .text_size(px(10.5))
                                    .text_color(t.accent)
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(format!("{} {}", pi_models.len(), i.t("tool_dialog.models_2"))),
                            )
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            // Fetch upstream
                            .child({
                                let t2 = t.clone();
                                button_with_icon_loading_l(
                                    "btn-pi-fetch-models",
                                    if has_models { crate::icons::REFRESH_SVG } else { crate::icons::DOWNLOAD_SVG },
                                    if is_fetching_models {
                                        i.t("tool_dialog.fetching")
                                    } else if has_models {
                                        i.t("tool_dialog.refresh")
                                    } else {
                                        i.t("tool_dialog.fetch_models")
                                    },
                                    ButtonVariant::Secondary,
                                    is_fetching_models,
                                    &t2,
                                    cx,
                                    |ws, _ev, _w, cx| {
                                        fetch_upstream_models_for_dialog(ws, cx);
                                    },
                                )
                            })
                            // Import all
                            .when(has_models, |row| {
                                let t2 = t.clone();
                                row.child(button_with_icon_l(
                                    "btn-pi-import-all",
                                    crate::icons::PLUS_SVG,
                                    i.t("tool_dialog.import_all"),
                                    ButtonVariant::Secondary,
                                    &t2,
                                    cx,
                                    move |ws, _ev, _w, cx| {
                                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                            let mut added = 0;
                                            for fm in &d.fetched_models {
                                                let exists = d.pi_models.iter().any(|m| m.id.read(cx).text().trim() == fm.id);
                                                if !exists {
                                                    let id_ent = cx.new(|cx| {
                                                        let mut inp = TextInput::new("模型 ID", cx);
                                                        inp.set_text_silent(fm.id.clone(), cx);
                                                        inp
                                                    });
                                                    let name_ent = cx.new(|cx| {
                                                        let mut inp = TextInput::new("显示名称", cx);
                                                        inp.set_text_silent(fm.display_name.clone().unwrap_or_else(|| fm.id.clone()), cx);
                                                        inp
                                                    });
                                                    let cw_str = fm.context_length.map(|l| l.to_string()).unwrap_or_else(|| "1000000".into());
                                                    let ctx_ent = cx.new(|cx| {
                                                        let mut inp = TextInput::new("例如 1000000", cx);
                                                        inp.set_text_silent(cw_str, cx);
                                                        inp
                                                    });
                                                    let max_ent = cx.new(|cx| {
                                                        let mut inp = TextInput::new("例如 128000", cx);
                                                        inp.set_text_silent("128000".to_string(), cx);
                                                        inp
                                                    });
                                                    let inferred = infer_pi_thinking_profile(&fm.id, &d.pi_api_format);
                                                    let reasoning = inferred.is_some()
                                                        || fm.id.contains("reasoner")
                                                        || fm.id.contains("r1")
                                                        || fm.id.contains("claude")
                                                        || fm.id.contains("o1")
                                                        || fm.id.contains("o3");
                                                    let is_anthropic = d.pi_api_format == "anthropic-messages" || d.pi_api_format == "bedrock-converse-stream";
                                                    let force_adaptive_thinking = inferred.as_ref().map(|(_, f)| *f).unwrap_or(false)
                                                        || (is_anthropic && (fm.id.contains("opus-5") || fm.id.contains("sonnet-5") || fm.id.contains("haiku-5")));
                                                    let raw_thinking_level_map = inferred.map(|(m, _)| m);
                                                    let thinking_level_inputs = build_pi_thinking_level_inputs(raw_thinking_level_map.as_ref(), cx);
                                                    let key = format!("pi_model_{}", d.pi_models.len());
                                                    d.pi_models.push(crate::pages::PiModelDraft {
                                                        key,
                                                        id: id_ent,
                                                        name: name_ent,
                                                        context_window: ctx_ent,
                                                        max_tokens: max_ent,
                                                        reasoning,
                                                        image_input: false,
                                                        force_adaptive_thinking,
                                                        raw_compat: None,
                                                        raw_thinking_level_map,
                                                        thinking_level_inputs,
                                                        is_thinking_map_expanded: false,
                                                        is_expanded: false,
                                                    });
                                                    added += 1;
                                                }
                                            }
                                            let msg = format!("{} {} {}", ws.i18n.t("tool_dialog.imported"), added, ws.i18n.t("tool_dialog.models_2"));
                                            ws.ui.toast(msg, false);
                                        }
                                        cx.notify();
                                    },
                                ))
                            })
                            // Add model row
                            .child({
                                let t2 = t.clone();
                                button_with_icon_l(
                                    "btn-pi-add-model",
                                    crate::icons::PLUS_SVG,
                                    i.t("tool_dialog.add_model"),
                                    ButtonVariant::Primary,
                                    &t2,
                                    cx,
                                    move |ws, _ev, _w, cx| {
                                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                            let key = format!("pi_model_{}", d.pi_models.len());
                                            let id_ent = cx.new(|cx| TextInput::new("模型 ID，如 deepseek-chat", cx));
                                            let name_ent = cx.new(|cx| TextInput::new("显示名称，如 DeepSeek-V3", cx));
                                            let cw_ent = cx.new(|cx| {
                                                let mut inp = TextInput::new("上下文窗口", cx);
                                                inp.set_text_silent("1000000", cx);
                                                inp
                                            });
                                            let mt_ent = cx.new(|cx| {
                                                let mut inp = TextInput::new("最大输出", cx);
                                                inp.set_text_silent("128000", cx);
                                                inp
                                            });
                                            let thinking_level_inputs = build_pi_thinking_level_inputs(None, cx);
                                            d.pi_models.push(crate::pages::PiModelDraft {
                                                key,
                                                id: id_ent,
                                                name: name_ent,
                                                reasoning: false,
                                                image_input: false,
                                                force_adaptive_thinking: false,
                                                raw_compat: None,
                                                raw_thinking_level_map: None,
                                                thinking_level_inputs,
                                                is_thinking_map_expanded: false,
                                                context_window: cw_ent,
                                                max_tokens: mt_ent,
                                                is_expanded: true,
                                            });
                                            let msg = ws.i18n.t("tool_dialog.model_row_added").to_string();
                                            ws.ui.toast(msg, false);
                                        }
                                        cx.notify();
                                    },
                                )
                            })
                    )
            );

            // Fetch Error Notice
            if let Some(err_txt) = &fetch_error {
                let t2 = t.clone();
                let dismiss_btn = crate::components::icon_button_svg(
                    "btn-dismiss-pi-fetch-err",
                    crate::icons::X_SVG,
                    i.t("tool_dialog.close"),
                    false,
                    &t2,
                    cx,
                    |ws, _, _, cx| {
                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                            d.fetch_error = None;
                        }
                        cx.notify();
                    },
                );
                pi_sec = pi_sec.child(
                    crate::components::error_strip(
                        "pi-fetch-err-strip",
                        i.t("tool_dialog.fetch_models_failed"),
                        err_txt,
                        &t2,
                        cx,
                        Some(dismiss_btn),
                    )
                );
            }

            // Pi Models Table
            if pi_models.is_empty() {
                pi_sec = pi_sec.child(
                    div()
                        .py(px(20.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(i.t("tool_dialog.no_models_configured_click"))
                );
            } else {
                // Table Header
                pi_sec = pi_sec.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(2.0))
                        .text_size(px(11.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_secondary)
                        .child(div().w(px(28.0)))
                        .child(div().flex_1().child(i.t("tool_dialog.model_id")))
                        .child(div().flex_1().child(i.t("tool_dialog.display_name")))
                        .child(div().w(px(28.0)))
                );

                for (idx, draft) in pi_models.iter().enumerate() {
                    let is_expanded = draft.is_expanded;
                    let is_reasoning = draft.reasoning;
                    let has_image = draft.image_input;
                    let is_adaptive = draft.force_adaptive_thinking;
                    let is_anthropic_api = pi_api_format == "anthropic-messages" || pi_api_format == "anyrouter-claude" || pi_api_format == "bedrock-converse-stream";
                    let show_adaptive_toggle = is_anthropic_api || draft.force_adaptive_thinking;
                    let t2 = t.clone();

                    let mut row_card = div()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(t2.card_bg)
                        .border_1()
                        .border_color(t2.card_border)
                        .flex()
                        .flex_col()
                        .gap(px(6.0));

                    // Row top controls
                    let mut top_row = div()
                        .flex()
                        .items_center()
                        .gap(px(6.0));

                    // Expand toggle
                    top_row = top_row.child(crate::components::icon_button_svg(
                        format!("btn-expand-pi-{idx}"),
                        if is_expanded { crate::icons::CHEVRON_DOWN_SVG } else { crate::icons::CHEVRON_RIGHT_SVG },
                        if is_expanded { i.t("tool_dialog.collapse") } else { i.t("tool_dialog.expand") },
                        false,
                        &t2,
                        cx,
                        move |ws, _ev, _w, cx| {
                            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                if let Some(m) = d.pi_models.get_mut(idx) {
                                    m.is_expanded = !m.is_expanded;
                                }
                            }
                            cx.notify();
                        },
                    ));

                    // Model ID input with fetch/dropdown
                    top_row = top_row.child(render_model_input_with_fetch(
                        format!("pi_{idx}"),
                        draft.id.clone(),
                        Some(draft.name.clone()),
                        cx,
                    ));

                    // Model Name input
                    top_row = top_row.child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(input_container(&t2, draft.name.clone()))
                    );

                    // Delete button
                    top_row = top_row.child(crate::components::icon_button_svg(
                        format!("btn-del-pi-model-{idx}"),
                        crate::icons::TRASH_SVG,
                        i.t("tool_dialog.remove_model"),
                        true,
                        &t2,
                        cx,
                        move |ws, _ev, _w, cx| {
                            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                if d.pi_models.len() > 1 {
                                    d.pi_models.remove(idx);
                                    let msg = ws.i18n.t("tool_dialog.model_removed").to_string();
                                    ws.ui.toast(msg, false);
                                } else {
                                    let msg = ws.i18n.t("tool_dialog.keep_at_least_one").to_string();
                                    ws.ui.toast(msg, true);
                                }
                            }
                            cx.notify();
                        },
                    ));

                    row_card = row_card.child(top_row);

                    // Expanded detail panel
                    if is_expanded {
                        let mut exp_panel = div()
                            .pl(px(34.0))
                            .pt(px(4.0))
                            .pb(px(2.0))
                            .border_l_2()
                            .border_color(t2.card_border)
                            .flex()
                            .flex_col()
                            .gap(px(6.0));

                        // 1. Reasoning toggle row
                        exp_panel = exp_panel.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .py(px(5.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .bg(t2.input_bg.opacity(0.35))
                                .border_1()
                                .border_color(t2.card_border.opacity(0.5))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(1.0))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(t2.text_primary)
                                                .child("🧠 思考推理 (Reasoning)")
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(t2.text_muted)
                                                .child("开启模型思维链与深度推理能力")
                                        )
                                )
                                .child(
                                    crate::components::toggle(
                                        format!("btn-toggle-reasoning-{idx}"),
                                        is_reasoning,
                                        &t2,
                                        cx,
                                        move |ws, _ev, _w, cx| {
                                            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                                let api_fmt = d.pi_api_format.clone();
                                                if let Some(m) = d.pi_models.get_mut(idx) {
                                                    m.reasoning = !m.reasoning;
                                                    if m.reasoning && m.raw_thinking_level_map.is_none() {
                                                        let cur_id = m.id.read(cx).text().trim().to_string();
                                                        if let Some((inferred_map, adaptive)) = infer_pi_thinking_profile(&cur_id, &api_fmt) {
                                                            sync_pi_thinking_level_inputs(&m.thinking_level_inputs, Some(&inferred_map), cx);
                                                            m.raw_thinking_level_map = Some(inferred_map);
                                                            if adaptive {
                                                                m.force_adaptive_thinking = true;
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                            cx.notify();
                                        },
                                    )
                                )
                        );

                        // 2. Image input toggle row
                        exp_panel = exp_panel.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .py(px(5.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .bg(t2.input_bg.opacity(0.35))
                                .border_1()
                                .border_color(t2.card_border.opacity(0.5))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(1.0))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(t2.text_primary)
                                                .child("🖼️ 支持图片输入 (Image Input)")
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(t2.text_muted)
                                                .child("允许向该模型发送图像等视觉内容")
                                        )
                                )
                                .child(
                                    crate::components::toggle(
                                        format!("btn-toggle-img-{idx}"),
                                        has_image,
                                        &t2,
                                        cx,
                                        move |ws, _ev, _w, cx| {
                                            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                                if let Some(m) = d.pi_models.get_mut(idx) {
                                                    m.image_input = !m.image_input;
                                                }
                                            }
                                            cx.notify();
                                        },
                                    )
                                )
                        );

                        // 3. Adaptive thinking toggle row (Anthropic only)
                        if show_adaptive_toggle {
                            exp_panel = exp_panel.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .py(px(5.0))
                                    .px(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(t2.input_bg.opacity(0.35))
                                    .border_1()
                                    .border_color(t2.card_border.opacity(0.5))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(1.0))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(t2.text_primary)
                                                    .child("⚡ 自适应思考 (Adaptive Thinking)")
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(t2.text_muted)
                                                    .child("Anthropic 协议自适应思考模式 (thinking.type: adaptive)")
                                            )
                                    )
                                    .child(
                                        crate::components::toggle(
                                            format!("btn-toggle-adaptive-{idx}"),
                                            is_adaptive,
                                            &t2,
                                            cx,
                                            move |ws, _ev, _w, cx| {
                                                if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                                    let api_fmt = d.pi_api_format.clone();
                                                    if let Some(m) = d.pi_models.get_mut(idx) {
                                                        m.force_adaptive_thinking = !m.force_adaptive_thinking;
                                                        if m.force_adaptive_thinking {
                                                            if !m.reasoning {
                                                                m.reasoning = true;
                                                            }
                                                            let is_map_empty = m.raw_thinking_level_map.as_ref().map(|map| map.is_empty()).unwrap_or(true);
                                                            if is_map_empty {
                                                                let cur_id = m.id.read(cx).text().trim().to_string();
                                                                let map = infer_pi_thinking_profile(&cur_id, &api_fmt)
                                                                    .map(|(inferred, _)| inferred)
                                                                    .unwrap_or_else(|| {
                                                                        let mut default_adaptive = serde_json::Map::new();
                                                                        default_adaptive.insert("xhigh".into(), Value::String("xhigh".into()));
                                                                        default_adaptive.insert("max".into(), Value::String("max".into()));
                                                                        default_adaptive
                                                                    });
                                                                sync_pi_thinking_level_inputs(&m.thinking_level_inputs, Some(&map), cx);
                                                                m.raw_thinking_level_map = Some(map);
                                                            }
                                                        }
                                                    }
                                                }
                                                cx.notify();
                                            },
                                        )
                                    )
                            );
                        }

                        // 3.5. Thinking Level Map (思考档位) when Reasoning is enabled
                        if is_reasoning {
                            let is_tm_expanded = draft.is_thinking_map_expanded;
                            let cur_map = draft.raw_thinking_level_map.clone().unwrap_or_default();
                            let has_custom_levels = !cur_map.is_empty();
                            let summary_text = if !has_custom_levels {
                                "跟随 Pi 默认".to_string()
                            } else {
                                let mut parts = Vec::new();
                                for &(lvl, label, _) in PI_THINKING_LEVEL_DEFS {
                                    let short_lbl = if lvl == "off" { "关闭" } else { label };
                                    match cur_map.get(lvl) {
                                        Some(Value::Null) => parts.push(format!("{short_lbl}: 不可用")),
                                        Some(Value::String(s)) => {
                                            let input_val = draft
                                                .thinking_level_inputs
                                                .iter()
                                                .find(|(k, _)| k == lvl)
                                                .map(|(_, ent)| ent.read(cx).text().trim().to_string())
                                                .filter(|v| !v.is_empty())
                                                .unwrap_or_else(|| s.clone());
                                            parts.push(format!("{short_lbl} ➔ {input_val}"));
                                        }
                                        _ => {}
                                    }
                                }
                                if parts.is_empty() {
                                    "跟随 Pi 默认".to_string()
                                } else {
                                    parts.join(" · ")
                                }
                            };

                            let mut tm_card = div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .py(px(6.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .bg(t2.input_bg.opacity(0.35))
                                .border_1()
                                .border_color(t2.card_border.opacity(0.5));

                            // Header row
                            let mut tm_header = div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(1.0))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(t2.text_primary)
                                                .child("🎚️ 思考档位 (Thinking Levels)")
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(if has_custom_levels { t2.accent } else { t2.text_muted })
                                                .truncate()
                                                .child(summary_text)
                                        )
                                );

                            let mut header_actions = div()
                                .flex()
                                .items_center()
                                .gap(px(4.0));

                            // Quick button: Enable XHigh & Max
                            {
                                let has_xhigh_and_max = matches!(cur_map.get("xhigh"), Some(Value::String(_)))
                                    && matches!(cur_map.get("max"), Some(Value::String(_)));
                                let t_btn = t2.clone();
                                let t_hover = t2.clone();
                                header_actions = header_actions.child(
                                    div()
                                        .id(gpui::SharedString::from(format!("btn-pi-tm-preset-max-{idx}")))
                                        .cursor_pointer()
                                        .px(px(6.0))
                                        .py(px(2.5))
                                        .rounded(px(4.0))
                                        .bg(if has_xhigh_and_max { t_btn.accent.opacity(0.15) } else { t_btn.card_bg })
                                        .border_1()
                                        .border_color(if has_xhigh_and_max { t_btn.accent } else { t_btn.card_border })
                                        .text_size(px(10.5))
                                        .font_weight(if has_xhigh_and_max { gpui::FontWeight::MEDIUM } else { gpui::FontWeight::NORMAL })
                                        .text_color(if has_xhigh_and_max { t_btn.accent } else { t_btn.text_secondary })
                                        .hover(move |s| {
                                            if has_xhigh_and_max {
                                                s.bg(t_hover.accent.opacity(0.22))
                                            } else {
                                                s.text_color(t_hover.text_primary)
                                                    .border_color(t_hover.accent.opacity(0.5))
                                            }
                                        })
                                        .child(if has_xhigh_and_max { "✓ 已开启 XHigh & Max" } else { "开启 XHigh & Max" })
                                        .on_click(cx.listener(move |ws, _ev, _w, cx| {
                                            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                                if let Some(m) = d.pi_models.get_mut(idx) {
                                                    let mut map = m.raw_thinking_level_map.take().unwrap_or_default();
                                                    let already_on = matches!(map.get("xhigh"), Some(Value::String(_)))
                                                        && matches!(map.get("max"), Some(Value::String(_)));
                                                    if already_on {
                                                        map.remove("xhigh");
                                                        map.remove("max");
                                                        sync_pi_thinking_level_inputs(&m.thinking_level_inputs, Some(&map), cx);
                                                        m.raw_thinking_level_map = if map.is_empty() { None } else { Some(map) };
                                                    } else {
                                                        map.insert("xhigh".into(), Value::String("xhigh".into()));
                                                        map.insert("max".into(), Value::String("max".into()));
                                                        sync_pi_thinking_level_inputs(&m.thinking_level_inputs, Some(&map), cx);
                                                        m.raw_thinking_level_map = Some(map);
                                                        m.is_thinking_map_expanded = true;
                                                    }
                                                }
                                            }
                                            cx.notify();
                                        }))
                                );
                            }

                            if has_custom_levels {
                                let t_btn = t2.clone();
                                header_actions = header_actions.child(
                                    div()
                                        .id(gpui::SharedString::from(format!("btn-pi-tm-reset-{idx}")))
                                        .cursor_pointer()
                                        .px(px(6.0))
                                        .py(px(2.5))
                                        .rounded(px(4.0))
                                        .bg(t_btn.card_bg)
                                        .border_1()
                                        .border_color(t_btn.card_border)
                                        .text_size(px(10.5))
                                        .text_color(t_btn.text_secondary)
                                        .hover(move |s| s.text_color(t_btn.text_primary))
                                        .child("重置默认")
                                        .on_click(cx.listener(move |ws, _ev, _w, cx| {
                                            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                                if let Some(m) = d.pi_models.get_mut(idx) {
                                                    m.raw_thinking_level_map = None;
                                                    sync_pi_thinking_level_inputs(&m.thinking_level_inputs, None, cx);
                                                }
                                            }
                                            cx.notify();
                                        }))
                                );
                            }

                            header_actions = header_actions.child(crate::components::icon_button_svg(
                                format!("btn-expand-pi-tm-{idx}"),
                                if is_tm_expanded { crate::icons::CHEVRON_DOWN_SVG } else { crate::icons::CHEVRON_RIGHT_SVG },
                                if is_tm_expanded { "收起思考档位" } else { "展开配置思考档位" },
                                false,
                                &t2,
                                cx,
                                move |ws, _ev, _w, cx| {
                                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                        if let Some(m) = d.pi_models.get_mut(idx) {
                                            m.is_thinking_map_expanded = !m.is_thinking_map_expanded;
                                        }
                                    }
                                    cx.notify();
                                },
                            ));

                            tm_header = tm_header.child(header_actions);
                            tm_card = tm_card.child(tm_header);

                            if is_tm_expanded {
                                let mut levels_list = div()
                                    .pt(px(4.0))
                                    .border_t_1()
                                    .border_color(t2.card_border.opacity(0.4))
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.0))
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(t2.text_muted)
                                            .child("配置 Pi 各思考档位向上游传递的参数值（如开启 xhigh / max），或将模型不支持的档位设为不可用。")
                                    );

                                for &(lvl, label, default_val) in PI_THINKING_LEVEL_DEFS {
                                    let entry_opt = cur_map.get(lvl);
                                    let mode = match entry_opt {
                                        None => 0u8, // Follow Pi default
                                        Some(Value::String(_)) => 1u8, // Mapped to value
                                        Some(Value::Null) => 2u8, // Unsupported
                                        _ => 0u8,
                                    };
                                    let lvl_input_ent = draft
                                        .thinking_level_inputs
                                        .iter()
                                        .find(|(k, _)| k == lvl)
                                        .map(|(_, e)| e.clone());

                                    let mut lvl_row = div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(6.0))
                                        .py(px(2.0))
                                        .px(px(4.0))
                                        .rounded(px(4.0))
                                        .bg(t2.card_bg.opacity(0.6))
                                        .child(
                                            div()
                                                .w(px(74.0))
                                                .text_size(px(11.0))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(t2.text_primary)
                                                .child(label)
                                        );

                                    let mut right_controls = div()
                                        .flex_1()
                                        .flex()
                                        .items_center()
                                        .justify_end()
                                        .gap(px(4.0));

                                    // Mode 0: Pi 默认
                                    {
                                        let is_sel = mode == 0;
                                        let t_m = t2.clone();
                                        let lvl_str = lvl.to_string();
                                        right_controls = right_controls.child(
                                            div()
                                                .id(gpui::SharedString::from(format!("btn-pi-tm-{idx}-{lvl}-default")))
                                                .cursor_pointer()
                                                .px(px(6.0))
                                                .py(px(2.0))
                                                .rounded(px(4.0))
                                                .border_1()
                                                .border_color(if is_sel { t_m.accent } else { t_m.card_border })
                                                .bg(if is_sel { t_m.accent.opacity(0.15) } else { t_m.input_bg.opacity(0.4) })
                                                .text_size(px(10.5))
                                                .text_color(if is_sel { t_m.accent } else { t_m.text_secondary })
                                                .child("Pi 默认")
                                                .on_click(cx.listener(move |ws, _ev, _w, cx| {
                                                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                                        if let Some(m) = d.pi_models.get_mut(idx) {
                                                            if let Some(map) = m.raw_thinking_level_map.as_mut() {
                                                                map.remove(&lvl_str);
                                                                if map.is_empty() {
                                                                    m.raw_thinking_level_map = None;
                                                                }
                                                            }
                                                        }
                                                    }
                                                    cx.notify();
                                                }))
                                        );
                                    }

                                    // Mode 1: 映射为
                                    {
                                        let is_sel = mode == 1;
                                        let t_m = t2.clone();
                                        let lvl_str = lvl.to_string();
                                        let def_str = default_val.to_string();
                                        right_controls = right_controls.child(
                                            div()
                                                .id(gpui::SharedString::from(format!("btn-pi-tm-{idx}-{lvl}-value")))
                                                .cursor_pointer()
                                                .px(px(6.0))
                                                .py(px(2.0))
                                                .rounded(px(4.0))
                                                .border_1()
                                                .border_color(if is_sel { t_m.accent } else { t_m.card_border })
                                                .bg(if is_sel { t_m.accent.opacity(0.15) } else { t_m.input_bg.opacity(0.4) })
                                                .text_size(px(10.5))
                                                .text_color(if is_sel { t_m.accent } else { t_m.text_secondary })
                                                .child("映射为")
                                                .on_click(cx.listener(move |ws, _ev, _w, cx| {
                                                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                                        if let Some(m) = d.pi_models.get_mut(idx) {
                                                            let cur_txt = m
                                                                .thinking_level_inputs
                                                                .iter()
                                                                .find(|(k, _)| k == &lvl_str)
                                                                .map(|(_, ent)| ent.read(cx).text().trim().to_string())
                                                                .filter(|s| !s.is_empty())
                                                                .unwrap_or_else(|| def_str.clone());
                                                            if let Some((_, ent)) = m.thinking_level_inputs.iter().find(|(k, _)| k == &lvl_str) {
                                                                ent.update(cx, |inp, cx| inp.set_text_silent(cur_txt.clone(), cx));
                                                            }
                                                            let mut map = m.raw_thinking_level_map.take().unwrap_or_default();
                                                            map.insert(lvl_str.clone(), Value::String(cur_txt));
                                                            m.raw_thinking_level_map = Some(map);
                                                        }
                                                    }
                                                    cx.notify();
                                                }))
                                        );
                                    }

                                    // Mode 2: 不可用
                                    {
                                        let is_sel = mode == 2;
                                        let t_m = t2.clone();
                                        let lvl_str = lvl.to_string();
                                        right_controls = right_controls.child(
                                            div()
                                                .id(gpui::SharedString::from(format!("btn-pi-tm-{idx}-{lvl}-null")))
                                                .cursor_pointer()
                                                .px(px(6.0))
                                                .py(px(2.0))
                                                .rounded(px(4.0))
                                                .border_1()
                                                .border_color(if is_sel { t_m.accent } else { t_m.card_border })
                                                .bg(if is_sel { t_m.accent.opacity(0.15) } else { t_m.input_bg.opacity(0.4) })
                                                .text_size(px(10.5))
                                                .text_color(if is_sel { t_m.accent } else { t_m.text_secondary })
                                                .child("不可用")
                                                .on_click(cx.listener(move |ws, _ev, _w, cx| {
                                                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                                        if let Some(m) = d.pi_models.get_mut(idx) {
                                                            let mut map = m.raw_thinking_level_map.take().unwrap_or_default();
                                                            map.insert(lvl_str.clone(), Value::Null);
                                                            m.raw_thinking_level_map = Some(map);
                                                        }
                                                    }
                                                    cx.notify();
                                                }))
                                        );
                                    }

                                    if mode == 1 {
                                        if let Some(inp_ent) = lvl_input_ent {
                                            right_controls = right_controls.child(
                                                div()
                                                    .w(px(96.0))
                                                    .child(input_container(&t2, inp_ent))
                                            );
                                        }
                                    }

                                    lvl_row = lvl_row.child(right_controls);
                                    levels_list = levels_list.child(lvl_row);
                                }

                                tm_card = tm_card.child(levels_list);
                            }

                            exp_panel = exp_panel.child(tm_card);
                        }

                        // 4. Numeric parameters row (Context Window & Max Tokens)
                        exp_panel = exp_panel.child(
                            div()
                                .flex()
                                .gap(px(8.0))
                                .items_center()
                                .pt(px(2.0))
                                // Context Window
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(div().text_size(px(11.0)).text_color(t2.text_muted).child("上下文窗口:"))
                                        .child(div().flex_1().child(input_container(&t2, draft.context_window.clone())))
                                )
                                // Max Tokens
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(div().text_size(px(11.0)).text_color(t2.text_muted).child("最大输出:"))
                                        .child(div().flex_1().child(input_container(&t2, draft.max_tokens.clone())))
                                )
                        );
                        row_card = row_card.child(exp_panel);
                    }

                    pi_sec = pi_sec.child(row_card);
                }
            }

            pi_sec.into_any_element()
        } else if tool == ToolId::Codex {
            // Codex Model Configuration
            let mut codex_sec = div().flex().flex_col().gap(px(10.0));

            // 1. Default Model Card
            let mut def_card = div()
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(t.sidebar_bg)
                .border_1()
                .border_color(t.card_border)
                .flex()
                .flex_col()
                .gap(px(8.0));

            def_card = def_card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .child(i.t("tool_dialog.default_model")),
                    ),
            );

            def_card = def_card.child(
                div()
                    .text_size(px(11.0))
                    .text_color(t.text_muted)
                    .child(i.t("tool_dialog.default_model_for_codex")),
            );

            let def_row = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().flex_1().child(render_model_input_with_fetch(
                    "codex_default_model".to_string(),
                    model.clone(),
                    None,
                    cx,
                )))
                .child({
                    let t2 = t.clone();
                    button_with_icon_loading_l(
                        "btn-fetch-models-codex-def",
                        if has_models { crate::icons::REFRESH_SVG } else { crate::icons::DOWNLOAD_SVG },
                        if is_fetching_models {
                            i.t("tool_dialog.fetching")
                        } else if has_models {
                            i.t("tool_dialog.refresh")
                        } else {
                            i.t("tool_dialog.fetch_models")
                        },
                        ButtonVariant::Secondary,
                        is_fetching_models,
                        &t2,
                        cx,
                        |ws, _ev, _w, cx| {
                            fetch_upstream_models_for_dialog(ws, cx);
                        },
                    )
                });
            def_card = def_card.child(def_row);
            codex_sec = codex_sec.child(def_card);

            // 2. Model Mapping Card
            let mut map_card = div()
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(t.sidebar_bg)
                .border_1()
                .border_color(t.card_border)
                .flex()
                .flex_col()
                .gap(px(10.0));

            map_card = map_card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child(i.t("tool_dialog.model_mapping_2")),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted)
                                    .child(i.t("tool_dialog.configure_model_mapping_betwee")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child({
                                let t2 = t.clone();
                                button_with_icon_loading_l(
                                    "btn-fetch-models-codex-map",
                                    if has_models { crate::icons::REFRESH_SVG } else { crate::icons::DOWNLOAD_SVG },
                                    if is_fetching_models {
                                        i.t("tool_dialog.fetching")
                                    } else if has_models {
                                        i.t("tool_dialog.refresh")
                                    } else {
                                        i.t("tool_dialog.fetch_models")
                                    },
                                    ButtonVariant::Secondary,
                                    is_fetching_models,
                                    &t2,
                                    cx,
                                    |ws, _ev, _w, cx| {
                                        fetch_upstream_models_for_dialog(ws, cx);
                                    },
                                )
                            })
                            .child({
                                let t2 = t.clone();
                                button_with_icon_l(
                                    "btn-add-codex-model",
                                    crate::icons::PLUS_SVG,
                                    i.t("tool_dialog.add_model"),
                                    ButtonVariant::Secondary,
                                    &t2,
                                    cx,
                                    |ws, _ev, _w, cx| {
                                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                            let idx = d.codex_catalog_models.len();
                                            let display_name = cx.new(|cx| TextInput::new(ws.i18n.t("tool_dialog.e_g_deepseek_v3"), cx));
                                            let model_ent = cx.new(|cx| TextInput::new(ws.i18n.t("tool_dialog.model_e_g_deepseek"), cx));
                                            let cw_ent = cx.new(|cx| {
                                                let mut inp = TextInput::new(ws.i18n.t("tool_dialog.e_g_128000"), cx);
                                                inp.set_text_silent("128000", cx);
                                                inp
                                            });
                                            d.codex_catalog_models.push(crate::pages::CodexCatalogModelDraft {
                                                key: format!("codex_cat_{idx}"),
                                                display_name,
                                                model: model_ent,
                                                context_window: cw_ent,
                                                reasoning_levels: String::new(),
                                            });
                                        }
                                        cx.notify();
                                    },
                                )
                            }),
                    ),
            );

            // Fetch error banner
            if let Some(err_txt) = &fetch_error {
                let t2 = t.clone();
                let dismiss_btn = crate::components::icon_button_svg(
                    "btn-dismiss-codex-fetch-err",
                    crate::icons::X_SVG,
                    i.t("tool_dialog.close"),
                    false,
                    &t2,
                    cx,
                    |ws, _, _, cx| {
                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                            d.fetch_error = None;
                        }
                        cx.notify();
                    },
                );
                map_card = map_card.child(crate::components::error_strip(
                    "codex-fetch-err-strip",
                    i.t("tool_dialog.fetch_models_failed"),
                    err_txt,
                    &t2,
                    cx,
                    Some(dismiss_btn),
                ));
            }

            if codex_catalog_models.is_empty() {
                map_card = map_card.child(
                    div()
                        .py(px(16.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(i.t("tool_dialog.no_model_mapping_configured")),
                );
            } else {
                // Table header
                map_card = map_card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(2.0))
                        .text_size(px(11.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_secondary)
                        .child(div().w(px(160.0)).child(i.t("tool_dialog.menu_display_name")))
                        .child(div().flex_1().child(i.t("tool_dialog.actual_request_model")))
                        .child(div().w(px(100.0)).child(i.t("tool_dialog.context_window")))
                        .child(div().w(px(90.0)).child(i.t("tool_dialog.reasoning_levels")))
                        .child(div().w(px(28.0))),
                );

                for (idx, draft) in codex_catalog_models.iter().enumerate() {
                    let t2 = t.clone();
                    let current_reasoning = draft.reasoning_levels.clone();

                    let row_div = div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .p(px(6.0))
                        .rounded(px(6.0))
                        .bg(t2.card_bg)
                        .border_1()
                        .border_color(t2.card_border)
                        .child(div().w(px(160.0)).child(input_container(&t2, draft.display_name.clone())))
                        .child(div().flex_1().child(render_model_input_with_fetch(
                            format!("codex_row_{idx}"),
                            draft.model.clone(),
                            Some(draft.display_name.clone()),
                            cx,
                        )))
                        .child(div().w(px(100.0)).child(input_container(&t2, draft.context_window.clone())))
                        .child({
                            let label = if current_reasoning.is_empty() {
                                i.t("tool_dialog.not_set").to_string()
                            } else {
                                current_reasoning.clone()
                            };
                            button_l(
                                gpui::SharedString::from(format!("btn-codex-row-eff-{idx}")),
                                gpui::SharedString::from(label),
                                ButtonVariant::Secondary,
                                &t2,
                                cx,
                                move |ws, _ev, _w, cx| {
                                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                        if let Some(m) = d.codex_catalog_models.get_mut(idx) {
                                            m.reasoning_levels = match m.reasoning_levels.as_str() {
                                                "" => "none".to_string(),
                                                "none" => "low".to_string(),
                                                "low" => "medium".to_string(),
                                                "medium" => "high".to_string(),
                                                "high" => "xhigh".to_string(),
                                                _ => String::new(),
                                            };
                                        }
                                    }
                                    cx.notify();
                                },
                            )
                        })
                        .child(crate::components::icon_button_svg(
                            format!("btn-del-codex-model-{idx}"),
                            crate::icons::TRASH_SVG,
                            i.t("tool_dialog.remove_model"),
                            true,
                            &t2,
                            cx,
                            move |ws, _ev, _w, cx| {
                                if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                    d.codex_catalog_models.remove(idx);
                                    let msg = ws.i18n.t("tool_dialog.model_removed").to_string();
                                    ws.ui.toast(msg, false);
                                }
                                cx.notify();
                            },
                        ));

                    map_card = map_card.child(row_div);
                }
            }

            codex_sec = codex_sec.child(map_card);
            codex_sec.into_any_element()
        } else {
            // Model section for Claude Code / generic tools
            let mut sec = div()
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(t.sidebar_bg)
                .border_1()
                .border_color(t.card_border)
                .flex()
                .flex_col()
                .gap(px(10.0));

            // Section Header: Title & Action buttons (Quick Set & Fetch Models)
            sec = sec.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child(i.t("tool_dialog.model_mapping")),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted)
                                    .child(i.t("tool_dialog.configure_request_models_displ")),
                            )
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            // Quick Set Wand2 button
                            .child({
                                let t2 = t.clone();
                                button_with_icon_l(
                                    "btn-quick-set-roles",
                                    crate::icons::WAND_SVG,
                                    i.t("tool_dialog.quick_set"),
                                    ButtonVariant::Secondary,
                                    &t2,
                                    cx,
                                    move |ws, _ev, _w, cx| {
                                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                            let base_m = {
                                                let m0 = d.model.read(cx).text().trim().to_string();
                                                let m1 = d.sonnet_model.read(cx).text().trim().to_string();
                                                let m2 = d.opus_model.read(cx).text().trim().to_string();
                                                let m3 = d.haiku_model.read(cx).text().trim().to_string();
                                                if !m0.is_empty() { m0 }
                                                else if !m1.is_empty() { m1 }
                                                else if !m2.is_empty() { m2 }
                                                else if !m3.is_empty() { m3 }
                                                else { String::new() }
                                            };
                                            if !base_m.is_empty() {
                                                d.sonnet_model.update(cx, |inp, cx| inp.set_text_silent(&base_m, cx));
                                                d.opus_model.update(cx, |inp, cx| inp.set_text_silent(&base_m, cx));
                                                d.haiku_model.update(cx, |inp, cx| inp.set_text_silent(&base_m, cx));
                                                d.subagent_model.update(cx, |inp, cx| inp.set_text_silent(&base_m, cx));
                                                d.fable_model.update(cx, |inp, cx| inp.set_text_silent(&base_m, cx));
                                                if d.sonnet_name.read(cx).text().trim().is_empty() {
                                                    d.sonnet_name.update(cx, |inp, cx| inp.set_text_silent(&base_m, cx));
                                                }
                                                if d.opus_name.read(cx).text().trim().is_empty() {
                                                    d.opus_name.update(cx, |inp, cx| inp.set_text_silent(&base_m, cx));
                                                }
                                                if d.haiku_name.read(cx).text().trim().is_empty() {
                                                    d.haiku_name.update(cx, |inp, cx| inp.set_text_silent(&base_m, cx));
                                                }
                                                if d.fable_name.read(cx).text().trim().is_empty() {
                                                    d.fable_name.update(cx, |inp, cx| inp.set_text_silent(&base_m, cx));
                                                }
                                                let msg = ws.i18n.t("tool_dialog.model_applied_to_all").to_string();
                                                ws.ui.toast(msg, false);
                                            } else {
                                                let msg = ws.i18n.t("tool_dialog.please_enter_a_model").to_string();
                                                ws.ui.toast(msg, true);
                                            }
                                        }
                                        cx.notify();
                                    },
                                )
                            })
                            // Fetch Models button
                            .child({
                                let t2 = t.clone();
                                button_with_icon_loading_l(
                                    "btn-fetch-models-top",
                                    if has_models { crate::icons::REFRESH_SVG } else { crate::icons::DOWNLOAD_SVG },
                                    if is_fetching_models {
                                        i.t("tool_dialog.fetching")
                                    } else if has_models {
                                        i.t("tool_dialog.refresh")
                                    } else {
                                        i.t("tool_dialog.fetch_models")
                                    },
                                    ButtonVariant::Secondary,
                                    is_fetching_models,
                                    &t2,
                                    cx,
                                    |ws, _ev, _w, cx| {
                                        fetch_upstream_models_for_dialog(ws, cx);
                                    },
                                )
                            })
                    )
            );

            // Fetch Error Notice
            if let Some(err_txt) = &fetch_error {
                let t2 = t.clone();
                let dismiss_btn = crate::components::icon_button_svg(
                    "btn-dismiss-fetch-err",
                    crate::icons::X_SVG,
                    i.t("tool_dialog.close"),
                    false,
                    &t2,
                    cx,
                    |ws, _, _, cx| {
                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                            d.fetch_error = None;
                        }
                        cx.notify();
                    },
                );
                sec = sec.child(
                    crate::components::error_strip(
                        "provider-fetch-err-strip",
                        i.t("tool_dialog.fetch_models_failed"),
                        err_txt,
                        &t2,
                        cx,
                        Some(dismiss_btn),
                    )
                );
            }

            // Claude Code Role Mapping Table
            if matches!(tool, ToolId::ClaudeCode | ToolId::ClaudeDesktop) {
                // Table header
                sec = sec.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(2.0))
                        .text_size(px(11.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_secondary)
                        .child(div().w(px(80.0)).child(i.t("tool_dialog.role")))
                        .child(div().flex_1().min_w(px(0.0)).child(i.t("tool_dialog.display_name")))
                        .child(div().flex_1().min_w(px(0.0)).child(i.t("tool_dialog.request_model")))
                        .child(div().w(px(64.0)).text_center().child(i.t("tool_dialog.k_1m_mode")))
                );

                // Helper to render role row
                let render_role_row = |role_lbl: &'static str,
                                       target_key: &'static str,
                                       model_ent: gpui::Entity<TextInput>,
                                       display_name_ent: Option<gpui::Entity<TextInput>>,
                                       is_1m: bool,
                                       toggle_1m: Option<Box<dyn Fn(&mut Workspace, &mut Context<Workspace>) + 'static>>,
                                       cx: &mut Context<Workspace>| -> gpui::AnyElement {
                    let t2 = t.clone();
                    let role_badge = div()
                        .w(px(80.0))
                        .h(px(32.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .bg(t2.input_bg)
                        .border_1()
                        .border_color(t2.input_border)
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t2.text_primary)
                        .child(role_lbl);

                    let display_name_cell = match &display_name_ent {
                        Some(dn) => div().flex_1().min_w(px(0.0)).child(input_container(&t2, dn.clone())).into_any_element(),
                        None => {
                            let disabled_box = div()
                                .w_full()
                                .h(px(32.0))
                                .flex()
                                .items_center()
                                .px(px(10.0))
                                .rounded(px(6.0))
                                .bg(t2.sidebar_bg)
                                .border_1()
                                .border_color(t2.card_border)
                                .shadow_xs()
                                .cursor_not_allowed()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(t2.text_muted)
                                        .child(i.t("tool_dialog.subagent_not_in_menu"))
                                );
                            div().flex_1().min_w(px(0.0)).child(disabled_box).into_any_element()
                        }
                    };

                    let one_m_cell = match toggle_1m {
                        Some(toggle) => {
                            let entity = cx.entity().clone();
                            let toggle = std::rc::Rc::new(toggle);
                            div()
                                .w(px(64.0))
                                .h(px(32.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    gpui_kit::component::checkbox::Checkbox::new(gpui::SharedString::from(format!("role-1m-{target_key}")))
                                        .checked(is_1m)
                                        .label("1M")
                                        .on_click(move |_checked, _window, cx| {
                                             let toggle = toggle.clone();
                                            entity.update(cx, |ws, cx| {
                                                toggle(ws, cx);
                                            });
                                        })
                                )
                                .into_any_element()
                        }
                        None => div().w(px(64.0)).into_any_element(),
                    };

                    let req_model_cell = render_model_input_with_fetch(
                        target_key.to_string(),
                        model_ent,
                        display_name_ent,
                        cx,
                    );

                    div()
                        .flex()
                        .items_start()
                        .gap(px(8.0))
                        .w_full()
                        .child(role_badge)
                        .child(display_name_cell)
                        .child(req_model_cell)
                        .child(one_m_cell)
                        .into_any_element()
                };

                // Sonnet
                sec = sec.child(render_role_row(
                    "Sonnet",
                    "sonnet",
                    sonnet_model.clone(),
                    Some(sonnet_name.clone()),
                    sonnet_1m,
                    Some(Box::new(|ws, cx| {
                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                            d.sonnet_1m = !d.sonnet_1m;
                        }
                        cx.notify();
                    })),
                    cx,
                ));

                // Opus
                sec = sec.child(render_role_row(
                    "Opus",
                    "opus",
                    opus_model.clone(),
                    Some(opus_name.clone()),
                    opus_1m,
                    Some(Box::new(|ws, cx| {
                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                            d.opus_1m = !d.opus_1m;
                        }
                        cx.notify();
                    })),
                    cx,
                ));

                // Haiku
                sec = sec.child(render_role_row(
                    "Haiku",
                    "haiku",
                    haiku_model.clone(),
                    Some(haiku_name.clone()),
                    haiku_1m,
                    Some(Box::new(|ws, cx| {
                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                            d.haiku_1m = !d.haiku_1m;
                        }
                        cx.notify();
                    })),
                    cx,
                ));

                // Subagent
                sec = sec.child(render_role_row(
                    "Subagent",
                    "subagent",
                    subagent_model.clone(),
                    None,
                    subagent_1m,
                    Some(Box::new(|ws, cx| {
                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                            d.subagent_1m = !d.subagent_1m;
                        }
                        cx.notify();
                    })),
                    cx,
                ));

                // Fable
                sec = sec.child(render_role_row(
                    "Fable",
                    "fable",
                    fable_model.clone(),
                    Some(fable_name.clone()),
                    fable_1m,
                    Some(Box::new(|ws, cx| {
                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                            d.fable_1m = !d.fable_1m;
                        }
                        cx.notify();
                    })),
                    cx,
                ));

                // Divider before fallback model
                sec = sec.child(div().h(px(1.0)).bg(t.card_border).my(px(2.0)));
            }

            // Fallback / Primary Model Field
            let fallback_field = div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(field_label(i.t("tool_dialog.default_fallback_model")))
                        .child({
                            if has_models {
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.accent)
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(format!("{} {} {}", i.t("tool_dialog.fetched"), fetched_models.len(), i.t("tool_dialog.models")))
                            } else {
                                div()
                            }
                        })
                )
                .child(render_model_input_with_fetch(
                    "primary".to_string(),
                    model.clone(),
                    None,
                    cx,
                ))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted)
                        .child(i.t("tool_dialog.used_for_requests_not")),
                );

            sec = sec.child(fallback_field);

            // Codex specific fields
            if tool == ToolId::Codex {
                let reasoning_levels = [
                    ("default", i.t("tool_dialog.default")),
                    ("low", i.t("tool_dialog.low")),
                    ("medium", i.t("tool_dialog.medium")),
                    ("high", i.t("tool_dialog.high")),
                ];
                let mut r_row = div().flex().gap(px(6.0)).flex_wrap();
                for (r_val, r_lbl) in reasoning_levels {
                    let is_curr = codex_reasoning_effort == r_val;
                    let r_val2 = r_val.to_string();
                    r_row = r_row.child(button_l(
                        gpui::SharedString::from(format!("reasoning-opt-{r_val}")),
                        r_lbl,
                        if is_curr {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        &t,
                        cx,
                        move |ws, _ev, _w, cx| {
                            if let Some(dialog) = ws.ui.provider_dialog.as_mut() {
                                dialog.codex_reasoning_effort = r_val2.clone();
                            }
                            cx.notify();
                        },
                    ));
                }

                let wire_apis = [
                    ("responses", i.t("tool_dialog.responses_native")),
                    ("chat", i.t("tool_dialog.chat_compatible")),
                ];
                let mut w_row = div().flex().gap(px(6.0)).flex_wrap();
                for (w_val, w_lbl) in wire_apis {
                    let is_curr = codex_wire_api == w_val;
                    let w_val2 = w_val.to_string();
                    w_row = w_row.child(button_l(
                        gpui::SharedString::from(format!("wire-api-opt-{w_val}")),
                        w_lbl,
                        if is_curr {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        },
                        &t,
                        cx,
                        move |ws, _ev, _w, cx| {
                            if let Some(dialog) = ws.ui.provider_dialog.as_mut() {
                                dialog.codex_wire_api = w_val2.clone();
                            }
                            cx.notify();
                        },
                    ));
                }

                sec = sec
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(field_label(i.t("tool_dialog.reasoning_effort")))
                            .child(r_row),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(field_label(i.t("tool_dialog.wire_api")))
                            .child(w_row),
                    );
            }

            sec.into_any_element()
        }
    };

    // Tab bar for Provider Dialog: Connection & Models vs Network, Headers & Billing
    let tab_bar = crate::components::segmented_tab_bar(
        "modal-tab",
        vec![
            (
                crate::pages::ProviderDialogTab::Connection,
                i.t("tool_dialog.connection_models"),
            ),
            (
                crate::pages::ProviderDialogTab::Advanced,
                i.t("tool_dialog.network_billing"),
            ),
        ],
        active_tab,
        &t,
        cx,
        |ws, tab, _win, cx| {
            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                d.active_tab = tab;
            }
            cx.notify();
        },
    );

    // Advanced Tab Cards:
    // 1. User-Agent Card
    let ua_card = section_card(i.t("tool_dialog.client_user_agent"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(field_label(i.t("tool_dialog.custom_user_agent_for")))
                .child(input_container(&t, custom_user_agent.clone()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(t.text_secondary)
                                .child(i.t("tool_dialog.quick_presets")),
                        )
                        .child(button_l(
                            "ua-pill-claude",
                            i.t("tool_dialog.claude_code_official"),
                            ButtonVariant::Secondary,
                            &t,
                            cx,
                            |ws, _ev, _w, cx| {
                                if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                    d.custom_user_agent.update(cx, |inp, cx| {
                                        inp.set_text_silent("claude-cli/2.1.322 (external, cli)", cx);
                                    });
                                    let has_ver = d.custom_headers_list.iter().any(|h| {
                                        h.key.read(cx).text().trim().eq_ignore_ascii_case("anthropic-version")
                                    });
                                    if !has_ver {
                                        let key = cx.new(|cx| {
                                            let mut inp = TextInput::new("Header 名称", cx);
                                            inp.set_text_silent("anthropic-version", cx);
                                            inp
                                        });
                                        let value = cx.new(|cx| {
                                            let mut inp = TextInput::new("Header 对应值", cx);
                                            inp.set_text_silent("2023-06-01", cx);
                                            inp
                                        });
                                        d.custom_headers_list.push(crate::pages::CustomHeaderDraft { key, value });
                                    }
                                }
                                cx.notify();
                            },
                        ))
                        .child(button_l(
                            "ua-pill-codex",
                            i.t("tool_dialog.codex_official"),
                            ButtonVariant::Secondary,
                            &t,
                            cx,
                            |ws, _ev, _w, cx| {
                                if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                    d.custom_user_agent.update(cx, |inp, cx| {
                                        inp.set_text_silent("codex_exec/0.167.0 (Linux; x86_64) (codex_exec; 0.167.0)", cx);
                                    });
                                    let has_orig = d.custom_headers_list.iter().any(|h| {
                                        h.key.read(cx).text().trim().eq_ignore_ascii_case("originator")
                                    });
                                    if !has_orig {
                                        let key = cx.new(|cx| {
                                            let mut inp = TextInput::new("Header 名称", cx);
                                            inp.set_text_silent("originator", cx);
                                            inp
                                        });
                                        let value = cx.new(|cx| {
                                            let mut inp = TextInput::new("Header 对应值", cx);
                                            inp.set_text_silent("codex_exec", cx);
                                            inp
                                        });
                                        d.custom_headers_list.push(crate::pages::CustomHeaderDraft { key, value });
                                    }
                                }
                                cx.notify();
                            },
                        ))
                        .child(button_l(
                            "ua-pill-kilo",
                            "Kilo-Code",
                            ButtonVariant::Secondary,
                            &t,
                            cx,
                            |ws, _ev, _w, cx| {
                                if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                    d.custom_user_agent.update(cx, |inp, cx| {
                                        inp.set_text_silent("Kilo-Code/1.0", cx);
                                    });
                                }
                                cx.notify();
                            },
                        ))
                        .child(button_l(
                            "ua-pill-clear",
                            i.t("tool_dialog.clear"),
                            ButtonVariant::Secondary,
                            &t,
                            cx,
                            |ws, _ev, _w, cx| {
                                if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                    d.custom_user_agent.update(cx, |inp, cx| {
                                        inp.set_text_silent("", cx);
                                    });
                                }
                                cx.notify();
                            },
                        )),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted)
                        .child(i.t("tool_dialog.tip_some_third_party")),
                ),
        );

    // 2. Custom HTTP Headers Card
    let headers_card = {
        let t2 = t.clone();
        let mut card = div()
            .p(px(12.0))
            .rounded(px(8.0))
            .bg(t.sidebar_bg)
            .border_1()
            .border_color(t.card_border)
            .flex()
            .flex_col()
            .gap(px(10.0));

        card = card.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.text_primary)
                                .child(i.t("tool_dialog.custom_http_headers")),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(t.accent_subtle)
                                .text_size(px(10.5))
                                .text_color(t.accent)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(format!("{} {}", custom_headers_list.len(), i.t("tool_dialog.items"))),
                        ),
                )
                .child(
                    button_with_icon_l(
                        "btn-add-custom-header",
                        crate::icons::PLUS_SVG,
                        i.t("tool_dialog.add_header"),
                        ButtonVariant::Secondary,
                        &t2,
                        cx,
                        |ws, _ev, _w, cx| {
                            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                let key = cx.new(|cx| TextInput::new("Header 名称 (如 X-Title)", cx));
                                let value = cx.new(|cx| TextInput::new("Header 对应值", cx));
                                d.custom_headers_list.push(crate::pages::CustomHeaderDraft { key, value });
                            }
                            cx.notify();
                        },
                    ),
                ),
        );

        if custom_headers_list.is_empty() {
            card = card.child(
                div()
                    .py(px(10.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .bg(t2.card_bg)
                    .border_1()
                    .border_color(t2.card_border)
                    .text_size(px(11.5))
                    .text_color(t2.text_muted)
                    .child(i.t("tool_dialog.no_custom_headers_configured")),
            );
        } else {
            let mut list_col = div().flex().flex_col().gap(px(6.0));
            for (idx, draft) in custom_headers_list.iter().enumerate() {
                let t3 = t2.clone();
                let k_inp = draft.key.clone();
                let v_inp = draft.value.clone();
                let row = div()
                    .id(gpui::SharedString::from(format!("header-row-{idx}")))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .w(px(240.0))
                            .flex_shrink_0()
                            .child(input_container(&t3, k_inp)),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(t3.text_muted)
                            .child(":"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(input_container(&t3, v_inp)),
                    )
                    .child(
                        crate::components::icon_button_svg(
                            format!("del-header-{idx}"),
                            crate::icons::TRASH_SVG,
                            i.t("tool_dialog.delete"),
                            false,
                            &t3,
                            cx,
                            move |ws, _ev, _w, cx| {
                                if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                    if idx < d.custom_headers_list.len() {
                                        d.custom_headers_list.remove(idx);
                                    }
                                }
                                cx.notify();
                            },
                        ),
                    );
                list_col = list_col.child(row);
            }
            card = card.child(list_col);
        }

        let quick_chips = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .flex_wrap()
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(t2.text_secondary)
                    .child(i.t("tool_dialog.quick_header_presets")),
            )
            .child(button_l(
                "hdr-pill-referer",
                "+ HTTP-Referer",
                ButtonVariant::Secondary,
                &t2,
                cx,
                |ws, _ev, _w, cx| {
                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                        let key = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 名称", cx);
                            inp.set_text_silent("HTTP-Referer", cx);
                            inp
                        });
                        let value = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 对应值", cx);
                            inp.set_text_silent("https://github.com/aitoolplus", cx);
                            inp
                        });
                        d.custom_headers_list.push(crate::pages::CustomHeaderDraft { key, value });
                    }
                    cx.notify();
                },
            ))
            .child(button_l(
                "hdr-pill-title",
                "+ X-Title",
                ButtonVariant::Secondary,
                &t2,
                cx,
                |ws, _ev, _w, cx| {
                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                        let key = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 名称", cx);
                            inp.set_text_silent("X-Title", cx);
                            inp
                        });
                        let value = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 对应值", cx);
                            inp.set_text_silent("AIToolPlus", cx);
                            inp
                        });
                        d.custom_headers_list.push(crate::pages::CustomHeaderDraft { key, value });
                    }
                    cx.notify();
                },
            ))
            .child(button_l(
                "hdr-pill-originator",
                "+ originator: codex_exec",
                ButtonVariant::Secondary,
                &t2,
                cx,
                |ws, _ev, _w, cx| {
                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                        let key = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 名称", cx);
                            inp.set_text_silent("originator", cx);
                            inp
                        });
                        let value = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 对应值", cx);
                            inp.set_text_silent("codex_exec", cx);
                            inp
                        });
                        d.custom_headers_list.push(crate::pages::CustomHeaderDraft { key, value });
                    }
                    cx.notify();
                },
            ))
            .child(button_l(
                "hdr-pill-anthropic-version",
                "+ anthropic-version",
                ButtonVariant::Secondary,
                &t2,
                cx,
                |ws, _ev, _w, cx| {
                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                        let key = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 名称", cx);
                            inp.set_text_silent("anthropic-version", cx);
                            inp
                        });
                        let value = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 对应值", cx);
                            inp.set_text_silent("2023-06-01", cx);
                            inp
                        });
                        d.custom_headers_list.push(crate::pages::CustomHeaderDraft { key, value });
                    }
                    cx.notify();
                },
            ));

        card = card.child(quick_chips).child(
            div()
                .text_size(px(11.0))
                .text_color(t2.text_muted)
                .child(i.t("tool_dialog.note_automatically_written_to")),
        );

        card
    };

    // 3. Billing & Cost Multiplier Card
    let billing_card = {
        let t2 = t.clone();
        let mut card = div()
            .p(px(12.0))
            .rounded(px(8.0))
            .bg(t.sidebar_bg)
            .border_1()
            .border_color(t.card_border)
            .flex()
            .flex_col()
            .gap(px(10.0));

        card = card.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.text_primary)
                                .child(i.t("tool_dialog.billing_multiplier")),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(t.text_muted)
                                .child(i.t("tool_dialog.compatible_with_cc_switch")),
                        ),
                )
                .child(
                    crate::components::toggle(
                        "prov-billing-toggle",
                        billing_enabled,
                        &t2,
                        cx,
                        move |ws, _ev, _w, cx| {
                            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                d.billing_enabled = !d.billing_enabled;
                            }
                            cx.notify();
                        },
                    ),
                ),
        );

        if !billing_enabled {
            card = card.child(
                div()
                    .py(px(8.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .bg(t2.card_bg)
                    .border_1()
                    .border_color(t2.card_border)
                    .text_size(px(11.5))
                    .text_color(t2.text_muted)
                    .child(i.t("tool_dialog.billing_is_disabled_using")),
            );
        } else {
            let mut form_col = div().flex().flex_col().gap(px(10.0));

            let multiplier_row = div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(field_label(i.t("tool_dialog.cost_multiplier")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(180.0))
                                .child(input_container(&t2, cost_multiplier.clone())),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .flex_wrap()
                                .child(button_l(
                                    "mul-pill-10",
                                    i.t("tool_dialog.k_1_0_standard"),
                                    ButtonVariant::Secondary,
                                    &t2,
                                    cx,
                                    |ws, _ev, _w, cx| {
                                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                            d.cost_multiplier.update(cx, |inp, cx| inp.set_text_silent("1.0", cx));
                                        }
                                        cx.notify();
                                    },
                                ))
                                .child(button_l(
                                    "mul-pill-07",
                                    i.t("tool_dialog.k_0_7_30_off"),
                                    ButtonVariant::Secondary,
                                    &t2,
                                    cx,
                                    |ws, _ev, _w, cx| {
                                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                            d.cost_multiplier.update(cx, |inp, cx| inp.set_text_silent("0.7", cx));
                                        }
                                        cx.notify();
                                    },
                                ))
                                .child(button_l(
                                    "mul-pill-15",
                                    i.t("tool_dialog.k_1_5_proxy"),
                                    ButtonVariant::Secondary,
                                    &t2,
                                    cx,
                                    |ws, _ev, _w, cx| {
                                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                            d.cost_multiplier.update(cx, |inp, cx| inp.set_text_silent("1.5", cx));
                                        }
                                        cx.notify();
                                    },
                                ))
                                .child(button_l(
                                    "mul-pill-20",
                                    i.t("tool_dialog.k_2_0_double"),
                                    ButtonVariant::Secondary,
                                    &t2,
                                    cx,
                                    |ws, _ev, _w, cx| {
                                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                            d.cost_multiplier.update(cx, |inp, cx| inp.set_text_silent("2.0", cx));
                                        }
                                        cx.notify();
                                    },
                                )),
                        ),
                );

            let sources = [
                ("inherit", i.t("tool_dialog.inherit_global")),
                ("request", i.t("tool_dialog.by_request_model")),
                ("response", i.t("tool_dialog.by_response_model")),
            ];
            let mut src_row = div().flex().gap(px(6.0)).flex_wrap();
            for (val, label) in sources {
                let is_sel = pricing_model_source == val;
                let val_str = val.to_string();
                src_row = src_row.child(button_l(
                    gpui::SharedString::from(format!("pms-btn-{val}")),
                    label,
                    if is_sel { ButtonVariant::Primary } else { ButtonVariant::Secondary },
                    &t2,
                    cx,
                    move |ws, _ev, _w, cx| {
                        if let Some(d) = ws.ui.provider_dialog.as_mut() {
                            d.pricing_model_source = val_str.clone();
                        }
                        cx.notify();
                    },
                ));
            }

            let src_hint = match pricing_model_source.as_str() {
                "request" => i.t("tool_dialog.calculates_cost_using_requeste"),
                "response" => i.t("tool_dialog.calculates_cost_using_response"),
                _ => i.t("tool_dialog.follows_global_default_billing"),
            };

            let pricing_source_sec = div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(field_label(i.t("tool_dialog.pricing_model_source")))
                .child(src_row)
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t2.text_muted)
                        .child(src_hint),
                );

            form_col = form_col.child(multiplier_row).child(pricing_source_sec);
            card = card.child(form_col);
        }

        card
    };

    // 4. Model Rewrites Card
    let rewrites_card = {
        let t2 = t.clone();
        let mut card = div()
            .p(px(12.0))
            .rounded(px(8.0))
            .bg(t.sidebar_bg)
            .border_1()
            .border_color(t.card_border)
            .flex()
            .flex_col()
            .gap(px(10.0));

        card = card.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.text_primary)
                                .child(i.t("tool_dialog.model_rewrites")),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(t.accent_subtle)
                                .text_size(px(10.5))
                                .text_color(t.accent)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(format!("{} {}", model_rewrites.len(), i.t("tool_dialog.rules"))),
                        ),
                )
                .child(
                    button_with_icon_l(
                        "btn-add-model-rewrite",
                        crate::icons::PLUS_SVG,
                        i.t("tool_dialog.add_rewrite_rule"),
                        ButtonVariant::Secondary,
                        &t2,
                        cx,
                        |ws, _ev, _w, cx| {
                            if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                let from = cx.new(|cx| TextInput::new("请求模型 (From，如 haiku)", cx));
                                let to = cx.new(|cx| TextInput::new("重定向至 (To，如 deepseek-chat)", cx));
                                d.model_rewrites.push(crate::pages::ModelRewriteDraft { from, to });
                            }
                            cx.notify();
                        },
                    ),
                ),
        );

        if model_rewrites.is_empty() {
            card = card.child(
                div()
                    .py(px(10.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .bg(t2.card_bg)
                    .border_1()
                    .border_color(t2.card_border)
                    .text_size(px(11.5))
                    .text_color(t2.text_muted)
                    .child(i.t("tool_dialog.no_model_rewrites_configured")),
            );
        } else {
            let mut list_col = div().flex().flex_col().gap(px(6.0));
            for (idx, draft) in model_rewrites.iter().enumerate() {
                let t3 = t2.clone();
                let from_inp = draft.from.clone();
                let to_inp = draft.to.clone();
                let row = div()
                    .id(gpui::SharedString::from(format!("rewrite-row-{idx}")))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(input_container(&t3, from_inp)),
                    )
                    .child(
                        div()
                            .px(px(4.0))
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(t3.accent)
                            .child("➔"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(input_container(&t3, to_inp)),
                    )
                    .child(
                        crate::components::icon_button_svg(
                            format!("del-rewrite-{idx}"),
                            crate::icons::TRASH_SVG,
                            i.t("tool_dialog.delete"),
                            false,
                            &t3,
                            cx,
                            move |ws, _ev, _w, cx| {
                                if let Some(d) = ws.ui.provider_dialog.as_mut() {
                                    if idx < d.model_rewrites.len() {
                                        d.model_rewrites.remove(idx);
                                    }
                                }
                                cx.notify();
                            },
                        ),
                    );
                list_col = list_col.child(row);
            }
            card = card.child(list_col);
        }

        card = card.child(
            div()
                .text_size(px(11.0))
                .text_color(t2.text_muted)
                .child(i.t("tool_dialog.e_g_map_claude")),
        );

        card
    };

    // 5. Raw Config Card
    let raw_card = section_card(i.t("tool_dialog.raw_config_json_toml"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(field_label(i.t("tool_dialog.underlying_config_merged_with")))
                .child(textarea_container(&t, settings.clone())),
        );

    // Scrollable Form Container with Active Tab View
    let mut scrollable_form = div()
        .id("provider-dialog-scroll-container")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .pr(px(6.0))
        .flex()
        .flex_col()
        .gap(px(12.0));

    match active_tab {
        crate::pages::ProviderDialogTab::Connection => {
            scrollable_form = scrollable_form
                .child(preset_bar)
                .child(basic_section)
                .child(connection_section)
                .child(model_section);
        }
        crate::pages::ProviderDialogTab::Advanced => {
            scrollable_form = scrollable_form
                .child(ua_card)
                .child(headers_card)
                .child(billing_card)
                .child(rewrites_card)
                .child(raw_card);
        }
    }

    // Fixed Footer Bar
    let dialog_clone = ws.ui.provider_dialog.clone();
    let footer_bar = div()
        .pt(px(12.0))
        .border_t_1()
        .border_color(t.card_border)
        .bg(t.card_bg)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(11.5))
                .text_color(t.text_muted)
                .child(if let Some(p_idx) = preset_index {
                    let p_name = presets.get(p_idx).map(|p| p.name).unwrap_or("");
                    format!("{} {}", i.t("tool_dialog.selected_preset"), p_name)
                } else {
                    "".to_string()
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(button_l(
                    "prov-cancel-btn",
                    i.t("tool_dialog.cancel"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    |ws, _ev, _w, cx| {
                        ws.ui.provider_dialog = None;
                        cx.notify();
                    },
                ))
                .child(button_with_icon_l(
                    "prov-save-btn",
                    crate::icons::CHECK_SVG,
                    i.t("tool_dialog.save_configuration"),
                    ButtonVariant::Primary,
                    &t,
                    cx,
                    move |ws, _ev, _w, cx| {
                        if let Some(dialog) = dialog_clone.clone() {
                            save_provider(dialog, ws, cx);
                        }
                    },
                )),
        );

    let content = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .gap(px(10.0))
        .child(tab_bar)
        .child(scrollable_form)
        .child(footer_bar);

    modal_scaffold_custom(
        &t,
        &title,
        px(780.0),
        content.into_any_element(),
        cx,
        |ws, _, _, cx| {
            ws.ui.provider_dialog = None;
            cx.notify();
        },
    )
}

pub struct ProviderFormData<'a> {
    pub tool: ToolId,
    pub name: &'a str,
    pub category: &'a str,
    pub base_url: &'a str,
    pub api_key: &'a str,
    pub api_format: &'a str,
    pub model: &'a str,
    pub sonnet_model: &'a str,
    pub sonnet_name: &'a str,
    pub opus_model: &'a str,
    pub opus_name: &'a str,
    pub haiku_model: &'a str,
    pub haiku_name: &'a str,
    pub fable_model: &'a str,
    pub fable_name: &'a str,
    pub subagent_model: &'a str,
    pub sonnet_1m: bool,
    pub opus_1m: bool,
    pub haiku_1m: bool,
    pub fable_1m: bool,
    pub subagent_1m: bool,
    pub pi_provider_key: &'a str,
    pub pi_api_format: &'a str,
    pub pi_models: &'a [Value],
    pub codex_wire_api: &'a str,
    pub codex_reasoning_effort: &'a str,
    pub codex_catalog_models: &'a [Value],
    pub custom_user_agent: &'a str,
    pub custom_headers: &'a str,
    pub headers_map: &'a [(String, String)],
    pub raw_settings_json: &'a str,
}

pub(super) fn build_provider_settings(form: &ProviderFormData<'_>) -> Result<String, String> {
    let ProviderFormData {
        tool,
        name,
        category,
        base_url,
        api_key,
        api_format,
        model,
        sonnet_model,
        sonnet_name,
        opus_model,
        opus_name,
        haiku_model,
        haiku_name,
        fable_model,
        fable_name,
        subagent_model,
        sonnet_1m,
        opus_1m,
        haiku_1m,
        fable_1m,
        subagent_1m,
        pi_provider_key,
        pi_api_format,
        pi_models,
        codex_wire_api,
        codex_reasoning_effort,
        codex_catalog_models,
        custom_user_agent,
        custom_headers,
        headers_map,
        raw_settings_json,
    } = *form;

    if category == "official" {
        let mut val: Value = serde_json::from_str(raw_settings_json)
            .unwrap_or_else(|_| serde_json::json!({ "env": {} }));
        if let Some(env) = val.get_mut("env").and_then(Value::as_object_mut) {
            if !model.trim().is_empty() {
                env.insert("ANTHROPIC_MODEL".into(), Value::String(model.trim().into()));
            }
            env.remove("ANTHROPIC_AUTH_TOKEN");
            env.remove("ANTHROPIC_API_KEY");
            env.remove("ANTHROPIC_BASE_URL");
        }
        return Ok(serde_json::to_string_pretty(&val).unwrap_or_default());
    }

    match tool {
        ToolId::ClaudeCode | ToolId::ClaudeDesktop => {
            let mut val: Value = serde_json::from_str(raw_settings_json)
                .unwrap_or_else(|_| serde_json::json!({ "env": {} }));
            if !val.is_object() {
                val = serde_json::json!({ "env": {} });
            }
            if tool == ToolId::ClaudeDesktop {
                if let Some(obj) = val.as_object_mut() {
                    if !base_url.trim().is_empty() {
                        obj.insert("inferenceGatewayBaseUrl".into(), Value::String(base_url.trim().into()));
                    }
                    if !model.trim().is_empty() {
                        obj.insert("inferenceModels".into(), Value::Array(vec![Value::String(model.trim().into())]));
                    }
                }
            }
            if val.get("env").is_none() {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("env".into(), serde_json::json!({}));
                }
            }
            if let Some(env) = val.get_mut("env").and_then(Value::as_object_mut) {
                if !base_url.trim().is_empty() {
                    env.insert("ANTHROPIC_BASE_URL".into(), Value::String(base_url.trim().into()));
                } else {
                    env.remove("ANTHROPIC_BASE_URL");
                }

                if !api_key.trim().is_empty() {
                    env.insert("ANTHROPIC_AUTH_TOKEN".into(), Value::String(api_key.trim().into()));
                } else {
                    env.remove("ANTHROPIC_AUTH_TOKEN");
                }

                if !model.trim().is_empty() {
                    env.insert("ANTHROPIC_MODEL".into(), Value::String(model.trim().into()));
                } else {
                    env.remove("ANTHROPIC_MODEL");
                }

                if !sonnet_model.trim().is_empty() {
                    let m = if sonnet_1m {
                        format!("{}[1M]", sonnet_model.trim())
                    } else {
                        sonnet_model.trim().to_string()
                    };
                    env.insert("ANTHROPIC_DEFAULT_SONNET_MODEL".into(), Value::String(m));
                } else {
                    env.remove("ANTHROPIC_DEFAULT_SONNET_MODEL");
                }
                if !sonnet_name.trim().is_empty() {
                    env.insert("ANTHROPIC_DEFAULT_SONNET_MODEL_NAME".into(), Value::String(sonnet_name.trim().into()));
                } else {
                    env.remove("ANTHROPIC_DEFAULT_SONNET_MODEL_NAME");
                }

                if !opus_model.trim().is_empty() {
                    let m = if opus_1m {
                        format!("{}[1M]", opus_model.trim())
                    } else {
                        opus_model.trim().to_string()
                    };
                    env.insert("ANTHROPIC_DEFAULT_OPUS_MODEL".into(), Value::String(m));
                } else {
                    env.remove("ANTHROPIC_DEFAULT_OPUS_MODEL");
                }
                if !opus_name.trim().is_empty() {
                    env.insert("ANTHROPIC_DEFAULT_OPUS_MODEL_NAME".into(), Value::String(opus_name.trim().into()));
                } else {
                    env.remove("ANTHROPIC_DEFAULT_OPUS_MODEL_NAME");
                }

                if !haiku_model.trim().is_empty() {
                    let m = if haiku_1m {
                        format!("{}[1M]", haiku_model.trim())
                    } else {
                        haiku_model.trim().to_string()
                    };
                    env.insert("ANTHROPIC_DEFAULT_HAIKU_MODEL".into(), Value::String(m));
                } else {
                    env.remove("ANTHROPIC_DEFAULT_HAIKU_MODEL");
                }
                if !haiku_name.trim().is_empty() {
                    env.insert("ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME".into(), Value::String(haiku_name.trim().into()));
                } else {
                    env.remove("ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME");
                }

                if !fable_model.trim().is_empty() {
                    let m = if fable_1m {
                        format!("{}[1M]", fable_model.trim())
                    } else {
                        fable_model.trim().to_string()
                    };
                    env.insert("ANTHROPIC_DEFAULT_FABLE_MODEL".into(), Value::String(m));
                } else {
                    env.remove("ANTHROPIC_DEFAULT_FABLE_MODEL");
                }
                if !fable_name.trim().is_empty() {
                    env.insert("ANTHROPIC_DEFAULT_FABLE_MODEL_NAME".into(), Value::String(fable_name.trim().into()));
                } else {
                    env.remove("ANTHROPIC_DEFAULT_FABLE_MODEL_NAME");
                }

                if !subagent_model.trim().is_empty() {
                    let m = if subagent_1m {
                        format!("{}[1M]", subagent_model.trim())
                    } else {
                        subagent_model.trim().to_string()
                    };
                    env.insert("CLAUDE_CODE_SUBAGENT_MODEL".into(), Value::String(m));
                } else {
                    env.remove("CLAUDE_CODE_SUBAGENT_MODEL");
                }

                if api_format != "anthropic" && !api_format.trim().is_empty() {
                    env.insert("API_FORMAT".into(), Value::String(api_format.trim().into()));
                } else {
                    env.remove("API_FORMAT");
                }

                if !custom_user_agent.trim().is_empty() {
                    env.insert("USER_AGENT".into(), Value::String(custom_user_agent.trim().into()));
                    env.insert("ANTHROPIC_USER_AGENT".into(), Value::String(custom_user_agent.trim().into()));
                } else {
                    env.remove("USER_AGENT");
                    env.remove("ANTHROPIC_USER_AGENT");
                }

                if !custom_headers.trim().is_empty() {
                    env.insert("CUSTOM_HEADERS".into(), Value::String(custom_headers.trim().into()));
                    env.insert("ANTHROPIC_CUSTOM_HEADERS".into(), Value::String(custom_headers.trim().into()));
                } else {
                    env.remove("CUSTOM_HEADERS");
                    env.remove("ANTHROPIC_CUSTOM_HEADERS");
                }
            }
            Ok(serde_json::to_string_pretty(&val).unwrap_or_default())
        }
        ToolId::Codex => {
            let val: Value = serde_json::from_str(raw_settings_json).unwrap_or_else(|_| serde_json::json!({}));
            let existing_toml = val
                .get("config")
                .or_else(|| val.get("toml"))
                .and_then(Value::as_str)
                .unwrap_or(raw_settings_json);
            let mut doc = existing_toml.parse::<toml_edit::DocumentMut>().unwrap_or_default();

            let effective_model = if !model.trim().is_empty() {
                model.trim().to_string()
            } else if let Some(first_cat) = codex_catalog_models.first().and_then(|v| v.get("model")).and_then(Value::as_str) {
                first_cat.to_string()
            } else {
                String::new()
            };

            if !effective_model.is_empty() {
                doc.insert("model", toml_edit::value(effective_model));
            }
            if codex_reasoning_effort != "default" && !codex_reasoning_effort.trim().is_empty() {
                doc.insert("model_reasoning_effort", toml_edit::value(codex_reasoning_effort.trim()));
            }
            let wire = if !codex_wire_api.trim().is_empty() {
                codex_wire_api.trim()
            } else {
                "responses"
            };

            let target_provider_key = doc
                .get("model_provider")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "openai")
                .map(String::from)
                .or_else(|| {
                    doc.get("model_providers")
                        .and_then(|v| v.as_table())
                        .and_then(|tbl| {
                            tbl.iter()
                                .map(|(k, _)| k.to_string())
                                .find(|k| k != "openai")
                        })
                })
                .unwrap_or_else(|| "custom".to_string());

            let display_name = if !name.trim().is_empty() {
                name.trim().to_string()
            } else {
                target_provider_key.clone()
            };

            if !base_url.trim().is_empty() || !api_key.trim().is_empty() {
                let mp = doc.entry("model_providers").or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
                if let Some(mp_tbl) = mp.as_table_mut() {
                    let custom_p = mp_tbl.entry(&target_provider_key).or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
                    if let Some(cp_tbl) = custom_p.as_table_mut() {
                        if cp_tbl
                            .get("name")
                            .and_then(|v| v.as_str())
                            .is_none_or(|s| s.trim().is_empty())
                        {
                            cp_tbl.insert("name", toml_edit::value(display_name));
                        }
                        if !base_url.trim().is_empty() {
                            cp_tbl.insert("base_url", toml_edit::value(base_url.trim()));
                        }
                        if !api_key.trim().is_empty() {
                            cp_tbl.insert("experimental_bearer_token", toml_edit::value(api_key.trim()));
                            cp_tbl.remove("api_key");
                        }
                        cp_tbl.insert("wire_api", toml_edit::value(wire));
                    }
                }
                doc.insert("model_provider", toml_edit::value(target_provider_key));
            } else if let Some(mp_tbl) = doc.get_mut("model_providers").and_then(|v| v.as_table_mut()) {
                for (k, item) in mp_tbl.iter_mut() {
                    let key_name = k.to_string();
                    if let Some(tbl) = item.as_table_mut() {
                        if tbl
                            .get("name")
                            .and_then(|v| v.as_str())
                            .is_none_or(|s| s.trim().is_empty())
                        {
                            let fallback = if !name.trim().is_empty() {
                                name.trim()
                            } else {
                                key_name.as_str()
                            };
                            tbl.insert("name", toml_edit::value(fallback));
                        }
                    }
                }
            }
            let toml_str = doc.to_string();

            let mut auth_obj = val.get("auth").and_then(Value::as_object).cloned().unwrap_or_default();
            if !api_key.trim().is_empty() {
                auth_obj.insert("OPENAI_API_KEY".into(), Value::String(api_key.trim().into()));
            }

            let mut out = serde_json::Map::new();
            out.insert("auth".into(), Value::Object(auth_obj));
            out.insert("config".into(), Value::String(toml_str.clone()));
            out.insert("toml".into(), Value::String(toml_str));
            if !codex_catalog_models.is_empty() {
                out.insert(
                    "modelCatalog".into(),
                    serde_json::json!({
                        "models": codex_catalog_models
                    }),
                );
            }
            Ok(serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_default())
        }
        ToolId::GeminiCli => {
            let mut val: Value = serde_json::from_str(raw_settings_json).unwrap_or_else(|_| serde_json::json!({ "env": {} }));
            if !val.is_object() {
                val = serde_json::json!({ "env": {} });
            }
            if val.get("env").and_then(Value::as_object).is_none() {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("env".into(), serde_json::json!({}));
                }
            }
            if let Some(env) = val.get_mut("env").and_then(Value::as_object_mut) {
                if !api_key.trim().is_empty() {
                    env.insert("GEMINI_API_KEY".into(), Value::String(api_key.trim().into()));
                }
                if !base_url.trim().is_empty() {
                    env.insert("GOOGLE_GEMINI_BASE_URL".into(), Value::String(base_url.trim().into()));
                }
                if !model.trim().is_empty() {
                    env.insert("GEMINI_MODEL".into(), Value::String(model.trim().into()));
                }
            }
            Ok(serde_json::to_string_pretty(&val).unwrap_or_default())
        }
        ToolId::Pi | ToolId::OhMyPi => {
            let mut val: Value = serde_json::from_str(raw_settings_json).unwrap_or_else(|_| serde_json::json!({}));
            if !val.is_object() {
                val = serde_json::json!({});
            }
            if let Some(obj) = val.as_object_mut() {
                if !name.trim().is_empty() {
                    obj.insert("name".into(), Value::String(name.trim().into()));
                } else {
                    obj.remove("name");
                }
                if !base_url.trim().is_empty() {
                    obj.insert("baseUrl".into(), Value::String(base_url.trim().into()));
                } else {
                    obj.remove("baseUrl");
                }
                if !api_key.trim().is_empty() {
                    obj.insert("apiKey".into(), Value::String(api_key.trim().into()));
                } else {
                    obj.remove("apiKey");
                }
                if !pi_api_format.trim().is_empty() {
                    obj.insert("api".into(), Value::String(pi_api_format.trim().into()));
                }
                if !pi_provider_key.trim().is_empty() {
                    obj.insert("_providerKey".into(), Value::String(pi_provider_key.trim().into()));
                }
                obj.insert("models".into(), Value::Array(pi_models.to_vec()));
                let mut h_obj = serde_json::Map::new();
                if !custom_user_agent.trim().is_empty() {
                    h_obj.insert("User-Agent".into(), Value::String(custom_user_agent.trim().into()));
                }
                for (k, v) in headers_map {
                    if !k.trim().is_empty() && !v.trim().is_empty() {
                        h_obj.insert(k.trim().into(), Value::String(v.trim().into()));
                    }
                }
                if !h_obj.is_empty() {
                    obj.insert("headers".into(), Value::Object(h_obj));
                } else {
                    obj.remove("headers");
                }
            }
            Ok(serde_json::to_string_pretty(&val).unwrap_or_default())
        }
        ToolId::OpenCode => {
            let mut val: Value = serde_json::from_str(raw_settings_json).unwrap_or_else(|_| serde_json::json!({}));
            if !val.is_object() {
                val = serde_json::json!({});
            }
            if let Some(obj) = val.as_object_mut() {
                if !obj.contains_key("npm") {
                    obj.insert("npm".into(), Value::String("@ai-sdk/openai-compatible".into()));
                }
                if !base_url.trim().is_empty() {
                    obj.insert("baseUrl".into(), Value::String(base_url.trim().into()));
                    let options = obj.entry("options").or_insert_with(|| serde_json::json!({}));
                    if let Some(opt_obj) = options.as_object_mut() {
                        opt_obj.insert("baseURL".into(), Value::String(base_url.trim().into()));
                    }
                }
                if !api_key.trim().is_empty() {
                    obj.insert("apiKey".into(), Value::String(api_key.trim().into()));
                    let options = obj.entry("options").or_insert_with(|| serde_json::json!({}));
                    if let Some(opt_obj) = options.as_object_mut() {
                        opt_obj.insert("apiKey".into(), Value::String(api_key.trim().into()));
                    }
                }
                if !model.trim().is_empty() {
                    obj.insert("model".into(), Value::String(model.trim().into()));
                }
            }
            Ok(serde_json::to_string_pretty(&val).unwrap_or_default())
        }
        ToolId::OpenClaw => {
            let mut val: Value = serde_json::from_str(raw_settings_json).unwrap_or_else(|_| serde_json::json!({}));
            if !val.is_object() {
                val = serde_json::json!({});
            }
            if let Some(obj) = val.as_object_mut() {
                if !base_url.trim().is_empty() {
                    obj.insert("baseUrl".into(), Value::String(base_url.trim().into()));
                }
                if !api_key.trim().is_empty() {
                    obj.insert("apiKey".into(), Value::String(api_key.trim().into()));
                }
                if !model.trim().is_empty() {
                    obj.insert("model".into(), Value::String(model.trim().into()));
                }
            }
            Ok(serde_json::to_string_pretty(&val).unwrap_or_default())
        }
        ToolId::Hermes => {
            let mut val: Value = serde_json::from_str(raw_settings_json).unwrap_or_else(|_| serde_json::json!({}));
            if !val.is_object() {
                val = serde_json::json!({});
            }
            if let Some(obj) = val.as_object_mut() {
                if !name.trim().is_empty() {
                    obj.insert("name".into(), Value::String(name.trim().into()));
                }
                if !base_url.trim().is_empty() {
                    obj.insert("base_url".into(), Value::String(base_url.trim().into()));
                }
                if !api_key.trim().is_empty() {
                    obj.insert("api_key".into(), Value::String(api_key.trim().into()));
                }
                if !model.trim().is_empty() {
                    obj.insert("model".into(), Value::String(model.trim().into()));
                }
            }
            Ok(serde_json::to_string_pretty(&val).unwrap_or_default())
        }
        ToolId::Grok => {
            let val: Value = serde_json::from_str(raw_settings_json).unwrap_or_else(|_| serde_json::json!({}));
            let existing_toml = val
                .get("config")
                .or_else(|| val.get("toml"))
                .and_then(Value::as_str)
                .unwrap_or(raw_settings_json);
            let mut doc = existing_toml.parse::<toml_edit::DocumentMut>().unwrap_or_default();
            let active_key = doc
                .get("models")
                .and_then(|v| v.as_table())
                .and_then(|t| t.get("default"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .or_else(|| {
                    doc.get("model")
                        .and_then(|v| v.as_table())
                        .and_then(|t| t.iter().next().map(|(k, _)| k.to_string()))
                })
                .unwrap_or_else(|| "custom".to_string());

            let models_tbl = doc.entry("models").or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
            if let Some(mt) = models_tbl.as_table_mut() {
                mt.insert("default", toml_edit::value(active_key.as_str()));
            }

            let m_tbl = doc.entry("model").or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
            if let Some(mt) = m_tbl.as_table_mut() {
                let entry = mt.entry(&active_key).or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
                if let Some(ct) = entry.as_table_mut() {
                    if !name.trim().is_empty() {
                        ct.insert("name", toml_edit::value(name.trim()));
                    } else if ct.get("name").is_none() {
                        ct.insert("name", toml_edit::value(active_key.as_str()));
                    }
                    if !model.trim().is_empty() {
                        ct.insert("model", toml_edit::value(model.trim()));
                    }
                    if !base_url.trim().is_empty() {
                        ct.insert("base_url", toml_edit::value(base_url.trim()));
                    }
                    if !api_key.trim().is_empty() {
                        ct.insert("api_key", toml_edit::value(api_key.trim()));
                    }
                    if ct.get("api_backend").is_none() {
                        ct.insert("api_backend", toml_edit::value("responses"));
                    }
                    if ct.get("context_window").is_none() {
                        ct.insert("context_window", toml_edit::value(500_000_i64));
                    }
                }
            }
            let toml_str = doc.to_string();
            let mut out = val.as_object().cloned().unwrap_or_default();
            out.insert("config".into(), Value::String(toml_str.clone()));
            out.insert("toml".into(), Value::String(toml_str));
            Ok(serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_default())
        }
        ToolId::Kimi => {
            let mut val: Value = serde_json::from_str(raw_settings_json).unwrap_or_else(|_| serde_json::json!({}));
            if !val.is_object() {
                val = serde_json::json!({});
            }
            if let Some(obj) = val.as_object_mut() {
                if !name.trim().is_empty() {
                    obj.insert("name".into(), Value::String(name.trim().into()));
                }
                if !base_url.trim().is_empty() {
                    obj.insert("base_url".into(), Value::String(base_url.trim().into()));
                }
                if !api_key.trim().is_empty() {
                    obj.insert("api_key".into(), Value::String(api_key.trim().into()));
                }
                let effective_model = model.trim();
                if !effective_model.is_empty() {
                    obj.insert("model".into(), Value::String(effective_model.into()));
                }
                let catalog_key = if !effective_model.is_empty() {
                    effective_model
                } else if !name.trim().is_empty() {
                    name.trim()
                } else {
                    "default"
                };
                let has_catalog = obj
                    .get("modelCatalog")
                    .and_then(Value::as_array)
                    .is_some_and(|arr| !arr.is_empty());
                if has_catalog {
                    if let Some(first) = obj
                        .get_mut("modelCatalog")
                        .and_then(Value::as_array_mut)
                        .and_then(|arr| arr.first_mut())
                        .and_then(Value::as_object_mut)
                    {
                        if !effective_model.is_empty() {
                            first.insert("key".into(), Value::String(effective_model.into()));
                            first.insert("model".into(), Value::String(effective_model.into()));
                        }
                        if !base_url.trim().is_empty() {
                            first.insert("base_url".into(), Value::String(base_url.trim().into()));
                        }
                        if !api_key.trim().is_empty() {
                            first.insert("api_key".into(), Value::String(api_key.trim().into()));
                        }
                    }
                } else {
                    let mut entry = serde_json::Map::new();
                    entry.insert("key".into(), Value::String(catalog_key.into()));
                    if !effective_model.is_empty() {
                        entry.insert("model".into(), Value::String(effective_model.into()));
                    }
                    if !base_url.trim().is_empty() {
                        entry.insert("base_url".into(), Value::String(base_url.trim().into()));
                    }
                    if !api_key.trim().is_empty() {
                        entry.insert("api_key".into(), Value::String(api_key.trim().into()));
                    }
                    obj.insert("modelCatalog".into(), Value::Array(vec![Value::Object(entry)]));
                }
            }
            Ok(serde_json::to_string_pretty(&val).unwrap_or_default())
        }
        ToolId::Dsh => {
            let mut val: Value = serde_json::from_str(raw_settings_json).unwrap_or_else(|_| serde_json::json!({}));
            if !val.is_object() {
                val = serde_json::json!({});
            }
            if let Some(obj) = val.as_object_mut() {
                if !name.trim().is_empty() {
                    obj.insert("name".into(), Value::String(name.trim().into()));
                }
                if !obj.contains_key("api") {
                    obj.insert("api".into(), Value::String("openai-completions".into()));
                }
                let options = obj.entry("options").or_insert_with(|| serde_json::json!({}));
                if !options.is_object() {
                    *options = serde_json::json!({});
                }
                if let Some(opt_obj) = options.as_object_mut() {
                    if !base_url.trim().is_empty() {
                        opt_obj.insert("baseURL".into(), Value::String(base_url.trim().into()));
                    }
                    if !api_key.trim().is_empty() {
                        opt_obj.insert("apiKey".into(), Value::String(api_key.trim().into()));
                    }
                }
                if !model.trim().is_empty() {
                    let m = model.trim();
                    obj.insert("defaultModel".into(), Value::String(m.into()));
                    let models = obj.entry("models").or_insert_with(|| serde_json::json!({}));
                    if !models.is_object() {
                        *models = serde_json::json!({});
                    }
                    if let Some(models_obj) = models.as_object_mut() {
                        models_obj.entry(m).or_insert_with(|| serde_json::json!({}));
                    }
                }
            }
            Ok(serde_json::to_string_pretty(&val).unwrap_or_default())
        }
        _ => {
            let mut val: Value = serde_json::from_str(raw_settings_json).unwrap_or_else(|_| serde_json::json!({}));
            if let Some(obj) = val.as_object_mut() {
                if !base_url.trim().is_empty() {
                    obj.insert("baseUrl".into(), Value::String(base_url.trim().into()));
                }
                if !api_key.trim().is_empty() {
                    obj.insert("apiKey".into(), Value::String(api_key.trim().into()));
                }
                if !model.trim().is_empty() {
                    obj.insert("model".into(), Value::String(model.trim().into()));
                }
            }
            Ok(serde_json::to_string_pretty(&val).unwrap_or_default())
        }
    }
}

pub(super) fn save_provider(
    state: ProviderDialogState,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) {
    let i = ws.i18n;
    let tool = state.tool;
    let editing_id = state.editing_id.clone();
    let name_txt: String = state.name.update(cx, |inp, _| inp.text().trim().to_string());
    let category: String = state.category.clone();
    let base_url_txt: String = state.base_url.update(cx, |inp, _| inp.text().trim().to_string());
    let api_key_txt: String = state.api_key.update(cx, |inp, _| inp.text().trim().to_string());
    let api_format: String = state.api_format.clone();
    let model_txt: String = state.model.update(cx, |inp, _| inp.text().trim().to_string());
    let sonnet_txt: String = state.sonnet_model.update(cx, |inp, _| inp.text().trim().to_string());
    let sonnet_name_txt: String = state.sonnet_name.update(cx, |inp, _| inp.text().trim().to_string());
    let opus_txt: String = state.opus_model.update(cx, |inp, _| inp.text().trim().to_string());
    let opus_name_txt: String = state.opus_name.update(cx, |inp, _| inp.text().trim().to_string());
    let haiku_txt: String = state.haiku_model.update(cx, |inp, _| inp.text().trim().to_string());
    let haiku_name_txt: String = state.haiku_name.update(cx, |inp, _| inp.text().trim().to_string());
    let fable_txt: String = state.fable_model.update(cx, |inp, _| inp.text().trim().to_string());
    let fable_name_txt: String = state.fable_name.update(cx, |inp, _| inp.text().trim().to_string());
    let subagent_model_txt: String = state.subagent_model.update(cx, |inp, _| inp.text().trim().to_string());
    let sonnet_1m: bool = state.sonnet_1m;
    let opus_1m: bool = state.opus_1m;
    let haiku_1m: bool = state.haiku_1m;
    let fable_1m: bool = state.fable_1m;
    let subagent_1m: bool = state.subagent_1m;
    let pi_provider_key_txt: String = state.pi_provider_key.update(cx, |inp, _| inp.text().trim().to_string());
    let pi_api_format: String = state.pi_api_format.clone();
    let codex_wire_api: String = state.codex_wire_api.clone();
    let codex_reasoning_effort: String = state.codex_reasoning_effort.clone();
    let custom_headers_txt: String = state.custom_headers.update(cx, |inp, _| inp.text().trim().to_string());
    let notes_txt: String = state.notes.update(cx, |inp, _| inp.text().trim().to_string());
    let website_txt: String = state.website.update(cx, |inp, _| inp.text().trim().to_string());
    let raw_settings_txt: String = state.settings.update(cx, |ta, _| ta.text().trim().to_string());

    // Advanced & Meta configuration
    let custom_user_agent_txt = state.custom_user_agent.update(cx, |inp, _| inp.text().trim().to_string());
    let mut custom_headers_items = Vec::new();
    let mut headers_kv = Vec::new();
    for draft in &state.custom_headers_list {
        let k = draft.key.update(cx, |inp, _| inp.text().trim().to_string());
        let v = draft.value.update(cx, |inp, _| inp.text().trim().to_string());
        if !k.is_empty() || !v.is_empty() {
            custom_headers_items.push(aitoolplus_core::providers::CustomHeaderItem {
                name: k.clone(),
                value: v.clone(),
            });
            if !k.is_empty() && !v.is_empty() {
                headers_kv.push((k, v));
            }
        }
    }
    let billing_enabled = state.billing_enabled;
    let cost_multiplier_txt = state.cost_multiplier.update(cx, |inp, _| inp.text().trim().to_string());
    let pricing_model_source = state.pricing_model_source.clone();

    let mut model_rewrites = Vec::new();
    for draft in &state.model_rewrites {
        let from = draft.from.update(cx, |inp, _| inp.text().trim().to_string());
        let to = draft.to.update(cx, |inp, _| inp.text().trim().to_string());
        if !from.is_empty() || !to.is_empty() {
            model_rewrites.push(aitoolplus_core::providers::ModelRewriteRule {
                from,
                to,
            });
        }
    }

    let meta = aitoolplus_core::providers::ProviderMeta {
        custom_user_agent: (!custom_user_agent_txt.is_empty()).then(|| custom_user_agent_txt.clone()),
        custom_headers: (!custom_headers_items.is_empty()).then(|| custom_headers_items),
        billing_enabled: billing_enabled.then_some(true),
        cost_multiplier: (!cost_multiplier_txt.is_empty()).then(|| cost_multiplier_txt),
        pricing_model_source: (pricing_model_source != "inherit").then(|| pricing_model_source),
        model_rewrites: (!model_rewrites.is_empty()).then(|| model_rewrites),
        api_format: (!api_format.is_empty()).then(|| api_format.clone()),
    };

    let mut env_headers = Vec::new();
    for (k, v) in &headers_kv {
        env_headers.push(format!("{k}: {v}"));
    }
    if !custom_headers_txt.is_empty() && !env_headers.iter().any(|h| h == &custom_headers_txt) {
        env_headers.push(custom_headers_txt);
    }
    let effective_custom_headers = env_headers.join(", ");

    if name_txt.is_empty() {
        let msg = i.t("tool_dialog.provider_name_is_required").to_string();
        ws.ui.toast(msg, true);
        cx.notify();
        return;
    }

    let is_pi = matches!(tool, ToolId::Pi | ToolId::OhMyPi);
    let mut pi_models_json = Vec::new();
    if is_pi {
        for draft in &state.pi_models {
            let m_id = draft.id.update(cx, |inp, _| inp.text().trim().to_string());
            if m_id.is_empty() {
                continue;
            }
            let m_name = draft.name.update(cx, |inp, _| inp.text().trim().to_string());
            let mut m_obj = serde_json::Map::new();
            m_obj.insert("id".into(), Value::String(m_id));
            if !m_name.is_empty() {
                m_obj.insert("name".into(), Value::String(m_name));
            }
            if draft.reasoning {
                m_obj.insert("reasoning".into(), Value::Bool(true));
            }
            let mut inputs = vec![Value::String("text".into())];
            if draft.image_input {
                inputs.push(Value::String("image".into()));
            }
            m_obj.insert("input".into(), Value::Array(inputs));
            let cw = draft.context_window.update(cx, |inp, _| inp.text().trim().to_string());
            if let Ok(cw_num) = cw.parse::<u64>() {
                m_obj.insert("contextWindow".into(), Value::Number(cw_num.into()));
            }
            let mt = draft.max_tokens.update(cx, |inp, _| inp.text().trim().to_string());
            if let Ok(mt_num) = mt.parse::<u64>() {
                m_obj.insert("maxTokens".into(), Value::Number(mt_num.into()));
            }
            let mut resolved_thinking_map = draft.raw_thinking_level_map.clone().unwrap_or_default();
            for &(lvl, _label, default_val) in PI_THINKING_LEVEL_DEFS {
                if matches!(resolved_thinking_map.get(lvl), Some(Value::String(_))) {
                    if let Some((_, ent)) = draft.thinking_level_inputs.iter().find(|(k, _)| k == lvl) {
                        let txt = ent.update(cx, |inp, _| inp.text().trim().to_string());
                        let final_val = if txt.is_empty() { default_val.to_string() } else { txt };
                        resolved_thinking_map.insert(lvl.to_string(), Value::String(final_val));
                    }
                }
            }

            if draft.force_adaptive_thinking {
                let mut compat_obj = draft.raw_compat.clone().unwrap_or_default();
                compat_obj.insert("forceAdaptiveThinking".into(), Value::Bool(true));
                compat_obj.insert("supportsTemperature".into(), Value::Bool(false));
                m_obj.insert("compat".into(), Value::Object(compat_obj));

                if resolved_thinking_map.is_empty() {
                    resolved_thinking_map.insert("xhigh".into(), Value::String("xhigh".into()));
                    resolved_thinking_map.insert("max".into(), Value::String("max".into()));
                    resolved_thinking_map.insert("minimal".into(), Value::String("low".into()));
                }
                m_obj.insert("thinkingLevelMap".into(), Value::Object(resolved_thinking_map));
            } else {
                if let Some(mut compat_obj) = draft.raw_compat.clone() {
                    compat_obj.remove("forceAdaptiveThinking");
                    if !compat_obj.is_empty() {
                        m_obj.insert("compat".into(), Value::Object(compat_obj));
                    }
                }
                if draft.reasoning && !resolved_thinking_map.is_empty() {
                    m_obj.insert("thinkingLevelMap".into(), Value::Object(resolved_thinking_map));
                }
            }
            pi_models_json.push(Value::Object(m_obj));
        }

        if pi_models_json.is_empty() {
            let msg = i.t("tool_dialog.please_configure_at_least").to_string();
            ws.ui.toast(msg, true);
            cx.notify();
            return;
        }
    }

    let mut codex_catalog_models_json = Vec::new();
    if tool == ToolId::Codex {
        for draft in &state.codex_catalog_models {
            let d_name = draft.display_name.update(cx, |inp, _| inp.text().trim().to_string());
            let m_name = draft.model.update(cx, |inp, _| inp.text().trim().to_string());
            let cw = draft.context_window.update(cx, |inp, _| inp.text().trim().to_string());
            let reasoning = &draft.reasoning_levels;
            if !m_name.is_empty() || !d_name.is_empty() {
                let mut obj = serde_json::Map::new();
                obj.insert(
                    "displayName".to_string(),
                    Value::String(if d_name.is_empty() {
                        m_name.clone()
                    } else {
                        d_name
                    }),
                );
                obj.insert("model".to_string(), Value::String(m_name));
                if !cw.is_empty() {
                    obj.insert("contextWindow".to_string(), Value::String(cw));
                }
                if !reasoning.is_empty() {
                    let levels: Vec<Value> = reasoning
                        .split(',')
                        .map(|s| Value::String(s.trim().to_string()))
                        .collect();
                    obj.insert("reasoningLevels".to_string(), Value::Array(levels));
                }
                codex_catalog_models_json.push(Value::Object(obj));
            }
        }
    }

    let form_data = ProviderFormData {
        tool,
        name: &name_txt,
        category: &category,
        base_url: &base_url_txt,
        api_key: &api_key_txt,
        api_format: &api_format,
        model: &model_txt,
        sonnet_model: &sonnet_txt,
        sonnet_name: &sonnet_name_txt,
        opus_model: &opus_txt,
        opus_name: &opus_name_txt,
        haiku_model: &haiku_txt,
        haiku_name: &haiku_name_txt,
        fable_model: &fable_txt,
        fable_name: &fable_name_txt,
        subagent_model: &subagent_model_txt,
        sonnet_1m,
        opus_1m,
        haiku_1m,
        fable_1m,
        subagent_1m,
        pi_provider_key: &pi_provider_key_txt,
        pi_api_format: &pi_api_format,
        pi_models: &pi_models_json,
        codex_wire_api: &codex_wire_api,
        codex_reasoning_effort: &codex_reasoning_effort,
        codex_catalog_models: &codex_catalog_models_json,
        custom_user_agent: &custom_user_agent_txt,
        custom_headers: &effective_custom_headers,
        headers_map: &headers_kv,
        raw_settings_json: &raw_settings_txt,
    };

    let settings_txt = match build_provider_settings(&form_data) {
        Ok(s) => s,
        Err(e) => {
            let msg = format!("{}: {}", i.t("tool_dialog.failed_to_build_settings"), e);
            ws.ui.toast(msg, true);
            cx.notify();
            return;
        }
    };

    let was_applied = editing_id.as_ref().and_then(|id| {
        ws.store
            .store()
            .tool(tool)
            .providers
            .iter()
            .find(|p| p.id == *id)
            .map(|p| p.is_applied)
    }).unwrap_or(false);

    let has_other_applied = ws.store
        .store()
        .tool(tool)
        .providers
        .iter()
        .filter(|p| editing_id.as_ref().map(|id| p.id != *id).unwrap_or(true))
        .any(|p| p.is_applied);
    let should_apply_new = editing_id.is_none() && !has_other_applied;

    let mut saved_target_id = String::new();
    let _ = ws.store.update(|store| {
        let section = store.tool_mut(tool);
        match editing_id.clone() {
            Some(id) => {
                saved_target_id = id.clone();
                aitoolplus_core::providers::update(&mut section.providers, &id, |p| {
                    p.name = name_txt.clone();
                    p.category = category.clone();
                    p.settings_config = settings_txt.clone();
                    p.notes = (!notes_txt.is_empty()).then(|| notes_txt.clone());
                    p.website_url = (!website_txt.is_empty()).then(|| website_txt.clone());
                    p.set_meta(&meta);
                });
            }
            None => {
                let mut p = aitoolplus_core::providers::ProviderRecord::new(
                    name_txt.clone(),
                    category.clone(),
                );
                if is_pi {
                    let key = if !pi_provider_key_txt.is_empty() {
                        pi_provider_key_txt.clone()
                    } else {
                        name_txt.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '-').collect()
                    };
                    let key = if key.is_empty() { "custom".to_string() } else { key };
                    p.id = format!("{}:{}", if tool == ToolId::Pi { "pi" } else { "omp" }, key);
                }
                p.settings_config = settings_txt.clone();
                p.notes = (!notes_txt.is_empty()).then(|| notes_txt.clone());
                p.website_url = (!website_txt.is_empty()).then(|| website_txt.clone());
                p.set_meta(&meta);
                if should_apply_new {
                    p.is_applied = true;
                }
                saved_target_id = p.id.clone();
                section.providers.push(p);
            }
        }
    });
    ws.persist_store();

    // Re-apply if this was the saved/active provider for Pi / OhMyPi or any other agent
    if tool == ToolId::Pi {
        let pi_target_id = editing_id.clone().unwrap_or_else(|| {
            let key = if !pi_provider_key_txt.is_empty() {
                pi_provider_key_txt.clone()
            } else {
                name_txt.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '-').collect()
            };
            let key = if key.is_empty() { "custom".to_string() } else { key };
            format!("pi:{key}")
        });

        // Ensure this saved provider is marked applied and persisted to ~/.pi/agent/models.json
        let _ = ws.store.update(|store| {
            if let Some(p) = store.tool_mut(ToolId::Pi).providers.iter_mut().find(|p| p.id == pi_target_id) {
                p.is_applied = true;
            }
        });
        ws.persist_store();

        if let Some(saved) = ws.store.store().tool(tool).providers.iter().find(|p| p.id == pi_target_id).cloned() {
            let _ = aitoolplus_core::pi_runtime::apply_provider(&ws.paths, &saved);
            ws.ui.pi_extensions = None;
        }
    } else if tool == ToolId::OhMyPi {
        let omp_target_id = editing_id.clone().unwrap_or_else(|| {
            let key = if !pi_provider_key_txt.is_empty() {
                pi_provider_key_txt.clone()
            } else {
                name_txt.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '-').collect()
            };
            let key = if key.is_empty() { "custom".to_string() } else { key };
            format!("omp:{key}")
        });
        let _ = ws.store.update(|store| {
            if let Some(p) = store.tool_mut(ToolId::OhMyPi).providers.iter_mut().find(|p| p.id == omp_target_id) {
                p.is_applied = true;
            }
        });
        ws.persist_store();
        if let Some(saved) = ws.store.store().tool(tool).providers.iter().find(|p| p.id == omp_target_id).cloned() {
            let omp_paths = aitoolplus_core::oh_my_pi::OmpRuntimePaths::from_paths(&ws.paths);
            let _ = aitoolplus_core::oh_my_pi::apply_provider(&omp_paths, &saved);
        }
    } else if was_applied || should_apply_new {
        let common = ws.store.store().tool(tool).common_config.clone();
        if let Some(saved) = ws.store.store().tool(tool).providers.iter().find(|p| p.id == saved_target_id).cloned() {
            let cli_key = match tool {
                ToolId::ClaudeCode => Some(aitoolplus_core::gateway::GatewayCliKey::Claude),
                ToolId::Codex => Some(aitoolplus_core::gateway::GatewayCliKey::Codex),
                _ => None,
            };
            let takeover_status = cli_key.map(|k| aitoolplus_core::gateway::get_cli_takeover_status(&ws.paths, k));
            let is_taken_over = takeover_status.as_ref().map(|s| s.enabled).unwrap_or(false);

            if is_taken_over {
                // Parity with cc-switch sync_live_for_provider_respecting_takeover:
                // 1) Update the restore source (backup snapshot) so future restores retain this provider's settings.
                let _ = aitoolplus_core::gateway::update_live_backup_from_provider(
                    &ws.paths,
                    cli_key.unwrap(),
                    &saved,
                    &common,
                );
                // 2) Keep the live file pointing to Gateway, but update friendly model names / non-conflicting fields.
                if tool == ToolId::ClaudeCode {
                    let settings_path = ws.paths.tool_root(ToolId::ClaudeCode).join("settings.json");
                    let port = ws.ui.gateway_status.as_ref().map(|s| s.port).unwrap_or(15721);
                    let endpoint = aitoolplus_core::gateway::cli_proxy::cli_gateway_endpoint(aitoolplus_core::gateway::GatewayCliKey::Claude, port);
                    let _ = aitoolplus_core::gateway::cli_proxy::claude::patch_claude_settings(
                        &settings_path,
                        &endpoint,
                        Some(&saved),
                    );
                } else if tool == ToolId::Codex {
                    let config_path = ws.paths.tool_root(ToolId::Codex).join("config.toml");
                    let auth_path = ws.paths.tool_root(ToolId::Codex).join("auth.json");
                    let port = ws.ui.gateway_status.as_ref().map(|s| s.port).unwrap_or(15721);
                    let endpoint = aitoolplus_core::gateway::cli_proxy::cli_gateway_endpoint(aitoolplus_core::gateway::GatewayCliKey::Codex, port);
                    let is_aggregate = takeover_status.as_ref().map(|s| s.mode == aitoolplus_core::gateway::GatewayProxyMode::Aggregate).unwrap_or(false);
                    let _ = aitoolplus_core::gateway::cli_proxy::codex::patch_codex_config(
                        &config_path,
                        &auth_path,
                        &endpoint,
                        is_aggregate,
                    );
                }
                tracing::info!("Updated provider {} while takeover is active (backup updated, proxy preserved)", saved.name);
            } else {
                let adapter = aitoolplus_core::adapters::adapter_for(tool);
                let ctx = aitoolplus_core::adapters::ApplyCtx {
                    paths: &ws.paths,
                    common_config: &common,
                    provider: &saved,
                    strategy: aitoolplus_core::config::MergeStrategy::default(),
                    provider_optional: false,
                };
                match adapter.apply(&ctx) {
                    Ok(report) => {
                        tracing::info!("Auto-applied updated provider {} for {:?} ({} files)", saved_target_id, tool, report.files.len());
                    }
                    Err(e) => {
                        tracing::error!("Failed to re-apply updated provider {} for {:?}: {e}", saved_target_id, tool);
                    }
                }
            }
        }
    }

    ws.ui.provider_dialog = None;
    let msg = i.t("tool_dialog.provider_saved").to_string();
    ws.ui.toast(msg, false);
    cx.notify();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_form<'a>(tool: ToolId, name: &'a str, base_url: &'a str, api_key: &'a str, model: &'a str, raw: &'a str) -> ProviderFormData<'a> {
        ProviderFormData {
            tool,
            name,
            category: "third_party",
            base_url,
            api_key,
            api_format: "openai",
            model,
            sonnet_model: "",
            sonnet_name: "",
            opus_model: "",
            opus_name: "",
            haiku_model: "",
            haiku_name: "",
            fable_model: "",
            fable_name: "",
            subagent_model: "",
            sonnet_1m: false,
            opus_1m: false,
            haiku_1m: false,
            fable_1m: false,
            subagent_1m: false,
            pi_provider_key: "",
            pi_api_format: "openai-completions",
            pi_models: &[],
            codex_wire_api: "responses",
            codex_reasoning_effort: "default",
            codex_catalog_models: &[],
            custom_user_agent: "",
            custom_headers: "",
            headers_map: &[],
            raw_settings_json: raw,
        }
    }

    #[test]
    fn codex_build_and_extract_uses_experimental_bearer_token() {
        let form = empty_form(
            ToolId::Codex,
            "MyCodex",
            "https://codex.example/v1",
            "sk-codex-123",
            "gpt-5-codex",
            "{}",
        );
        let built = build_provider_settings(&form).expect("build codex");
        let v: Value = serde_json::from_str(&built).expect("json");
        let toml_str = v["toml"].as_str().expect("toml");
        let doc = toml_str.parse::<toml_edit::DocumentMut>().expect("parse toml");
        let tbl = doc["model_providers"]["custom"].as_table().expect("custom table");
        assert_eq!(tbl["name"].as_str(), Some("MyCodex"));
        assert_eq!(tbl["base_url"].as_str(), Some("https://codex.example/v1"));
        assert_eq!(tbl["experimental_bearer_token"].as_str(), Some("sk-codex-123"));
        assert!(tbl.get("api_key").is_none());

        let extracted = extract_provider_config(ToolId::Codex, &built);
        assert_eq!(extracted.base_url, "https://codex.example/v1");
        assert_eq!(extracted.api_key, "sk-codex-123");
        assert_eq!(extracted.model, "gpt-5-codex");
    }

    #[test]
    fn grok_build_and_extract_populates_default_and_model_fields() {
        let form = empty_form(
            ToolId::Grok,
            "CustomGrok",
            "https://grok.example/v1",
            "xai-key-1",
            "grok-4",
            "{}",
        );
        let built = build_provider_settings(&form).expect("build grok");
        let v: Value = serde_json::from_str(&built).expect("json");
        let toml_str = v["toml"].as_str().expect("toml");
        let doc = toml_str.parse::<toml_edit::DocumentMut>().expect("parse toml");
        assert_eq!(doc["models"]["default"].as_str(), Some("custom"));
        let entry = doc["model"]["custom"].as_table().expect("model.custom");
        assert_eq!(entry["name"].as_str(), Some("CustomGrok"));
        assert_eq!(entry["model"].as_str(), Some("grok-4"));
        assert_eq!(entry["base_url"].as_str(), Some("https://grok.example/v1"));
        assert_eq!(entry["api_key"].as_str(), Some("xai-key-1"));
        assert_eq!(entry["api_backend"].as_str(), Some("responses"));
        assert_eq!(entry["context_window"].as_integer(), Some(500_000));

        let extracted = extract_provider_config(ToolId::Grok, &built);
        assert_eq!(extracted.base_url, "https://grok.example/v1");
        assert_eq!(extracted.api_key, "xai-key-1");
        assert_eq!(extracted.model, "grok-4");
    }

    #[test]
    fn kimi_build_and_extract_includes_snake_case_and_model_catalog() {
        let form = empty_form(
            ToolId::Kimi,
            "MyKimi",
            "https://kimi.example/v1",
            "sk-kimi",
            "kimi-k2",
            "{}",
        );
        let built = build_provider_settings(&form).expect("build kimi");
        let v: Value = serde_json::from_str(&built).expect("json");
        assert_eq!(v["name"], "MyKimi");
        assert_eq!(v["base_url"], "https://kimi.example/v1");
        assert_eq!(v["api_key"], "sk-kimi");
        assert_eq!(v["model"], "kimi-k2");
        assert_eq!(v["modelCatalog"][0]["key"], "kimi-k2");
        assert_eq!(v["modelCatalog"][0]["model"], "kimi-k2");

        let extracted = extract_provider_config(ToolId::Kimi, &built);
        assert_eq!(extracted.base_url, "https://kimi.example/v1");
        assert_eq!(extracted.api_key, "sk-kimi");
        assert_eq!(extracted.model, "kimi-k2");
    }

    #[test]
    fn dsh_build_and_extract_writes_options_and_models_map() {
        let form = empty_form(
            ToolId::Dsh,
            "MyDsh",
            "https://dsh.example/v1",
            "sk-dsh",
            "deepseek-chat",
            "{}",
        );
        let built = build_provider_settings(&form).expect("build dsh");
        let v: Value = serde_json::from_str(&built).expect("json");
        assert_eq!(v["name"], "MyDsh");
        assert_eq!(v["api"], "openai-completions");
        assert_eq!(v["options"]["baseURL"], "https://dsh.example/v1");
        assert_eq!(v["options"]["apiKey"], "sk-dsh");
        assert_eq!(v["defaultModel"], "deepseek-chat");
        assert!(v["models"]["deepseek-chat"].is_object());

        let extracted = extract_provider_config(ToolId::Dsh, &built);
        assert_eq!(extracted.base_url, "https://dsh.example/v1");
        assert_eq!(extracted.api_key, "sk-dsh");
        assert_eq!(extracted.model, "deepseek-chat");
    }

    #[test]
    fn hermes_gemini_and_claude_desktop_build_valid_fields() {
        let hermes_form = empty_form(
            ToolId::Hermes,
            "MyHermes",
            "https://hermes.example/v1",
            "sk-h",
            "hermes-model",
            "{}",
        );
        let hv: Value = serde_json::from_str(&build_provider_settings(&hermes_form).unwrap()).unwrap();
        assert_eq!(hv["name"], "MyHermes");
        assert_eq!(hv["base_url"], "https://hermes.example/v1");

        let gemini_form = empty_form(
            ToolId::GeminiCli,
            "MyGemini",
            "https://gemini.example",
            "gm-key",
            "gemini-2.5-pro",
            "{}",
        );
        let gv: Value = serde_json::from_str(&build_provider_settings(&gemini_form).unwrap()).unwrap();
        assert_eq!(gv["env"]["GEMINI_API_KEY"], "gm-key");
        assert_eq!(gv["env"]["GOOGLE_GEMINI_BASE_URL"], "https://gemini.example");
        assert_eq!(gv["env"]["GEMINI_MODEL"], "gemini-2.5-pro");

        let cd_form = empty_form(
            ToolId::ClaudeDesktop,
            "MyCD",
            "https://cd.example",
            "sk-cd",
            "claude-sonnet-4-5",
            "{}",
        );
        let cdv: Value = serde_json::from_str(&build_provider_settings(&cd_form).unwrap()).unwrap();
        assert_eq!(cdv["inferenceGatewayBaseUrl"], "https://cd.example");
        assert_eq!(cdv["inferenceModels"][0], "claude-sonnet-4-5");
    }
}

