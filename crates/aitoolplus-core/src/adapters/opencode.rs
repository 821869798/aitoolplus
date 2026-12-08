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

    if changed {
        write_atomic(&path, &serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        Ok(vec![path])
    } else {
        Ok(vec![])
    }
}

/// Parse JSONC (strip line/block comments outside strings).
fn parse_jsonc(raw: &str) -> Result<Value, String> {
    if raw.trim().is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    let cleaned = strip_jsonc_comments(raw);
    serde_json::from_str(&cleaned).map_err(|e| format!("failed to parse config: {e}"))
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
                || payload.get("base_url").is_some());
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
            if let Some(providers) = merged.get_mut("provider").and_then(Value::as_object_mut) {
                providers.insert(provider_key, provider_entry);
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
        // provider payload landed
        assert_eq!(v["apiKey"], "sk-1");
        assert_eq!(v["model"], "anthropic/claude-sonnet-4");
        assert_eq!(v["small_model"], "anthropic/claude-haiku");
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
}
