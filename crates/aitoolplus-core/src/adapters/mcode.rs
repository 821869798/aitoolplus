//! MiniMax Code (`mcode` / Mavis) adapter: `~/.minimax/config.yaml`.
//!
//! Aligns with cc-switch (`mcode_config.rs` & `services/provider/mod.rs`):
//! - Data dir: explicit override > `MINIMAX_DATA_DIR` > `MAVIS_DATA_DIR` > `~/.minimax`
//! - Managed providers live under top-level `custom_provider.<key>` (`kind` omitted or `"custom"`).
//!   Entries with `kind != "custom"` (e.g. `kind: minimax` official nodes) are left untouched.
//! - MCode owns `defaultModel` and `defaultLightModel` (`"custom_provider:<key>/<model_id>"`);
//!   updating/disabling/removing a referenced provider or model is refused while referenced.
//! - Directory lock `<canonical_config_yaml_path>.lock` (10s stale timeout) prevents clobbering
//!   concurrent MCode writes.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{Map, Value};

use crate::adapters::{
    AppliedReport, ApplyCtx, ApplyError, ToolAdapter, backup_file, merged_payload, write_atomic,
};
use crate::paths::Paths;
use crate::providers::ProviderRecord;
use crate::tools::ToolId;

pub struct McodeAdapter;

const LOCK_STALE_AGE: Duration = Duration::from_secs(10);
pub const PROMPT_MAX_BYTES: usize = 32 * 1024;

pub fn mcode_root(paths: &Paths) -> PathBuf {
    if let Some(dir) = paths.tool_roots.get(&ToolId::Mcode) {
        return dir.clone();
    }
    if crate::paths::home_dir().as_deref() == Some(paths.home.as_path()) {
        for var in ["MINIMAX_DATA_DIR", "MAVIS_DATA_DIR"] {
            if let Ok(dir) = std::env::var(var)
                && !dir.trim().is_empty()
            {
                return PathBuf::from(dir.trim());
            }
        }
    }
    paths.home.join(".minimax")
}

pub fn config_path(paths: &Paths) -> PathBuf {
    paths.tool_root(ToolId::Mcode).join("config.yaml")
}

pub fn mcp_path(paths: &Paths) -> PathBuf {
    paths.tool_root(ToolId::Mcode).join("mcp.json")
}

pub fn sqlite_db_path(paths: &Paths) -> PathBuf {
    paths
        .tool_root(ToolId::Mcode)
        .join("v2")
        .join("sqlite")
        .join("runtime-state.sqlite")
}

pub fn provider_key_for(provider: &ProviderRecord) -> String {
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
        .strip_prefix("mcode:")
        .unwrap_or(&provider.id)
        .to_string()
}

pub fn valid_provider_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

struct McodeConfigLock {
    lock_dir: PathBuf,
}

impl Drop for McodeConfigLock {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.lock_dir);
    }
}

fn lock_dir_for(path: &Path) -> PathBuf {
    let base = if path.exists() {
        path.canonicalize().ok()
    } else {
        None
    }
    .unwrap_or_else(|| {
        path.parent()
            .and_then(|p| p.canonicalize().ok())
            .and_then(|dir| path.file_name().map(|name| dir.join(name)))
            .unwrap_or_else(|| path.to_path_buf())
    });
    PathBuf::from(format!("{}.lock", base.display()))
}

fn acquire_config_lock(path: &Path) -> Result<McodeConfigLock, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let lock_dir = lock_dir_for(path);
    match fs::create_dir(&lock_dir) {
        Ok(()) => Ok(McodeConfigLock { lock_dir }),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            let stale = fs::metadata(&lock_dir)
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|mtime| SystemTime::now().duration_since(mtime).ok())
                .is_some_and(|age| age > LOCK_STALE_AGE);
            if stale {
                let _ = fs::remove_dir_all(&lock_dir);
                fs::create_dir(&lock_dir).map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        "MCode configuration is busy; retry after MCode finishes saving".to_string()
                    } else {
                        e.to_string()
                    }
                })?;
                Ok(McodeConfigLock { lock_dir })
            } else {
                Err("MCode configuration is busy; retry after MCode finishes saving".to_string())
            }
        }
        Err(err) => Err(format!("Failed to acquire MCode config lock: {err}")),
    }
}

fn read_yaml_doc(path: &Path) -> Result<serde_yaml::Value, String> {
    if !path.exists() {
        return Ok(serde_yaml::Value::Mapping(Default::default()));
    }
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(serde_yaml::Value::Mapping(Default::default()));
    }
    let doc: serde_yaml::Value =
        serde_yaml::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))?;
    if !matches!(doc, serde_yaml::Value::Mapping(_)) {
        return Err(format!("{} root must be a YAML mapping", path.display()));
    }
    Ok(doc)
}

fn save_yaml_atomic(path: &Path, doc: &serde_yaml::Value) -> Result<(), String> {
    let text = serde_yaml::to_string(doc).map_err(|e| e.to_string())?;
    write_atomic(path, &text).map_err(|e| e.to_string())
}

fn is_custom_provider(json: &Value) -> bool {
    match json.get("kind") {
        None => true,
        Some(Value::String(k)) => k == "custom",
        _ => false,
    }
}

fn check_default_model_guard(
    doc: &serde_yaml::Value,
    key: &str,
    replacement: Option<&Value>,
) -> Result<(), String> {
    let Some(root_map) = doc.as_mapping() else {
        return Ok(());
    };
    let prefix = format!("custom_provider:{key}/");
    for field in ["defaultModel", "defaultLightModel"] {
        let Some(selected) = root_map
            .get(&serde_yaml::Value::String(field.into()))
            .and_then(|v| v.as_str())
            .map(str::trim)
        else {
            continue;
        };
        let Some(model_id) = selected.strip_prefix(&prefix) else {
            continue;
        };
        match replacement {
            None => {
                return Err(format!(
                    "Cannot remove/disable MCode provider '{key}': referenced by {field} ({selected})"
                ));
            }
            Some(entry) => {
                if entry.get("enabled").and_then(Value::as_bool) == Some(false) {
                    return Err(format!(
                        "Cannot disable MCode provider '{key}': referenced by {field} ({selected})"
                    ));
                }
                let model_ok = entry
                    .get("models")
                    .and_then(Value::as_object)
                    .and_then(|models| models.get(model_id))
                    .and_then(Value::as_object)
                    .is_some_and(|m| m.get("enabled").and_then(Value::as_bool) != Some(false));
                if !model_ok {
                    return Err(format!(
                        "Cannot remove or disable model '{model_id}' on '{key}': referenced by {field}"
                    ));
                }
            }
        }
    }
    Ok(())
}

fn valid_http_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url.trim()) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some_and(|h| !h.is_empty())
}

pub fn normalize_and_validate_provider(
    key: &str,
    provider_name: &str,
    raw: &Value,
) -> Result<Value, String> {
    if !valid_provider_key(key) {
        return Err(format!(
            "Invalid MCode provider key '{key}': only [A-Za-z0-9_-] allowed"
        ));
    }
    let Some(src) = raw.as_object() else {
        return Err("MCode provider settings must be a JSON object".into());
    };
    let mut obj = src.clone();

    // Validate API protocol
    let api = match obj.get("api") {
        None => "anthropic-messages".to_string(),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            match trimmed {
                "anthropic-messages" | "openai-completions" | "openai-responses" => {
                    trimmed.to_string()
                }
                _ => {
                    return Err(format!(
                        "Invalid MCode api '{trimmed}': expected anthropic-messages, openai-completions, or openai-responses"
                    ));
                }
            }
        }
        Some(_) => {
            return Err("Invalid MCode api: expected string".into());
        }
    };
    obj.insert("api".into(), Value::String(api));

    let display_name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let trimmed = provider_name.trim();
            (!trimmed.is_empty()).then_some(trimmed)
        })
        .unwrap_or(key)
        .to_string();
    obj.insert("name".into(), Value::String(display_name));
    obj.insert("kind".into(), Value::String("custom".into()));
    if !obj.get("enabled").is_some_and(Value::is_boolean) {
        obj.insert("enabled".into(), Value::Bool(true));
    }

    // Merge legacy flat fields into `options.{baseURL, apiKey}`
    let legacy_base_url = obj
        .get("baseUrl")
        .or_else(|| obj.get("base_url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let legacy_api_key = obj
        .get("apiKey")
        .or_else(|| obj.get("api_key"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let legacy_model = obj
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    for strip in ["_providerKey", "baseUrl", "base_url", "apiKey", "api_key", "model", "headers"] {
        obj.remove(strip);
    }

    let mut options = obj
        .get("options")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if !options
        .get("baseURL")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
        && let Some(u) = legacy_base_url
    {
        options.insert("baseURL".into(), Value::String(u));
    }
    if !options
        .get("apiKey")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty())
        && let Some(k) = legacy_api_key
    {
        options.insert("apiKey".into(), Value::String(k));
    }
    let base_url = options
        .get("baseURL")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    if !valid_http_url(&base_url) {
        return Err("MCode options.baseURL must be a valid http(s) URL".into());
    }
    let api_key = options
        .get("apiKey")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    if api_key.is_empty() {
        return Err("MCode options.apiKey is required".into());
    }
    options.insert("baseURL".into(), Value::String(base_url));
    options.insert("apiKey".into(), Value::String(api_key));
    obj.insert("options".into(), Value::Object(options));

    let has_models = obj
        .get("models")
        .and_then(Value::as_object)
        .is_some_and(|m| !m.is_empty());
    if !has_models && let Some(dm) = legacy_model {
        let mut models = Map::new();
        models.insert(dm.clone(), serde_json::json!({ "name": dm }));
        obj.insert("models".into(), Value::Object(models));
    }
    let Some(models_obj) = obj.get("models").and_then(Value::as_object) else {
        return Err("MCode provider requires at least one model in `models`".into());
    };
    if models_obj.is_empty()
        || models_obj
            .iter()
            .any(|(k, v)| k.trim().is_empty() || !v.is_object())
    {
        return Err(
            "MCode `models` must be a non-empty map of model IDs to objects".into(),
        );
    }

    Ok(Value::Object(obj))
}

/// Import managed `custom_provider` entries from `config.yaml` into UI store records.
pub fn import_into(paths: &Paths, providers: &mut Vec<ProviderRecord>) -> Result<usize, String> {
    let path = config_path(paths);
    let doc = read_yaml_doc(&path)?;
    let Some(custom_map) = doc
        .get("custom_provider")
        .and_then(serde_yaml::Value::as_mapping)
    else {
        return Ok(0);
    };

    let mut added = 0;
    let mut next = providers.iter().map(|p| p.sort_index).max().unwrap_or(-1);
    let mut active_keys = std::collections::HashSet::new();

    for (raw_key, raw_val) in custom_map {
        let Some(key) = raw_key.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Ok(json) = serde_json::to_value(raw_val) else {
            continue;
        };
        if !is_custom_provider(&json) {
            continue;
        }
        active_keys.insert(key.to_string());
        let name = json
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(key)
            .to_string();
        let stable_id = format!("mcode:{key}");
        if let Some(existing) = providers
            .iter_mut()
            .find(|p| p.id == stable_id || provider_key_for(p) == key)
        {
            existing.name = name;
            existing.settings_config = serde_json::to_string_pretty(&json).unwrap_or_default();
            existing.is_applied = true;
            existing.touch();
        } else {
            next += 1;
            let mut rec = ProviderRecord::new(name, "custom");
            rec.id = stable_id;
            rec.sort_index = next;
            rec.is_applied = true;
            rec.settings_config = serde_json::to_string_pretty(&json).unwrap_or_default();
            providers.push(rec);
            added += 1;
        }
    }

    for rec in providers.iter_mut() {
        let key = provider_key_for(rec);
        if !active_keys.contains(&key) {
            rec.is_applied = false;
        }
    }

    Ok(added)
}

pub fn set_provider_enabled(
    paths: &Paths,
    provider: &ProviderRecord,
    enabled: bool,
) -> Result<Vec<PathBuf>, String> {
    if enabled {
        let ctx = ApplyCtx {
            paths,
            common_config: "{}",
            provider,
            strategy: crate::config::MergeStrategy::default(),
            provider_optional: false,
        };
        McodeAdapter
            .apply(&ctx)
            .map(|r| r.files)
            .map_err(|e| e.to_string())
    } else {
        remove_provider(paths, &provider_key_for(provider))
    }
}

pub fn remove_provider(paths: &Paths, provider_id: &str) -> Result<Vec<PathBuf>, String> {
    let path = config_path(paths);
    if !path.exists() {
        return Ok(vec![]);
    }
    let key = provider_id.strip_prefix("mcode:").unwrap_or(provider_id);
    let _lock = acquire_config_lock(&path)?;
    let mut doc = read_yaml_doc(&path)?;
    check_default_model_guard(&doc, key, None)?;

    let mut changed = false;
    if let Some(root_map) = doc.as_mapping_mut() {
        let cp_key = serde_yaml::Value::String("custom_provider".into());
        if let Some(cp_map) = root_map
            .get_mut(&cp_key)
            .and_then(serde_yaml::Value::as_mapping_mut)
        {
            if let Some(existing_val) = cp_map.get(&serde_yaml::Value::String(key.into()))
                && serde_json::to_value(existing_val)
                    .ok()
                    .is_some_and(|v| !is_custom_provider(&v))
            {
                return Err(format!(
                    "MCode provider '{key}' is managed by MCode directly (non-custom kind)"
                ));
            }
            if cp_map
                .remove(&serde_yaml::Value::String(key.into()))
                .is_some()
            {
                changed = true;
            }
        }
    }

    if changed {
        backup_file(paths, ToolId::Mcode, &path);
        save_yaml_atomic(&path, &doc)?;
        Ok(vec![path])
    } else {
        Ok(vec![])
    }
}

impl ToolAdapter for McodeAdapter {
    fn tool(&self) -> ToolId {
        ToolId::Mcode
    }

    fn apply(&self, ctx: &ApplyCtx) -> Result<AppliedReport, ApplyError> {
        let path = config_path(ctx.paths);
        let key = provider_key_for(ctx.provider);
        let payload = merged_payload(ctx);
        let normalized = normalize_and_validate_provider(&key, &ctx.provider.name, &payload)
            .map_err(ApplyError::Message)?;

        let _lock = acquire_config_lock(&path).map_err(ApplyError::Message)?;
        if path.exists() {
            backup_file(ctx.paths, ToolId::Mcode, &path);
        }
        let mut doc = read_yaml_doc(&path).map_err(ApplyError::Message)?;
        check_default_model_guard(&doc, &key, Some(&normalized)).map_err(ApplyError::Message)?;

        let yaml_entry =
            serde_yaml::to_value(&normalized).map_err(|e| ApplyError::Message(e.to_string()))?;
        let root_map = doc
            .as_mapping_mut()
            .ok_or_else(|| ApplyError::Message("config.yaml root must be a mapping".into()))?;
        let cp_key = serde_yaml::Value::String("custom_provider".into());
        if !matches!(root_map.get(&cp_key), Some(serde_yaml::Value::Mapping(_))) {
            root_map.insert(cp_key.clone(), serde_yaml::Value::Mapping(Default::default()));
        }
        let cp_map = root_map.get_mut(&cp_key).unwrap().as_mapping_mut().unwrap();
        if let Some(existing_val) = cp_map.get(&serde_yaml::Value::String(key.clone()))
            && serde_json::to_value(existing_val)
                .ok()
                .is_some_and(|v| !is_custom_provider(&v))
        {
            return Err(ApplyError::Message(format!(
                "MCode provider key '{key}' conflicts with an existing built-in provider"
            )));
        }
        cp_map.insert(serde_yaml::Value::String(key), yaml_entry);

        save_yaml_atomic(&path, &doc).map_err(ApplyError::Message)?;
        Ok(AppliedReport { files: vec![path] })
    }

    fn read_current(&self, paths: &Paths) -> Result<Value, ApplyError> {
        let doc = read_yaml_doc(&config_path(paths)).map_err(ApplyError::Message)?;
        serde_json::to_value(doc).map_err(|e| ApplyError::Message(e.to_string()))
    }

    fn prompt_file(&self, paths: &Paths) -> Option<PathBuf> {
        Some(paths.tool_root(ToolId::Mcode).join("AGENTS.md"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MergeStrategy;
    use serde_json::json;

    fn setup() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().join("home"), dir.path().join("data"));
        (dir, paths)
    }

    #[test]
    fn apply_and_import_preserves_top_level_and_non_custom_providers() {
        let (_dir, paths) = setup();
        let cfg = config_path(&paths);
        fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        fs::write(
            &cfg,
            "defaultModel: minimax_api/MiniMax-M2\ncustom_provider:\n  official:\n    kind: minimax\n    name: Official MiniMax\nminimax_api:\n  apiKey: secret\n",
        )
        .unwrap();

        let mut p = ProviderRecord::new("My Relay", "custom");
        p.id = "mcode:my-relay".into();
        p.set_settings(&json!({
            "api": "openai-completions",
            "options": {
                "baseURL": "https://relay.example/v1",
                "apiKey": "sk-mcode-1"
            },
            "models": {
                "MiniMax-M3": {"name": "MiniMax M3", "reasoning": true}
            }
        }));
        set_provider_enabled(&paths, &p, true).unwrap();

        let cur = McodeAdapter.read_current(&paths).unwrap();
        assert_eq!(cur["defaultModel"], "minimax_api/MiniMax-M2");
        assert_eq!(cur["minimax_api"]["apiKey"], "secret");
        assert_eq!(cur["custom_provider"]["official"]["kind"], "minimax");
        assert_eq!(
            cur["custom_provider"]["my-relay"]["options"]["baseURL"],
            "https://relay.example/v1"
        );

        let mut imported = Vec::new();
        let count = import_into(&paths, &mut imported).unwrap();
        assert_eq!(count, 1, "only custom provider imported, not kind=minimax");
        assert_eq!(imported[0].id, "mcode:my-relay");
        assert_eq!(imported[0].name, "My Relay");
    }

    #[test]
    fn default_model_guard_blocks_disabling_or_removing_active_model() {
        let (_dir, paths) = setup();
        let cfg = config_path(&paths);
        fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        fs::write(
            &cfg,
            "defaultModel: custom_provider:relay/m1\ndefaultLightModel: custom_provider:relay/m2\ncustom_provider:\n  relay:\n    kind: custom\n    name: Relay\n    enabled: true\n    api: anthropic-messages\n    options:\n      baseURL: https://relay.example/v1\n      apiKey: sk-1\n    models:\n      m1:\n        name: M1\n      m2:\n        name: M2\n",
        )
        .unwrap();

        // Removing referenced provider is rejected
        let err = remove_provider(&paths, "mcode:relay").unwrap_err();
        assert!(err.contains("defaultModel"));

        // Removing a model referenced by defaultLightModel is rejected
        let mut p = ProviderRecord::new("Relay", "custom");
        p.id = "mcode:relay".into();
        p.set_settings(&json!({
            "api": "anthropic-messages",
            "options": {"baseURL": "https://relay.example/v1", "apiKey": "sk-1"},
            "models": {"m1": {"name": "M1"}}
        }));
        let err2 = set_provider_enabled(&paths, &p, true).unwrap_err();
        assert!(err2.contains("defaultLightModel"));
    }

    #[test]
    fn validates_api_url_key_and_models() {
        let (_dir, paths) = setup();
        let mut bad = ProviderRecord::new("Bad", "custom");
        bad.id = "mcode:bad".into();
        bad.set_settings(&json!({
            "api": "invalid-protocol",
            "options": {"baseURL": "https://x.com/v1", "apiKey": "sk-1"},
            "models": {"m1": {"name": "M1"}}
        }));
        {
            let ctx = ApplyCtx {
                paths: &paths,
                common_config: "{}",
                provider: &bad,
                strategy: MergeStrategy::default(),
                provider_optional: false,
            };
            assert!(McodeAdapter.apply(&ctx).is_err());
        }

        bad.set_settings(&json!({
            "api": "anthropic-messages",
            "options": {"baseURL": "ftp://bad.com", "apiKey": "sk-1"},
            "models": {"m1": {"name": "M1"}}
        }));
        {
            let ctx = ApplyCtx {
                paths: &paths,
                common_config: "{}",
                provider: &bad,
                strategy: MergeStrategy::default(),
                provider_optional: false,
            };
            assert!(McodeAdapter.apply(&ctx).is_err());
        }

        bad.set_settings(&json!({
            "api": "anthropic-messages",
            "options": {"baseURL": "https://good.com/v1", "apiKey": "sk-1"},
            "models": {}
        }));
        let ctx = ApplyCtx {
            paths: &paths,
            common_config: "{}",
            provider: &bad,
            strategy: MergeStrategy::default(),
            provider_optional: false,
        };
        assert!(McodeAdapter.apply(&ctx).is_err());
    }
}
