//! OpenClaw adapter: single-file `~/.openclaw/openclaw.json`.
//!
//! OpenClaw is a config-FILE module (not a root module): every page section
//! edits the same JSON object, so writes must deep-merge and never drop
//! unknown top-level fields (upstream `open_claw/AGENTS.md`).

use crate::adapters::{
    AppliedReport, ApplyCtx, ApplyError, ToolAdapter, backup_file, merged_payload,
};
use crate::tools::ToolId;

pub struct OpenClawAdapter;

pub fn parse_openclaw_json5(raw: &str) -> Result<serde_json::Value, String> {
    if raw.trim().is_empty() {
        return Ok(serde_json::Value::Object(serde_json::Map::new()));
    }
    json5::from_str::<serde_json::Value>(raw)
        .map_err(|e| format!("failed to parse OpenClaw JSON5 config: {e}"))
}

pub fn provider_key_for(provider: &crate::providers::ProviderRecord) -> String {
    if let Some(pk) = provider
        .settings()
        .get("_providerKey")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return pk.to_string();
    }
    provider
        .id
        .strip_prefix("openclaw:")
        .unwrap_or(&provider.id)
        .to_string()
}

pub fn set_provider_enabled(
    paths: &crate::paths::Paths,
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
        OpenClawAdapter
            .apply(&ctx)
            .map(|r| r.files)
            .map_err(|e| e.to_string())
    } else {
        remove_provider(paths, &provider_key_for(provider))
    }
}

impl ToolAdapter for OpenClawAdapter {
    fn tool(&self) -> ToolId {
        ToolId::OpenClaw
    }

    fn apply(&self, ctx: &ApplyCtx) -> Result<AppliedReport, ApplyError> {
        let path = ctx.paths.primary_config(ToolId::OpenClaw);
        if path.exists() {
            backup_file(ctx.paths, ToolId::OpenClaw, &path);
        }
        let payload = merged_payload(ctx);

        let mut merged: serde_json::Value = if path.exists() {
            let raw = std::fs::read_to_string(&path)?;
            parse_openclaw_json5(&raw).map_err(ApplyError::Message)?
        } else {
            serde_json::Value::Object(serde_json::Map::new())
        };
        if !merged.is_object() {
            return Err(ApplyError::Message(
                "openclaw.json root must be a JSON object".into(),
            ));
        }

        let provider_key = provider_key_for(ctx.provider);
        let is_full_doc = payload.get("models").and_then(|m| m.get("providers")).is_some();
        let is_single_provider = !is_full_doc
            && (payload.get("baseUrl").is_some()
                || payload.get("base_url").is_some()
                || payload.get("apiKey").is_some()
                || payload.get("api_key").is_some()
                || payload.get("models").is_some()
                || payload.get("api").is_some());
        if is_single_provider {
            // Self-heal any flat keys that previous buggy versions may have written at root.
            if let Some(root_obj) = merged.as_object_mut() {
                for dirty_key in ["baseUrl", "apiKey", "base_url", "api_key"] {
                    root_obj.remove(dirty_key);
                }
            }
            if !merged.get("models").is_some_and(serde_json::Value::is_object) {
                merged["models"] = serde_json::json!({
                    "mode": "merge",
                    "providers": {}
                });
            }
            if !merged["models"].get("mode").is_some_and(serde_json::Value::is_string) {
                merged["models"]["mode"] = serde_json::json!("merge");
            }
            if !merged["models"].get("providers").is_some_and(serde_json::Value::is_object) {
                merged["models"]["providers"] = serde_json::json!({});
            }

            let mut entry = payload.clone();
            if let Some(obj) = entry.as_object_mut() {
                let legacy_model = obj
                    .get("model")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let legacy_base_url = obj
                    .get("base_url")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let legacy_api_key = obj
                    .get("api_key")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                for key in ["_providerKey", "base_url", "api_key", "model"] {
                    obj.remove(key);
                }
                let has_base_url = obj
                    .get("baseUrl")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
                if !has_base_url && let Some(bu) = legacy_base_url {
                    obj.insert("baseUrl".into(), serde_json::Value::String(bu));
                }
                let has_api_key = obj
                    .get("apiKey")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
                if !has_api_key && let Some(ak) = legacy_api_key {
                    obj.insert("apiKey".into(), serde_json::Value::String(ak));
                }
                if !obj.get("api").and_then(serde_json::Value::as_str).is_some_and(|s| !s.trim().is_empty()) {
                    obj.insert("api".into(), serde_json::json!("openai-completions"));
                }
                let has_models = obj.get("models").and_then(serde_json::Value::as_array).is_some_and(|a| !a.is_empty());
                if !has_models {
                    if let Some(ref m) = legacy_model {
                        obj.insert("models".into(), serde_json::json!([{ "id": m, "name": m }]));
                    } else if !obj.get("models").is_some_and(serde_json::Value::is_array) {
                        obj.insert("models".into(), serde_json::json!([]));
                    }
                }
            }

            if let Some(providers) = merged["models"]["providers"].as_object_mut() {
                providers.insert(provider_key.clone(), entry);
            }

            // Initialize `agents.defaults.model.primary` ONLY when unset; never hijack
            // an already-configured primary model on additive provider edits/enables.
            if let Some(m) = payload.get("model").and_then(serde_json::Value::as_str)
                && !m.trim().is_empty()
            {
                let has_primary = merged
                    .pointer("/agents/defaults/model/primary")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
                if !has_primary {
                    let full_m = if m.contains('/') {
                        m.to_string()
                    } else {
                        format!("{}/{}", provider_key, m)
                    };
                    if !merged.get("agents").is_some_and(serde_json::Value::is_object) {
                        merged["agents"] = serde_json::json!({});
                    }
                    if !merged["agents"].get("defaults").is_some_and(serde_json::Value::is_object) {
                        merged["agents"]["defaults"] = serde_json::json!({});
                    }
                    if !merged["agents"]["defaults"].get("model").is_some_and(serde_json::Value::is_object) {
                        merged["agents"]["defaults"]["model"] = serde_json::json!({});
                    }
                    merged["agents"]["defaults"]["model"]["primary"] = serde_json::Value::String(full_m);
                }
            }
        } else {
            crate::adapters::merge_json_value(&mut merged, &payload);
        }

        crate::adapters::write_atomic(&path, &serde_json::to_string_pretty(&merged).unwrap())?;
        Ok(AppliedReport { files: vec![path] })
    }

    fn read_current(&self, paths: &crate::paths::Paths) -> Result<serde_json::Value, ApplyError> {
        let path = paths.primary_config(ToolId::OpenClaw);
        if !path.exists() {
            return Ok(serde_json::Value::Object(serde_json::Map::new()));
        }
        let raw = std::fs::read_to_string(&path)?;
        parse_openclaw_json5(&raw).map_err(ApplyError::Message)
    }
}

/// Import all `models.providers` entries from `openclaw.json` into the store.
pub fn import_into(
    paths: &crate::paths::Paths,
    providers: &mut Vec<crate::providers::ProviderRecord>,
) -> Result<usize, String> {
    let path = paths.primary_config(ToolId::OpenClaw);
    if !path.exists() {
        return Ok(0);
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let val = parse_openclaw_json5(&raw)?;
    let Some(prov_map) = val
        .get("models")
        .and_then(|m| m.get("providers"))
        .and_then(serde_json::Value::as_object)
    else {
        return Ok(0);
    };

    let mut added = 0usize;
    let mut next = providers.iter().map(|p| p.sort_index).max().unwrap_or(-1);
    let mut active_keys = std::collections::HashSet::new();

    for (key, entry) in prov_map {
        let Some(mut obj) = entry.as_object().cloned() else {
            continue;
        };
        active_keys.insert(key.clone());
        let name = obj
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(key)
            .to_string();
        obj.insert("_providerKey".into(), serde_json::Value::String(key.clone()));
        let stable_id = format!("openclaw:{key}");
        if let Some(existing) = providers
            .iter_mut()
            .find(|p| p.id == stable_id || provider_key_for(p) == *key)
        {
            existing.name = name;
            existing.settings_config =
                serde_json::to_string_pretty(&serde_json::Value::Object(obj)).unwrap_or_default();
            existing.is_applied = true;
            existing.touch();
        } else {
            next += 1;
            let mut rec = crate::providers::ProviderRecord::new(name, "custom");
            rec.id = stable_id;
            rec.sort_index = next;
            rec.is_applied = true;
            rec.settings_config =
                serde_json::to_string_pretty(&serde_json::Value::Object(obj)).unwrap_or_default();
            providers.push(rec);
            added += 1;
        }
    }

    for rec in providers.iter_mut() {
        let pk = provider_key_for(rec);
        if !active_keys.contains(&pk) {
            rec.is_applied = false;
        }
    }

    Ok(added)
}

/// Split an OpenClaw `<provider_key>/<model_id>` model reference on the FIRST slash only.
pub fn split_model_value(value: &str) -> Option<(String, String)> {
    let idx = value.find('/')?;
    let provider = value[..idx].trim().to_string();
    let model = value[idx + 1..].trim().to_string();
    if provider.is_empty() || model.is_empty() {
        return None;
    }
    Some((provider, model))
}

/// Top-level `agents.defaults.model` settings stored in `openclaw.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenClawModelSettings {
    pub primary: Option<String>,
    pub fallbacks: Vec<String>,
}

/// Structured OpenClaw model option with human-readable provider/model labels
/// and exact `<provider_key>/<model_id>` value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenClawModelOption {
    pub value: String,
    pub provider_key: String,
    pub provider_name: String,
    pub model_id: String,
    pub model_name: String,
}

impl OpenClawModelOption {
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

pub fn format_model_display(value: &str, entries: &[OpenClawModelOption]) -> String {
    if let Some(entry) = entries.iter().find(|e| e.value == value) {
        return entry.display_label();
    }
    if let Some((prov, model)) = split_model_value(value) {
        return format!("{model} · {prov}");
    }
    value.to_string()
}

fn clean_opt(opt: &Option<String>) -> Option<String> {
    opt.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn clean_fallbacks(fallbacks: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in fallbacks {
        let trimmed = item.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

/// Read `agents.defaults.model` (`primary` / `fallbacks`) from `openclaw.json`.
pub fn read_model_settings(paths: &crate::paths::Paths) -> Result<OpenClawModelSettings, String> {
    let path = paths.primary_config(ToolId::OpenClaw);
    if !path.exists() {
        return Ok(OpenClawModelSettings::default());
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("read failed: {e}"))?;
    let val = parse_openclaw_json5(&raw)?;
    let model_obj = val
        .get("agents")
        .and_then(|a| a.get("defaults"))
        .and_then(|d| d.get("model"))
        .and_then(serde_json::Value::as_object);
    let primary = model_obj
        .and_then(|m| m.get("primary"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let raw_fallbacks: Vec<String> = model_obj
        .and_then(|m| m.get("fallbacks"))
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Ok(OpenClawModelSettings {
        primary,
        fallbacks: clean_fallbacks(&raw_fallbacks),
    })
}

/// Persist `agents.defaults.model` (`primary` / `fallbacks`) to `openclaw.json`.
/// `None` / empty `Vec` removes only the corresponding field while preserving sibling settings.
pub fn write_model_settings(
    paths: &crate::paths::Paths,
    settings: &OpenClawModelSettings,
) -> Result<std::path::PathBuf, String> {
    let primary = clean_opt(&settings.primary);
    let fallbacks = clean_fallbacks(&settings.fallbacks);

    if let Some(p) = &primary
        && split_model_value(p).is_none()
    {
        return Err(format!(
            "Invalid OpenClaw primary model '{p}': expected <provider_id>/<model_id>"
        ));
    }
    for fb in &fallbacks {
        if split_model_value(fb).is_none() {
            return Err(format!(
                "Invalid OpenClaw fallback model '{fb}': expected <provider_id>/<model_id>"
            ));
        }
    }

    let path = paths.primary_config(ToolId::OpenClaw);
    let mut config = if path.exists() {
        backup_file(paths, ToolId::OpenClaw, &path);
        let raw = std::fs::read_to_string(&path).map_err(|e| format!("read failed: {e}"))?;
        parse_openclaw_json5(&raw)?
    } else {
        serde_json::json!({})
    };
    let Some(root) = config.as_object_mut() else {
        return Err("openclaw.json root must be a JSON object".into());
    };

    if primary.is_some() || !fallbacks.is_empty() {
        if !root
            .get("agents")
            .is_some_and(serde_json::Value::is_object)
        {
            root.insert("agents".into(), serde_json::json!({}));
        }
        let agents = root
            .get_mut("agents")
            .and_then(serde_json::Value::as_object_mut)
            .unwrap();
        if !agents
            .get("defaults")
            .is_some_and(serde_json::Value::is_object)
        {
            agents.insert("defaults".into(), serde_json::json!({}));
        }
        let defaults = agents
            .get_mut("defaults")
            .and_then(serde_json::Value::as_object_mut)
            .unwrap();
        if !defaults
            .get("model")
            .is_some_and(serde_json::Value::is_object)
        {
            defaults.insert("model".into(), serde_json::json!({}));
        }
        let model_obj = defaults
            .get_mut("model")
            .and_then(serde_json::Value::as_object_mut)
            .unwrap();
        match primary {
            Some(p) => {
                model_obj.insert("primary".into(), serde_json::Value::String(p));
            }
            None => {
                model_obj.remove("primary");
            }
        }
        if fallbacks.is_empty() {
            model_obj.remove("fallbacks");
        } else {
            model_obj.insert(
                "fallbacks".into(),
                serde_json::Value::Array(
                    fallbacks
                        .into_iter()
                        .map(serde_json::Value::String)
                        .collect(),
                ),
            );
        }
    } else if let Some(defaults) = root
        .get_mut("agents")
        .and_then(|a| a.get_mut("defaults"))
        .and_then(serde_json::Value::as_object_mut)
    {
        if let Some(model_obj) = defaults
            .get_mut("model")
            .and_then(serde_json::Value::as_object_mut)
        {
            model_obj.remove("primary");
            model_obj.remove("fallbacks");
            if model_obj.is_empty() {
                defaults.remove("model");
            }
        } else {
            defaults.remove("model");
        }
    }

    let pretty = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    crate::adapters::write_atomic(&path, &pretty).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Collect available `<provider_key>/<model_id>` entries from `openclaw.json`
/// (`models.providers`, `agents.defaults.models`, and active `primary`/`fallbacks`)
/// using human-readable provider names (from store lookup or `provider.name`).
pub fn models_catalog_entries(
    paths: &crate::paths::Paths,
    store_provider_names: &std::collections::HashMap<String, String>,
) -> Result<Vec<OpenClawModelOption>, String> {
    let path = paths.primary_config(ToolId::OpenClaw);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("read failed: {e}"))?;
    let val = parse_openclaw_json5(&raw)?;
    let mut provider_names: std::collections::BTreeMap<String, String> =
        std::collections::BTreeMap::new();
    for (k, v) in store_provider_names {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            provider_names.insert(k.clone(), trimmed.to_string());
        }
    }
    let mut by_value: std::collections::BTreeMap<String, OpenClawModelOption> =
        std::collections::BTreeMap::new();

    if let Some(providers) = val
        .get("models")
        .and_then(|m| m.get("providers"))
        .and_then(serde_json::Value::as_object)
    {
        for (prov_key, prov_val) in providers {
            let pk = prov_key.trim();
            if pk.is_empty() {
                continue;
            }
            let prov_name = store_provider_names
                .get(pk)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    prov_val
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or(pk)
                .to_string();
            provider_names.insert(pk.to_string(), prov_name.clone());

            if let Some(arr) = prov_val.get("models").and_then(serde_json::Value::as_array) {
                for m_item in arr {
                    let (mid, mname) = match m_item {
                        serde_json::Value::String(s) => {
                            let id = s.trim();
                            (id.to_string(), id.to_string())
                        }
                        obj => {
                            let Some(id) = obj
                                .get("id")
                                .and_then(serde_json::Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            else {
                                continue;
                            };
                            let name = obj
                                .get("name")
                                .and_then(serde_json::Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .unwrap_or(id);
                            (id.to_string(), name.to_string())
                        }
                    };
                    if mid.is_empty() {
                        continue;
                    }
                    let value = format!("{pk}/{mid}");
                    by_value.insert(
                        value.clone(),
                        OpenClawModelOption {
                            value,
                            provider_key: pk.to_string(),
                            provider_name: prov_name.clone(),
                            model_id: mid,
                            model_name: mname,
                        },
                    );
                }
            }
        }
    }

    if let Some(catalog) = val
        .get("agents")
        .and_then(|a| a.get("defaults"))
        .and_then(|d| d.get("models"))
        .and_then(serde_json::Value::as_object)
    {
        for (model_ref, entry_val) in catalog {
            let trimmed = model_ref.trim();
            if let Some((pk, mid)) = split_model_value(trimmed) {
                let prov_name = provider_names
                    .get(&pk)
                    .cloned()
                    .unwrap_or_else(|| pk.clone());
                let alias = entry_val
                    .get("alias")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                by_value
                    .entry(trimmed.to_string())
                    .or_insert_with(|| OpenClawModelOption {
                        value: trimmed.to_string(),
                        provider_key: pk,
                        provider_name: prov_name,
                        model_id: mid.clone(),
                        model_name: alias.unwrap_or(mid),
                    });
            }
        }
    }

    if let Some(model_obj) = val
        .get("agents")
        .and_then(|a| a.get("defaults"))
        .and_then(|d| d.get("model"))
        .and_then(serde_json::Value::as_object)
    {
        let mut active_refs: Vec<&str> = Vec::new();
        if let Some(p) = model_obj.get("primary").and_then(serde_json::Value::as_str) {
            active_refs.push(p);
        }
        if let Some(fbs) = model_obj
            .get("fallbacks")
            .and_then(serde_json::Value::as_array)
        {
            for fb in fbs.iter().filter_map(serde_json::Value::as_str) {
                active_refs.push(fb);
            }
        }
        for raw_ref in active_refs {
            let trimmed = raw_ref.trim();
            if let Some((pk, mid)) = split_model_value(trimmed) {
                let prov_name = provider_names
                    .get(&pk)
                    .cloned()
                    .unwrap_or_else(|| pk.clone());
                by_value
                    .entry(trimmed.to_string())
                    .or_insert_with(|| OpenClawModelOption {
                        value: trimmed.to_string(),
                        provider_key: pk,
                        provider_name: prov_name,
                        model_id: mid.clone(),
                        model_name: mid,
                    });
            }
        }
    }

    let mut entries: Vec<OpenClawModelOption> = by_value.into_values().collect();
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

/// Remove an OpenClaw provider from openclaw.json.
pub fn remove_provider(paths: &crate::paths::Paths, provider_id: &str) -> Result<Vec<std::path::PathBuf>, String> {
    let path = paths.primary_config(ToolId::OpenClaw);
    if !path.exists() {
        return Ok(vec![]);
    }
    let key = provider_id.strip_prefix("openclaw:").unwrap_or(provider_id);
    let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut config = parse_openclaw_json5(&raw)?;
    let mut changed = false;

    if let Some(providers) = config
        .get_mut("models")
        .and_then(|m| m.get_mut("providers"))
        .and_then(serde_json::Value::as_object_mut)
    {
        if providers.remove(key).is_some() {
            changed = true;
        }
    }
    if let Some(m) = config.get("models").and_then(|m| m.get("model")).and_then(serde_json::Value::as_str) {
        if m.starts_with(&format!("{key}/")) || m == key {
            if let Some(models) = config.get_mut("models").and_then(serde_json::Value::as_object_mut) {
                models.remove("model");
                changed = true;
            }
        }
    }
    if let Some(model_obj) = config
        .get_mut("agents")
        .and_then(|a| a.get_mut("defaults"))
        .and_then(|d| d.get_mut("model"))
        .and_then(serde_json::Value::as_object_mut)
    {
        let matches_provider = |val: &str| val.starts_with(&format!("{key}/")) || val == key;
        if model_obj
            .get("primary")
            .and_then(serde_json::Value::as_str)
            .is_some_and(matches_provider)
        {
            model_obj.remove("primary");
            changed = true;
        }
        if let Some(fbs) = model_obj
            .get_mut("fallbacks")
            .and_then(serde_json::Value::as_array_mut)
        {
            let before = fbs.len();
            fbs.retain(|item| {
                item.as_str()
                    .map(|s| !matches_provider(s))
                    .unwrap_or(true)
            });
            if fbs.len() != before {
                changed = true;
            }
            if fbs.is_empty() {
                model_obj.remove("fallbacks");
            }
        }
    }

    if let Some(catalog) = config
        .get_mut("agents")
        .and_then(|a| a.get_mut("defaults"))
        .and_then(|d| d.get_mut("models"))
        .and_then(serde_json::Value::as_object_mut)
    {
        let prefix = format!("{key}/");
        let before = catalog.len();
        catalog.retain(|k, _| !k.starts_with(&prefix) && k != key);
        if catalog.len() != before {
            changed = true;
        }
    }

    if changed {
        backup_file(paths, ToolId::OpenClaw, &path);
        crate::adapters::write_atomic(&path, &serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        Ok(vec![path])
    } else {
        Ok(vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MergeStrategy;
    use crate::paths::Paths;
    use crate::providers::ProviderRecord;
    use serde_json::json;

    #[test]
    fn writes_openclaw_json_not_config_json() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("appdata"));
        let mut p = ProviderRecord::new("OC", "custom");
        p.set_settings(&json!({"model": "gpt-4o"}));
        let ctx = ApplyCtx {
            paths: &paths,
            common_config: "{}",
            provider: &p,
            strategy: MergeStrategy::default(),
            provider_optional: false,
        };
        let report = OpenClawAdapter.apply(&ctx).unwrap();
        assert!(
            report.files[0].ends_with("openclaw.json"),
            "wrong file: {:?}",
            report.files[0]
        );
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&report.files[0]).unwrap()).unwrap();
        assert_eq!(v["model"], "gpt-4o");
    }

    #[test]
    fn apply_preserves_other_sections_of_same_object() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("appdata"));
        let cfg = paths.home.join(".openclaw").join("openclaw.json");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(
            &cfg,
            r#"{"env":{"CLAW_KEY":"keep"},"tools":{"web":{"enabled":true}},"agents":{"defaults":{"temperature":0.7}}}"#,
        )
        .unwrap();

        let mut p = ProviderRecord::new("OC", "custom");
        p.set_settings(&json!({"model": "claude-sonnet-4"}));
        let ctx = ApplyCtx {
            paths: &paths,
            common_config: "{}",
            provider: &p,
            strategy: MergeStrategy::default(),
            provider_optional: false,
        };
        OpenClawAdapter.apply(&ctx).unwrap();

        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        // provider field written
        assert_eq!(v["model"], "claude-sonnet-4");
        // other sections of the same object survive
        assert_eq!(v["env"]["CLAW_KEY"], "keep");
        assert_eq!(v["tools"]["web"]["enabled"], true);
        assert_eq!(v["agents"]["defaults"]["temperature"], 0.7);
    }

    #[test]
    fn apply_projects_models_providers_and_primary_model() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("appdata"));
        let mut p = ProviderRecord::new("MyOpenClaw", "custom");
        p.id = "openclaw:custom-gw".to_string();
        p.set_settings(&json!({
            "baseUrl": "https://api.gw.com/v1",
            "apiKey": "sk-123",
            "model": "claude-3-5-sonnet"
        }));
        let ctx = ApplyCtx {
            paths: &paths,
            common_config: "{}",
            provider: &p,
            strategy: MergeStrategy::default(),
            provider_optional: false,
        };
        let report = OpenClawAdapter.apply(&ctx).unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&report.files[0]).unwrap()).unwrap();
        assert_eq!(v["models"]["providers"]["custom-gw"]["baseUrl"], "https://api.gw.com/v1");
        assert_eq!(v["models"]["providers"]["custom-gw"]["apiKey"], "sk-123");
        assert_eq!(v["agents"]["defaults"]["model"]["primary"], "custom-gw/claude-3-5-sonnet");
    }

    #[test]
    fn test_remove_provider_cleans_config() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("appdata"));
        let cfg = paths.primary_config(ToolId::OpenClaw);
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(
            &cfg,
            r#"{
                "models": {
                    "providers": {
                        "to_remove": {"baseUrl": "https://r.com"},
                        "keep": {"baseUrl": "https://k.com"}
                    }
                },
                "agents": {
                    "defaults": {
                        "model": {
                            "primary": "to_remove/m1"
                        }
                    }
                }
            }"#,
        ).unwrap();

        let removed = remove_provider(&paths, "openclaw:to_remove").unwrap();
        assert!(!removed.is_empty());

        let content = std::fs::read_to_string(&cfg).unwrap();
        let json: serde_json::Value = serde_json::from_str(&content).unwrap();
        assert!(json["models"]["providers"].get("to_remove").is_none());
        assert!(json["models"]["providers"].get("keep").is_some());
        assert!(json["agents"]["defaults"]["model"].get("primary").is_none());
    }

    #[test]
    fn json5_parsed_safely_no_root_pollution_and_toggle_coexists() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("appdata"));
        let cfg = paths.primary_config(ToolId::OpenClaw);
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(
            &cfg,
            "// user comment\n{\n  env: { CLAW_KEY: 'keep' },\n  models: {\n    mode: 'merge',\n    providers: {\n      existing: { baseUrl: 'https://keep.example/v1', api: 'openai-completions', models: [] },\n    },\n  },\n}\n",
        )
        .unwrap();

        let mut p1 = ProviderRecord::new("Custom1", "custom");
        p1.id = "custom-one".into();
        p1.set_settings(&json!({
            "baseUrl": "https://one.example/v1",
            "apiKey": "sk-1",
            "api": "openai-completions",
            "models": [
                {"id": "gpt-5.4", "name": "GPT 5.4"},
                {"id": "claude-sonnet-4-6", "name": "Claude Sonnet 4.6"}
            ]
        }));
        set_provider_enabled(&paths, &p1, true).unwrap();

        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(v["env"]["CLAW_KEY"], "keep");
        assert!(v.get("baseUrl").is_none(), "baseUrl leaked to root: {v}");
        assert!(v.get("apiKey").is_none(), "apiKey leaked to root: {v}");
        assert!(v["models"]["providers"]["existing"].is_object());
        assert_eq!(v["models"]["providers"]["custom-one"]["models"][0]["id"], "gpt-5.4");
        assert_eq!(v["models"]["providers"]["custom-one"]["models"][1]["id"], "claude-sonnet-4-6");

        // Corrupt JSON5 must fail cleanly instead of wiping config
        std::fs::write(&cfg, "{ broken json5").unwrap();
        assert!(OpenClawAdapter.apply(&ApplyCtx {
            paths: &paths,
            common_config: "{}",
            provider: &p1,
            strategy: MergeStrategy::default(),
            provider_optional: false,
        }).is_err());
    }

    #[test]
    fn legacy_snake_case_migrates_credentials_and_model_list() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("appdata"));
        let mut legacy = ProviderRecord::new("LegacyClaw", "custom");
        legacy.id = "legacy-claw".into();
        legacy.set_settings(&json!({
            "base_url": "https://legacy-claw.example/v1",
            "api_key": "sk-claw-legacy",
            "model": "claw-model-1"
        }));
        set_provider_enabled(&paths, &legacy, true).unwrap();

        let cfg = paths.primary_config(ToolId::OpenClaw);
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        let entry = &v["models"]["providers"]["legacy-claw"];
        assert_eq!(entry["baseUrl"], "https://legacy-claw.example/v1");
        assert_eq!(entry["apiKey"], "sk-claw-legacy");
        assert_eq!(entry["api"], "openai-completions");
        assert_eq!(entry["models"][0]["id"], "claw-model-1");
        assert_eq!(entry["models"][0]["name"], "claw-model-1");
    }

    #[test]
    fn model_settings_read_write_and_clear_individual_fields() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("appdata"));
        let cfg = paths.primary_config(ToolId::OpenClaw);
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(
            &cfg,
            r#"{
                "env": {"OPENCLAW_HOME": "/custom"},
                "models": {"mode": "merge", "providers": {"relay": {"baseUrl": "https://x.com/v1", "apiKey": "k", "models": [{"id": "m1"}, {"id": "m2"}]}}},
                "agents": {"defaults": {"temperature": 0.6}}
            }"#,
        )
        .unwrap();

        assert_eq!(read_model_settings(&paths).unwrap(), OpenClawModelSettings::default());

        let both = OpenClawModelSettings {
            primary: Some("relay/m1".into()),
            fallbacks: vec!["relay/m2".into(), "openai/gpt-5.4".into()],
        };
        write_model_settings(&paths, &both).unwrap();
        assert_eq!(read_model_settings(&paths).unwrap(), both);

        // Clearing only fallbacks preserves primary, temperature, env, and models
        let only_primary = OpenClawModelSettings {
            primary: Some("relay/m1".into()),
            fallbacks: Vec::new(),
        };
        write_model_settings(&paths, &only_primary).unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(v["env"]["OPENCLAW_HOME"], "/custom");
        assert_eq!(v["agents"]["defaults"]["temperature"], 0.6);
        assert_eq!(v["agents"]["defaults"]["model"]["primary"], "relay/m1");
        assert!(v["agents"]["defaults"]["model"].get("fallbacks").is_none());

        // Clearing primary removes `agents.defaults.model` completely when empty
        write_model_settings(&paths, &OpenClawModelSettings::default()).unwrap();
        let v2: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(v2["agents"]["defaults"]["temperature"], 0.6);
        assert!(v2["agents"]["defaults"].get("model").is_none());
    }

    #[test]
    fn model_settings_rejects_bare_model_without_slash() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("appdata"));
        let err = write_model_settings(
            &paths,
            &OpenClawModelSettings {
                primary: Some("gpt-5.4".into()),
                fallbacks: Vec::new(),
            },
        )
        .unwrap_err();
        assert!(err.contains("provider_id"));
    }

    #[test]
    fn models_catalog_entries_resolves_uuid_provider_names_and_model_names() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("appdata"));
        let cfg = paths.primary_config(ToolId::OpenClaw);
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(
            &cfg,
            r#"{
                "models": {
                    "providers": {
                        "4b985aaf-ebfd-4dc0-99d1-7d7b7ce9e11c": {
                            "baseUrl": "https://relay.example/v1",
                            "api": "openai-completions",
                            "models": [
                                {"id": "gpt-5.4", "name": "GPT 5.4"},
                                {"id": "deepseek/deepseek-flash"}
                            ]
                        }
                    }
                },
                "agents": {
                    "defaults": {
                        "model": {
                            "primary": "4b985aaf-ebfd-4dc0-99d1-7d7b7ce9e11c/gpt-5.4",
                            "fallbacks": ["openai/gpt-4o-mini"]
                        },
                        "models": {
                            "openai/gpt-4o-mini": {"alias": "GPT 4o Mini"}
                        }
                    }
                }
            }"#,
        )
        .unwrap();

        let mut store_names = std::collections::HashMap::new();
        store_names.insert(
            "4b985aaf-ebfd-4dc0-99d1-7d7b7ce9e11c".to_string(),
            "MyClaw".to_string(),
        );
        let entries = models_catalog_entries(&paths, &store_names).unwrap();
        assert_eq!(entries.len(), 3);
        let gpt = entries
            .iter()
            .find(|e| e.value == "4b985aaf-ebfd-4dc0-99d1-7d7b7ce9e11c/gpt-5.4")
            .unwrap();
        assert_eq!(gpt.display_label(), "GPT 5.4 · MyClaw");
        assert!(!gpt.display_label().contains("4b985aaf"));
        assert_eq!(format_model_display(&gpt.value, &entries), "GPT 5.4 · MyClaw");
        let ds = entries
            .iter()
            .find(|e| e.value == "4b985aaf-ebfd-4dc0-99d1-7d7b7ce9e11c/deepseek/deepseek-flash")
            .unwrap();
        assert_eq!(ds.display_label(), "deepseek/deepseek-flash · MyClaw");
        let fb = entries.iter().find(|e| e.value == "openai/gpt-4o-mini").unwrap();
        assert_eq!(fb.display_label(), "GPT 4o Mini · openai");
    }

    #[test]
    fn remove_provider_also_prunes_matching_fallbacks() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("appdata"));
        let cfg = paths.primary_config(ToolId::OpenClaw);
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(
            &cfg,
            r#"{
                "models": {"providers": {"to_remove": {"baseUrl": "https://r.com"}, "keep": {"baseUrl": "https://k.com"}}},
                "agents": {
                    "defaults": {
                        "model": {
                            "primary": "keep/m0",
                            "fallbacks": ["to_remove/m1", "keep/m2"]
                        }
                    }
                }
            }"#,
        )
        .unwrap();

        remove_provider(&paths, "openclaw:to_remove").unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&cfg).unwrap()).unwrap();
        assert_eq!(json["agents"]["defaults"]["model"]["primary"], "keep/m0");
        assert_eq!(
            json["agents"]["defaults"]["model"]["fallbacks"],
            serde_json::json!(["keep/m2"])
        );
    }
}
