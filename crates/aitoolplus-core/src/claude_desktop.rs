//! Claude Desktop 3P (third-party) gateway profile writer.
//!
//! Schema (from ai-toolbox `coding/claude_desktop/AGENTS.md`):
//! - `claude_desktop_config.json`: live config carrying the applied profile
//! - `configLibrary/<PROFILE_ID>.json`: persisted profiles
//! - `configLibrary/_meta.json`: `{ appliedId: "<profile id>" }`
//! - Applied state reads ONLY `_meta.appliedId` + profile's
//!   `inferenceGatewayBaseUrl` / `inferenceModels` (not `deploymentMode`)
//! - Official restore: clear appliedId and remove 3P-managed keys from the
//!   live config, leaving Claude Desktop on official endpoints.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::paths::Paths;
use crate::providers::ProviderRecord;

pub struct ClaudeDesktopPaths {
    pub root: PathBuf,
    pub root_3p: PathBuf,
    pub live_config: PathBuf,
    pub live_config_3p: PathBuf,
    pub config_library: PathBuf,
    pub meta: PathBuf,
}

fn root_3p_sibling(root: &std::path::Path) -> PathBuf {
    let name = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Claude");
    let suffixed = if name.ends_with("-3p") {
        name.to_string()
    } else {
        format!("{name}-3p")
    };
    root.with_file_name(suffixed)
}

impl ClaudeDesktopPaths {
    pub fn from_paths(paths: &Paths) -> Self {
        let root = claude_desktop_root(paths);
        let root_3p = root_3p_sibling(&root);
        let library = root_3p.join("configLibrary");
        Self {
            live_config: root.join("claude_desktop_config.json"),
            live_config_3p: root_3p.join("claude_desktop_config.json"),
            config_library: library.clone(),
            meta: library.join("_meta.json"),
            root,
            root_3p,
        }
    }
}

/// Windows: `%LOCALAPPDATA%\Claude` (or MSIX `Packages\Claude_*\LocalCache\Roaming\Claude`);
/// macOS: `~/Library/Application Support/Claude`; Linux: `~/.config/Claude`.
pub fn claude_desktop_root(paths: &Paths) -> PathBuf {
    if let Some(dir) = paths.tool_roots.get(&crate::tools::ToolId::ClaudeDesktop) {
        return dir.clone();
    }
    if let Ok(env) = std::env::var("CLAUDE_DESKTOP_ROOT")
        && !env.is_empty()
    {
        return PathBuf::from(env);
    }
    #[cfg(target_os = "windows")]
    {
        let local_base = if crate::paths::home_dir().as_deref() == Some(paths.home.as_path()) {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| paths.home.join("AppData").join("Local"))
        } else {
            paths.home.join("AppData").join("Local")
        };
        let standard = local_base.join("Claude");
        let packages = local_base.join("Packages");
        if !standard.exists() && packages.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&packages) {
                for entry in entries.flatten() {
                    let fname = entry.file_name().to_string_lossy().to_string();
                    if fname.starts_with("Claude_") {
                        let msix_dir = entry
                            .path()
                            .join("LocalCache")
                            .join("Roaming")
                            .join("Claude");
                        if msix_dir.exists() {
                            return msix_dir;
                        }
                    }
                }
            }
        }
        return standard;
    }
    #[cfg(target_os = "macos")]
    {
        return paths
            .home
            .join("Library")
            .join("Application Support")
            .join("Claude");
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        return paths.home.join(".config").join("Claude");
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct LibraryMeta {
    #[serde(default)]
    pub entries: Vec<LibraryMetaEntry>,
    #[serde(default, rename = "appliedId", skip_serializing_if = "Option::is_none")]
    pub applied_id: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct LibraryMetaEntry {
    pub id: String,
    pub name: String,
}

/// Keys this app manages on the live configs.
pub const GATEWAY_KEYS: [&str; 3] = [
    "inferenceGatewayBaseUrl",
    "inferenceModels",
    "deploymentMode",
];

fn read_json_object(path: &PathBuf) -> Result<Value, String> {
    if !path.exists() {
        return Ok(Value::Object(Default::default()));
    }
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    if raw.trim().is_empty() {
        return Ok(Value::Object(Default::default()));
    }
    serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))
}

fn write_json_atomic(path: &PathBuf, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, &text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}

/// Canonical profile key for Claude Desktop `configLibrary/<key>.json`.
pub fn profile_key_for(record: &ProviderRecord) -> String {
    if let Some(pk) = record
        .settings()
        .get("_providerKey")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return pk.to_string();
    }
    if let Some(stripped) = record.id.strip_prefix("cd:") {
        let s = stripped.trim();
        if !s.is_empty() {
            return s.to_string();
        }
    }
    let key: String = record
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = key.trim_matches('-').to_lowercase();
    if trimmed.is_empty() {
        record.id.clone()
    } else {
        trimmed
    }
}

/// Build a canonical Claude Desktop 3P profile object from stored provider settings.
fn normalize_3p_profile(raw: &Value, display_name: &str) -> Value {
    let mut obj = raw.as_object().cloned().unwrap_or_default();
    let env = obj.remove("env");
    obj.remove("_providerKey");

    let base_url = obj
        .get("inferenceGatewayBaseUrl")
        .or_else(|| obj.get("baseUrl"))
        .or_else(|| obj.get("base_url"))
        .or_else(|| env.as_ref().and_then(|e| e.get("ANTHROPIC_BASE_URL")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let api_key = obj
        .get("inferenceGatewayApiKey")
        .or_else(|| obj.get("apiKey"))
        .or_else(|| obj.get("api_key"))
        .or_else(|| env.as_ref().and_then(|e| e.get("ANTHROPIC_AUTH_TOKEN")))
        .or_else(|| env.as_ref().and_then(|e| e.get("ANTHROPIC_API_KEY")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    obj.insert("profileName".into(), Value::String(display_name.to_string()));
    obj.insert("inferenceProvider".into(), Value::String("gateway".into()));
    obj.insert(
        "inferenceGatewayAuthScheme".into(),
        Value::String("bearer".into()),
    );
    obj.entry("disableDeploymentModeChooser")
        .or_insert_with(|| Value::Bool(true));
    obj.entry("coworkEgressAllowedHosts")
        .or_insert_with(|| serde_json::json!(["*"]));

    if let Some(u) = base_url {
        obj.insert("inferenceGatewayBaseUrl".into(), Value::String(u));
    }
    if let Some(k) = api_key {
        obj.insert("inferenceGatewayApiKey".into(), Value::String(k));
    }

    let has_models = obj
        .get("inferenceModels")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    if !has_models {
        let mut models = Vec::new();
        let mut seen = std::collections::HashSet::new();
        if let Some(e) = env.as_ref().and_then(Value::as_object) {
            for (model_env, name_env) in [
                ("ANTHROPIC_DEFAULT_SONNET_MODEL", "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME"),
                ("ANTHROPIC_DEFAULT_OPUS_MODEL", "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME"),
                ("ANTHROPIC_DEFAULT_HAIKU_MODEL", "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME"),
                ("ANTHROPIC_DEFAULT_FABLE_MODEL", "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME"),
                ("ANTHROPIC_MODEL", ""),
            ] {
                if let Some(raw_m) = e.get(model_env).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    let is_1m = raw_m.ends_with("[1M]") || raw_m.ends_with("[1m]");
                    let clean_m = raw_m
                        .strip_suffix("[1M]")
                        .or_else(|| raw_m.strip_suffix("[1m]"))
                        .unwrap_or(raw_m)
                        .to_string();
                    if seen.insert(clean_m.clone()) {
                        let label = (!name_env.is_empty())
                            .then(|| e.get(name_env).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()))
                            .flatten();
                        if label.is_some() || is_1m {
                            let mut entry = serde_json::Map::new();
                            entry.insert("name".into(), Value::String(clean_m));
                            if let Some(lbl) = label {
                                entry.insert("labelOverride".into(), Value::String(lbl.to_string()));
                            }
                            if is_1m {
                                entry.insert("supports1m".into(), Value::Bool(true));
                                entry.insert("prefer1m".into(), Value::Bool(true));
                            }
                            models.push(Value::Object(entry));
                        } else {
                            models.push(Value::String(clean_m));
                        }
                    }
                }
            }
        }
        if !models.is_empty() {
            obj.insert("inferenceModels".into(), Value::Array(models));
        } else {
            obj.remove("inferenceModels");
        }
    } else if let Some(arr) = obj.get_mut("inferenceModels").and_then(Value::as_array_mut) {
        for item in arr.iter_mut() {
            if let Some(mobj) = item.as_object_mut()
                && mobj.get("supports1m").and_then(Value::as_bool) == Some(true)
            {
                mobj.entry("prefer1m").or_insert_with(|| Value::Bool(true));
            }
        }
    }
    Value::Object(obj)
}

/// Import all `configLibrary/*.json` profiles (excluding `_meta.json`).
pub fn import_runtime(
    paths: &ClaudeDesktopPaths,
    providers: &mut Vec<ProviderRecord>,
) -> Result<usize, String> {
    if !paths.config_library.exists() {
        return Ok(0);
    }
    let meta: LibraryMeta = read_json_object(&paths.meta)
        .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))?;

    let mut added = 0;
    let mut next = providers.iter().map(|p| p.sort_index).max().unwrap_or(-1);
    for entry in std::fs::read_dir(&paths.config_library)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if name == "_meta" {
            continue;
        }
        let profile = read_json_object(&path)?;
        let display = profile
            .get("profileName")
            .and_then(Value::as_str)
            .or_else(|| {
                meta.entries
                    .iter()
                    .find(|e| e.id == name)
                    .map(|e| e.name.as_str())
            })
            .unwrap_or(name)
            .to_string();

        let stable_id = format!("cd:{name}");
        let is_applied = meta.applied_id.as_deref() == Some(name);
        if let Some(record) = providers.iter_mut().find(|p| p.id == stable_id) {
            record.name = display;
            record.settings_config = serde_json::to_string_pretty(&profile).unwrap_or_default();
            record.is_applied = is_applied;
            record.touch();
            continue;
        }
        next += 1;
        let mut record = ProviderRecord::new(display, "custom");
        record.id = stable_id;
        record.sort_index = next;
        record.is_applied = is_applied;
        record.settings_config = serde_json::to_string_pretty(&profile).unwrap_or_default();
        providers.push(record);
        added += 1;
    }
    Ok(added)
}

/// Save a profile into `Claude-3p/configLibrary/<id>.json`.
pub fn save_profile(paths: &ClaudeDesktopPaths, provider: &ProviderRecord) -> Result<(), String> {
    let profile_id = provider
        .id
        .strip_prefix("cd:")
        .unwrap_or(&provider.id)
        .to_string();
    let raw: Value = serde_json::from_str(&provider.settings_config)
        .map_err(|e| format!("invalid profile JSON: {e}"))?;
    let profile = normalize_3p_profile(&raw, &provider.name);
    write_json_atomic(
        &paths.config_library.join(format!("{profile_id}.json")),
        &profile,
    )
}

/// Apply a profile: write `Claude-3p/configLibrary/<id>.json`, `_meta.json` (`entries` + `appliedId`),
/// and set `deploymentMode: "3p"` in both `Claude` and `Claude-3p` live configs.
pub fn apply_profile(
    paths: &ClaudeDesktopPaths,
    provider: &ProviderRecord,
) -> Result<Vec<PathBuf>, String> {
    let profile_id = provider
        .id
        .strip_prefix("cd:")
        .unwrap_or(&provider.id)
        .to_string();
    save_profile(paths, provider)?;

    // Patch deploymentMode = "3p" in both Claude and Claude-3p claude_desktop_config.json files,
    // preserving user settings (`mcpServers`, `theme`, etc.).
    let mut files = Vec::new();
    for cfg_path in [&paths.live_config, &paths.live_config_3p] {
        let mut live = read_json_object(cfg_path)?;
        if let Some(obj) = live.as_object_mut() {
            obj.insert("deploymentMode".into(), Value::String("3p".into()));
        }
        write_json_atomic(cfg_path, &live)?;
        files.push(cfg_path.clone());
    }

    // Update _meta.json: register in `entries` and mark `appliedId`.
    let mut meta: LibraryMeta = read_json_object(&paths.meta)
        .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
        .unwrap_or_default();
    if let Some(existing) = meta.entries.iter_mut().find(|e| e.id == profile_id) {
        existing.name = provider.name.clone();
    } else {
        meta.entries.push(LibraryMetaEntry {
            id: profile_id.clone(),
            name: provider.name.clone(),
        });
    }
    meta.applied_id = Some(profile_id);
    let meta_val = serde_json::to_value(&meta).map_err(|e| e.to_string())?;
    write_json_atomic(&paths.meta, &meta_val)?;
    files.push(paths.meta.clone());

    Ok(files)
}

/// Official restore: clear `_meta.appliedId`, set `deploymentMode: "1p"` in both
/// `Claude` and `Claude-3p` configs, and remove stale 3P gateway keys.
pub fn restore_official(paths: &ClaudeDesktopPaths) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    if paths.meta.exists() {
        let mut meta: LibraryMeta = read_json_object(&paths.meta)
            .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
            .unwrap_or_default();
        meta.applied_id = None;
        let meta_val = serde_json::to_value(&meta).map_err(|e| e.to_string())?;
        write_json_atomic(&paths.meta, &meta_val)?;
        files.push(paths.meta.clone());
    }

    for cfg_path in [&paths.live_config, &paths.live_config_3p] {
        if !cfg_path.exists() {
            continue;
        }
        let mut live = read_json_object(cfg_path)?;
        if let Some(obj) = live.as_object_mut() {
            for key in GATEWAY_KEYS {
                obj.remove(key);
            }
            if let Some(ent) = obj.get_mut("enterpriseConfig").and_then(Value::as_object_mut) {
                for key in GATEWAY_KEYS {
                    ent.remove(key);
                }
                if ent.is_empty() {
                    obj.remove("enterpriseConfig");
                }
            }
            obj.insert("deploymentMode".into(), Value::String("1p".into()));
        }
        write_json_atomic(cfg_path, &live)?;
        files.push(cfg_path.clone());
    }
    Ok(files)
}

/// Remove a profile from configLibrary, clean `_meta.entries`, and restore official if applied.
pub fn remove_provider(paths: &ClaudeDesktopPaths, id: &str) -> Result<Vec<PathBuf>, String> {
    let profile_id = id.strip_prefix("cd:").unwrap_or(id);
    let mut files = vec![];
    let file = paths.config_library.join(format!("{profile_id}.json"));
    if file.exists() {
        std::fs::remove_file(&file).map_err(|e| e.to_string())?;
        files.push(file);
    }
    if paths.meta.exists() {
        let mut meta: LibraryMeta = read_json_object(&paths.meta)
            .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
            .unwrap_or_default();
        let was_applied = meta.applied_id.as_deref() == Some(profile_id);
        let before = meta.entries.len();
        meta.entries.retain(|e| e.id != profile_id);
        if meta.entries.len() != before {
            let meta_val = serde_json::to_value(&meta).map_err(|e| e.to_string())?;
            write_json_atomic(&paths.meta, &meta_val)?;
        }
        if was_applied {
            let restored = restore_official(paths)?;
            files.extend(restored);
        }
    }
    Ok(files)
}

/// Read the effective live state for the Runtime tab.
pub fn read_state(paths: &ClaudeDesktopPaths) -> Result<Value, String> {
    let meta = read_json_object(&paths.meta)?;
    let live = read_json_object(&paths.live_config)?;
    let applied_id = meta.get("appliedId").and_then(Value::as_str);
    let profile = match applied_id {
        Some(id) => read_json_object(&paths.config_library.join(format!("{id}.json"))).ok(),
        None => None,
    };
    Ok(serde_json::json!({
        "appliedId": applied_id,
        "deploymentMode": live.get("deploymentMode"),
        "liveGatewayBaseUrl": live.get("inferenceGatewayBaseUrl"),
        "liveInferenceModels": live.get("inferenceModels"),
        "profileGatewayBaseUrl": profile.as_ref().and_then(|p| p.get("inferenceGatewayBaseUrl")),
        "profileInferenceModels": profile.as_ref().and_then(|p| p.get("inferenceModels")),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, ClaudeDesktopPaths) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Claude");
        let root_3p = dir.path().join("Claude-3p");
        let paths = ClaudeDesktopPaths {
            live_config: root.join("claude_desktop_config.json"),
            live_config_3p: root_3p.join("claude_desktop_config.json"),
            config_library: root_3p.join("configLibrary"),
            meta: root_3p.join("configLibrary").join("_meta.json"),
            root,
            root_3p,
        };
        std::fs::create_dir_all(&paths.config_library).unwrap();
        std::fs::create_dir_all(&paths.root).unwrap();
        (dir, paths)
    }

    #[test]
    fn profile_lifecycle_with_meta_and_restore() {
        let (_dir, paths) = setup();
        // existing live config with unrelated content
        std::fs::write(
            &paths.live_config,
            r#"{"mcpServers": {"fs": {"command": "npx"}}, "theme": "dark"}"#,
        )
        .unwrap();

        let mut p = ProviderRecord::new("My Gateway", "custom");
        p.id = "cd:my-gateway".into();
        p.set_settings(&serde_json::json!({
            "inferenceGatewayBaseUrl": "https://gw.example.com",
            "inferenceModels": ["m1", "m2"],
            "profileName": "My Gateway"
        }));

        let files = apply_profile(&paths, &p).unwrap();
        assert_eq!(files.len(), 3);

        // import sees exactly one applied profile
        let mut providers = vec![];
        assert_eq!(import_runtime(&paths, &mut providers).unwrap(), 1);
        assert_eq!(providers[0].id, "cd:my-gateway");
        assert!(providers[0].is_applied);

        // live configs: deploymentMode = "3p", unrelated kept; profile in Claude-3p/configLibrary
        let live: Value =
            serde_json::from_str(&std::fs::read_to_string(&paths.live_config).unwrap()).unwrap();
        let live_3p: Value =
            serde_json::from_str(&std::fs::read_to_string(&paths.live_config_3p).unwrap()).unwrap();
        assert_eq!(live["deploymentMode"], "3p");
        assert_eq!(live_3p["deploymentMode"], "3p");
        assert_eq!(live["mcpServers"]["fs"]["command"], "npx");
        assert_eq!(live["theme"], "dark");

        let stored_profile: Value = serde_json::from_str(
            &std::fs::read_to_string(paths.config_library.join("my-gateway.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(stored_profile["inferenceProvider"], "gateway");
        assert_eq!(stored_profile["inferenceGatewayAuthScheme"], "bearer");
        assert_eq!(stored_profile["inferenceGatewayBaseUrl"], "https://gw.example.com");
        assert_eq!(stored_profile["inferenceModels"][0], "m1");

        // state view mirrors upstream semantics
        let state = read_state(&paths).unwrap();
        assert_eq!(state["appliedId"], "my-gateway");
        assert_eq!(state["profileGatewayBaseUrl"], "https://gw.example.com");

        // official restore sets deploymentMode = "1p" and clears appliedId
        restore_official(&paths).unwrap();
        let live: Value =
            serde_json::from_str(&std::fs::read_to_string(&paths.live_config).unwrap()).unwrap();
        assert_eq!(live["deploymentMode"], "1p");
        assert!(live.get("inferenceGatewayBaseUrl").is_none());
        assert!(live.get("inferenceModels").is_none());
        // unrelated content still present
        assert_eq!(live["mcpServers"]["fs"]["command"], "npx");
        let meta: Value =
            serde_json::from_str(&std::fs::read_to_string(&paths.meta).unwrap()).unwrap();
        assert!(meta.get("appliedId").is_none());
        // profile file itself survives restore
        assert!(paths.config_library.join("my-gateway.json").exists());

        // remove_provider deletes the file and cleans _meta.entries
        remove_provider(&paths, "cd:my-gateway").unwrap();
        assert!(!paths.config_library.join("my-gateway.json").exists());
    }
}
