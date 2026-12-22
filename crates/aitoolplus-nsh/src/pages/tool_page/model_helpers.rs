//! Pure GPUI-parity helpers for upstream model fetching, 5-tier relevance ranking,
//! vendor grouping, Pi thinking-profile inference, and Codex reasoning-level inference.

use aitoolplus_core::ToolId;
use aitoolplus_core::api_hub::{FetchedModel, ModelsFetchError};
use aitoolplus_core::settings::Language;
use nsh_base::SelectItem;
use serde_json::Value;

use crate::i18n;

pub fn is_optional_limits_tool(tool: ToolId) -> bool {
    matches!(
        tool,
        ToolId::OpenCode | ToolId::Hermes | ToolId::Dsh | ToolId::Mcode
    )
}

pub fn normalize_api_format_for_fetch(
    tool: ToolId,
    _api_format: &str,
    pi_api_format: &str,
    codex_wire_api: &str,
) -> &'static str {
    match tool {
        ToolId::Pi | ToolId::OpenClaw | ToolId::Mcode | ToolId::Dsh => match pi_api_format {
            "anyrouter-claude" | "anthropic-messages" => "anthropic",
            "anyrouter-codex" | "openai-responses" | "openai-codex-responses" => {
                "openai_responses"
            }
            "google-generative-ai" => "gemini",
            _ => "openai",
        },
        ToolId::OpenCode => match pi_api_format {
            "@ai-sdk/anthropic" => "anthropic",
            "@ai-sdk/google" => "gemini",
            _ => "openai",
        },
        ToolId::Hermes => match pi_api_format {
            "anthropic_messages" | "anthropic" => "anthropic",
            "codex_responses" | "responses" => "openai_responses",
            _ => "openai",
        },
        ToolId::Codex => match codex_wire_api {
            "anthropic" => "anthropic",
            "responses" => "openai_responses",
            _ => "openai",
        },
        ToolId::ClaudeCode | ToolId::ClaudeDesktop => "anthropic",
        _ => "openai",
    }
}

pub fn format_models_fetch_error(lang: Language, err: &ModelsFetchError) -> String {
    match err {
        ModelsFetchError::Auth => i18n::raw(
            lang,
            "鉴权失败 (401/403)：请检查 API Key 是否有效",
            "Authentication failed (401/403): verify your API key",
        )
        .to_string(),
        ModelsFetchError::Network(msg) => i18n::raw(
            lang,
            &format!("网络错误：{msg}"),
            &format!("Network error: {msg}"),
        )
        .to_string(),
        ModelsFetchError::Parse(msg) => i18n::raw(
            lang,
            &format!("解析模型列表失败：{msg}"),
            &format!("Failed to parse model list: {msg}"),
        )
        .to_string(),
        ModelsFetchError::Unsupported(msg) => i18n::raw(
            lang,
            &format!("当前接口不支持自动获取模型：{msg}"),
            &format!("Endpoint does not support model listing: {msg}"),
        )
        .to_string(),
    }
}

fn match_model_rank(m: &FetchedModel, q: &str) -> Option<u8> {
    let id = m.id.to_ascii_lowercase();
    let dn = m
        .display_name
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    let own = m.owned_by.as_deref().unwrap_or("").to_ascii_lowercase();
    if id.starts_with(q) {
        Some(0)
    } else if id.contains(q) {
        Some(1)
    } else if !dn.is_empty() && dn.starts_with(q) {
        Some(2)
    } else if !dn.is_empty() && dn.contains(q) {
        Some(3)
    } else if !own.is_empty() && own.contains(q) {
        Some(4)
    } else {
        None
    }
}

pub fn rank_and_filter_models<'a>(models: &'a [FetchedModel], query: &str) -> Vec<&'a FetchedModel> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return models.iter().collect();
    }
    let mut ranked: Vec<(u8, usize, &'a FetchedModel)> = models
        .iter()
        .enumerate()
        .filter_map(|(idx, m)| match_model_rank(m, &q).map(|r| (r, idx, m)))
        .collect();
    ranked.sort_by_key(|(r, idx, _)| (*r, *idx));
    ranked.into_iter().map(|(_, _, m)| m).collect()
}

pub fn format_model_option_title(m: &FetchedModel) -> String {
    let mut parts = m.id.clone();
    if let Some(dn) = m.display_name.as_deref() {
        let d = dn.trim();
        if !d.is_empty() && d != m.id {
            parts.push_str(&format!(" ({d})"));
        }
    }
    if let Some(ctx) = m.context_length
        && ctx > 0
    {
        parts.push_str(&format!(" · {}k", ctx / 1000));
    }
    parts
}

/// Group relevance-ranked upstream models by vendor (`owned_by`),
/// preserving **relevance-first insertion order** (NOT alphabetical `BTreeMap`).
pub fn grouped_fetched_models(
    models: &[FetchedModel],
    query: &str,
) -> Vec<(String, Vec<FetchedModel>)> {
    let filtered = rank_and_filter_models(models, query);
    let mut vendor_order: Vec<String> = Vec::new();
    let mut by_vendor: std::collections::HashMap<String, Vec<FetchedModel>> =
        std::collections::HashMap::new();
    for m in filtered {
        let vendor = m
            .owned_by
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Other")
            .to_ascii_uppercase();
        if !by_vendor.contains_key(&vendor) {
            vendor_order.push(vendor.clone());
        }
        by_vendor.entry(vendor).or_default().push(m.clone());
    }
    vendor_order
        .into_iter()
        .filter_map(|v| by_vendor.remove(&v).map(|list| (v, list)))
        .collect()
}

/// Build vendor-grouped, relevance-ranked `SelectItem` list for `nsh_base::combobox`.
/// Preserves custom free-text query values so users can always type an unlisted model ID.
#[allow(dead_code)]
pub fn grouped_model_select_items(
    models: &[FetchedModel],
    query: &str,
    current: &str,
) -> Vec<SelectItem> {
    let groups = grouped_fetched_models(models, query);
    let mut items = Vec::with_capacity(models.len() + 2);
    let cur_trim = current.trim();
    if !cur_trim.is_empty() && !models.iter().any(|m| m.id == cur_trim) {
        items.push(SelectItem::new(cur_trim.to_owned(), cur_trim.to_owned()).group("CUSTOM"));
    }
    let q_trim = query.trim();
    if !q_trim.is_empty()
        && q_trim != cur_trim
        && !models.iter().any(|m| m.id == q_trim)
    {
        items.push(SelectItem::new(q_trim.to_owned(), q_trim.to_owned()).group("CUSTOM"));
    }
    for (vendor, list) in groups {
        for m in list {
            items.push(
                SelectItem::new(m.id.clone(), format_model_option_title(&m)).group(vendor.clone()),
            );
        }
    }
    items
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
        || api_format == "bedrock-converse-stream"
        || api_format == "@ai-sdk/anthropic"
        || api_format == "@ai-sdk/amazon-bedrock";
    let is_openai = api_format.is_empty()
        || api_format == "openai-completions"
        || api_format == "openai-responses"
        || api_format == "openai-codex-responses"
        || api_format == "anyrouter-codex"
        || api_format == "@ai-sdk/openai-compatible"
        || api_format == "@ai-sdk/openai";
    let is_gemini = api_format.is_empty()
        || api_format == "google-generative-ai"
        || api_format == "@ai-sdk/google";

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
        if id.contains("gpt-6-astra") || id.contains("gpt-6.") || id.contains("gpt-6-") {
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

pub const CODEX_CATALOG_EFFORTS: &[&str] =
    &["none", "minimal", "low", "medium", "high", "xhigh", "max"];

pub fn parse_codex_reasoning_levels(raw: &str) -> Vec<String> {
    let selected: Vec<String> = raw
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    CODEX_CATALOG_EFFORTS
        .iter()
        .filter(|&&eff| selected.iter().any(|s| s == eff))
        .map(|&eff| eff.to_string())
        .collect()
}

pub fn infer_codex_reasoning_levels(model_id: &str) -> String {
    let Some((map, _)) = infer_pi_thinking_profile(model_id, "openai-responses") else {
        return String::new();
    };
    let mut levels = Vec::new();
    for (k, v) in map {
        let Some(val_str) = v.as_str() else {
            continue;
        };
        let norm = match k.as_str() {
            "off" => "none",
            _ => val_str,
        };
        let lower = norm.trim().to_ascii_lowercase();
        if CODEX_CATALOG_EFFORTS.contains(&lower.as_str()) && !levels.contains(&lower) {
            levels.push(lower);
        }
    }
    parse_codex_reasoning_levels(&levels.join(",")).join(",")
}

/// Merge new reasoning levels into an existing comma-separated Codex list
/// in canonical order without dropping existing levels like `minimal` or `none`.
pub fn merge_codex_reasoning_levels(existing: &str, add: &[&str]) -> String {
    let mut combined: Vec<String> = existing
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    for &lvl in add {
        let lower = lvl.to_ascii_lowercase();
        if !combined.contains(&lower) {
            combined.push(lower);
        }
    }
    parse_codex_reasoning_levels(&combined.join(",")).join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fm(id: &str, owned_by: &str) -> FetchedModel {
        FetchedModel {
            id: id.into(),
            display_name: None,
            owned_by: Some(owned_by.into()),
            context_length: Some(200_000),
            input_price: None,
            output_price: None,
            tool_support: None,
            vision_support: None,
        }
    }

    #[test]
    fn grouped_fetched_models_preserves_relevance_order_and_vendor_search() {
        let models = vec![
            fm("anthropic/claude-sonnet-4.5", "anthropic"),
            fm("gpt-5-codex", "openai"),
            fm("deepseek-chat", "deepseek"),
        ];
        // Prefix match puts OPENAI first (ahead of alphabetical ANTHROPIC)
        let by_prefix = grouped_fetched_models(&models, "gpt");
        assert_eq!(by_prefix.len(), 1);
        assert_eq!(by_prefix[0].0, "OPENAI");
        assert_eq!(by_prefix[0].1[0].id, "gpt-5-codex");

        // Vendor search matches owned_by even when ID doesn't contain "openai"
        let by_vendor = grouped_fetched_models(&models, "openai");
        assert_eq!(by_vendor.len(), 1);
        assert_eq!(by_vendor[0].0, "OPENAI");
        assert_eq!(by_vendor[0].1[0].id, "gpt-5-codex");
    }

    #[test]
    fn merge_codex_reasoning_levels_keeps_existing() {
        assert_eq!(
            merge_codex_reasoning_levels("minimal,low", &["low", "medium", "high", "xhigh", "max"]),
            "minimal,low,medium,high,xhigh,max"
        );
    }
}
