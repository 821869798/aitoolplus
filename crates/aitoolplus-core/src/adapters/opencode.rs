//! OpenCode adapter: `opencode.json` / `opencode.jsonc` single-file config.
//!
//! Ported from ai-toolbox `coding/open_code/AGENTS.md` semantics:
//! - Config file priority: explicit path (common_config.config_path) >
//!   `OPENCODE_CONFIG` env > default `~/.config/opencode/opencode.json`;
//!   `.jsonc` wins over `.json` when both exist (JSONC = JSON with comments)
//! - prompt file is `AGENTS.md` **beside the current config file** — never a
//!   hardcoded `~/.config/opencode/AGENTS.md`
//! - model values use `provider_id/model_id`; splitting only on the FIRST
//!   `/` (model ids may themselves contain slashes)
//! - writing must preserve unknown top-level fields (agents, tools, …)

use serde_json::{Map, Value};

use crate::adapters::{
    AppliedReport, ApplyCtx, ApplyError, ToolAdapter, backup_file, merged_payload, write_atomic,
};
use crate::paths::Paths;
use crate::tools::ToolId;

pub struct OpenCodeAdapter;

/// Resolve the effective config file path (upstream priority).
pub fn resolve_config_file(paths: &Paths) -> std::path::PathBuf {
    let root = paths.tool_root(ToolId::OpenCode);
    if let Ok(env) = std::env::var("OPENCODE_CONFIG")
        && !env.trim().is_empty()
    {
        let p = std::path::PathBuf::from(env);
        if p.is_absolute() {
            return p;
        }
    }
    let jsonc = root.join("opencode.jsonc");
    if jsonc.exists() {
        return jsonc;
    }
    root.join("opencode.json")
}

/// Resolve the OpenCode config map key for a stored [`ProviderRecord`].
pub fn provider_key_for(provider: &crate::providers::ProviderRecord) -> String {
    if let Some(pk) = provider
        .settings()
        .get("_providerKey")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return pk.to_string();
    }
    provider
        .id
        .strip_prefix("opencode:")
        .unwrap_or(&provider.id)
        .to_string()
}

/// Enable or disable a single OpenCode provider in `opencode.json` / `opencode.jsonc`
/// without clobbering sibling providers or user top-level settings.
pub fn set_provider_enabled(
    paths: &Paths,
    provider: &crate::providers::ProviderRecord,
    enabled: bool,
) -> Result<Vec<std::path::PathBuf>, String> {
    if enabled {
        let ctx = ApplyCtx {
            paths,
            common_config: "{}",
            provider,
            strategy: crate::config::MergeStrategy::default(),
            provider_optional: false,
        };
        OpenCodeAdapter
            .apply(&ctx)
            .map(|r| r.files)
            .map_err(|e| e.to_string())
    } else {
        remove_provider(paths, &provider_key_for(provider))
    }
}

/// Remove an OpenCode provider from the effective config file (opencode.json / opencode.jsonc).
pub fn remove_provider(paths: &Paths, provider_id: &str) -> Result<Vec<std::path::PathBuf>, String> {
    let path = resolve_config_file(paths);
    if !path.exists() {
        return Ok(vec![]);
    }
    let key = provider_id.strip_prefix("opencode:").unwrap_or(provider_id);
    let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut config = parse_jsonc(&raw).map_err(|e| e.to_string())?;
    let mut changed = false;

    if let Some(providers) = config.get_mut("provider").and_then(Value::as_object_mut) {
        if providers.remove(key).is_some() {
            changed = true;
        }
    }
    if let Some(providers) = config.get_mut("providers").and_then(Value::as_object_mut) {
        if providers.remove(key).is_some() {
            changed = true;
        }
    }
    if let Some(m) = config.get("model").and_then(Value::as_str) {
        if m.starts_with(&format!("{key}/")) || m == key {
            if let Some(obj) = config.as_object_mut() {
                obj.remove("model");
                changed = true;
            }
        }
    }
    if let Some(m) = config.get("small_model").and_then(Value::as_str) {
        if m.starts_with(&format!("{key}/")) || m == key {
            if let Some(obj) = config.as_object_mut() {
                obj.remove("small_model");
                changed = true;
            }
        }
    }

    if changed {
        backup_file(paths, ToolId::OpenCode, &path);
        write_atomic(&path, &serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        Ok(vec![path])
    } else {
        Ok(vec![])
    }
}

/// Top-level default models stored in `opencode.json` / `opencode.jsonc`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenCodeModelSettings {
    pub model: Option<String>,
    pub small_model: Option<String>,
}

fn clean_opt(opt: &Option<String>) -> Option<String> {
    opt.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Read top-level `model` and `small_model` from `opencode.json` / `opencode.jsonc`.
pub fn read_model_settings(paths: &Paths) -> Result<OpenCodeModelSettings, String> {
    let path = resolve_config_file(paths);
    if !path.exists() {
        return Ok(OpenCodeModelSettings::default());
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("read failed: {e}"))?;
    let val = parse_jsonc(&raw)?;
    Ok(OpenCodeModelSettings {
        model: val
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        small_model: val
            .get("small_model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    })
}

/// Persist top-level `model` and `small_model` to `opencode.json` / `opencode.jsonc`.
/// `None` removes the corresponding key while leaving sibling settings untouched.
pub fn write_model_settings(
    paths: &Paths,
    settings: &OpenCodeModelSettings,
) -> Result<std::path::PathBuf, String> {
    let model = clean_opt(&settings.model);
    let small_model = clean_opt(&settings.small_model);

    if let Some(m) = &model
        && split_model_value(m).is_none()
    {
        return Err(format!(
            "Invalid OpenCode model '{m}': expected <provider_id>/<model_id>"
        ));
    }
    if let Some(m) = &small_model
        && split_model_value(m).is_none()
    {
        return Err(format!(
            "Invalid OpenCode small_model '{m}': expected <provider_id>/<model_id>"
        ));
    }

    let path = resolve_config_file(paths);
    let mut config = if path.exists() {
        backup_file(paths, ToolId::OpenCode, &path);
        let raw = std::fs::read_to_string(&path).map_err(|e| format!("read failed: {e}"))?;
        parse_jsonc(&raw)?
    } else {
        serde_json::json!({ "$schema": "https://opencode.ai/config.json" })
    };

    let Some(obj) = config.as_object_mut() else {
        return Err("OpenCode config root must be a JSON object".into());
    };
    if !obj.contains_key("$schema") {
        obj.insert(
            "$schema".into(),
            Value::String("https://opencode.ai/config.json".into()),
        );
    }
    match model {
        Some(m) => {
            obj.insert("model".into(), Value::String(m));
        }
        None => {
            obj.remove("model");
        }
    }
    match small_model {
        Some(m) => {
            obj.insert("small_model".into(), Value::String(m));
        }
        None => {
            obj.remove("small_model");
        }
    }

    let pretty = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    write_atomic(&path, &pretty).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Structured OpenCode model option with human-readable provider/model labels
/// and the exact `<provider_key>/<model_id>` config value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenCodeModelOption {
    /// Exact value written to `opencode.json`: `<provider_key>/<model_id>`.
    pub value: String,
    pub provider_key: String,
    /// Readable provider name (`provider.name` if present, else `provider_key`).
    pub provider_name: String,
    pub model_id: String,
    /// Readable model name (`models[id].name` if present, else `model_id`).
    pub model_name: String,
}

impl OpenCodeModelOption {
    pub fn display_label(&self) -> String {
        format!("{} · {}", self.model_name, self.provider_name)
    }

    pub fn search_text(&self) -> String {
        format!(
            "{} {} {} {}",
            self.model_name, self.model_id, self.provider_name, self.value
        )
    }
}

/// Format an OpenCode `<provider_key>/<model_id>` config value using readable names when known.
pub fn format_model_display(value: &str, entries: &[OpenCodeModelOption]) -> String {
    if let Some(entry) = entries.iter().find(|e| e.value == value) {
        return entry.display_label();
    }
    if let Some((prov, model)) = split_model_value(value) {
        return format!("{model} · {prov}");
    }
    value.to_string()
}

/// Collect available `<provider_key>/<model_id>` entries from `opencode.json` / `opencode.jsonc`
/// with readable provider/model names across both V1 (`provider`) and V2 (`providers`).
pub fn models_catalog_entries(paths: &Paths) -> Result<Vec<OpenCodeModelOption>, String> {
    let path = resolve_config_file(paths);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("read failed: {e}"))?;
    let val = parse_jsonc(&raw)?;
    let mut provider_names: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    let mut providers_with_models: std::collections::BTreeSet<String> =
        std::collections::BTreeSet::new();
    let mut by_value: std::collections::BTreeMap<String, OpenCodeModelOption> =
        std::collections::BTreeMap::new();

    for section_key in ["provider", "providers"] {
        if let Some(providers) = val.get(section_key).and_then(Value::as_object) {
            for (prov_key, prov_val) in providers {
                let pk = prov_key.trim();
                if pk.is_empty() {
                    continue;
                }
                let prov_name = prov_val
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(pk)
                    .to_string();
                provider_names.insert(pk.to_string(), prov_name.clone());

                if let Some(m_map) = prov_val.get("models").and_then(Value::as_object) {
                    for (model_id, model_val) in m_map {
                        let mid = model_id.trim();
                        if mid.is_empty() {
                            continue;
                        }
                        providers_with_models.insert(pk.to_string());
                        let model_name = model_val
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(mid)
                            .to_string();
                        let value = format!("{pk}/{mid}");
                        by_value.insert(
                            value.clone(),
                            OpenCodeModelOption {
                                value,
                                provider_key: pk.to_string(),
                                provider_name: prov_name.clone(),
                                model_id: mid.to_string(),
                                model_name,
                            },
                        );
                    }
                }
            }
        }
    }
    for top_key in ["model", "small_model"] {
        if let Some(v) = val.get(top_key).and_then(Value::as_str).map(str::trim)
            && let Some((pk, mid)) = split_model_value(v)
            && !by_value.contains_key(v)
            && !providers_with_models.contains(&pk)
        {
            let prov_name = provider_names
                .get(&pk)
                .cloned()
                .unwrap_or_else(|| pk.clone());
            by_value.insert(
                v.to_string(),
                OpenCodeModelOption {
                    value: v.to_string(),
                    provider_key: pk,
                    provider_name: prov_name,
                    model_id: mid.clone(),
                    model_name: mid,
                },
            );
        }
    }

    let mut entries: Vec<OpenCodeModelOption> = by_value.into_values().collect();
    entries.sort_by(|a, b| {
        a.provider_name
            .to_ascii_lowercase()
            .cmp(&b.provider_name.to_ascii_lowercase())
            .then_with(|| {
                a.model_name
                    .to_ascii_lowercase()
                    .cmp(&b.model_name.to_ascii_lowercase())
            })
            .then_with(|| a.value.cmp(&b.value))
    });
    Ok(entries)
}

/// Collect available `<provider_key>/<model_id>` entries from `opencode.json` / `opencode.jsonc`
/// across both V1 (`provider`) and V2 (`providers`) declarations, plus currently selected models.
pub fn models_catalog(paths: &Paths) -> Result<Vec<String>, String> {
    Ok(models_catalog_entries(paths)?
        .into_iter()
        .map(|e| e.value)
        .collect())
}

/// Parse JSONC (strip line/block comments outside strings, allow trailing commas).
pub fn parse_jsonc(raw: &str) -> Result<Value, String> {
    if raw.trim().is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    let cleaned = strip_jsonc_comments(raw);
    json5::from_str::<Value>(&cleaned)
        .or_else(|_| serde_json::from_str(&cleaned))
        .map_err(|e| format!("failed to parse config: {e}"))
}

fn strip_jsonc_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_string = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(&n) = chars.peek() {
                    out.push(n);
                    chars.next();
                }
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                for c2 in chars.by_ref() {
                    if c2 == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next(); // consume '*'
                // consume until the closing "*/" appears
                let mut prev: Option<char> = None;
                for c2 in chars.by_ref() {
                    if prev == Some('*') && c2 == '/' {
                        break;
                    }
                    prev = Some(c2);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// Split an OpenCode model value on the FIRST slash only:
/// `zenmux/openai/gpt-5.5` -> provider `zenmux`, model `openai/gpt-5.5`.
pub fn split_model_value(value: &str) -> Option<(String, String)> {
    let idx = value.find('/')?;
    let provider = value[..idx].to_string();
    let model = value[idx + 1..].to_string();
    if provider.is_empty() || model.is_empty() {
        return None;
    }
    Some((provider, model))
}

impl ToolAdapter for OpenCodeAdapter {
    fn tool(&self) -> ToolId {
        ToolId::OpenCode
    }

    fn apply(&self, ctx: &ApplyCtx) -> Result<AppliedReport, ApplyError> {
        let path = resolve_config_file(ctx.paths);
        if path.exists() {
            backup_file(ctx.paths, ToolId::OpenCode, &path);
        }
        let payload = merged_payload(ctx);

        // deep-merge into the existing config, preserving unknown fields
        let current: Value = if path.exists() {
            parse_jsonc(&std::fs::read_to_string(&path).unwrap_or_default())
                .unwrap_or(Value::Object(Map::new()))
        } else {
            Value::Object(Map::new())
        };
        let mut merged = current;
        let provider_key = provider_key_for(ctx.provider);
        let is_full_doc = payload.get("provider").is_some_and(Value::is_object);
        let is_single_provider = !is_full_doc
            && (payload.get("npm").is_some()
                || payload.get("options").is_some()
                || payload.get("models").is_some()
                || payload.get("baseUrl").is_some()
                || payload.get("base_url").is_some()
                || payload.get("apiKey").is_some()
                || payload.get("api_key").is_some()
                || payload.get("name").is_some());
        if is_single_provider {
            if let Some(obj) = merged.as_object_mut() {
                if !obj.contains_key("$schema") {
                    obj.insert(
                        "$schema".into(),
                        Value::String("https://opencode.ai/config.json".into()),
                    );
                }
                // Remove bare root `model` values that omit `provider_id/` (invalid in OpenCode)
                if obj
                    .get("model")
                    .and_then(Value::as_str)
                    .is_some_and(|m| !m.contains('/'))
                {
                    obj.remove("model");
                }
                // Self-heal previously corrupted root configs where `provider` was written as a non-object string
                let corrupted_provider = obj.get("provider").is_some_and(|v| !v.is_object());
                if corrupted_provider {
                    obj.insert("provider".into(), serde_json::json!({}));
                    for dirty_key in [
                        "base_url",
                        "api_key",
                        "baseUrl",
                        "apiKey",
                        "npm",
                        "options",
                    ] {
                        obj.remove(dirty_key);
                    }
                } else if !obj.contains_key("provider") {
                    obj.insert("provider".into(), serde_json::json!({}));
                }
            }
            let mut provider_entry = payload.clone();
            if let Some(entry_obj) = provider_entry.as_object_mut() {
                let legacy_model = entry_obj
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                let legacy_base_url = entry_obj
                    .get("baseUrl")
                    .or_else(|| entry_obj.get("base_url"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                let legacy_api_key = entry_obj
                    .get("apiKey")
                    .or_else(|| entry_obj.get("api_key"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);

                for internal_key in [
                    "_providerKey",
                    "base_url",
                    "api_key",
                    "baseUrl",
                    "apiKey",
                    "model",
                ] {
                    entry_obj.remove(internal_key);
                }
                if entry_obj.get("provider").is_some_and(|v| !v.is_object()) {
                    entry_obj.remove("provider");
                }
                let has_name = entry_obj
                    .get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
                if !has_name && !ctx.provider.name.trim().is_empty() {
                    entry_obj.insert("name".into(), Value::String(ctx.provider.name.trim().to_string()));
                }
                let has_npm = entry_obj
                    .get("npm")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
                if !has_npm {
                    entry_obj.insert("npm".into(), Value::String("@ai-sdk/openai-compatible".into()));
                }
                if legacy_base_url.is_some() || legacy_api_key.is_some() {
                    let options = entry_obj
                        .entry("options")
                        .or_insert_with(|| serde_json::json!({}));
                    if !options.is_object() {
                        *options = serde_json::json!({});
                    }
                    if let Some(opt_obj) = options.as_object_mut() {
                        let has_bu = opt_obj
                            .get("baseURL")
                            .and_then(Value::as_str)
                            .is_some_and(|s| !s.trim().is_empty());
                        if !has_bu && let Some(bu) = legacy_base_url {
                            opt_obj.insert("baseURL".into(), Value::String(bu));
                        }
                        let has_ak = opt_obj
                            .get("apiKey")
                            .and_then(Value::as_str)
                            .is_some_and(|s| !s.trim().is_empty());
                        if !has_ak && let Some(ak) = legacy_api_key {
                            opt_obj.insert("apiKey".into(), Value::String(ak));
                        }
                    }
                }
                let has_models = entry_obj
                    .get("models")
                    .and_then(Value::as_object)
                    .is_some_and(|m| !m.is_empty());
                if !has_models && let Some(m) = legacy_model {
                    let prefix = format!("{provider_key}/");
                    let clean_id = m.strip_prefix(&prefix).unwrap_or(&m).trim().to_string();
                    if !clean_id.is_empty() {
                        entry_obj.insert(
                            "models".into(),
                            serde_json::json!({ clean_id.clone(): { "name": clean_id } }),
                        );
                    }
                }
            }
            let old_ids = merged
                .get("provider")
                .and_then(|p| p.get(&provider_key))
                .or_else(|| merged.get("providers").and_then(|p| p.get(&provider_key)))
                .map(opencode_provider_model_ids)
                .unwrap_or_default();
            let new_ids = opencode_provider_model_ids(&provider_entry);
            if let Some(providers) = merged.get_mut("provider").and_then(Value::as_object_mut) {
                providers.insert(provider_key.clone(), provider_entry);
            }
            if let Some(obj) = merged.as_object_mut() {
                for (top_key, fallback_on_delete) in [("model", true), ("small_model", false)] {
                    let matched_mid = obj
                        .get(top_key)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .and_then(split_model_value)
                        .filter(|(pk, _)| pk == &provider_key)
                        .map(|(_, mid)| mid);
                    if let Some(cur_mid) = matched_mid {
                        match crate::adapters::reconcile_provider_model_id(
                            &old_ids,
                            &new_ids,
                            &cur_mid,
                            fallback_on_delete,
                        ) {
                            Some(next_mid) => {
                                obj.insert(
                                    top_key.into(),
                                    Value::String(format!("{provider_key}/{next_mid}")),
                                );
                            }
                            None => {
                                obj.remove(top_key);
                            }
                        }
                    }
                }
            }
        } else {
            deep_merge(&mut merged, &payload);
        }
        write_atomic(&path, &serde_json::to_string_pretty(&merged).unwrap())?;
        Ok(AppliedReport { files: vec![path] })
    }

    fn read_current(&self, paths: &Paths) -> Result<Value, ApplyError> {
        let path = resolve_config_file(paths);
        if !path.exists() {
            return Ok(Value::Object(Map::new()));
        }
        let raw = std::fs::read_to_string(&path)?;
        parse_jsonc(&raw).map_err(ApplyError::Message)
    }

    fn prompt_file(&self, paths: &Paths) -> Option<std::path::PathBuf> {
        // AGENTS.md lives beside the current config file — not a hardcoded path.
        let config = resolve_config_file(paths);
        Some(
            config
                .parent()
                .map(|d| d.join("AGENTS.md"))
                .unwrap_or_else(|| paths.tool_root(ToolId::OpenCode).join("AGENTS.md")),
        )
    }
}

fn opencode_provider_model_ids(entry: &Value) -> Vec<String> {
    entry
        .get("models")
        .and_then(Value::as_object)
        .map(|m| {
            m.keys()
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn deep_merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                match b.get_mut(k) {
                    Some(existing) => deep_merge(existing, v),
                    None => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, p) => *b = p.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MergeStrategy;
    use crate::providers::ProviderRecord;
    use serde_json::json;

    fn setup() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("data"));
        (dir, paths)
    }

    fn ctx<'a>(paths: &'a Paths, p: &'a ProviderRecord) -> ApplyCtx<'a> {
        ApplyCtx {
            paths,
            common_config: "{}",
            provider: p,
            strategy: MergeStrategy::default(),
            provider_optional: false,
        }
    }

    #[test]
    fn jsonc_takes_precedence_and_comments_parse() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("opencode.json"), r#"{"model":"plain"}"#).unwrap();
        std::fs::write(
            root.join("opencode.jsonc"),
            "// leading comment\n{\n  /* block */\n  \"model\": \"anthropic/claude-sonnet-4\"\n}\n",
        )
        .unwrap();

        assert!(resolve_config_file(&paths).ends_with("opencode.jsonc"));

        let v = OpenCodeAdapter.read_current(&paths).unwrap();
        assert_eq!(v["model"], "anthropic/claude-sonnet-4");
    }

    #[test]
    fn apply_preserves_unknown_top_level_fields() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("opencode.json"),
            r#"{"agents":{"coder":{"mode":"primary"}},"tools":{"web":true}}"#,
        )
        .unwrap();

        let mut p = ProviderRecord::new("Custom", "custom");
        p.id = "opencode:anthropic".into();
        p.set_settings(&json!({
            "provider": "anthropic",
            "apiKey": "sk-1",
            "model": "anthropic/claude-sonnet-4",
            "small_model": "anthropic/claude-haiku"
        }));
        OpenCodeAdapter.apply(&ctx(&paths, &p)).unwrap();

        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("opencode.json")).unwrap())
                .unwrap();
        // Single-provider payload is nested under provider.<key> (no root apiKey pollution)
        assert!(v.get("apiKey").is_none());
        assert_eq!(v["provider"]["anthropic"]["options"]["apiKey"], "sk-1");
        assert_eq!(
            v["provider"]["anthropic"]["models"]["claude-sonnet-4"]["name"],
            "claude-sonnet-4"
        );
        // unknown sections survive
        assert_eq!(v["agents"]["coder"]["mode"], "primary");
        assert_eq!(v["tools"]["web"], true);
    }

    #[test]
    fn model_values_split_on_first_slash_only() {
        assert_eq!(
            split_model_value("zenmux/openai/gpt-5.5"),
            Some(("zenmux".into(), "openai/gpt-5.5".into()))
        );
        assert_eq!(
            split_model_value("anthropic/claude-sonnet-4"),
            Some(("anthropic".into(), "claude-sonnet-4".into()))
        );
        assert_eq!(split_model_value("noprovider"), None);
        assert_eq!(split_model_value("/leading"), None);
        assert_eq!(split_model_value("trailing/"), None);
    }

    #[test]
    fn prompt_sits_beside_current_config_file() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let prompt = OpenCodeAdapter.prompt_file(&paths).unwrap();
        assert!(prompt.ends_with("opencode\\AGENTS.md") || prompt.ends_with("opencode/AGENTS.md"));
        assert!(!prompt.to_string_lossy().contains(".json"));
    }

    /// Env mutation is process-global; serialize this test so it never races
    /// with the other tests in this binary. (Edition 2024 makes env mutation
    /// unsafe because it can race with other threads.)
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn opencode_config_env_override_wins() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let tmp = std::env::temp_dir().join("aitoolplus-test-opencode.json");
        std::fs::write(&tmp, "{}").unwrap();
        unsafe {
            std::env::set_var("OPENCODE_CONFIG", &tmp);
        }
        let resolved = resolve_config_file(&paths);
        unsafe {
            std::env::remove_var("OPENCODE_CONFIG");
        }
        assert_eq!(resolved, tmp);
    }

    #[test]
    fn test_remove_provider_cleans_config() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let cfg = resolve_config_file(&paths);
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(
            &cfg,
            r#"{
                "provider": {"to_remove": {"name": "R"}},
                "providers": {"to_remove": {"name": "R"}, "keep": {"name": "K"}},
                "model": "to_remove/m1"
            }"#,
        ).unwrap();

        let removed = remove_provider(&paths, "opencode:to_remove").unwrap();
        assert!(!removed.is_empty());

        let content = std::fs::read_to_string(&cfg).unwrap();
        let json: Value = serde_json::from_str(&content).unwrap();
        assert!(json.get("provider").and_then(|p| p.get("to_remove")).is_none());
        assert!(json.get("providers").and_then(|p| p.get("to_remove")).is_none());
        assert!(json.get("providers").and_then(|p| p.get("keep")).is_some());
        assert!(json.get("model").is_none());
    }

    #[test]
    fn apply_writes_structured_provider_with_multi_models_and_heals_corrupted_root() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("opencode.json"),
            r#"{
                "provider": "custom",
                "npm": "@ai-sdk/openai-compatible",
                "baseUrl": "https://old.example/v1",
                "apiKey": "sk-old",
                "options": {"baseURL": "https://old.example/v1"},
                "agents": {"coder": {"mode": "primary"}}
            }"#,
        )
        .unwrap();

        let mut p1 = ProviderRecord::new("gt-token", "custom");
        p1.id = "gt-token".into();
        p1.set_settings(&json!({
            "npm": "@ai-sdk/openai-compatible",
            "name": "gt-token",
            "provider": "custom",
            "baseUrl": "https://gt-token.example/v1",
            "apiKey": "sk-1",
            "options": {
                "baseURL": "https://gt-token.example/v1",
                "apiKey": "sk-1"
            },
            "models": {
                "gpt-5.4": { "name": "GPT 5.4", "limit": { "context": 272000, "output": 128000 } },
                "claude-sonnet-4-6": { "name": "Claude Sonnet 4.6" }
            }
        }));

        let mut p2 = ProviderRecord::new("anyrouter", "custom");
        p2.id = "anyrouter".into();
        p2.set_settings(&json!({
            "npm": "@ai-sdk/anthropic",
            "name": "anyrouter",
            "options": {
                "baseURL": "https://anyrouter.top",
                "apiKey": "sk-2"
            },
            "models": {
                "claude-opus-4-6": { "name": "Claude Opus 4.6" },
                "claude-haiku-4-5": { "name": "Claude Haiku 4.5" }
            }
        }));

        OpenCodeAdapter.apply(&ctx(&paths, &p1)).unwrap();
        OpenCodeAdapter.apply(&ctx(&paths, &p2)).unwrap();

        let v: Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("opencode.json")).unwrap())
                .unwrap();
        assert!(v["provider"].is_object());
        assert!(v.get("npm").is_none());
        assert!(v.get("baseUrl").is_none());
        assert!(v.get("apiKey").is_none());
        assert!(v.get("options").is_none());
        assert_eq!(v["agents"]["coder"]["mode"], "primary");
        assert_eq!(v["provider"]["gt-token"]["models"]["gpt-5.4"]["name"], "GPT 5.4");
        assert_eq!(v["provider"]["gt-token"]["models"]["claude-sonnet-4-6"]["name"], "Claude Sonnet 4.6");
        assert!(v["provider"]["gt-token"].get("baseUrl").is_none());
        assert_eq!(v["provider"]["anyrouter"]["npm"], "@ai-sdk/anthropic");
        assert_eq!(v["provider"]["anyrouter"]["models"]["claude-opus-4-6"]["name"], "Claude Opus 4.6");
        assert_eq!(v["provider"]["anyrouter"]["models"]["claude-haiku-4-5"]["name"], "Claude Haiku 4.5");
    }

    #[test]
    fn set_provider_enabled_toggles_single_provider_without_affecting_others() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let mut p1 = ProviderRecord::new("one", "custom");
        p1.id = "one".into();
        p1.set_settings(&json!({
            "npm": "@ai-sdk/openai-compatible",
            "options": {"baseURL": "https://one.example/v1", "apiKey": "sk-1"},
            "models": {"m1": {"name": "M1"}}
        }));
        let mut p2 = ProviderRecord::new("two", "custom");
        p2.id = "two".into();
        p2.set_settings(&json!({
            "npm": "@ai-sdk/openai",
            "options": {"baseURL": "https://two.example/v1", "apiKey": "sk-2"},
            "models": {"m2": {"name": "M2"}}
        }));

        set_provider_enabled(&paths, &p1, true).unwrap();
        set_provider_enabled(&paths, &p2, true).unwrap();
        set_provider_enabled(&paths, &p1, false).unwrap();

        let v = OpenCodeAdapter.read_current(&paths).unwrap();
        assert!(v["provider"].get("one").is_none());
        assert!(v["provider"].get("two").is_some());
    }

    #[test]
    fn legacy_single_model_record_migrates_into_models_and_cleans_bare_root_model() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("opencode.json"),
            r#"{
                "provider": {},
                "model": "gpt-6.2-astra",
                "$schema": "https://opencode.ai/config.json"
            }"#,
        )
        .unwrap();

        let mut p = ProviderRecord::new("gt-token", "custom");
        p.id = "gt-token-uuid".into();
        p.set_settings(&json!({
            "provider": "custom",
            "npm": "@ai-sdk/openai-compatible",
            "baseUrl": "https://gt-token.zhuziplay.com/v1",
            "apiKey": "sk-legacy",
            "model": "gpt-6.2-astra",
            "options": {
                "baseURL": "https://gt-token.zhuziplay.com/v1",
                "apiKey": "sk-legacy"
            }
        }));

        OpenCodeAdapter.apply(&ctx(&paths, &p)).unwrap();
        let v = OpenCodeAdapter.read_current(&paths).unwrap();
        assert!(v.get("model").is_none(), "bare root model should be removed: {v}");
        let entry = &v["provider"]["gt-token-uuid"];
        assert_eq!(entry["name"], "gt-token");
        assert_eq!(entry["npm"], "@ai-sdk/openai-compatible");
        assert_eq!(entry["options"]["baseURL"], "https://gt-token.zhuziplay.com/v1");
        assert_eq!(entry["options"]["apiKey"], "sk-legacy");
        assert_eq!(entry["models"]["gpt-6.2-astra"]["name"], "gpt-6.2-astra");
    }

    #[test]
    fn model_settings_read_write_and_clear_individual_fields() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("opencode.json"),
            r#"{"theme":"dark","provider":{"relay":{"models":{"gpt-6.2-astra":{"name":"GPT"}}}}}"#,
        )
        .unwrap();

        assert_eq!(read_model_settings(&paths).unwrap(), OpenCodeModelSettings::default());

        let both = OpenCodeModelSettings {
            model: Some("relay/gpt-6.2-astra".into()),
            small_model: Some("opencode/big-pickle".into()),
        };
        write_model_settings(&paths, &both).unwrap();
        assert_eq!(read_model_settings(&paths).unwrap(), both);

        // Clearing only `small_model` keeps `model` and unknown keys (`theme`, `provider`)
        let only_main = OpenCodeModelSettings {
            model: Some("relay/gpt-6.2-astra".into()),
            small_model: None,
        };
        write_model_settings(&paths, &only_main).unwrap();
        let raw = std::fs::read_to_string(root.join("opencode.json")).unwrap();
        let v: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["model"], "relay/gpt-6.2-astra");
        assert!(v.get("small_model").is_none());
        assert!(v["provider"]["relay"].is_object());

        // Clearing `model` as well removes both keys cleanly
        write_model_settings(&paths, &OpenCodeModelSettings::default()).unwrap();
        let v2: Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("opencode.json")).unwrap())
                .unwrap();
        assert!(v2.get("model").is_none());
        assert!(v2.get("small_model").is_none());
    }

    #[test]
    fn model_settings_rejects_bare_model_without_slash() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let err = write_model_settings(
            &paths,
            &OpenCodeModelSettings {
                model: Some("gpt-6.2-astra".into()),
                small_model: None,
            },
        )
        .unwrap_err();
        assert!(err.contains("provider_id"));
    }

    #[test]
    fn models_catalog_merges_v1_v2_and_active_models() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("opencode.json"),
            r#"{
                "model": "opencode/big-pickle",
                "provider": {"p1": {"models": {"m1": {}, "openrouter/claude": {}}}},
                "providers": {"p2": {"models": {"m2": {}}}}
            }"#,
        )
        .unwrap();

        let cat = models_catalog(&paths).unwrap();
        assert_eq!(
            cat,
            vec![
                "opencode/big-pickle".to_string(),
                "p1/m1".to_string(),
                "p1/openrouter/claude".to_string(),
                "p2/m2".to_string(),
            ]
        );
    }

    #[test]
    fn remove_provider_also_clears_matching_small_model() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("opencode.json"),
            r#"{
                "provider": {"relay": {"models": {"m1": {}}}},
                "model": "relay/m1",
                "small_model": "relay/m-small"
            }"#,
        )
        .unwrap();

        remove_provider(&paths, "relay").unwrap();
        let v = OpenCodeAdapter.read_current(&paths).unwrap();
        assert!(v.get("model").is_none());
        assert!(v.get("small_model").is_none());
    }

    #[test]
    fn models_catalog_entries_uses_readable_provider_and_model_names() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("opencode.json"),
            r#"{
                "provider": {
                    "4b985aaf-ebfd-4dc0-99d1-7d7b7ce9e11c": {
                        "name": "gt-token",
                        "models": {
                            "gpt-6.2-astra": {"name": "gpt-6.2-astra"},
                            "deepseek/deepseek-flash": {"name": "deepseek/deepseek-flash"}
                        }
                    }
                }
            }"#,
        )
        .unwrap();

        let entries = models_catalog_entries(&paths).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].display_label(), "deepseek/deepseek-flash · gt-token");
        assert_eq!(
            entries[0].value,
            "4b985aaf-ebfd-4dc0-99d1-7d7b7ce9e11c/deepseek/deepseek-flash"
        );
        assert_eq!(entries[1].display_label(), "gpt-6.2-astra · gt-token");
        assert_eq!(
            entries[1].value,
            "4b985aaf-ebfd-4dc0-99d1-7d7b7ce9e11c/gpt-6.2-astra"
        );
        assert_eq!(
            format_model_display(&entries[1].value, &entries),
            "gpt-6.2-astra · gt-token"
        );
    }

    #[test]
    fn renaming_or_deleting_provider_model_syncs_default_models_and_prunes_ghost_catalog() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_dir, paths) = setup();
        let root = paths.tool_root(ToolId::OpenCode);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("opencode.json"),
            r#"{
                "model": "gt-token/gpt-6.2-astra",
                "small_model": "gt-token/gpt-6.2-astra",
                "provider": {
                    "gt-token": {
                        "name": "gt-token",
                        "npm": "@ai-sdk/openai-compatible",
                        "models": {
                            "gpt-6.2-astra": {"name": "gpt-6.2-astra"},
                            "deepseek-v3": {"name": "deepseek-v3"}
                        }
                    }
                }
            }"#,
        )
        .unwrap();

        // 1. In-place rename A -> B updates both `model` and `small_model`
        let mut p = ProviderRecord::new("gt-token", "custom");
        p.id = "gt-token".into();
        p.set_settings(&json!({
            "name": "gt-token",
            "npm": "@ai-sdk/openai-compatible",
            "models": {
                "gpt-6.3-astra": {"name": "gpt-6.3-astra"},
                "deepseek-v3": {"name": "deepseek-v3"}
            }
        }));
        set_provider_enabled(&paths, &p, true).unwrap();
        let ms = read_model_settings(&paths).unwrap();
        assert_eq!(ms.model.as_deref(), Some("gt-token/gpt-6.3-astra"));
        assert_eq!(ms.small_model.as_deref(), Some("gt-token/gpt-6.3-astra"));

        // 2. Deleting B falls `model` back to remaining model and clears `small_model`
        p.set_settings(&json!({
            "name": "gt-token",
            "npm": "@ai-sdk/openai-compatible",
            "models": {
                "deepseek-v3": {"name": "deepseek-v3"}
            }
        }));
        set_provider_enabled(&paths, &p, true).unwrap();
        let ms2 = read_model_settings(&paths).unwrap();
        assert_eq!(ms2.model.as_deref(), Some("gt-token/deepseek-v3"));
        assert!(ms2.small_model.is_none());

        // 3. Stale top-level model for a configured provider with explicit models is not resurrected in catalog
        std::fs::write(
            root.join("opencode.json"),
            r#"{
                "model": "gt-token/deleted-model",
                "provider": {
                    "gt-token": {
                        "name": "gt-token",
                        "models": {
                            "deepseek-v3": {"name": "deepseek-v3"}
                        }
                    }
                }
            }"#,
        )
        .unwrap();
        let cat = models_catalog(&paths).unwrap();
        assert_eq!(cat, vec!["gt-token/deepseek-v3".to_string()]);
    }
}
