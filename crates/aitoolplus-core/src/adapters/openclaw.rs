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

            if let Some(m) = payload.get("model").and_then(serde_json::Value::as_str) {
                if !m.trim().is_empty() {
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
    if let Some(primary) = config
        .get("agents")
        .and_then(|a| a.get("defaults"))
        .and_then(|d| d.get("model"))
        .and_then(|m| m.get("primary"))
        .and_then(serde_json::Value::as_str)
    {
        if primary.starts_with(&format!("{key}/")) || primary == key {
            if let Some(m) = config
                .get_mut("agents")
                .and_then(|a| a.get_mut("defaults"))
                .and_then(|d| d.get_mut("model"))
                .and_then(serde_json::Value::as_object_mut)
            {
                m.remove("primary");
                changed = true;
            }
        }
    }

    if changed {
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
}
