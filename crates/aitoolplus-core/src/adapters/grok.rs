//! Grok adapter: writes `~/.grok/config.toml` (models catalog) and
//! `~/.grok/auth.json` (official OAuth scope map).
//!
//! Real Grok CLI schema (from ai-toolbox `coding/grok/AGENTS.md`):
//! - `[models].default` selects the active model key
//! - each provider owns its own `[model.<key>]` table: base_url, api_key,
//!   api_backend, env_key, sampling/retry/timeout/reasoning fields…
//! - `auth.json` is `{ "<issuer>::<client_id>": { ...credential... } }`
//!   where `key` holds the access token; unknown OAuth fields preserved
//! - Common/MCP/Plugins/Skills sections must be preserved field-by-field

use serde_json::Value;

use crate::adapters::{
    AppliedReport, ApplyCtx, ApplyError, ToolAdapter, backup_file, merged_payload, write_atomic,
};
use crate::paths::Paths;
use crate::tools::ToolId;

pub struct GrokAdapter;

fn json_to_toml_item(v: &Value) -> toml_edit::Item {
    match v {
        Value::String(s) => toml_edit::value(s.as_str()),
        Value::Bool(b) => toml_edit::value(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                toml_edit::value(i)
            } else if let Some(f) = n.as_f64() {
                toml_edit::value(f)
            } else {
                toml_edit::value(n.to_string())
            }
        }
        Value::Array(items) => {
            let mut arr = toml_edit::Array::new();
            for item in items {
                match item {
                    Value::String(s) => arr.push(s.as_str()),
                    Value::Bool(b) => arr.push(*b),
                    Value::Number(n) => {
                        if let Some(i) = n.as_i64() {
                            arr.push(i);
                        } else if let Some(f) = n.as_f64() {
                            arr.push(f);
                        }
                    }
                    _ => {}
                }
            }
            toml_edit::Item::Value(toml_edit::Value::Array(arr))
        }
        Value::Object(map) => {
            let mut tbl = toml_edit::Table::new();
            for (k, val) in map {
                tbl.insert(k, json_to_toml_item(val));
            }
            toml_edit::Item::Table(tbl)
        }
        Value::Null => toml_edit::value(""),
    }
}

const DEFAULT_GROK_CONTEXT_WINDOW: i64 = 500_000;

fn parse_toml_catalog_fallback(
    payload: &Value,
    provider_name: &str,
) -> (Option<String>, Vec<(String, Value)>) {
    let raw_toml = payload
        .get("config")
        .or_else(|| payload.get("toml"))
        .and_then(Value::as_str);

    let mut toml_default_fallback = None;
    if let Some(toml_str) = raw_toml
        && let Ok(parsed) = toml_str.parse::<toml::Table>()
    {
        let toml_default = parsed
            .get("models")
            .and_then(|v| v.as_table())
            .and_then(|m| m.get("default"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);

        if let Some(model_tbl) = parsed.get("model").and_then(|v| v.as_table()) {
            let mut entries = Vec::new();
            for (k, v) in model_tbl {
                if let Some(tbl) = v.as_table()
                    && let Ok(mut json_val) = serde_json::to_value(tbl)
                {
                    if let Some(obj) = json_val.as_object_mut() {
                        obj.entry("key").or_insert_with(|| Value::String(k.clone()));
                        if !obj.get("name").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()) {
                            let fallback_name = if provider_name.trim().is_empty() {
                                k.as_str()
                            } else {
                                provider_name.trim()
                            };
                            obj.insert("name".into(), Value::String(fallback_name.to_string()));
                        }
                    }
                    entries.push((k.clone(), json_val));
                }
            }
            if !entries.is_empty() {
                return (toml_default, entries);
            }
        }
        toml_default_fallback = toml_default;
    }

    // Flat JSON fallback (e.g. default_settings_for or direct form fields).
    let base_url = payload
        .get("base_url")
        .or_else(|| payload.get("baseUrl"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let api_key = payload
        .get("api_key")
        .or_else(|| payload.get("apiKey"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let model = payload
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or(toml_default_fallback);

    if base_url.is_none() && api_key.is_none() && model.is_none() {
        return (None, vec![]);
    }

    let key = model.clone().unwrap_or_else(|| "custom".to_string());
    let mut obj = serde_json::Map::new();
    let display_name = if provider_name.trim().is_empty() {
        key.as_str()
    } else {
        provider_name.trim()
    };
    obj.insert("name".into(), Value::String(display_name.to_string()));
    obj.insert("model".into(), Value::String(model.unwrap_or_else(|| key.clone())));
    if let Some(u) = base_url {
        obj.insert("base_url".into(), Value::String(u));
    }
    if let Some(k) = api_key {
        obj.insert("api_key".into(), Value::String(k));
    }
    obj.insert("api_backend".into(), Value::String("responses".into()));
    obj.insert(
        "context_window".into(),
        Value::Number(DEFAULT_GROK_CONTEXT_WINDOW.into()),
    );
    (Some(key.clone()), vec![(key, Value::Object(obj))])
}

impl ToolAdapter for GrokAdapter {
    fn tool(&self) -> ToolId {
        ToolId::Grok
    }

    fn apply(&self, ctx: &ApplyCtx) -> Result<AppliedReport, ApplyError> {
        let payload = merged_payload(ctx);
        let root = ctx.paths.tool_root(ToolId::Grok);
        let cfg = root.join("config.toml");
        let mut files = vec![];

        if cfg.exists() {
            backup_file(ctx.paths, ToolId::Grok, &cfg);
        }
        let mut doc: toml_edit::DocumentMut = if cfg.exists() {
            std::fs::read_to_string(&cfg)
                .unwrap_or_default()
                .parse()
                .unwrap_or_default()
        } else {
            Default::default()
        };
        if let Ok(common) = serde_json::from_str::<Value>(ctx.common_config) {
            crate::config::merge_json_into_toml(
                &mut doc,
                &common,
                &["models", "model", "mcp_servers"],
            )
            .map_err(ApplyError::Message)?;
        }

        // Clean the previous provider's managed [model.<key>] keys, then
        // write the new catalog. `[models].default` is shared and updated.
        let previous_key = ctx
            .provider
            .settings()
            .get("_grokModelKey")
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(prev) = previous_key
            && let Some(tbl) = doc.get_mut("model").and_then(|t| t.as_table_like_mut())
        {
            tbl.remove(&prev);
        }

        let mut catalog: Vec<(String, Value)> = payload
            .get("modelCatalog")
            .or_else(|| payload.get("model_catalog"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| {
                        let key = m.get("key")?.as_str()?.to_string();
                        Some((key, m.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut toml_default_key = None;
        if catalog.is_empty() {
            let (td, fallback_catalog) = parse_toml_catalog_fallback(&payload, &ctx.provider.name);
            toml_default_key = td;
            catalog = fallback_catalog;
        }

        // Default model: TOML [models].default takes precedence over stale flat `model`,
        // then catalog's first key. When switching to Official, clear default/managed entries.
        let is_official = ctx.provider.category == "official";
        let default_key = if is_official {
            None
        } else {
            toml_default_key
                .or_else(|| {
                    payload
                        .get("model")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                })
                .or_else(|| catalog.first().map(|(k, _)| k.clone()))
        };

        // Remove previously active managed key (`prev_default`) and explicitly tracked
        // `_grokModelKey`; never delete unrelated user-authored [model.*] tables.
        let prev_default = doc
            .get("models")
            .and_then(|v| v.as_table_like())
            .and_then(|m| m.get("default"))
            .and_then(|v| v.as_str())
            .map(String::from);
        let keep_keys: std::collections::HashSet<&str> = if is_official {
            Default::default()
        } else {
            catalog.iter().map(|(k, _)| k.as_str()).collect()
        };
        let remove_empty_model_tbl;
        {
            if let Some(tbl) = doc.get_mut("model").and_then(|t| t.as_table_like_mut()) {
                if let Some(prev) = ctx
                    .provider
                    .settings()
                    .get("_grokModelKey")
                    .and_then(Value::as_str)
                    && !keep_keys.contains(prev)
                {
                    tbl.remove(prev);
                }
                if let Some(ref pd) = prev_default
                    && !keep_keys.contains(pd.as_str())
                    && tbl.get(pd.as_str()).and_then(|i| i.as_table_like()).is_some_and(|sub| {
                        sub.contains_key("base_url")
                            || sub.contains_key("api_key")
                            || sub.contains_key("api_backend")
                    })
                {
                    tbl.remove(pd.as_str());
                }
                remove_empty_model_tbl = tbl.is_empty();
            } else {
                remove_empty_model_tbl = false;
            }
        }
        if remove_empty_model_tbl {
            doc.remove("model");
        }

        if !is_official && !catalog.is_empty() {
            let model_root = doc
                .entry("model")
                .or_insert_with(|| {
                    let mut t = toml_edit::Table::new();
                    t.set_implicit(true);
                    toml_edit::Item::Table(t)
                });
            if let Some(model_tbl) = model_root.as_table_like_mut() {
                for (key, model) in &catalog {
                    let mut model_obj = model.get("toml").cloned().unwrap_or_else(|| model.clone());
                    if let Some(obj) = model_obj.as_object_mut() {
                        obj.remove("key");
                        obj.remove("toml");
                        if !obj
                            .get("name")
                            .and_then(Value::as_str)
                            .is_some_and(|s| !s.trim().is_empty())
                        {
                            let fallback_name = if !ctx.provider.name.trim().is_empty() {
                                ctx.provider.name.trim()
                            } else {
                                key.as_str()
                            };
                            obj.insert("name".into(), Value::String(fallback_name.to_string()));
                        }
                        if !obj
                            .get("model")
                            .and_then(Value::as_str)
                            .is_some_and(|s| !s.trim().is_empty())
                        {
                            obj.insert("model".into(), Value::String(key.clone()));
                        }
                        if !obj
                            .get("api_backend")
                            .and_then(Value::as_str)
                            .is_some_and(|s| !s.trim().is_empty())
                        {
                            obj.insert("api_backend".into(), Value::String("responses".into()));
                        }
                        if obj
                            .get("context_window")
                            .and_then(Value::as_i64)
                            .is_none_or(|n| n <= 0)
                        {
                            obj.insert(
                                "context_window".into(),
                                Value::Number(DEFAULT_GROK_CONTEXT_WINDOW.into()),
                            );
                        }
                    }
                    let mut entry_tbl = toml_edit::Table::new();
                    if let Some(obj) = model_obj.as_object() {
                        for (fk, fv) in obj {
                            entry_tbl.insert(fk, json_to_toml_item(fv));
                        }
                    }
                    model_tbl.insert(key, toml_edit::Item::Table(entry_tbl));
                }
            }
        }

        if let Some(dk) = &default_key {
            if let Some(models_tbl) = doc
                .entry("models")
                .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
                .as_table_like_mut()
            {
                models_tbl.insert("default", toml_edit::value(dk.as_str()));
                models_tbl.insert("session_summary", toml_edit::value(dk.as_str()));
                if payload.get("defaultReasoningEffort").and_then(Value::as_str).is_none() {
                    models_tbl.remove("default_reasoning_effort");
                }
            }
        } else if is_official {
            let empty_models;
            {
                if let Some(models_tbl) = doc.get_mut("models").and_then(|t| t.as_table_like_mut()) {
                    models_tbl.remove("default");
                    models_tbl.remove("session_summary");
                    empty_models = models_tbl.is_empty();
                } else {
                    empty_models = false;
                }
            }
            if empty_models {
                doc.remove("models");
            }
        }

        // Optional reasoning effort on [models] for providers that specify it.
        if let Some(effort) = payload
            .get("defaultReasoningEffort")
            .and_then(Value::as_str)
        {
            if let Some(models_tbl) = doc
                .entry("models")
                .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
                .as_table_like_mut()
            {
                models_tbl.insert("default_reasoning_effort", toml_edit::value(effort));
            }
        }

        write_atomic(&cfg, &doc.to_string())?;
        files.push(cfg);

        Ok(AppliedReport { files })
    }

    fn read_current(&self, paths: &Paths) -> Result<Value, ApplyError> {
        let cfg = paths.tool_root(ToolId::Grok).join("config.toml");
        if !cfg.exists() {
            return Ok(Value::Object(Default::default()));
        }
        let raw = std::fs::read_to_string(&cfg)?;
        Ok(serde_json::json!({ "toml": raw }))
    }

    fn prompt_file(&self, paths: &Paths) -> Option<std::path::PathBuf> {
        Some(paths.tool_root(ToolId::Grok).join("AGENTS.md"))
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
    fn apply_writes_toml_catalog_and_preserves_mcp() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".grok").join("config.toml");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(
            &cfg,
            "[mcp_servers.fs]\ncommand = \"npx\"\n\n[other]\nx = 1\n",
        )
        .unwrap();

        let mut p = ProviderRecord::new("GrokProxy", "custom");
        p.set_settings(&json!({
            "model": "my-grok",
            "modelCatalog": [
                {"key": "my-grok", "model": "grok-4", "base_url": "https://x.example/v1", "api_key": "gk-1"}
            ],
            "api_key": "gk-1"
        }));
        GrokAdapter.apply(&ctx(&paths, &p)).unwrap();

        let toml = std::fs::read_to_string(&cfg).unwrap();
        assert!(
            toml.contains("[model.my-grok]"),
            "model table missing: {toml}"
        );
        assert!(toml.contains("base_url = \"https://x.example/v1\""));
        assert!(toml.contains("api_key = \"gk-1\""));
        assert!(toml.contains("[models]"));
        assert!(toml.contains("default = \"my-grok\""));
        // unrelated sections survive
        assert!(toml.contains("[mcp_servers.fs]"));
        assert!(toml.contains("command = \"npx\""));
        assert!(toml.contains("[other]"));

        assert!(!paths.home.join(".grok").join("auth.json").exists());
    }

    #[test]
    fn applying_new_catalog_removes_stale_model_keys() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".grok").join("config.toml");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();

        let mut p = ProviderRecord::new("P1", "custom");
        p.set_settings(&json!({
            "model": "k1",
            "modelCatalog": [{"key": "k1", "base_url": "https://a/v1"}]
        }));
        GrokAdapter.apply(&ctx(&paths, &p)).unwrap();
        let toml = std::fs::read_to_string(&cfg).unwrap();
        assert!(toml.contains("[model.k1]"));

        let mut p2 = ProviderRecord::new("P2", "custom");
        p2.set_settings(
            &json!({"model": "k2", "modelCatalog": [{"key": "k2", "base_url": "https://b/v1"}]}),
        );
        GrokAdapter.apply(&ctx(&paths, &p2)).unwrap();
        let toml = std::fs::read_to_string(&cfg).unwrap();
        assert!(!toml.contains("[model.k1]"), "stale key kept: {toml}");
        assert!(toml.contains("[model.k2]"));
        assert!(toml.contains("default = \"k2\""));
    }

    #[test]
    fn apply_toml_and_flat_form_writes_valid_grok_config() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".grok").join("config.toml");

        let mut p = ProviderRecord::new("My Grok Relay", "custom");
        p.set_settings(&json!({
            "config": "[models]\ndefault = \"grok-4\"\n\n[model.grok-4]\nname = \"My Grok Relay\"\nmodel = \"grok-4\"\nbase_url = \"https://grok-relay.example/v1\"\napi_key = \"gk-toml\"\napi_backend = \"responses\"\ncontext_window = 500000\n"
        }));
        GrokAdapter.apply(&ctx(&paths, &p)).unwrap();
        let toml = std::fs::read_to_string(&cfg).unwrap();
        let parsed: toml::Table = toml.parse().unwrap();
        assert_eq!(parsed["models"]["default"].as_str(), Some("grok-4"));
        assert_eq!(
            parsed["model"]["grok-4"]["name"].as_str(),
            Some("My Grok Relay")
        );
        assert_eq!(
            parsed["model"]["grok-4"]["base_url"].as_str(),
            Some("https://grok-relay.example/v1")
        );
        assert_eq!(
            parsed["model"]["grok-4"]["api_backend"].as_str(),
            Some("responses")
        );
        assert_eq!(
            parsed["model"]["grok-4"]["context_window"].as_integer(),
            Some(500_000)
        );
    }

    #[test]
    fn dotted_key_quotes_and_official_switch_clears_default() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".grok").join("config.toml");

        let mut custom = ProviderRecord::new("Dotted", "custom");
        custom.set_settings(&json!({
            "config": "[models]\ndefault = \"grok-4.5\"\n\n[model.\"grok-4.5\"]\nname = \"Dotted\"\nmodel = \"grok-4.5\"\nbase_url = \"https://relay.example/v1\"\napi_key = \"gk-dot\"\n"
        }));
        GrokAdapter.apply(&ctx(&paths, &custom)).unwrap();
        let parsed: toml::Table = std::fs::read_to_string(&cfg).unwrap().parse().unwrap();
        assert_eq!(parsed["models"]["default"].as_str(), Some("grok-4.5"));
        assert_eq!(
            parsed["model"]["grok-4.5"]["base_url"].as_str(),
            Some("https://relay.example/v1")
        );

        let mut official = ProviderRecord::new("Official", "official");
        official.set_settings(&json!({ "config": "" }));
        GrokAdapter.apply(&ctx(&paths, &official)).unwrap();
        let after: toml::Table = std::fs::read_to_string(&cfg).unwrap().parse().unwrap();
        assert!(after.get("models").is_none());
        assert!(after.get("model").is_none());
    }
}
