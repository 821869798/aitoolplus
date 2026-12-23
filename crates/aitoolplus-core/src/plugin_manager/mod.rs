//! Unified plugin manager dispatching across 7 supported AI coding agents:
//! Claude Code, Codex, Grok Build, Antigravity, MiniMax Code, OpenClaw, and Pi.

mod apps_cli;
mod apps_http;
pub mod runner;
pub mod types;

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::paths::Paths;
use crate::tools::ToolId;

pub use types::{
    ERR_AUTH_REQUIRED, ERR_CLI_NOT_INSTALLED, ERR_IN_USE, ERR_NEEDS_TERMINAL_CONFIRM,
    ERR_UPDATE_NEEDS_REINSTALL, ERR_UPDATE_UNSUPPORTED_SOURCE, PluginActionOutcome, PluginApp,
    PluginAppFeatures, PluginEntry, PluginMarketplace,
};

pub fn list_installed(app: PluginApp, paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    match app {
        PluginApp::Claude => apps_cli::claude_list_installed(paths),
        PluginApp::Codex => apps_cli::codex_list_installed(paths),
        PluginApp::Grok => apps_cli::grok_list_installed(paths),
        PluginApp::Mcode => apps_cli::mcode_list_installed(paths),
        PluginApp::OpenClaw => apps_cli::openclaw_list_installed(paths),
        PluginApp::Pi => apps_http::pi_list_installed(paths),
        PluginApp::Antigravity => apps_http::agy_list_installed(paths),
    }
}

pub fn list_catalog(app: PluginApp, paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    match app {
        PluginApp::Claude => apps_cli::claude_list_catalog(paths),
        PluginApp::Codex => apps_cli::codex_list_catalog(paths),
        PluginApp::Grok => apps_cli::grok_list_catalog(paths),
        PluginApp::Mcode => apps_cli::mcode_list_catalog(paths),
        PluginApp::OpenClaw => apps_cli::openclaw_list_catalog(paths),
        PluginApp::Pi => apps_http::pi_list_catalog(),
        PluginApp::Antigravity => apps_http::agy_list_catalog(),
    }
}

pub fn list_marketplaces(app: PluginApp, paths: &Paths) -> Result<Vec<PluginMarketplace>, String> {
    match app {
        PluginApp::Claude => apps_cli::claude_list_marketplaces(paths),
        PluginApp::Codex => apps_cli::codex_list_marketplaces(paths),
        PluginApp::Grok => apps_cli::grok_list_marketplaces(paths),
        _ => Ok(Vec::new()),
    }
}

pub fn install_plugin(
    app: PluginApp,
    paths: &Paths,
    id: &str,
) -> Result<PluginActionOutcome, String> {
    match app {
        PluginApp::Claude => apps_cli::claude_install(paths, id),
        PluginApp::Codex => apps_cli::codex_install(paths, id),
        PluginApp::Grok => apps_cli::grok_install(paths, id),
        PluginApp::Mcode => apps_cli::mcode_install(paths, id),
        PluginApp::OpenClaw => apps_cli::openclaw_install(paths, id),
        PluginApp::Pi => apps_http::pi_install(paths, id),
        PluginApp::Antigravity => apps_http::agy_install(paths, id),
    }
}

pub fn uninstall_plugin(
    app: PluginApp,
    paths: &Paths,
    id: &str,
) -> Result<PluginActionOutcome, String> {
    match app {
        PluginApp::Claude => apps_cli::claude_uninstall(paths, id),
        PluginApp::Codex => apps_cli::codex_uninstall(paths, id),
        PluginApp::Grok => apps_cli::grok_uninstall(paths, id),
        PluginApp::Mcode => apps_cli::mcode_uninstall(paths, id),
        PluginApp::OpenClaw => apps_cli::openclaw_uninstall(paths, id),
        PluginApp::Pi => apps_http::pi_uninstall(paths, id),
        PluginApp::Antigravity => apps_http::agy_uninstall(paths, id),
    }
}

pub fn set_plugin_enabled(
    app: PluginApp,
    paths: &Paths,
    id: &str,
    enabled: bool,
) -> Result<PluginActionOutcome, String> {
    match app {
        PluginApp::Claude => apps_cli::claude_set_enabled(paths, id, enabled),
        PluginApp::Codex => apps_cli::codex_set_enabled(paths, id, enabled),
        PluginApp::Grok => apps_cli::grok_set_enabled(paths, id, enabled),
        PluginApp::Mcode => apps_cli::mcode_set_enabled(paths, id, enabled),
        PluginApp::OpenClaw => apps_cli::openclaw_set_enabled(paths, id, enabled),
        PluginApp::Pi => apps_http::pi_set_enabled(paths, id, enabled),
        PluginApp::Antigravity => apps_http::agy_set_enabled(paths, id, enabled),
    }
}

pub fn update_plugin(
    app: PluginApp,
    paths: &Paths,
    entry: &PluginEntry,
) -> Result<PluginActionOutcome, String> {
    match app {
        PluginApp::Claude => apps_cli::claude_update(paths, &entry.id),
        PluginApp::Codex => apps_cli::codex_update(paths, &entry.id),
        PluginApp::Grok => apps_cli::grok_update(paths, &entry.id),
        PluginApp::Mcode => Err("MiniMax Code 暂不支持单独更新插件".into()),
        PluginApp::OpenClaw => apps_cli::openclaw_update(paths, &entry.id),
        PluginApp::Pi => apps_http::pi_update(paths, &entry.id),
        PluginApp::Antigravity => apps_http::agy_update(paths, entry),
    }
}

pub fn add_marketplace(
    app: PluginApp,
    paths: &Paths,
    source: &str,
) -> Result<PluginActionOutcome, String> {
    match app {
        PluginApp::Claude => apps_cli::claude_add_marketplace(paths, source),
        PluginApp::Codex => apps_cli::codex_add_marketplace(paths, source),
        PluginApp::Grok => apps_cli::grok_add_marketplace(paths, source),
        _ => Err(format!("{} 不支持自定义市场源", app.display_name())),
    }
}

pub fn remove_marketplace(
    app: PluginApp,
    paths: &Paths,
    name: &str,
) -> Result<PluginActionOutcome, String> {
    match app {
        PluginApp::Claude => apps_cli::claude_remove_marketplace(paths, name),
        PluginApp::Codex => apps_cli::codex_remove_marketplace(paths, name),
        PluginApp::Grok => apps_cli::grok_remove_marketplace(paths, name),
        _ => Err(format!("{} 不支持移除市场源", app.display_name())),
    }
}

pub fn refresh_marketplaces(
    app: PluginApp,
    paths: &Paths,
) -> Result<PluginActionOutcome, String> {
    match app {
        PluginApp::Claude => apps_cli::claude_refresh_marketplaces(paths),
        PluginApp::Codex => apps_cli::codex_refresh_marketplaces(paths),
        PluginApp::Grok => apps_cli::grok_refresh_marketplaces(paths),
        PluginApp::OpenClaw => apps_cli::openclaw_refresh_marketplaces(paths),
        PluginApp::Pi | PluginApp::Antigravity => Ok(PluginActionOutcome::changed()),
        PluginApp::Mcode => Ok(PluginActionOutcome::unchanged()),
    }
}

/// Filter out catalog entries that are already installed, honoring cross-ID alignment
/// (`installed_id` for OpenClaw/Antigravity, `catalog_id` for Pi/legacy Antigravity).
pub fn available_from_catalog(
    catalog: &[PluginEntry],
    installed: &[PluginEntry],
) -> Vec<PluginEntry> {
    let mut keys: HashSet<String> = HashSet::new();
    for p in installed {
        keys.insert(p.id.to_ascii_lowercase());
        if let Some(ref cid) = p.catalog_id {
            keys.insert(cid.to_ascii_lowercase());
        }
        if !p.name.is_empty() && !p.marketplace.is_empty() {
            keys.insert(format!("{}@{}", p.name, p.marketplace).to_ascii_lowercase());
        }
    }
    catalog
        .iter()
        .filter(|c| {
            if keys.contains(&c.id.to_ascii_lowercase()) {
                return false;
            }
            if let Some(ref iid) = c.installed_id
                && keys.contains(&iid.to_ascii_lowercase())
            {
                return false;
            }
            true
        })
        .cloned()
        .collect()
}

/// Read-only Kimi plugin entry mirroring `ai-toolbox` (`~/.kimi/plugins/installed.json`
/// or directory scan fallback under `managed/` / `plugins/`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KimiPlugin {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

pub fn kimi_plugins_dir(paths: &Paths) -> PathBuf {
    paths.tool_root(ToolId::Kimi).join("plugins")
}

pub fn list_kimi_plugins(paths: &Paths) -> Vec<KimiPlugin> {
    list_kimi_plugins_from_dir(&kimi_plugins_dir(paths))
}

pub fn list_kimi_plugins_from_dir(plugins_dir: &Path) -> Vec<KimiPlugin> {
    let parse_item = |fallback_name: Option<&str>, item: &Value| -> Option<KimiPlugin> {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .or_else(|| item.get("id").and_then(Value::as_str))
            .or(fallback_name)
            .map(str::trim)
            .filter(|s| !s.is_empty())?
            .to_string();
        let version = item
            .get("version")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let enabled = item.get("enabled").and_then(Value::as_bool).or_else(|| {
            item.get("status")
                .and_then(Value::as_str)
                .map(|s| s == "enabled")
        });
        Some(KimiPlugin {
            name,
            version,
            description,
            enabled,
        })
    };

    let installed_json_path = plugins_dir.join("installed.json");
    if installed_json_path.is_file()
        && let Some(value) = runner::read_json_with_json5_fallback(&installed_json_path)
    {
        if let Some(arr) = value.as_array() {
            let mut out: Vec<KimiPlugin> =
                arr.iter().filter_map(|item| parse_item(None, item)).collect();
            out.sort_by(|a, b| a.name.cmp(&b.name));
            return out;
        }
        if let Some(map) = value.as_object() {
            let mut out: Vec<KimiPlugin> = map
                .iter()
                .filter_map(|(k, item)| parse_item(Some(k.as_str()), item))
                .collect();
            out.sort_by(|a, b| a.name.cmp(&b.name));
            return out;
        }
    }

    let scan_dir = if plugins_dir.join("managed").is_dir() {
        plugins_dir.join("managed")
    } else {
        plugins_dir.to_path_buf()
    };
    let Ok(entries) = std::fs::read_dir(&scan_dir) else {
        return Vec::new();
    };
    let mut plugins = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "managed" || name == ".git" {
            continue;
        }
        let mut version = None;
        let mut description = None;
        for manifest_name in ["plugin.json", "package.json", "manifest.json"] {
            let mp = path.join(manifest_name);
            if mp.is_file()
                && let Some(m) = runner::read_json_with_json5_fallback(&mp)
            {
                if version.is_none() {
                    version = m
                        .get("version")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from);
                }
                if description.is_none() {
                    description = m
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from);
                }
            }
        }
        plugins.push(KimiPlugin {
            name,
            version,
            description,
            enabled: Some(true),
        });
    }
    plugins.sort_by(|a, b| a.name.cmp(&b.name));
    plugins
}

/// Enrich installed entries that lack manifest descriptions/display names using catalog metadata.
pub fn enrich_installed_from_catalog(
    installed: &[PluginEntry],
    catalog: &[PluginEntry],
) -> Vec<PluginEntry> {
    if catalog.is_empty() || installed.is_empty() {
        return installed.to_vec();
    }
    let mut by_id: HashMap<String, usize> = HashMap::with_capacity(catalog.len());
    let mut by_name: HashMap<String, usize> = HashMap::with_capacity(catalog.len());
    let mut by_installed_id: HashMap<String, usize> = HashMap::new();
    for (idx, c) in catalog.iter().enumerate() {
        by_id.entry(c.id.to_ascii_lowercase()).or_insert(idx);
        if !c.name.is_empty() {
            by_name.entry(c.name.to_ascii_lowercase()).or_insert(idx);
        }
        if let Some(ref iid) = c.installed_id {
            by_installed_id
                .entry(iid.to_ascii_lowercase())
                .or_insert(idx);
        }
    }
    installed
        .iter()
        .map(|item| {
            let mut out = item.clone();
            let id_key = item.id.to_ascii_lowercase();
            let hit_idx = by_id
                .get(&id_key)
                .copied()
                .or_else(|| {
                    item.catalog_id.as_deref().and_then(|cid| {
                        let k = cid.to_ascii_lowercase();
                        by_id.get(&k).or_else(|| by_name.get(&k)).copied()
                    })
                })
                .or_else(|| by_installed_id.get(&id_key).copied());
            if let Some(m) = hit_idx.and_then(|i| catalog.get(i)) {
                if out.description.is_none() {
                    out.description = m.description.clone();
                }
                if out.display_name.is_none() {
                    out.display_name = m.display_name.clone();
                }
                if out.category.is_none() {
                    out.category = m.category.clone();
                }
            }
            out
        })
        .collect()
}
