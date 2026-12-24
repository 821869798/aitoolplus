//! Kimi adapter: writes `~/.kimi-code/config.toml` (providers + models
//! catalog) and `~/.kimi-code/credentials/<name>.json` (official OAuth).
//!
//! Real Kimi Code schema (from ai-toolbox `coding/kimi/AGENTS.md`):
//! - `[models].default_model` selects the active model key
//! - each model key points at a provider: `[models.<key>].provider`
//! - provider tables: `[providers.<key>]` with type/base_url/api_key
//! - Kimi CLI hard-validates `max_context_size` > 0; missing/non-positive
//!   values must fall back to 262144 (256k)
//! - official credentials live in `<root>/credentials/*.json`
//! - Common/MCP/Plugins/Skills sections preserved field-by-field

use serde_json::Value;

use crate::adapters::{
    AppliedReport, ApplyCtx, ApplyError, ToolAdapter, backup_file, merged_payload, write_atomic,
};
use crate::paths::Paths;
use crate::tools::ToolId;

pub struct KimiAdapter;

/// Conservative default context window (matches upstream kimi-for-coding).
const DEFAULT_MAX_CONTEXT_SIZE: i64 = 262144;

impl ToolAdapter for KimiAdapter {
    fn tool(&self) -> ToolId {
        ToolId::Kimi
    }

    fn apply(&self, ctx: &ApplyCtx) -> Result<AppliedReport, ApplyError> {
        let payload = merged_payload(ctx);
        let root = ctx.paths.tool_root(ToolId::Kimi);
        let cfg = root.join("config.toml");
        let mut files = vec![];

        if cfg.exists() {
            backup_file(ctx.paths, ToolId::Kimi, &cfg);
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
                &["models", "providers", "mcp_servers", "default_model"],
            )
            .map_err(ApplyError::Message)?;
        }

        // Clean managed [models.<key>] and [providers.<key>] keys that the
        // incoming catalog no longer owns, preserving user-added locals.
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

        if catalog.is_empty() {
            let model_str = payload
                .get("model")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let base_url = payload
                .get("base_url")
                .or_else(|| payload.get("baseUrl"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let api_key = payload
                .get("api_key")
                .or_else(|| payload.get("apiKey"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if model_str.is_some() || base_url.is_some() || api_key.is_some() {
                let key = model_str.unwrap_or("kimi-k2").to_string();
                let mut entry = serde_json::json!({
                    "key": key,
                    "model": key,
                    "maxContextSize": DEFAULT_MAX_CONTEXT_SIZE,
                });
                if !ctx.provider.name.trim().is_empty() {
                    entry["displayName"] = Value::String(ctx.provider.name.trim().to_string());
                }
                catalog.push((key, entry));
            }
        }

        let keep_keys: std::collections::HashSet<String> =
            catalog.iter().map(|(k, _)| k.clone()).collect();

        // Preserve official OAuth providers (`managed:*` or carrying `oauth`) and any models
        // pointing at them, plus unrelated user-authored entries.
        let protected_providers: std::collections::HashSet<String> = doc
            .get("providers")
            .and_then(|t| t.as_table_like())
            .map(|tbl| {
                tbl.iter()
                    .filter(|(k, v)| {
                        k.starts_with("managed:")
                            || v.as_table_like().is_some_and(|st| st.contains_key("oauth"))
                    })
                    .map(|(k, _)| k.to_string())
                    .collect()
            })
            .unwrap_or_default();

        // Only prune keys previously recorded as managed by this provider record OR the
        // previously active `default_model` (never wipe `managed:*` OAuth or unrelated user tables).
        let prev_default = doc
            .get("default_model")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let prev_default_provider = prev_default.as_deref().and_then(|dk| {
            doc.get("models")
                .and_then(|t| t.as_table_like())
                .and_then(|tbl| tbl.get(dk))
                .and_then(|v| v.as_table_like())
                .and_then(|st| st.get("provider"))
                .and_then(|pv| pv.as_str())
                .map(String::from)
        });
        let previous_keys: std::collections::HashSet<String> = ctx
            .provider
            .settings()
            .get("_kimiManagedKeys")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();

        if let Some(tbl) = doc.get_mut("models").and_then(|t| t.as_table_like_mut()) {
            tbl.remove("default_model");
            let existing: Vec<(String, Option<String>)> = tbl
                .iter()
                .map(|(k, v)| {
                    let prov = v
                        .as_table_like()
                        .and_then(|st| st.get("provider"))
                        .and_then(|pv| pv.as_str())
                        .map(String::from);
                    (k.to_string(), prov)
                })
                .collect();
            for (key, prov) in existing {
                let is_protected = prov
                    .as_deref()
                    .is_some_and(|p| protected_providers.contains(p) || p.starts_with("managed:"));
                let is_prev =
                    previous_keys.contains(&key) || prev_default.as_deref() == Some(key.as_str());
                if !is_protected && is_prev && !keep_keys.contains(&key) {
                    tbl.remove(&key);
                }
            }
        }

        if let Some(tbl) = doc.get_mut("providers").and_then(|t| t.as_table_like_mut()) {
            let existing: Vec<String> = tbl.iter().map(|(k, _)| k.to_string()).collect();
            for key in existing {
                let is_prev = previous_keys.contains(&key)
                    || prev_default_provider.as_deref() == Some(key.as_str());
                if !protected_providers.contains(&key)
                    && !key.starts_with("managed:")
                    && is_prev
                    && !keep_keys.contains(&key)
                {
                    tbl.remove(&key);
                }
            }
        }

        // Project the catalog using toml_edit directly so keys containing dots
        // (e.g. "kimi-k2.5") are properly quoted instead of split into subtables.
        let top_base_url = payload
            .get("base_url")
            .or_else(|| payload.get("baseUrl"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let top_api_key = payload
            .get("api_key")
            .or_else(|| payload.get("apiKey"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let default_type = if top_base_url.is_some_and(|u| u.contains("moonshot")) {
            "kimi"
        } else {
            "openai"
        };
        let p_type = payload
            .get("type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_type);

        for (key, model) in &catalog {
            let model_id = model
                .get("model")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(key.as_str());
            let max_ctx = model
                .get("maxContextSize")
                .or_else(|| model.get("max_context_size"))
                .and_then(Value::as_i64)
                .filter(|v| *v > 0)
                .unwrap_or(DEFAULT_MAX_CONTEXT_SIZE);
            let entry_base_url = top_base_url.or_else(|| {
                model
                    .get("base_url")
                    .or_else(|| model.get("baseUrl"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            });
            let entry_api_key = top_api_key.or_else(|| {
                model
                    .get("api_key")
                    .or_else(|| model.get("apiKey"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            });

            if let Some(models_tbl) = doc
                .entry("models")
                .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
                .as_table_like_mut()
            {
                let model_item = models_tbl
                    .entry(key)
                    .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
                if let Some(mt) = model_item.as_table_like_mut() {
                    mt.insert("model", toml_edit::value(model_id));
                    mt.insert("provider", toml_edit::value(key.as_str()));
                    mt.insert("max_context_size", toml_edit::value(max_ctx));
                    if let Some(display) = model
                        .get("display_name")
                        .or_else(|| model.get("displayName"))
                        .and_then(Value::as_str)
                    {
                        mt.insert("display_name", toml_edit::value(display));
                    }
                }
            }

            if let Some(providers_tbl) = doc
                .entry("providers")
                .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
                .as_table_like_mut()
            {
                let prov_item = providers_tbl
                    .entry(key)
                    .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
                if let Some(pt) = prov_item.as_table_like_mut() {
                    pt.insert("type", toml_edit::value(p_type));
                    if let Some(bu) = entry_base_url {
                        pt.insert("base_url", toml_edit::value(bu));
                    }
                    if let Some(ak) = entry_api_key {
                        pt.insert("api_key", toml_edit::value(ak));
                    }
                }
            }
        }

        // Default model selection lives at TOML root (`default_model = "..."`) in kimi-cli.
        let default_key = payload
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| catalog.first().map(|(k, _)| k.clone()));
        if let Some(dk) = &default_key {
            doc.insert("default_model", toml_edit::value(dk.as_str()));
        }

        write_atomic(&cfg, &doc.to_string())?;
        files.push(cfg);

        Ok(AppliedReport { files })
    }

    fn read_current(&self, paths: &Paths) -> Result<Value, ApplyError> {
        let cfg = paths.tool_root(ToolId::Kimi).join("config.toml");
        if !cfg.exists() {
            return Ok(Value::Object(Default::default()));
        }
        let raw = std::fs::read_to_string(&cfg)?;
        Ok(serde_json::json!({ "toml": raw }))
    }

    fn prompt_file(&self, paths: &Paths) -> Option<std::path::PathBuf> {
        Some(paths.tool_root(ToolId::Kimi).join("AGENTS.md"))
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
    fn root_is_kimi_code_dir() {
        let (_dir, paths) = setup();
        assert_eq!(paths.tool_root(ToolId::Kimi), paths.home.join(".kimi-code"));
    }

    #[test]
    fn apply_writes_models_providers_and_preserves_sections() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".kimi-code").join("config.toml");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(
            &cfg,
            "[mcp_servers.fs]\ncommand = \"npx\"\n\n[other]\nx = 1\n",
        )
        .unwrap();

        let mut p = ProviderRecord::new("Moonshot", "custom");
        p.set_settings(&json!({
            "base_url": "https://api.moonshot.cn/v1",
            "api_key": "mk-1",
            "model": "kimi-k2",
            "modelCatalog": [{"key": "kimi-k2", "model": "kimi-k2", "maxContextSize": 1048576}]
        }));
        KimiAdapter.apply(&ctx(&paths, &p)).unwrap();

        let toml = std::fs::read_to_string(&cfg).unwrap();
        assert!(
            toml.contains("[models.kimi-k2]"),
            "models table missing: {toml}"
        );
        assert!(toml.contains("max_context_size = 1048576"));
        assert!(toml.contains("provider = \"kimi-k2\""));
        assert!(toml.contains("[providers.kimi-k2]"));
        assert!(toml.contains("base_url = \"https://api.moonshot.cn/v1\""));
        assert!(toml.contains("api_key = \"mk-1\""));
        assert!(toml.contains("default_model = \"kimi-k2\""));
        // unrelated sections survive
        assert!(toml.contains("[mcp_servers.fs]"));
        assert!(toml.contains("[other]"));
    }

    #[test]
    fn missing_or_nonpositive_context_falls_back() {
        let (_dir, paths) = setup();
        let mut p = ProviderRecord::new("X", "custom");
        p.set_settings(&json!({
            "base_url": "https://a/v1",
            "modelCatalog": [{"key": "m1", "model": "m1"}]
        }));
        KimiAdapter.apply(&ctx(&paths, &p)).unwrap();
        let toml =
            std::fs::read_to_string(paths.home.join(".kimi-code").join("config.toml")).unwrap();
        assert!(toml.contains("max_context_size = 262144"));

        let mut p2 = ProviderRecord::new("Y", "custom");
        p2.set_settings(&json!({
            "base_url": "https://b/v1",
            "modelCatalog": [{"key": "m2", "maxContextSize": 0}]
        }));
        KimiAdapter.apply(&ctx(&paths, &p2)).unwrap();
        let toml =
            std::fs::read_to_string(paths.home.join(".kimi-code").join("config.toml")).unwrap();
        assert!(!toml.contains("[models.m1]"));
        assert!(toml.contains("max_context_size = 262144"));
    }

    #[test]
    fn apply_flat_form_synthesizes_models_and_providers() {
        let (_dir, paths) = setup();
        let mut p = ProviderRecord::new("Kimi Relay", "custom");
        p.set_settings(&json!({
            "baseUrl": "https://relay.moonshot.example/v1",
            "apiKey": "mk-flat",
            "model": "kimi-k2.5"
        }));
        KimiAdapter.apply(&ctx(&paths, &p)).unwrap();
        let toml =
            std::fs::read_to_string(paths.home.join(".kimi-code").join("config.toml")).unwrap();
        let parsed: toml::Table = toml.parse().unwrap();
        assert_eq!(
            parsed["default_model"].as_str(),
            Some("kimi-k2.5")
        );
        assert_eq!(
            parsed["providers"]["kimi-k2.5"]["type"].as_str(),
            Some("kimi")
        );
        assert_eq!(parsed["models"]["kimi-k2.5"]["model"].as_str(), Some("kimi-k2.5"));
        assert_eq!(
            parsed["models"]["kimi-k2.5"]["provider"].as_str(),
            Some("kimi-k2.5")
        );
        assert_eq!(
            parsed["models"]["kimi-k2.5"]["max_context_size"].as_integer(),
            Some(262144)
        );
        assert_eq!(
            parsed["providers"]["kimi-k2.5"]["base_url"].as_str(),
            Some("https://relay.moonshot.example/v1")
        );
        assert_eq!(
            parsed["providers"]["kimi-k2.5"]["api_key"].as_str(),
            Some("mk-flat")
        );
    }

    #[test]
    fn preserves_managed_oauth_uses_openai_type_and_snake_display_name() {
        let (_dir, paths) = setup();
        let cfg = paths.home.join(".kimi-code").join("config.toml");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(
            &cfg,
            "default_model = \"kimi-code/k2\"\n\n[providers.\"managed:kimi-code\"]\ntype = \"kimi\"\noauth = { access_token = \"tok\" }\n\n[models.\"kimi-code/k2\"]\nprovider = \"managed:kimi-code\"\nmodel = \"k2\"\nmax_context_size = 262144\n",
        )
        .unwrap();

        let mut p = ProviderRecord::new("Relay", "custom");
        p.set_settings(&json!({
            "base_url": "https://relay.example.com/v1",
            "api_key": "sk-kimi",
            "model": "gpt-5",
            "modelCatalog": [{ "key": "gpt-5", "model": "gpt-5", "display_name": "GPT 5" }]
        }));
        KimiAdapter.apply(&ctx(&paths, &p)).unwrap();

        let parsed: toml::Table = std::fs::read_to_string(&cfg).unwrap().parse().unwrap();
        assert!(parsed["providers"].get("managed:kimi-code").is_some());
        assert!(parsed["models"].get("kimi-code/k2").is_some());
        assert_eq!(parsed["providers"]["gpt-5"]["type"].as_str(), Some("openai"));
        assert_eq!(parsed["models"]["gpt-5"]["display_name"].as_str(), Some("GPT 5"));
        assert!(parsed["models"]["gpt-5"].get("displayName").is_none());
    }
}
