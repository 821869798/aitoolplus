//! Codex adapter: writes `~/.codex/config.toml` + `~/.codex/auth.json`.
//!
//! Ported from ai-toolbox `coding/codex/commands.rs` semantics:
//! - provider config is authored as TOML text (e.g. `model_provider = "x"`
//!   + `[model_providers.x]` tables); common config is a second TOML layer
//! - merge: provider overlays common (provider scalars/tables win)
//! - config.toml write: strip protected top-level keys from the managed
//!   layer, remove previously-managed fields that are gone, then merge the
//!   new layer over the existing disk document, and stamp `#:schema none`
//! - auth.json: only `OPENAI_API_KEY` + `auth_mode` are managed; runtime
//!   OAuth `tokens` are always preserved; empty managed key removes ours
//!   and marks `chatgpt` mode when tokens remain

use serde_json::{Map, Value};

use crate::adapters::{
    AppliedReport, ApplyCtx, ApplyError, ToolAdapter, backup_file, write_atomic,
};
use crate::paths::Paths;
use crate::tools::ToolId;

pub struct CodexAdapter;

/// Top-level config.toml keys the managed layer never overwrites.
const PROTECTED_TOP_LEVEL_TOML_KEYS: &[&str] = &["mcp_servers", "projects"];

/// Built-in provider IDs that Codex 0.148+ rejects if declared as `[model_providers.<id>]`.
pub const RESERVED_CODEX_PROVIDER_IDS: &[&str] = &["openai", "ollama", "lmstudio"];

fn parse_toml_document(raw: &str, label: &str) -> Result<toml_edit::DocumentMut, String> {
    if raw.trim().is_empty() {
        return Ok(toml_edit::DocumentMut::new());
    }
    raw.parse::<toml_edit::DocumentMut>()
        .map_err(|e| format!("Failed to parse {label}: {e}"))
}

/// Merge `overlay` into `base`: tables recurse, everything else replaces.
fn merge_toml_tables(base: &mut toml_edit::Table, overlay: &toml_edit::Table) {
    for (key, overlay_item) in overlay.iter() {
        if let Some(base_item) = base.get_mut(key) {
            merge_toml_items(base_item, overlay_item);
        } else {
            base.insert(key, overlay_item.clone());
        }
    }
}

fn merge_toml_items(base: &mut toml_edit::Item, overlay: &toml_edit::Item) {
    match (base, overlay) {
        (toml_edit::Item::Table(base_table), toml_edit::Item::Table(overlay_table)) => {
            merge_toml_tables(base_table, overlay_table);
        }
        (base_item, overlay_item) => {
            *base_item = overlay_item.clone();
        }
    }
}

/// Remove previously-managed fields from `current` (recursively for tables).
#[allow(dead_code)] // upstream parity helper
fn remove_managed_toml_fields(
    current: &mut toml_edit::Table,
    previous: &toml_edit::Table,
    preserve_protected: bool,
) {
    let mut to_remove = vec![];
    for (key, previous_item) in previous.iter() {
        let key_name = key.to_string();
        if preserve_protected && PROTECTED_TOP_LEVEL_TOML_KEYS.contains(&key_name.as_str()) {
            continue;
        }
        let should_remove = if let Some(current_item) = current.get_mut(key) {
            match previous_item {
                toml_edit::Item::Table(prev_child) => {
                    if let Some(cur_child) = current_item.as_table_mut() {
                        remove_managed_toml_fields(cur_child, prev_child, false);
                        cur_child.is_empty()
                    } else {
                        true
                    }
                }
                _ => true,
            }
        } else {
            false
        };
        if should_remove {
            to_remove.push(key.to_string());
        }
    }
    for key in to_remove {
        current.remove(&key);
    }
}

fn strip_protected_top_level(doc: &mut toml_edit::DocumentMut) {
    for key in PROTECTED_TOP_LEVEL_TOML_KEYS {
        doc.as_table_mut().remove(key);
    }
}

/// Provider TOML text (from the record) + common TOML text -> managed TOML.
pub fn append_toml_configs(provider: &str, common: &str) -> Result<String, String> {
    let provider_content = provider.trim();
    let common_content = common.trim();

    if provider_content.is_empty() {
        return Ok(common_content.to_string());
    }
    if common_content.is_empty() {
        return Ok(provider_content.to_string());
    }

    let mut provider_doc = parse_toml_document(provider_content, "provider config")?;
    let mut common_doc = parse_toml_document(common_content, "common config")?;
    normalize_model_providers_tables(&mut provider_doc);
    normalize_model_providers_tables(&mut common_doc);
    merge_toml_tables(common_doc.as_table_mut(), provider_doc.as_table());
    Ok(common_doc.to_string())
}

/// auth.json merge: only OPENAI_API_KEY/auth_mode are ours.
pub fn merge_codex_auth_json(existing: &Value, managed: &Value) -> Value {
    merge_codex_auth_json_with_policy(existing, managed, true)
}

pub fn merge_codex_auth_json_with_policy(
    existing: &Value,
    managed: &Value,
    preserve_official_tokens: bool,
) -> Value {
    let mut merged = existing.as_object().cloned().unwrap_or_default();
    if !preserve_official_tokens {
        merged.remove("tokens");
    }
    let api_key = managed.get("OPENAI_API_KEY").and_then(Value::as_str);
    match api_key {
        Some(key) if !key.is_empty() => {
            merged.insert("OPENAI_API_KEY".into(), Value::String(key.into()));
            merged.insert("auth_mode".into(), Value::String("apikey".into()));
        }
        _ => {
            merged.remove("OPENAI_API_KEY");
            if merged
                .get("tokens")
                .and_then(Value::as_object)
                .is_some_and(|t| !t.is_empty())
            {
                merged.insert("auth_mode".into(), Value::String("chatgpt".into()));
            }
        }
    }
    Value::Object(merged)
}

/// Build the final config.toml: existing disk minus previously-managed
/// fields, plus the new managed layer, with the schema header stamped.
pub fn build_written_config_toml(
    existing: &str,
    previous_managed: Option<&str>,
    next_managed: &str,
    sweep_stale_providers: bool,
) -> Result<String, String> {
    build_written_config_toml_with_provider_name(
        existing,
        previous_managed,
        next_managed,
        sweep_stale_providers,
        None,
    )
}

pub fn build_written_config_toml_with_provider_name(
    existing: &str,
    previous_managed: Option<&str>,
    next_managed: &str,
    sweep_stale_providers: bool,
    preferred_provider_name: Option<&str>,
) -> Result<String, String> {
    let mut current = parse_toml_document(existing, "existing config.toml")?;
    let mut next = parse_toml_document(next_managed, "new config.toml")?;
    normalize_model_providers_tables(&mut current);
    normalize_model_providers_tables(&mut next);
    strip_protected_top_level(&mut next);

    // Merge FIRST (overwrites in place, no remove-then-insert), then sweep
    // keys the new layer does not declare. This ordering avoids the
    // toml_edit duplicate-render quirk for root scalars that sit after a
    // table header in the original document.
    merge_toml_tables(current.as_table_mut(), next.as_table());

    if let Some(prev_text) = previous_managed {
        let mut prev = parse_toml_document(prev_text, "previous config.toml")?;
        normalize_model_providers_tables(&mut prev);
        strip_protected_top_level(&mut prev);
        // Only remove fields the NEXT layer no longer declares.
        let mut keep = parse_toml_document(next_managed, "next config.toml")?;
        normalize_model_providers_tables(&mut keep);
        strip_protected_top_level(&mut keep);
        remove_fields_absent_from(current.as_table_mut(), prev.as_table(), keep.as_table());
    }

    if sweep_stale_providers {
        sweep_stale_model_providers(&mut current, next.as_table());
    }

    // Strip reserved built-in IDs from `[model_providers]` (Codex 0.148+ rejects them)
    // and leave root `model_provider` unset for official built-in `openai`.
    if let Some(providers) = current
        .get_mut("model_providers")
        .and_then(|t| t.as_table_mut())
    {
        for reserved in RESERVED_CODEX_PROVIDER_IDS {
            providers.remove(reserved);
        }
        if providers.is_empty() {
            current.as_table_mut().remove("model_providers");
        }
    }
    if current
        .get("model_provider")
        .and_then(|v| v.as_str())
        .is_some_and(|s| s.trim() == "openai")
    {
        current.as_table_mut().remove("model_provider");
    }

    ensure_model_provider_names(&mut current, preferred_provider_name);
    normalize_codex_wire_api_for_disk(&mut current);

    let content = current.to_string();
    if content.trim_start().starts_with("#:schema") {
        Ok(content)
    } else {
        Ok(format!("#:schema none\n{content}"))
    }
}

/// Remove `previous` fields that `keep` no longer declares (previous keys
/// that survived into the next layer belong to the new provider).
fn remove_fields_absent_from(
    current: &mut toml_edit::Table,
    previous: &toml_edit::Table,
    keep: &toml_edit::Table,
) {
    let mut to_remove = vec![];
    for (key, previous_item) in previous.iter() {
        if keep.contains_key(key) {
            continue;
        }
        let should_remove = if let Some(current_item) = current.get_mut(key) {
            match previous_item {
                toml_edit::Item::Table(prev_child) => {
                    if let Some(cur_child) = current_item.as_table_mut() {
                        let keep_child = keep.get(key).and_then(|i| i.as_table());
                        match keep_child {
                            Some(kc) => {
                                remove_fields_absent_from(cur_child, prev_child, kc);
                                cur_child.is_empty()
                            }
                            None => true,
                        }
                    } else {
                        true
                    }
                }
                _ => true,
            }
        } else {
            false
        };
        if should_remove {
            to_remove.push(key.to_string());
        }
    }
    for key in to_remove {
        current.remove(&key);
    }
}

/// Normalize `model_providers` and each `model_providers.<id>` entry from
/// inline tables into standard TOML tables so `toml_edit` renders clean
/// `[model_providers.<id>]` sections and table-based helpers never skip entries.
pub fn normalize_model_providers_tables(doc: &mut toml_edit::DocumentMut) {
    let converted_root = doc
        .get("model_providers")
        .and_then(|item| item.as_inline_table())
        .map(|inline| {
            let mut tbl = inline.clone().into_table();
            tbl.set_implicit(true);
            tbl
        });
    if let Some(tbl) = converted_root {
        doc.as_table_mut()
            .insert("model_providers", toml_edit::Item::Table(tbl));
    }

    let Some(providers) = doc
        .get_mut("model_providers")
        .and_then(|t| t.as_table_mut())
    else {
        return;
    };

    let keys: Vec<String> = providers.iter().map(|(k, _)| k.to_string()).collect();
    for key in keys {
        let converted_child = providers
            .get(&key)
            .and_then(|item| item.as_inline_table())
            .map(|inline| inline.clone().into_table());
        if let Some(tbl) = converted_child {
            providers.insert(&key, toml_edit::Item::Table(tbl));
        }
    }

    if !providers.is_empty() && providers.iter().all(|(_, item)| item.is_table()) {
        providers.set_implicit(true);
    }
}

/// Ensure every `[model_providers.<id>]` table declares a non-empty `name`.
/// Codex CLI rejects `config.toml` when any `model_providers.*` entry omits `name`.
pub fn ensure_model_provider_names(doc: &mut toml_edit::DocumentMut, preferred_name: Option<&str>) {
    normalize_model_providers_tables(doc);

    let active_selector = doc
        .get("model_provider")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let Some(providers) = doc
        .get_mut("model_providers")
        .and_then(|t| t.as_table_mut())
    else {
        return;
    };

    let total_providers = providers.len();
    let trimmed_preferred = preferred_name.map(str::trim).filter(|s| !s.is_empty());

    for (key, item) in providers.iter_mut() {
        let key_name = key.to_string();
        let Some(tbl) = item.as_table_mut() else {
            continue;
        };
        let has_name = tbl
            .get("name")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.trim().is_empty());
        if !has_name {
            let resolved = if active_selector.as_deref() == Some(key_name.as_str())
                || total_providers == 1
            {
                trimmed_preferred.unwrap_or(key_name.as_str())
            } else {
                key_name.as_str()
            };
            tbl.insert("name", toml_edit::value(resolved));
        }
    }
}

/// Normalize deprecated `wire_api = "chat"` / `"openai_chat"` values to `"responses"`
/// when writing `~/.codex/config.toml` to disk (Codex CLI 0.149+/0.179+ rejects `"chat"`).
/// Call this only on disk writes — keep `store.json` settings/meta intact so the dialog
/// and Local Gateway still preserve `"chat"` translation intent.
pub fn normalize_codex_wire_api_for_disk(doc: &mut toml_edit::DocumentMut) {
    let Some(providers) = doc
        .get_mut("model_providers")
        .and_then(|t| t.as_table_mut())
    else {
        return;
    };
    for (_, item) in providers.iter_mut() {
        let Some(tbl) = item.as_table_mut() else {
            continue;
        };
        if let Some(wa) = tbl.get("wire_api").and_then(|v| v.as_str())
            && matches!(wa.trim().to_ascii_lowercase().as_str(), "chat" | "openai_chat")
        {
            tbl.insert("wire_api", toml_edit::value("responses"));
        }
    }
}

/// Populate `experimental_bearer_token` on custom third-party `[model_providers.<id>]`
/// tables (Codex 0.149+ no longer reads `OPENAI_API_KEY` from `auth.json` for custom
/// providers), skipping tables that already declare their own `env_key` or auth headers.
pub fn ensure_custom_provider_bearer_token(toml_text: &str, api_key: &str) -> String {
    let trimmed_key = api_key.trim();
    if trimmed_key.is_empty() {
        return toml_text.to_string();
    }
    let Ok(mut doc) = parse_toml_document(toml_text, "config") else {
        return toml_text.to_string();
    };
    normalize_model_providers_tables(&mut doc);
    let active_selector = doc
        .get("model_provider")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let Some(providers) = doc
        .get_mut("model_providers")
        .and_then(|t| t.as_table_mut())
    else {
        return toml_text.to_string();
    };

    let target_key = active_selector
        .filter(|sel| *sel != "openai" && providers.contains_key(sel))
        .or_else(|| {
            providers
                .iter()
                .map(|(k, _)| k.to_string())
                .find(|k| k != "openai")
        });

    if let Some(key) = target_key
        && let Some(tbl) = providers.get_mut(&key).and_then(|t| t.as_table_mut())
    {
        let has_env_key = tbl
            .get("env_key")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.trim().is_empty());
        let has_external_auth = tbl.get("auth").is_some()
            || tbl.get("aws").is_some()
            || tbl
                .get("http_headers")
                .and_then(|h| h.as_table_like())
                .is_some_and(|h| h.iter().any(|(hk, _)| hk.eq_ignore_ascii_case("authorization")));
        if !has_env_key && !has_external_auth {
            tbl.insert("experimental_bearer_token", toml_edit::value(trimmed_key));
            // Strip non-standard `api_key` from TOML provider table once bearer token is set.
            tbl.remove("api_key");
        }
    }

    doc.to_string()
}

/// Remove `[model_providers.*]` tables and root `model_provider` from
/// `current` when the incoming layer doesn't declare them.
fn sweep_stale_model_providers(current: &mut toml_edit::DocumentMut, next: &toml_edit::Table) {
    let next_providers: std::collections::HashSet<String> = next
        .get("model_providers")
        .and_then(|t| t.as_table())
        .map(|t| t.iter().map(|(k, _)| k.to_string()).collect())
        .unwrap_or_default();

    // The root selector is overwritten by the merge when the new layer
    // declares it; only remove it when the new layer has no selector
    // (avoids remove+insert duplicate renders on docs where the key sits
    // after a table header — a toml_edit position quirk).
    if !next.contains_key("model_provider") {
        current.as_table_mut().remove("model_provider");
    }

    // Drop provider tables the new layer doesn't declare.
    let stale: Vec<String> = current
        .get("model_providers")
        .and_then(|t| t.as_table())
        .map(|t| {
            t.iter()
                .map(|(k, _)| k.to_string())
                .filter(|k| !next_providers.contains(k))
                .collect()
        })
        .unwrap_or_default();
    if let Some(existing) = current
        .get_mut("model_providers")
        .and_then(|t| t.as_table_mut())
    {
        for k in &stale {
            existing.remove(k);
        }
        if existing.is_empty() {
            current.as_table_mut().remove("model_providers");
        }
    }
}

/// The provider record's settings_config for Codex is TOML text or JSON containing config/toml.
fn provider_toml_text(record_settings: &str) -> String {
    // UI/presets store Codex config as {"config":"..."} or {"toml":"..."};
    // imported legacy records may still contain raw TOML text.
    let trimmed = record_settings.trim();
    if trimmed.starts_with('{') {
        serde_json::from_str::<Value>(trimmed)
            .ok()
            .and_then(|value| {
                value
                    .get("config")
                    .or_else(|| value.get("toml"))
                    .and_then(Value::as_str)
                    .map(String::from)
            })
            .unwrap_or_default()
    } else {
        trimmed.to_string()
    }
}

/// Extract the managed api key from JSON auth or TOML text.
fn extract_provider_api_key(record_settings: &str, provider_toml: &str) -> Option<String> {
    let trimmed = record_settings.trim();
    if trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            if let Some(auth) = val.get("auth").and_then(Value::as_object) {
                if let Some(k) = auth
                    .get("OPENAI_API_KEY")
                    .or_else(|| auth.get("api_key"))
                    .or_else(|| auth.get("token"))
                    .and_then(Value::as_str)
                {
                    if !k.trim().is_empty() {
                        return Some(k.trim().to_string());
                    }
                }
            }
        }
    }
    let doc = parse_toml_document(provider_toml, "provider config").ok()?;
    if let Some(key) = doc.get("model_providers").and_then(|t| t.as_table_like()) {
        for (_, item) in key.iter() {
            if let Some(tbl) = item.as_table_like() {
                if let Some(k) = tbl
                    .get("experimental_bearer_token")
                    .or_else(|| tbl.get("api_key"))
                    .and_then(|v| v.as_str())
                {
                    let kt = k.trim();
                    if !kt.is_empty() {
                        return Some(kt.to_string());
                    }
                }
            }
        }
    }
    if let Some(k) = doc
        .get("experimental_bearer_token")
        .and_then(|v| v.as_str())
    {
        let kt = k.trim();
        if !kt.is_empty() {
            return Some(kt.to_string());
        }
    }
    None
}

/// Canonical reasoning effort levels Codex CLI understands, with the same
/// descriptions the official Codex catalog templates use. `none` disables thinking.
pub const CODEX_REASONING_LEVEL_DESCRIPTIONS: &[(&str, &str)] = &[
    ("none", "Disable Thinking"),
    ("minimal", "Minimal reasoning"),
    ("low", "Fast responses with lighter reasoning"),
    (
        "medium",
        "Balances speed and reasoning depth for everyday tasks",
    ),
    ("high", "Greater reasoning depth for complex problems"),
    ("xhigh", "Extra high reasoning depth for complex problems"),
    ("max", "Maximum reasoning depth for the hardest problems"),
    ("ultra", "Ultra reasoning depth"),
];

pub fn codex_reasoning_level_description(effort: &str) -> Option<&'static str> {
    CODEX_REASONING_LEVEL_DESCRIPTIONS
        .iter()
        .find(|(candidate, _)| *candidate == effort)
        .map(|(_, description)| *description)
}

/// User-declared levels normalized to the canonical efforts Codex understands,
/// in canonical (lowest -> highest) order regardless of declaration order.
pub fn codex_canonical_efforts(levels: &[String]) -> Vec<&'static str> {
    let normalized: Vec<String> = levels
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    CODEX_REASONING_LEVEL_DESCRIPTIONS
        .iter()
        .filter(|(effort, _)| normalized.iter().any(|candidate| candidate == effort))
        .map(|(effort, _)| *effort)
        .collect()
}

fn codex_supported_reasoning_levels(efforts: &[&str]) -> Value {
    let entries: Vec<Value> = efforts
        .iter()
        .map(|effort| {
            let description = codex_reasoning_level_description(effort)
                .expect("canonical effort always has a description");
            serde_json::json!({ "effort": effort, "description": description })
        })
        .collect();
    Value::Array(entries)
}

fn default_codex_efforts_for_model(slug: &str) -> Vec<&'static str> {
    let id = slug.trim().to_ascii_lowercase();
    if id.contains("gpt-5.6")
        || id.contains("gpt-5-6")
        || id.contains("gpt-6")
    {
        vec!["low", "medium", "high", "xhigh", "max"]
    } else if id.contains("gpt-5.2")
        || id.contains("gpt-5-2")
        || id.contains("gpt-5.3")
        || id.contains("gpt-5-3")
        || id.contains("gpt-5.4")
        || id.contains("gpt-5-4")
        || id.contains("gpt-5.5")
        || id.contains("gpt-5-5")
        || id == "o3"
        || id.starts_with("o3-")
        || id == "o4-mini"
        || id.starts_with("o4-mini-")
    {
        vec!["none", "low", "medium", "high", "xhigh"]
    } else {
        vec!["low", "medium", "high"]
    }
}

fn extract_raw_reasoning_levels(entry: &Value) -> Vec<String> {
    let raw = entry
        .get("reasoningLevels")
        .or_else(|| entry.get("reasoning_levels"));
    match raw {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(String::from)
            .collect(),
        _ => Vec::new(),
    }
}

/// Build a Codex-CLI-compatible `model_catalog.json` document from UI `modelCatalog.models`
/// entries, matching `cc-switch`'s `codex_catalog_model_entry` + DeepSeek catalog template.
pub fn build_codex_catalog_json(ui_models: &[Value]) -> Option<Value> {
    let mut entries = Vec::new();
    for (idx, m) in ui_models.iter().enumerate() {
        let Some(obj) = m.as_object() else {
            continue;
        };
        let has_full_cli_entry = obj
            .get("slug")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
            && obj
                .get("base_instructions")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
            && obj
                .get("supported_reasoning_levels")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty());

        if has_full_cli_entry {
            let mut full = obj.clone();
            let raw_levels = extract_raw_reasoning_levels(m);
            let canonical = codex_canonical_efforts(&raw_levels);
            if !canonical.is_empty() {
                full.insert(
                    "supported_reasoning_levels".into(),
                    codex_supported_reasoning_levels(&canonical),
                );
                let explicit_default = obj
                    .get("defaultReasoningLevel")
                    .or_else(|| obj.get("default_reasoning_level"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .map(str::to_ascii_lowercase);
                let resolved_default = explicit_default
                    .as_deref()
                    .filter(|d| canonical.contains(d))
                    .or_else(|| canonical.iter().copied().find(|&e| e == "high"))
                    .or_else(|| canonical.iter().copied().find(|&e| e == "medium"))
                    .or_else(|| canonical.last().copied());
                if let Some(def) = resolved_default {
                    full.insert("default_reasoning_level".into(), Value::String(def.into()));
                }
            }
            entries.push(Value::Object(full));
            continue;
        }

        let slug = obj
            .get("model")
            .or_else(|| obj.get("slug"))
            .or_else(|| obj.get("id"))
            .or_else(|| obj.get("displayName"))
            .or_else(|| obj.get("display_name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let Some(slug) = slug else {
            continue;
        };

        let display_name = obj
            .get("displayName")
            .or_else(|| obj.get("display_name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(slug);

        let description = obj
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("Custom model {display_name}"));

        let parsed_cw = obj
            .get("contextWindow")
            .or_else(|| obj.get("context_window"))
            .and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
            })
            .filter(|&n| n > 0);
        let context_window = parsed_cw.unwrap_or_else(|| {
            let low = slug.to_ascii_lowercase();
            if low.contains("gpt-5") || low.contains("gpt-6") {
                272_000
            } else {
                128_000
            }
        });

        let raw_levels = extract_raw_reasoning_levels(m);
        let canonical = codex_canonical_efforts(&raw_levels);
        let efforts = if canonical.is_empty() {
            default_codex_efforts_for_model(slug)
        } else {
            canonical
        };

        let explicit_default = obj
            .get("defaultReasoningLevel")
            .or_else(|| obj.get("default_reasoning_level"))
            .and_then(Value::as_str)
            .map(str::trim)
            .map(str::to_ascii_lowercase);
        let default_level = explicit_default
            .as_deref()
            .filter(|d| efforts.contains(d))
            .or_else(|| efforts.iter().copied().find(|&e| e == "high"))
            .or_else(|| efforts.iter().copied().find(|&e| e == "medium"))
            .or_else(|| efforts.last().copied())
            .unwrap_or("high");

        let base_instructions = obj
            .get("base_instructions")
            .or_else(|| obj.get("baseInstructions"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("You are Codex, an agentic coding assistant.");

        entries.push(serde_json::json!({
            "slug": slug,
            "display_name": display_name,
            "description": description,
            "default_reasoning_level": default_level,
            "supported_reasoning_levels": codex_supported_reasoning_levels(&efforts),
            "shell_type": "shell_command",
            "visibility": "list",
            "minimal_client_version": "0.144.0",
            "supported_in_api": true,
            "availability_nux": Value::Null,
            "upgrade": Value::Null,
            "priority": 1000 + idx as i64,
            "base_instructions": base_instructions,
            "model_messages": {
                "instructions_template": base_instructions,
                "instructions_variables": {
                    "personality_default": "",
                    "personality_friendly": "",
                    "personality_pragmatic": ""
                },
                "approvals": Value::Null
            },
            "experimental_supported_tools": [],
            "supports_search_tool": false,
            "default_service_tier": Value::Null,
            "supports_reasoning_summaries": true,
            "reasoning_summary_format": "experimental",
            "default_reasoning_summary": "none",
            "support_verbosity": false,
            "default_verbosity": "low",
            "apply_patch_tool_type": "freeform",
            "web_search_tool_type": "text",
            "supports_image_detail_original": true,
            "truncation_policy": {
                "mode": "tokens",
                "limit": 10000
            },
            "supports_parallel_tool_calls": true,
            "tool_mode": Value::Null,
            "multi_agent_version": "v2",
            "use_responses_lite": false,
            "include_skills_usage_instructions": false,
            "auto_review_model_override": Value::Null,
            "context_window": context_window,
            "max_context_window": context_window,
            "effective_context_window_percent": 95,
            "auto_compact_token_limit": Value::Null,
            "input_modalities": ["text", "image"],
            "prefer_websockets": false
        }));
    }

    if entries.is_empty() {
        None
    } else {
        Some(serde_json::json!({ "models": entries }))
    }
}

/// Set or clear top-level `model_catalog_json` on Codex `config.toml` without
/// corrupting `[table]` sections or clobbering a user's non-managed catalog path.
fn set_or_clear_root_model_catalog_json(toml_text: &str, catalog_path: Option<&str>) -> String {
    let has_schema_prefix = toml_text.trim_start().starts_with("#:schema");
    let Ok(mut doc) = parse_toml_document(toml_text, "config.toml") else {
        return toml_text.to_string();
    };
    match catalog_path {
        Some(path_str) => {
            doc.as_table_mut()
                .insert("model_catalog_json", toml_edit::value(path_str));
        }
        None => {
            let is_managed = doc
                .get("model_catalog_json")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s.contains("cc-switch-model-catalog.json"));
            if is_managed {
                doc.as_table_mut().remove("model_catalog_json");
            }
        }
    }
    let content = doc.to_string();
    if has_schema_prefix && !content.trim_start().starts_with("#:schema") {
        format!("#:schema none\n{content}")
    } else {
        content
    }
}

/// Render the merged Codex `config.toml` for a provider record and return
/// `(toml_text, extracted_api_key)`. Shared by `CodexAdapter::apply` and
/// Gateway live backup updates so both preserve user sections, normalize
/// inline tables, guarantee non-empty `model_providers.*.name`, and populate
/// `experimental_bearer_token` for custom providers.
pub fn render_codex_config_for_provider(
    existing_cfg: &str,
    common_toml: &str,
    provider: &crate::providers::ProviderRecord,
) -> Result<(String, Option<String>), String> {
    let raw_provider_toml = provider_toml_text(&provider.settings_config);
    let common_toml = common_toml.trim().to_string();

    let has_custom_base_url = parse_toml_document(&raw_provider_toml, "provider config")
        .ok()
        .and_then(|doc| {
            doc.get("model_providers")
                .and_then(|t| t.as_table_like())
                .map(|mp| {
                    mp.iter().any(|(k, v)| {
                        k != "openai"
                            && v.as_table_like()
                                .and_then(|t| t.get("base_url"))
                                .and_then(|b| b.as_str())
                                .is_some_and(|s| !s.trim().is_empty())
                    })
                })
        })
        .unwrap_or(false);
    let is_official = crate::providers::is_official_provider(ToolId::Codex, &provider.id)
        || (provider.category == "official" && !has_custom_base_url)
        || raw_provider_toml.contains("model_provider = \"openai\"");
    let unify_history = std::env::var("AITOOLPLUS_CODEX_UNIFY_HISTORY")
        .ok()
        .map(|v| v == "1")
        .unwrap_or(false);

    let provider_toml = if is_official && unify_history {
        crate::codex_history::inject_codex_unified_session_bucket(&raw_provider_toml)
            .unwrap_or_else(|_| raw_provider_toml.clone())
    } else if is_official && !unify_history {
        crate::codex_history::strip_codex_unified_session_bucket(&raw_provider_toml)
            .unwrap_or_else(|_| raw_provider_toml.clone())
    } else {
        raw_provider_toml
    };

    // Managed layer for this provider.
    let next_managed = append_toml_configs(&provider_toml, &common_toml)?;

    // Remove the previous provider's footprint: any root `model_provider`
    // + `[model_providers.*]` tables the new layer does not declare.
    let extracted_api_key = extract_provider_api_key(&provider.settings_config, &provider_toml);
    let mut final_toml = build_written_config_toml_with_provider_name(
        existing_cfg,
        Some(&provider_toml),
        &next_managed,
        true,
        Some(&provider.name),
    )?;

    if !is_official {
        if let Some(ref api_key) = extracted_api_key {
            final_toml = ensure_custom_provider_bearer_token(&final_toml, api_key);
        } else if let Ok(mut doc) = parse_toml_document(&final_toml, "final config")
            && let Ok(next_doc) = parse_toml_document(&next_managed, "next config")
        {
            let mut changed = false;
            if let Some(mps) = doc.get_mut("model_providers").and_then(|t| t.as_table_mut()) {
                for (k, item) in mps.iter_mut() {
                    let next_tbl = next_doc
                        .get("model_providers")
                        .and_then(|t| t.as_table_like())
                        .and_then(|t| t.get(k.get()))
                        .and_then(|t| t.as_table_like());
                    let next_has_bearer =
                        next_tbl.is_some_and(|t| t.contains_key("experimental_bearer_token"));
                    let next_has_api_key = next_tbl.is_some_and(|t| t.contains_key("api_key"));
                    if let Some(tbl) = item.as_table_mut() {
                        if !next_has_bearer && tbl.remove("experimental_bearer_token").is_some() {
                            changed = true;
                        }
                        if !next_has_api_key && tbl.remove("api_key").is_some() {
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                final_toml = doc.to_string();
            }
        }
    }
    // Sweep cleared optional top-level fields (`model_reasoning_effort`) absent from `next_managed`.
    if let Ok(mut doc) = parse_toml_document(&final_toml, "final config")
        && let Ok(next_doc) = parse_toml_document(&next_managed, "next config")
        && !next_doc.contains_key("model_reasoning_effort")
        && doc.as_table_mut().remove("model_reasoning_effort").is_some()
    {
        final_toml = doc.to_string();
    }

    Ok((final_toml, extracted_api_key))
}

impl ToolAdapter for CodexAdapter {
    fn tool(&self) -> ToolId {
        ToolId::Codex
    }

    fn apply(&self, ctx: &ApplyCtx) -> Result<AppliedReport, ApplyError> {
        let root = ctx.paths.tool_root(ToolId::Codex);
        let cfg = root.join("config.toml");
        let auth = root.join("auth.json");
        let mut files = vec![];

        // Existing disk state.
        let existing_cfg = if cfg.exists() {
            std::fs::read_to_string(&cfg).unwrap_or_default()
        } else {
            String::new()
        };
        if cfg.exists() {
            backup_file(ctx.paths, ToolId::Codex, &cfg);
        }

        let _ = ctx.strategy; // Codex uses its own TOML-layer merge.

        // Handle model catalog if present in provider settings
        let mut catalog_file_opt = None;
        if let Ok(val) = serde_json::from_str::<Value>(&ctx.provider.settings_config) {
            if let Some(models) = val
                .get("modelCatalog")
                .and_then(|mc| mc.get("models"))
                .and_then(Value::as_array)
            {
                if let Some(cat_val) = build_codex_catalog_json(models) {
                    let cat_path = root.join("cc-switch-model-catalog.json");
                    let cat_text = serde_json::to_string_pretty(&cat_val).unwrap_or_default();
                    write_atomic(&cat_path, &cat_text)?;
                    files.push(cat_path.clone());
                    catalog_file_opt = Some(cat_path);
                }
            }
        }

        let (mut final_toml, extracted_api_key) =
            render_codex_config_for_provider(&existing_cfg, ctx.common_config, ctx.provider)
                .map_err(ApplyError::Message)?;

        let cat_str_opt = catalog_file_opt.map(|p| p.to_string_lossy().replace('\\', "/"));
        final_toml = set_or_clear_root_model_catalog_json(&final_toml, cat_str_opt.as_deref());

        write_atomic(&cfg, &final_toml)?;
        files.push(cfg);

        // auth.json: always reconcile managed fields, keep OAuth runtime data.
        let is_official = crate::providers::is_official_provider(ToolId::Codex, &ctx.provider.id)
            || (ctx.provider.category == "official" && ctx.provider.resolve_credentials(ToolId::Codex).0.trim().is_empty());
        let existing_auth: Value = if auth.exists() {
            serde_json::from_str(&std::fs::read_to_string(&auth).unwrap_or_default())
                .unwrap_or(Value::Object(Map::new()))
        } else {
            Value::Object(Map::new())
        };
        let has_oauth_tokens = existing_auth
            .get("tokens")
            .and_then(Value::as_object)
            .is_some_and(|t| !t.is_empty());
        let preserve = std::env::var("AITOOLPLUS_CODEX_PRESERVE_AUTH")
            .ok()
            .map(|value| value == "1")
            .unwrap_or(true);
        let managed = if is_official || (preserve && has_oauth_tokens) {
            Value::Object(Map::new())
        } else if let Some(api_key) = extracted_api_key {
            serde_json::json!({ "OPENAI_API_KEY": api_key })
        } else {
            Value::Object(Map::new())
        };
        if auth.exists() || !managed.as_object().is_some_and(|o| o.is_empty()) {
            let merged = merge_codex_auth_json_with_policy(&existing_auth, &managed, preserve);
            if merged != existing_auth || !auth.exists() {
                if auth.exists() {
                    backup_file(ctx.paths, ToolId::Codex, &auth);
                }
                write_atomic(&auth, &serde_json::to_string_pretty(&merged).unwrap())?;
                files.push(auth);
            }
        }

        Ok(AppliedReport { files })
    }

    fn read_current(&self, paths: &Paths) -> Result<Value, ApplyError> {
        let path = paths.primary_config(ToolId::Codex);
        if !path.exists() {
            return Ok(Value::Object(Map::new()));
        }
        let raw = std::fs::read_to_string(&path)?;
        Ok(serde_json::json!({ "toml": raw }))
    }

    fn prompt_file(&self, paths: &Paths) -> Option<std::path::PathBuf> {
        Some(paths.tool_root(ToolId::Codex).join("AGENTS.md"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MergeStrategy;
    use crate::providers::ProviderRecord;

    fn setup() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("data"));
        (dir, paths)
    }

    fn ctx<'a>(paths: &'a Paths, p: &'a ProviderRecord) -> ApplyCtx<'a> {
        ApplyCtx {
            paths,
            common_config: "",
            provider: p,
            strategy: MergeStrategy::default(),
            provider_optional: false,
        }
    }

    #[test]
    fn provider_overlays_common() {
        let provider = "model = \"glm-5.2\"\nmodel_reasoning_effort = \"high\"\n";
        let common = "approval_policy = \"never\"\nmodel = \"gpt-5.4\"\n";
        let merged = append_toml_configs(provider, common).unwrap();
        let doc = parse_toml_document(&merged, "merged").unwrap();
        assert_eq!(doc["model"].as_str(), Some("glm-5.2"));
        assert_eq!(doc["model_reasoning_effort"].as_str(), Some("high"));
        assert_eq!(doc["approval_policy"].as_str(), Some("never"));
    }

    #[test]
    fn provider_tables_merge_into_common_tables() {
        let provider = "[model_providers.custom]\nname = \"custom\"\n";
        let common = "[model_providers.custom]\nwire_api = \"responses\"\n";
        let merged = append_toml_configs(provider, common).unwrap();
        let doc = parse_toml_document(&merged, "merged").unwrap();
        assert_eq!(
            doc["model_providers"]["custom"]["name"].as_str(),
            Some("custom")
        );
        assert_eq!(
            doc["model_providers"]["custom"]["wire_api"].as_str(),
            Some("responses")
        );
    }

    #[test]
    fn empty_layers_pass_through() {
        assert_eq!(append_toml_configs("", "a = 1").unwrap(), "a = 1");
        assert_eq!(append_toml_configs("b = 2", "").unwrap(), "b = 2");
    }

    #[test]
    fn write_preserves_mcp_and_oauth_and_stamps_schema() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".codex").join("config.toml");
        let auth = paths.home.join(".codex").join("auth.json");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        // Realistic layout: root scalars before any table header (in TOML,
        // keys after [mcp_servers.fs] belong to that table, not the root).
        std::fs::write(&cfg, "model_provider = \"old\"\n\n[mcp_servers.fs]\ncommand = \"npx\"\n\n[model_providers.old]\nname = \"old\"\n").unwrap();
        std::fs::write(
            &auth,
            r#"{"OPENAI_API_KEY": "old-key", "tokens": {"access_token": "t"}}"#,
        )
        .unwrap();

        let mut p = ProviderRecord::new("My Provider", "custom");
        p.settings_config = "model_provider = \"my-provider\"\n\n[model_providers.my-provider]\nname = \"my-provider\"\nbase_url = \"https://api.example.com/v1\"\nwire_api = \"responses\"\napi_key = \"sk-1\"\n".into();

        let report = CodexAdapter.apply(&ctx(&paths, &p)).unwrap();
        assert_eq!(report.files.len(), 2);

        let toml = std::fs::read_to_string(&cfg).unwrap();
        assert!(toml.starts_with("#:schema none"), "schema header missing");
        assert!(toml.contains("[mcp_servers.fs]"), "mcp lost");
        assert!(toml.contains("model_provider = \"my-provider\""));
        assert!(toml.contains("[model_providers.my-provider]"));
        assert!(toml.contains("base_url = \"https://api.example.com/v1\""));
        assert!(
            toml.contains("experimental_bearer_token = \"sk-1\""),
            "custom bearer token missing in config.toml: {toml}"
        );
        assert!(
            !toml.contains("[model_providers.old]"),
            "previous provider table kept"
        );
        assert!(
            !toml.contains("model_provider = \"old\""),
            "dangling model_provider kept"
        );

        let auth_v: Value = serde_json::from_str(&std::fs::read_to_string(&auth).unwrap()).unwrap();
        // With preserve_official_auth enabled (default) and ChatGPT OAuth tokens present,
        // auth.json preserves OAuth tokens & reverts auth_mode to chatgpt while config.toml
        // carries experimental_bearer_token.
        assert!(auth_v.get("OPENAI_API_KEY").is_none());
        assert_eq!(auth_v["auth_mode"], "chatgpt");
        assert_eq!(
            auth_v["tokens"]["access_token"], "t",
            "oauth runtime data lost"
        );
    }

    #[test]
    fn auth_preservation_policy() {
        let existing = serde_json::json!({
            "tokens": {"access_token": "t"},
            "other": true
        });
        let managed = serde_json::json!({"OPENAI_API_KEY": "k"});
        let preserved = merge_codex_auth_json_with_policy(&existing, &managed, true);
        assert_eq!(preserved["tokens"]["access_token"], "t");
        let removed = merge_codex_auth_json_with_policy(&existing, &managed, false);
        assert!(removed.get("tokens").is_none());
        assert_eq!(removed["other"], true);
    }

    #[test]
    fn empty_api_key_removes_managed_and_marks_chatgpt() {
        let existing = serde_json::json!({
            "OPENAI_API_KEY": "old",
            "tokens": {"id_token": "x"},
        });
        let merged = merge_codex_auth_json(&existing, &serde_json::json!({}));
        assert!(merged.get("OPENAI_API_KEY").is_none());
        assert_eq!(merged["auth_mode"], "chatgpt");
        assert_eq!(merged["tokens"]["id_token"], "x");
    }

    #[test]
    fn empty_provider_keeps_common_only() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".codex").join("config.toml");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();

        let mut p = ProviderRecord::new("P", "custom");
        p.settings_config = "{}".into(); // JSON-shaped -> treated as empty TOML
        let mut c = ctx(&paths, &p);
        c.common_config = "approval_policy = \"never\"";
        let report = CodexAdapter.apply(&c).unwrap();
        let toml = std::fs::read_to_string(&report.files[0]).unwrap();
        assert!(toml.contains("approval_policy = \"never\""));
    }

    #[test]
    fn test_codex_adapter_unified_session_history_injection() {
        let (_dir, paths) = setup();
        let mut p = ProviderRecord::new("OpenAI 官方 / Official", "official");
        p.id = "codex-official".into();
        p.settings_config = "model_provider = \"openai\"\n\n[model_providers.openai]\nname = \"OpenAI\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n".into();

        // 1. Without unification env var: Codex 0.148+ forbids [model_providers.openai];
        // official direct mode leaves model_provider unset (implicit built-in openai).
        unsafe {
            std::env::set_var("AITOOLPLUS_CODEX_UNIFY_HISTORY", "0");
        }
        let report = CodexAdapter.apply(&ctx(&paths, &p)).unwrap();
        let toml = std::fs::read_to_string(&report.files[0]).unwrap();
        assert!(!toml.contains("model_provider = \"openai\""), "must omit built-in selector: {toml}");
        assert!(!toml.contains("[model_providers.openai]"), "must omit reserved table: {toml}");

        // 2. With unification env var: writes custom unified table
        unsafe {
            std::env::set_var("AITOOLPLUS_CODEX_UNIFY_HISTORY", "1");
        }
        let report = CodexAdapter.apply(&ctx(&paths, &p)).unwrap();
        let toml = std::fs::read_to_string(&report.files[0]).unwrap();
        assert!(toml.contains("model_provider = \"custom\""));
        assert!(toml.contains("[model_providers.custom]"));
        assert!(toml.contains("requires_openai_auth = true"));
        assert!(!toml.contains("[model_providers.openai]"));

        // Clean up env
        unsafe {
            std::env::remove_var("AITOOLPLUS_CODEX_UNIFY_HISTORY");
        }
    }

    #[test]
    fn heals_missing_model_provider_name_on_apply() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".codex").join("config.toml");

        let mut p = ProviderRecord::new("My Relay", "custom");
        p.settings_config = serde_json::json!({
            "config": "model_provider = \"custom\"\n\n[model_providers.custom]\nbase_url = \"https://relay.example.com/v1\"\nwire_api = \"responses\"\napi_key = \"sk-1\"\n"
        })
        .to_string();

        CodexAdapter.apply(&ctx(&paths, &p)).unwrap();
        let written = std::fs::read_to_string(&cfg).unwrap();
        let doc = parse_toml_document(&written, "written").unwrap();
        assert_eq!(
            doc["model_providers"]["custom"]["name"].as_str(),
            Some("My Relay")
        );
        assert_eq!(
            doc["model_providers"]["custom"]["experimental_bearer_token"].as_str(),
            Some("sk-1")
        );
        assert!(
            doc["model_providers"]["custom"].get("api_key").is_none(),
            "non-standard api_key should migrate to experimental_bearer_token: {written}"
        );
    }

    #[test]
    fn codex_model_catalog_writes_valid_cli_schema_and_root_toml_key() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".codex").join("config.toml");
        let cat_path = paths.home.join(".codex").join("cc-switch-model-catalog.json");

        let mut p = ProviderRecord::new("GPT-6 Provider", "custom");
        p.settings_config = serde_json::json!({
            "auth": { "OPENAI_API_KEY": "sk-test" },
            "config": "model = \"gpt-6.2-astra\"\nmodel_reasoning_effort = \"max\"\nmodel_provider = \"custom\"\n\n[model_providers.custom]\nname = \"GPT-6 Provider\"\nbase_url = \"https://api.example.com/v1\"\nwire_api = \"responses\"\n",
            "modelCatalog": {
                "models": [
                    {
                        "displayName": "GPT-6.2 Astra",
                        "model": "gpt-6.2-astra",
                        "contextWindow": "272000",
                        "reasoningLevels": ["max", "low", "bogus", "xhigh", "medium", "high"]
                    },
                    {
                        "displayName": "Minimal Only",
                        "model": "no-think-model",
                        "contextWindow": 64000,
                        "reasoningLevels": ["none"]
                    }
                ]
            }
        })
        .to_string();

        CodexAdapter.apply(&ctx(&paths, &p)).unwrap();

        let written_toml = std::fs::read_to_string(&cfg).unwrap();
        let doc = parse_toml_document(&written_toml, "written").unwrap();
        assert_eq!(doc["model_reasoning_effort"].as_str(), Some("max"));
        // Root `model_catalog_json` must live at TOML root, NOT nested under [model_providers.custom].
        let root_cat = doc
            .get("model_catalog_json")
            .and_then(|v| v.as_str())
            .expect("model_catalog_json must be a top-level string key");
        assert!(root_cat.ends_with("cc-switch-model-catalog.json"));
        assert!(
            doc["model_providers"]["custom"].get("model_catalog_json").is_none(),
            "model_catalog_json leaked into [model_providers.custom]: {written_toml}"
        );

        let catalog_v: Value = serde_json::from_str(&std::fs::read_to_string(&cat_path).unwrap()).unwrap();
        let models = catalog_v["models"].as_array().unwrap();
        assert_eq!(models.len(), 2);

        let m0 = &models[0];
        assert_eq!(m0["slug"], "gpt-6.2-astra");
        assert_eq!(m0["display_name"], "GPT-6.2 Astra");
        assert_eq!(m0["context_window"], 272_000);
        assert_eq!(m0["max_context_window"], 272_000);
        assert!(m0["base_instructions"].as_str().is_some_and(|s| !s.is_empty()));
        assert_eq!(m0["experimental_supported_tools"], serde_json::json!([]));
        assert_eq!(m0["minimal_client_version"], "0.144.0");
        assert_eq!(
            m0["model_messages"]["instructions_template"],
            m0["base_instructions"]
        );
        assert_eq!(m0["shell_type"], "shell_command");
        assert_eq!(m0["visibility"], "list");
        assert_eq!(m0["default_reasoning_level"], "high");
        let efforts: Vec<&str> = m0["supported_reasoning_levels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["effort"].as_str().unwrap())
            .collect();
        // Canonical order preserved & unknown efforts dropped.
        assert_eq!(efforts, vec!["low", "medium", "high", "xhigh", "max"]);
        assert_eq!(
            m0["supported_reasoning_levels"][4]["description"],
            "Maximum reasoning depth for the hardest problems"
        );

        let m1 = &models[1];
        assert_eq!(m1["slug"], "no-think-model");
        assert_eq!(m1["context_window"], 64_000);
        assert_eq!(m1["default_reasoning_level"], "none");
        assert_eq!(m1["supported_reasoning_levels"][0]["effort"], "none");
        assert_eq!(m1["supported_reasoning_levels"][0]["description"], "Disable Thinking");
    }

    #[test]
    fn codex_switching_away_clears_managed_catalog_and_preserves_custom_catalog() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".codex").join("config.toml");

        let mut p_cat = ProviderRecord::new("With Catalog", "custom");
        p_cat.settings_config = serde_json::json!({
            "config": "model = \"gpt-6.2-astra\"\nmodel_provider = \"custom\"\n\n[model_providers.custom]\nname = \"With Catalog\"\nbase_url = \"https://api.example.com/v1\"\nwire_api = \"responses\"\n",
            "modelCatalog": {
                "models": [{ "displayName": "GPT-6.2", "model": "gpt-6.2-astra" }]
            }
        })
        .to_string();
        CodexAdapter.apply(&ctx(&paths, &p_cat)).unwrap();
        let toml_1 = std::fs::read_to_string(&cfg).unwrap();
        assert!(
            parse_toml_document(&toml_1, "toml_1")
                .unwrap()
                .get("model_catalog_json")
                .is_some()
        );

        // Switching to a provider without modelCatalog clears managed model_catalog_json.
        let mut p_plain = ProviderRecord::new("OpenAI Official", "official");
        p_plain.id = "codex-official".into();
        p_plain.settings_config = "model_provider = \"openai\"\n\n[model_providers.openai]\nname = \"OpenAI\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n".into();
        CodexAdapter.apply(&ctx(&paths, &p_plain)).unwrap();
        let toml_2 = std::fs::read_to_string(&cfg).unwrap();
        assert!(
            parse_toml_document(&toml_2, "toml_2")
                .unwrap()
                .get("model_catalog_json")
                .is_none(),
            "managed model_catalog_json should be removed when switching to provider without catalog: {toml_2}"
        );

        // User's own external model_catalog_json path is preserved.
        let existing_custom = "#:schema none\nmodel_catalog_json = \"C:/custom/my-catalog.json\"\n";
        std::fs::write(&cfg, existing_custom).unwrap();
        CodexAdapter.apply(&ctx(&paths, &p_plain)).unwrap();
        let toml_3 = std::fs::read_to_string(&cfg).unwrap();
        assert_eq!(
            parse_toml_document(&toml_3, "toml_3")
                .unwrap()
                .get("model_catalog_json")
                .and_then(|v| v.as_str()),
            Some("C:/custom/my-catalog.json")
        );
    }

    #[test]
    fn codex_adapter_output_loads_cleanly_in_installed_codex_cli() {
        let (_dir, paths) = setup();
        let codex_home = paths.tool_root(ToolId::Codex);
        let mut p = ProviderRecord::new("GPT-6 Live Check", "custom");
        p.settings_config = serde_json::json!({
            "auth": { "OPENAI_API_KEY": "sk-test-cli" },
            "config": "model = \"gpt-6.2-astra\"\nmodel_reasoning_effort = \"max\"\nmodel_provider = \"custom\"\n\n[model_providers.custom]\nname = \"GPT-6 Live Check\"\nbase_url = \"https://example.invalid/v1\"\nwire_api = \"responses\"\n",
            "modelCatalog": {
                "models": [
                    {
                        "displayName": "GPT-6.2 Astra",
                        "model": "gpt-6.2-astra",
                        "contextWindow": "272000",
                        "reasoningLevels": ["none", "minimal", "low", "medium", "high", "xhigh", "max"]
                    }
                ]
            }
        })
        .to_string();

        CodexAdapter.apply(&ctx(&paths, &p)).unwrap();

        let probe = std::process::Command::new("codex")
            .args(["features", "list"])
            .env("CODEX_HOME", &codex_home)
            .output();

        let Ok(out) = probe else {
            // Gracefully skip if codex CLI binary is not installed in the test environment.
            return;
        };
        assert!(
            out.status.success(),
            "installed codex CLI rejected generated config.toml / cc-switch-model-catalog.json:\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn inline_table_model_providers_are_normalized_named_and_swept() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".codex").join("config.toml");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();

        // Case 1: Inline root `model_providers = { ... }` with a stale provider on disk.
        std::fs::write(
            &cfg,
            "model_provider = \"stale\"\nmodel_providers = { stale = { base_url = \"https://old.example/v1\" } }\n\n[projects.'c:\\work']\ntrust_level = \"trusted\"\n",
        )
        .unwrap();

        let mut p1 = ProviderRecord::new("gt-token", "custom");
        p1.settings_config = serde_json::json!({
            "auth": { "OPENAI_API_KEY": "sk-inline-1" },
            "config": "model_provider = \"gt-token\"\nmodel_providers = { gt-token = { base_url = \"https://gt-token.example/v1\", wire_api = \"responses\" } }\n"
        })
        .to_string();

        CodexAdapter.apply(&ctx(&paths, &p1)).unwrap();
        let text1 = std::fs::read_to_string(&cfg).unwrap();
        assert!(
            text1.contains("[model_providers.gt-token]"),
            "expected standard [model_providers.gt-token] table header: {text1}"
        );
        assert!(
            !text1.contains("model_providers = {"),
            "inline model_providers table must be normalized: {text1}"
        );
        let doc1 = parse_toml_document(&text1, "doc1").unwrap();
        assert_eq!(
            doc1["model_providers"]["gt-token"]["name"].as_str(),
            Some("gt-token")
        );
        assert_eq!(
            doc1["model_providers"]["gt-token"]["experimental_bearer_token"].as_str(),
            Some("sk-inline-1")
        );
        assert!(doc1["model_providers"].get("stale").is_none());
        assert!(text1.contains("[projects.'c:\\work']"));

        // Case 2: `[model_providers]` table with inline child `gt-token = { ... }`.
        std::fs::write(&cfg, "").unwrap();
        let mut p2 = ProviderRecord::new("gt-token", "custom");
        p2.settings_config = serde_json::json!({
            "auth": { "OPENAI_API_KEY": "sk-inline-2" },
            "config": "model_provider = \"gt-token\"\n\n[model_providers]\ngt-token = { base_url = \"https://gt-token2.example/v1\", wire_api = \"responses\" }\n"
        })
        .to_string();

        CodexAdapter.apply(&ctx(&paths, &p2)).unwrap();
        let text2 = std::fs::read_to_string(&cfg).unwrap();
        assert!(
            text2.contains("[model_providers.gt-token]"),
            "expected standard [model_providers.gt-token] table header: {text2}"
        );
        assert!(
            !text2.contains("gt-token = {"),
            "inline child provider table must be normalized: {text2}"
        );
        let doc2 = parse_toml_document(&text2, "doc2").unwrap();
        assert_eq!(
            doc2["model_providers"]["gt-token"]["name"].as_str(),
            Some("gt-token")
        );
        assert_eq!(
            doc2["model_providers"]["gt-token"]["experimental_bearer_token"].as_str(),
            Some("sk-inline-2")
        );
    }
}
