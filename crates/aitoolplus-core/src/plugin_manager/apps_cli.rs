//! CLI-backed plugin managers for Claude Code, Codex, Grok Build, MiniMax Code, and OpenClaw.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use serde_json::Value;
use toml_edit::{DocumentMut, Item, Table, value as toml_value};

use crate::paths::Paths;

use super::runner::{
    CODEX_LIST_TIMEOUT, CliOutput, LIST_TIMEOUT, NETWORK_TIMEOUT, TOGGLE_TIMEOUT, app_config_dir,
    failure_detail, parse_json_payload, read_json_with_json5_fallback, run_plugin_cli,
    strip_verbatim_prefix, validate_marketplace_source, validate_safe_arg,
};
use super::types::{
    ERR_AUTH_REQUIRED, ERR_NEEDS_TERMINAL_CONFIRM, PluginActionOutcome, PluginApp, PluginEntry,
    PluginMarketplace,
};

fn str_field<'a>(obj: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn split_at_id(id: &str) -> (String, String) {
    match id.rsplit_once('@') {
        Some((n, m)) => (n.to_string(), m.to_string()),
        None => (id.to_string(), String::new()),
    }
}

fn manifest_capabilities(root: &Path, manifest: Option<&Value>) -> Vec<String> {
    let mut caps = Vec::new();
    let has_non_empty = |k: &str| {
        manifest
            .and_then(|m| m.get(k))
            .is_some_and(|v| match v {
                Value::Null => false,
                Value::Array(a) => !a.is_empty(),
                Value::Object(o) => !o.is_empty(),
                Value::String(s) => !s.trim().is_empty(),
                _ => true,
            })
    };
    if root.join("skills").is_dir() || has_non_empty("skills") {
        caps.push("skills".into());
    }
    if root.join("agents").is_dir() || has_non_empty("agents") {
        caps.push("agents".into());
    }
    if root.join("hooks").is_dir() || has_non_empty("hooks") {
        caps.push("hooks".into());
    }
    if root.join(".mcp.json").exists() || has_non_empty("mcpServers") || has_non_empty("mcp_servers")
    {
        caps.push("mcp".into());
    }
    if root.join(".lsp.json").exists() || has_non_empty("lspServers") || has_non_empty("lsp_servers")
    {
        caps.push("lsp".into());
    }
    if has_non_empty("apps") {
        caps.push("apps".into());
    }
    caps
}

fn read_toml_doc(path: &Path) -> Result<DocumentMut, String> {
    if !path.exists() {
        return Ok(DocumentMut::new());
    }
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
    raw.parse::<DocumentMut>()
        .map_err(|e| format!("解析 {} 失败: {e}", path.display()))
}

fn ensure_table<'a>(item: &'a mut Item) -> &'a mut Table {
    if !item.is_table() {
        *item = Item::Table(Table::new());
    }
    item.as_table_mut().expect("table ensured")
}

/// Merge `available` and `installed` into a single stateless catalog matching `cc-switch`:
/// keeps `available` entries first, appends `installed` entries reset to catalog shape so
/// uninstalling a plugin immediately re-exposes it in Discover without re-fetching catalogs.
fn catalog_from_split(
    available: Vec<PluginEntry>,
    installed: Vec<PluginEntry>,
) -> Vec<PluginEntry> {
    let mut seen = HashSet::new();
    let mut catalog = Vec::with_capacity(available.len() + installed.len());
    for entry in available {
        if seen.insert(entry.id.clone()) {
            catalog.push(entry);
        }
    }
    for entry in installed {
        if seen.insert(entry.id.clone()) {
            catalog.push(PluginEntry {
                installed: false,
                enabled: false,
                scope: None,
                project_path: None,
                manageable: true,
                removable: true,
                installable: true,
                catalog_id: None,
                install_path: None,
                updated_at: None,
                ..entry
            });
        }
    }
    catalog
}

fn claude_action_result(out: &CliOutput) -> Result<Value, String> {
    if let Ok(value) = parse_json_payload(&out.stdout) {
        if value.get("outcome").and_then(Value::as_str) == Some("ok") && out.success {
            return Ok(value);
        }
        if value.get("shownCommand").is_some_and(Value::is_object) {
            return Err(ERR_NEEDS_TERMINAL_CONFIRM.to_string());
        }
        if let Some(msg) = str_field(&value, &["message"]) {
            return Err(msg.to_string());
        }
    }
    Err(failure_detail(&out.stdout, &out.stderr))
}

// ===========================================================================
// 1. Claude Code (`claude plugin ...`)
// ===========================================================================

fn claude_known_marketplaces_path(paths: &Paths) -> std::path::PathBuf {
    app_config_dir(PluginApp::Claude, paths)
        .join("plugins")
        .join("known_marketplaces.json")
}

fn snapshot_claude_auto_update(paths: &Paths) -> HashMap<String, bool> {
    let mut flags = HashMap::new();
    let path = claude_known_marketplaces_path(paths);
    if let Some(Value::Object(map)) = read_json_with_json5_fallback(&path) {
        for (name, val) in map {
            if let Some(b) = val
                .get("autoUpdateEnabled")
                .or_else(|| val.get("auto_update_enabled"))
                .and_then(Value::as_bool)
            {
                flags.insert(name, b);
            }
        }
    }
    flags
}

fn restore_claude_auto_update(paths: &Paths, flags: &HashMap<String, bool>) {
    if flags.is_empty() {
        return;
    }
    let path = claude_known_marketplaces_path(paths);
    let Some(mut doc) = read_json_with_json5_fallback(&path) else {
        return;
    };
    let Some(map) = doc.as_object_mut() else {
        return;
    };
    let mut changed = false;
    for (name, enabled) in flags {
        if let Some(obj) = map.get_mut(name).and_then(Value::as_object_mut) {
            let cur = obj
                .get("autoUpdateEnabled")
                .or_else(|| obj.get("auto_update_enabled"))
                .and_then(Value::as_bool);
            if cur != Some(*enabled) {
                obj.insert("autoUpdateEnabled".into(), Value::Bool(*enabled));
                changed = true;
            }
        }
    }
    if changed {
        let _ = crate::store::save_json_atomic(&path, &doc);
    }
}

pub fn parse_claude_plugins(val: &Value, installed_default: bool) -> Vec<PluginEntry> {
    let arr = match val {
        Value::Array(a) => a,
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(id) = str_field(item, &["id", "pluginId"]) else {
            continue;
        };
        let (name_part, mkt_part) = split_at_id(id);
        let name = str_field(item, &["name"]).unwrap_or(&name_part).to_string();
        let marketplace = str_field(item, &["marketplaceName", "marketplace"])
            .unwrap_or(&mkt_part)
            .to_string();
        let install_path = str_field(item, &["installPath", "readFromFolder"]).map(String::from);
        let manifest = install_path
            .as_deref()
            .map(Path::new)
            .map(|p| p.join(".claude-plugin").join("plugin.json"))
            .and_then(|mp| read_json_with_json5_fallback(&mp));
        let iface = manifest.as_ref().and_then(|m| m.get("interface"));
        let display_name = iface
            .and_then(|i| str_field(i, &["displayName"]))
            .or_else(|| str_field(item, &["displayName"]))
            .map(String::from);
        let description = iface
            .and_then(|i| str_field(i, &["shortDescription", "description"]))
            .or_else(|| manifest.as_ref().and_then(|m| str_field(m, &["description"])))
            .or_else(|| str_field(item, &["description"]))
            .map(String::from);
        let category = iface
            .and_then(|i| str_field(i, &["category"]))
            .or_else(|| str_field(item, &["category"]))
            .map(String::from);
        let scope = str_field(item, &["scope"]).map(String::from);
        let is_user_scope = scope.as_deref().is_none_or(|s| s == "user");
        let project_path = (scope.as_deref() != Some("user"))
            .then(|| str_field(item, &["projectPath"]))
            .flatten()
            .map(String::from);
        let caps = install_path
            .as_deref()
            .map(|p| manifest_capabilities(Path::new(p), manifest.as_ref()))
            .unwrap_or_default();

        out.push(PluginEntry {
            id: id.to_string(),
            name,
            marketplace,
            display_name,
            version: str_field(item, &["version", "folderVersion"])
                .or_else(|| manifest.as_ref().and_then(|m| str_field(m, &["version"])))
                .map(String::from),
            description,
            category,
            installed: installed_default,
            enabled: item
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            scope,
            project_path,
            manageable: !installed_default || is_user_scope,
            removable: installed_default && is_user_scope,
            installable: !installed_default,
            installed_id: None,
            catalog_id: None,
            install_path,
            updated_at: str_field(item, &["lastUpdated", "installedAt"]).map(String::from),
            capabilities: caps,
        });
    }
    out
}

pub fn parse_claude_marketplaces(val: &Value) -> Vec<PluginMarketplace> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = str_field(item, &["name"])?.to_string();
            let top_source = str_field(item, &["repo", "url", "path"]).map(String::from);
            let source = top_source.unwrap_or_else(|| match item.get("source") {
                Some(Value::String(s)) => s.trim().to_string(),
                Some(obj) => str_field(obj, &["repo", "url", "path"])
                    .unwrap_or("")
                    .to_string(),
                None => String::new(),
            });
            let location = str_field(item, &["installLocation", "path"]).map(strip_verbatim_prefix);
            let source_display = if source == "directory" || source.is_empty() {
                location.clone().unwrap_or(source)
            } else {
                source
            };
            Some(PluginMarketplace {
                name,
                source: source_display,
                location,
                removable: true,
            })
        })
        .collect()
}

pub fn claude_list_installed(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(PluginApp::Claude, paths, &["plugin", "list", "--json"], LIST_TIMEOUT)?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    Ok(parse_claude_plugins(&val, true))
}

pub fn claude_list_catalog(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(
        PluginApp::Claude,
        paths,
        &["plugin", "list", "--available", "--json"],
        LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    let available = parse_claude_plugins(val.get("available").unwrap_or(&val), false);
    let installed = val
        .get("installed")
        .map(|v| parse_claude_plugins(v, true))
        .unwrap_or_default();
    Ok(catalog_from_split(available, installed))
}

pub fn claude_install(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let flags = snapshot_claude_auto_update(paths);
    let out = run_plugin_cli(
        PluginApp::Claude,
        paths,
        &["plugin", "install", &id, "--scope", "user", "--json"],
        NETWORK_TIMEOUT,
    )?;
    restore_claude_auto_update(paths, &flags);
    claude_action_result(&out)?;
    Ok(PluginActionOutcome::changed())
}

pub fn claude_uninstall(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let flags = snapshot_claude_auto_update(paths);
    let out = run_plugin_cli(
        PluginApp::Claude,
        paths,
        &["plugin", "uninstall", &id, "--scope", "user", "--keep-data", "--json"],
        TOGGLE_TIMEOUT,
    )?;
    restore_claude_auto_update(paths, &flags);
    claude_action_result(&out)?;
    Ok(PluginActionOutcome::changed())
}

pub fn claude_set_enabled(
    paths: &Paths,
    id: &str,
    enabled: bool,
) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let verb = if enabled { "enable" } else { "disable" };
    let out = run_plugin_cli(
        PluginApp::Claude,
        paths,
        &["plugin", verb, &id, "--scope", "user", "--json"],
        TOGGLE_TIMEOUT,
    )?;
    claude_action_result(&out)?;
    Ok(PluginActionOutcome::changed())
}

pub fn claude_update(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let flags = snapshot_claude_auto_update(paths);
    let out = run_plugin_cli(
        PluginApp::Claude,
        paths,
        &["plugin", "update", &id, "--scope", "user", "--json"],
        NETWORK_TIMEOUT,
    )?;
    restore_claude_auto_update(paths, &flags);
    let val = claude_action_result(&out)?;
    if val.get("updateOutcome").and_then(Value::as_str) == Some("up_to_date") {
        return Ok(PluginActionOutcome::unchanged());
    }
    Ok(PluginActionOutcome::changed())
}

pub fn claude_list_marketplaces(paths: &Paths) -> Result<Vec<PluginMarketplace>, String> {
    let out = run_plugin_cli(
        PluginApp::Claude,
        paths,
        &["plugin", "marketplace", "list", "--json"],
        LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    Ok(parse_claude_marketplaces(&val))
}

pub fn claude_add_marketplace(paths: &Paths, source: &str) -> Result<PluginActionOutcome, String> {
    let src = validate_marketplace_source(source)?;
    let flags = snapshot_claude_auto_update(paths);
    let out = run_plugin_cli(
        PluginApp::Claude,
        paths,
        &["plugin", "marketplace", "add", &src, "--json"],
        NETWORK_TIMEOUT,
    )?;
    restore_claude_auto_update(paths, &flags);
    claude_action_result(&out)?;
    Ok(PluginActionOutcome::changed())
}

pub fn claude_remove_marketplace(paths: &Paths, name: &str) -> Result<PluginActionOutcome, String> {
    let name = validate_safe_arg(name, "市场名称")?;
    let flags = snapshot_claude_auto_update(paths);
    let out = run_plugin_cli(
        PluginApp::Claude,
        paths,
        &["plugin", "marketplace", "remove", &name, "--json"],
        TOGGLE_TIMEOUT,
    )?;
    restore_claude_auto_update(paths, &flags);
    claude_action_result(&out)?;
    Ok(PluginActionOutcome::changed())
}

pub fn claude_refresh_marketplaces(paths: &Paths) -> Result<PluginActionOutcome, String> {
    let markets = claude_list_marketplaces(paths)?;
    if markets.is_empty() {
        return Ok(PluginActionOutcome::unchanged());
    }
    let total = markets.len();
    let flags = snapshot_claude_auto_update(paths);
    let mut errs = Vec::new();
    for m in markets {
        if let Ok(name) = validate_safe_arg(&m.name, "市场名称") {
            let res = run_plugin_cli(
                PluginApp::Claude,
                paths,
                &["plugin", "marketplace", "update", &name, "--json"],
                NETWORK_TIMEOUT,
            )
            .and_then(|o| claude_action_result(&o));
            if let Err(e) = res {
                errs.push(format!("{}: {e}", m.name));
            }
        }
    }
    restore_claude_auto_update(paths, &flags);
    if !errs.is_empty() {
        if errs.len() == total {
            return Err(errs.join("\n"));
        }
        return Ok(PluginActionOutcome {
            changed: true,
            message: Some(errs.join("；")),
            needs_configuration: false,
        });
    }
    Ok(PluginActionOutcome::changed())
}

// ===========================================================================
// 2. Codex (`codex plugin ...` + direct `config.toml` enable/disable)
// ===========================================================================

fn codex_config_path(paths: &Paths) -> std::path::PathBuf {
    app_config_dir(PluginApp::Codex, paths).join("config.toml")
}

fn codex_configured_marketplaces(paths: &Paths) -> BTreeMap<String, (String, String)> {
    let mut map = BTreeMap::new();
    if let Ok(doc) = read_toml_doc(&codex_config_path(paths))
        && let Some(tbl) = doc.get("marketplaces").and_then(Item::as_table_like)
    {
        for (name, item) in tbl.iter() {
            if let Some(sub) = item.as_table_like() {
                let stype = sub
                    .get("source_type")
                    .and_then(Item::as_str)
                    .unwrap_or("")
                    .to_string();
                let src = sub
                    .get("source")
                    .and_then(Item::as_str)
                    .map(strip_verbatim_prefix)
                    .unwrap_or_default();
                map.insert(name.to_string(), (stype, src));
            }
        }
    }
    map
}

fn codex_plugin_enabled_in_config(paths: &Paths, id: &str) -> Option<bool> {
    let doc = read_toml_doc(&codex_config_path(paths)).ok()?;
    doc.get("plugins")
        .and_then(Item::as_table_like)
        .and_then(|t| t.get(id))
        .and_then(Item::as_table_like)
        .and_then(|p| p.get("enabled"))
        .and_then(Item::as_bool)
}

pub fn parse_codex_plugins(val: &Value, key: &str, installed_default: bool) -> Vec<PluginEntry> {
    let arr = match val.get(key).and_then(Value::as_array) {
        Some(a) => a,
        None => match val.as_array() {
            Some(a) if key == "installed" => a,
            _ => return Vec::new(),
        },
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(id) = str_field(item, &["pluginId", "id"]) else {
            continue;
        };
        let (name_part, mkt_part) = split_at_id(id);
        let name = str_field(item, &["name"]).unwrap_or(&name_part).to_string();
        let marketplace = str_field(item, &["marketplaceName", "marketplace"])
            .unwrap_or(&mkt_part)
            .to_string();
        let local_path = item
            .get("source")
            .filter(|s| s.get("source").and_then(Value::as_str) == Some("local"))
            .and_then(|s| str_field(s, &["path"]))
            .map(strip_verbatim_prefix);
        let manifest = local_path
            .as_deref()
            .map(Path::new)
            .map(|p| p.join(".codex-plugin").join("plugin.json"))
            .and_then(|mp| read_json_with_json5_fallback(&mp));
        let iface = manifest.as_ref().and_then(|m| m.get("interface"));
        let display_name = iface
            .and_then(|i| str_field(i, &["displayName"]))
            .or_else(|| str_field(item, &["displayName"]))
            .map(String::from);
        let description = iface
            .and_then(|i| str_field(i, &["shortDescription", "description"]))
            .or_else(|| manifest.as_ref().and_then(|m| str_field(m, &["description"])))
            .or_else(|| str_field(item, &["description"]))
            .map(String::from);
        let category = iface
            .and_then(|i| str_field(i, &["category"]))
            .or_else(|| str_field(item, &["category"]))
            .map(String::from);
        let install_policy = str_field(item, &["installPolicy"]).unwrap_or("AVAILABLE");
        let installable = install_policy != "NOT_AVAILABLE";
        let caps = local_path
            .as_deref()
            .map(|p| manifest_capabilities(Path::new(p), manifest.as_ref()))
            .unwrap_or_default();

        out.push(PluginEntry {
            id: id.to_string(),
            name,
            marketplace,
            display_name,
            version: str_field(item, &["version"]).map(String::from),
            description,
            category,
            installed: item
                .get("installed")
                .and_then(Value::as_bool)
                .unwrap_or(installed_default),
            enabled: item
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            scope: None,
            project_path: None,
            manageable: true,
            removable: installed_default,
            installable,
            installed_id: None,
            catalog_id: None,
            install_path: local_path,
            updated_at: None,
            capabilities: caps,
        });
    }
    out
}

pub fn parse_codex_marketplaces(
    val: &Value,
    configured: &BTreeMap<String, (String, String)>,
) -> Vec<PluginMarketplace> {
    let arr = val
        .get("marketplaces")
        .and_then(Value::as_array)
        .or_else(|| val.as_array());
    let Some(arr) = arr else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = str_field(item, &["name"])?.to_string();
            let root = str_field(item, &["root", "path"]).map(strip_verbatim_prefix);
            let cfg = configured.get(&name);
            let removable = cfg.is_some();
            let source = cfg
                .map(|(_, s)| s.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| root.clone())
                .unwrap_or_default();
            Some(PluginMarketplace {
                name,
                source,
                location: root,
                removable,
            })
        })
        .collect()
}

pub fn codex_list_installed(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(
        PluginApp::Codex,
        paths,
        &["plugin", "list", "--json"],
        CODEX_LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    Ok(parse_codex_plugins(&val, "installed", true))
}

pub fn codex_list_catalog(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(
        PluginApp::Codex,
        paths,
        &["plugin", "list", "--available", "--json"],
        CODEX_LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    let available = parse_codex_plugins(&val, "available", false);
    let installed = parse_codex_plugins(&val, "installed", true);
    Ok(catalog_from_split(available, installed))
}

pub fn codex_install(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let out = run_plugin_cli(
        PluginApp::Codex,
        paths,
        &["plugin", "add", &id, "--json"],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn codex_uninstall(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let out = run_plugin_cli(
        PluginApp::Codex,
        paths,
        &["plugin", "remove", &id, "--json"],
        TOGGLE_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn codex_set_enabled(
    paths: &Paths,
    id: &str,
    enabled: bool,
) -> Result<PluginActionOutcome, String> {
    let config_path = codex_config_path(paths);
    let mut doc = read_toml_doc(&config_path)?;
    let plugins = ensure_table(doc.entry("plugins").or_insert(Item::None));
    let entry = ensure_table(plugins.entry(id).or_insert(Item::None));
    entry["enabled"] = toml_value(enabled);
    crate::adapters::write_atomic(&config_path, &doc.to_string())
        .map_err(|e| format!("写入 {} 失败: {e}", config_path.display()))?;
    Ok(PluginActionOutcome::changed())
}

pub fn codex_update(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let (_, mkt) = split_at_id(&id);
    let configured = codex_configured_marketplaces(paths);
    if let Some((stype, _)) = configured.get(&mkt)
        && stype == "git"
        && let Ok(mkt_safe) = validate_safe_arg(&mkt, "市场名称")
    {
        let up = run_plugin_cli(
            PluginApp::Codex,
            paths,
            &["plugin", "marketplace", "upgrade", &mkt_safe, "--json"],
            NETWORK_TIMEOUT,
        )?;
        if !up.success {
            return Err(failure_detail(&up.stdout, &up.stderr));
        }
    }
    let was_disabled = codex_plugin_enabled_in_config(paths, &id) == Some(false);
    let out = run_plugin_cli(
        PluginApp::Codex,
        paths,
        &["plugin", "add", &id, "--json"],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    if was_disabled {
        let _ = codex_set_enabled(paths, &id, false);
    }
    Ok(PluginActionOutcome::changed())
}

pub fn codex_list_marketplaces(paths: &Paths) -> Result<Vec<PluginMarketplace>, String> {
    let out = run_plugin_cli(
        PluginApp::Codex,
        paths,
        &["plugin", "marketplace", "list", "--json"],
        LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    let configured = codex_configured_marketplaces(paths);
    Ok(parse_codex_marketplaces(&val, &configured))
}

pub fn codex_add_marketplace(paths: &Paths, source: &str) -> Result<PluginActionOutcome, String> {
    let src = validate_marketplace_source(source)?;
    let out = run_plugin_cli(
        PluginApp::Codex,
        paths,
        &["plugin", "marketplace", "add", &src, "--json"],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    if let Ok(val) = parse_json_payload(&out.stdout)
        && val.get("alreadyAdded").and_then(Value::as_bool) == Some(true)
    {
        return Ok(PluginActionOutcome::unchanged());
    }
    Ok(PluginActionOutcome::changed())
}

pub fn codex_remove_marketplace(paths: &Paths, name: &str) -> Result<PluginActionOutcome, String> {
    let name = validate_safe_arg(name, "市场名称")?;
    let out = run_plugin_cli(
        PluginApp::Codex,
        paths,
        &["plugin", "marketplace", "remove", &name, "--json"],
        TOGGLE_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn codex_refresh_marketplaces(paths: &Paths) -> Result<PluginActionOutcome, String> {
    let out = run_plugin_cli(
        PluginApp::Codex,
        paths,
        &["plugin", "marketplace", "upgrade", "--json"],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

// ===========================================================================
// 3. Grok Build (`grok plugin ...` + `config.toml` enabled/disabled lists)
// ===========================================================================

fn grok_plugin_states(paths: &Paths) -> (HashSet<String>, HashSet<String>) {
    let mut enabled = HashSet::new();
    let mut disabled = HashSet::new();
    let cfg = app_config_dir(PluginApp::Grok, paths).join("config.toml");
    if let Ok(doc) = read_toml_doc(&cfg)
        && let Some(tbl) = doc.get("plugins").and_then(Item::as_table_like)
    {
        if let Some(arr) = tbl.get("enabled").and_then(Item::as_array) {
            for v in arr.iter().filter_map(|x| x.as_str()) {
                enabled.insert(v.to_string());
            }
        }
        if let Some(arr) = tbl.get("disabled").and_then(Item::as_array) {
            for v in arr.iter().filter_map(|x| x.as_str()) {
                disabled.insert(v.to_string());
            }
        }
    }
    (enabled, disabled)
}

fn grok_is_enabled(name: &str, enabled_set: &HashSet<String>, disabled_set: &HashSet<String>) -> bool {
    let matches_key = |set: &HashSet<String>| {
        set.contains(name)
            || set
                .iter()
                .any(|k| k.rsplit_once('/').is_some_and(|(_, tail)| tail == name))
    };
    let is_dis = matches_key(disabled_set);
    let is_en = matches_key(enabled_set);
    !is_dis || is_en
}

pub fn parse_grok_plugins(
    val: &Value,
    want_installed: bool,
    enabled_set: &HashSet<String>,
    disabled_set: &HashSet<String>,
) -> Vec<PluginEntry> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(name) = str_field(item, &["name", "plugin_id", "id"]) else {
            continue;
        };
        let status = str_field(item, &["status"]).unwrap_or("");
        let is_installed = match status {
            "installed" => true,
            "available" => false,
            "disabled" => true,
            _ => want_installed,
        };
        if is_installed != want_installed {
            continue;
        }
        let clean_name = name.split_once('@').map(|(a, _)| a).unwrap_or(name);
        let marketplace = str_field(item, &["marketplace", "marketplace_name"])
            .unwrap_or("")
            .to_string();
        let path_str = str_field(item, &["path", "source"]).map(String::from);
        let manifest = path_str.as_deref().and_then(|p| {
            let root = Path::new(p);
            [".grok-plugin/plugin.json", ".claude-plugin/plugin.json", "plugin.json"]
                .iter()
                .map(|sub| root.join(sub))
                .find(|mp| mp.is_file())
                .and_then(|mp| read_json_with_json5_fallback(&mp))
        });
        let mut caps = Vec::new();
        if item.get("skill_count").and_then(Value::as_u64).unwrap_or(0) > 0 {
            caps.push("skills".into());
        }
        for (f, lbl) in [
            ("has_hooks", "hooks"),
            ("has_agents", "agents"),
            ("has_mcp", "mcp"),
            ("has_apps", "apps"),
        ] {
            if item.get(f).and_then(Value::as_bool).unwrap_or(false) {
                caps.push(lbl.into());
            }
        }
        if caps.is_empty()
            && let Some(ref p) = path_str
        {
            caps = manifest_capabilities(Path::new(p), manifest.as_ref());
        }
        let enabled = if is_installed {
            if status == "disabled" {
                false
            } else {
                grok_is_enabled(clean_name, enabled_set, disabled_set)
            }
        } else {
            false
        };
        out.push(PluginEntry {
            id: clean_name.to_string(),
            name: clean_name.to_string(),
            marketplace,
            display_name: manifest
                .as_ref()
                .and_then(|m| str_field(m, &["displayName", "name"]))
                .or_else(|| str_field(item, &["display_name"]))
                .map(String::from),
            version: str_field(item, &["version", "active_version"])
                .or_else(|| manifest.as_ref().and_then(|m| str_field(m, &["version"])))
                .map(String::from),
            description: str_field(item, &["description"])
                .or_else(|| manifest.as_ref().and_then(|m| str_field(m, &["description"])))
                .map(String::from),
            category: manifest
                .as_ref()
                .and_then(|m| str_field(m, &["category"]))
                .map(String::from),
            installed: is_installed,
            enabled,
            scope: None,
            project_path: None,
            manageable: true,
            removable: is_installed,
            installable: !is_installed,
            installed_id: None,
            catalog_id: None,
            install_path: path_str,
            updated_at: None,
            capabilities: caps,
        });
    }
    out
}

pub fn parse_grok_marketplaces(val: &Value) -> Vec<PluginMarketplace> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = str_field(item, &["name"])?.to_string();
            let (source, location) = match item.get("source") {
                Some(Value::String(s)) => (s.clone(), None),
                Some(obj) => {
                    let loc = str_field(obj, &["path"]).map(strip_verbatim_prefix);
                    let src = str_field(obj, &["url", "repo", "git", "path"])
                        .map(String::from)
                        .or_else(|| loc.clone())
                        .unwrap_or_default();
                    (src, loc)
                }
                None => (String::new(), None),
            };
            Some(PluginMarketplace {
                name,
                source,
                location,
                removable: true,
            })
        })
        .collect()
}

pub fn grok_list_installed(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(PluginApp::Grok, paths, &["plugin", "list", "--json"], LIST_TIMEOUT)?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    let (en, dis) = grok_plugin_states(paths);
    Ok(parse_grok_plugins(&val, true, &en, &dis))
}

pub fn grok_list_catalog(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(
        PluginApp::Grok,
        paths,
        &["plugin", "list", "--available", "--json"],
        LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    let (en, dis) = grok_plugin_states(paths);
    let available = parse_grok_plugins(&val, false, &en, &dis);
    let installed = parse_grok_plugins(&val, true, &en, &dis);
    Ok(catalog_from_split(available, installed))
}

pub fn grok_install(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件名称")?;
    let out = run_plugin_cli(
        PluginApp::Grok,
        paths,
        &["plugin", "install", &id, "--trust"],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn grok_uninstall(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件名称")?;
    let out = run_plugin_cli(
        PluginApp::Grok,
        paths,
        &["plugin", "uninstall", &id, "--confirm"],
        TOGGLE_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn grok_set_enabled(
    paths: &Paths,
    id: &str,
    enabled: bool,
) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件名称")?;
    let verb = if enabled { "enable" } else { "disable" };
    let out = run_plugin_cli(
        PluginApp::Grok,
        paths,
        &["plugin", verb, &id],
        TOGGLE_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

/// `grok plugin update <name>` prints `<id>: updated (<from> -> <to>)` per item.
/// Returns false when every pair has identical versions or stdout indicates up-to-date.
pub fn grok_update_changed(stdout: &str) -> bool {
    let pairs: Vec<(String, String)> = stdout
        .lines()
        .filter_map(|line| {
            let inner = line.trim().strip_suffix(')')?;
            let inner = &inner[inner.rfind('(')? + 1..];
            let (from, to) = inner.split_once(" -> ")?;
            Some((from.trim().to_string(), to.trim().to_string()))
        })
        .collect();
    if pairs.is_empty() {
        let lower = stdout.to_ascii_lowercase();
        return !(lower.contains("up to date") || lower.contains("no update"));
    }
    pairs.iter().any(|(from, to)| from != to)
}

pub fn grok_update(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件名称")?;
    let out = run_plugin_cli(
        PluginApp::Grok,
        paths,
        &["plugin", "update", &id],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(if grok_update_changed(&out.stdout) {
        PluginActionOutcome::changed()
    } else {
        PluginActionOutcome::unchanged()
    })
}

pub fn grok_list_marketplaces(paths: &Paths) -> Result<Vec<PluginMarketplace>, String> {
    let out = run_plugin_cli(
        PluginApp::Grok,
        paths,
        &["plugin", "marketplace", "list", "--json"],
        LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    Ok(parse_grok_marketplaces(&val))
}

pub fn grok_add_marketplace(paths: &Paths, source: &str) -> Result<PluginActionOutcome, String> {
    let src = validate_marketplace_source(source)?;
    let out = run_plugin_cli(
        PluginApp::Grok,
        paths,
        &["plugin", "marketplace", "add", &src],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn grok_remove_marketplace(paths: &Paths, name: &str) -> Result<PluginActionOutcome, String> {
    let name = validate_safe_arg(name, "市场名称")?;
    let out = run_plugin_cli(
        PluginApp::Grok,
        paths,
        &["plugin", "marketplace", "remove", &name],
        TOGGLE_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn grok_refresh_marketplaces(paths: &Paths) -> Result<PluginActionOutcome, String> {
    let markets = grok_list_marketplaces(paths)?;
    if markets.is_empty() {
        return Ok(PluginActionOutcome::unchanged());
    }
    let mut errs = Vec::new();
    for m in markets {
        if let Ok(name) = validate_safe_arg(&m.name, "市场名称") {
            let res = run_plugin_cli(
                PluginApp::Grok,
                paths,
                &["plugin", "marketplace", "update", &name],
                NETWORK_TIMEOUT,
            );
            match res {
                Ok(o) if !o.success => errs.push(format!("{}: {}", m.name, failure_detail(&o.stdout, &o.stderr))),
                Err(e) => errs.push(format!("{}: {e}", m.name)),
                _ => {}
            }
        }
    }
    Ok(PluginActionOutcome {
        changed: true,
        message: (!errs.is_empty()).then(|| errs.join("；")),
        needs_configuration: false,
    })
}

// ===========================================================================
// 4. MiniMax Code (`mcode plugin ...`)
// ===========================================================================

pub fn parse_mcode_plugins(val: &Value, key: &str, installed_default: bool) -> Vec<PluginEntry> {
    let Some(arr) = val.get(key).and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = str_field(item, &["id", "pluginId"])?.to_string();
            if !installed_default && item.get("installed").and_then(Value::as_bool) == Some(true) {
                return None;
            }
            let (name_part, mkt_part) = split_at_id(&id);
            let mut caps = Vec::new();
            if let Some(c) = item.get("capabilities").and_then(Value::as_object) {
                if c.get("skillCount").and_then(Value::as_u64).unwrap_or(0) > 0 {
                    caps.push("skills".into());
                }
                if c.get("mcpServerCount").and_then(Value::as_u64).unwrap_or(0) > 0 {
                    caps.push("mcp".into());
                }
                if c.get("appCount").and_then(Value::as_u64).unwrap_or(0) > 0 {
                    caps.push("apps".into());
                }
            }
            Some(PluginEntry {
                id,
                name: str_field(item, &["name"]).unwrap_or(&name_part).to_string(),
                marketplace: str_field(item, &["marketplace", "marketplaceName"])
                    .unwrap_or(&mkt_part)
                    .to_string(),
                display_name: str_field(item, &["displayName"]).map(String::from),
                version: str_field(item, &["version"]).map(String::from),
                description: str_field(item, &["description"]).map(String::from),
                category: str_field(item, &["category"]).map(String::from),
                installed: installed_default,
                enabled: installed_default
                    && item
                        .get("enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                scope: None,
                project_path: None,
                manageable: true,
                removable: installed_default,
                installable: !installed_default,
                installed_id: None,
                catalog_id: None,
                install_path: None,
                updated_at: None,
                capabilities: caps,
            })
        })
        .collect()
}

fn check_mcode_auth(stdout: &str, stderr: &str) -> String {
    let combined = format!("{stdout}\n{stderr}");
    if combined.contains("PLUGIN_AUTH_REQUIRED")
        || combined.to_ascii_lowercase().contains("login required")
    {
        ERR_AUTH_REQUIRED.to_string()
    } else {
        failure_detail(stdout, stderr)
    }
}

pub fn mcode_list_installed(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(PluginApp::Mcode, paths, &["plugin", "list", "--json"], LIST_TIMEOUT)?;
    if !out.success {
        return Err(check_mcode_auth(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    Ok(parse_mcode_plugins(&val, "installed", true))
}

pub fn mcode_list_catalog(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(
        PluginApp::Mcode,
        paths,
        &["plugin", "list", "--available", "--json"],
        LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(check_mcode_auth(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    let available = parse_mcode_plugins(&val, "available", false);
    let installed = parse_mcode_plugins(&val, "installed", true);
    Ok(catalog_from_split(available, installed))
}

pub fn mcode_install(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let out = run_plugin_cli(
        PluginApp::Mcode,
        paths,
        &["plugin", "add", &id, "--json"],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(check_mcode_auth(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn mcode_uninstall(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let out = run_plugin_cli(
        PluginApp::Mcode,
        paths,
        &["plugin", "remove", &id, "--json"],
        TOGGLE_TIMEOUT,
    )?;
    if !out.success {
        return Err(check_mcode_auth(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn mcode_set_enabled(
    paths: &Paths,
    id: &str,
    enabled: bool,
) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let verb = if enabled { "enable" } else { "disable" };
    let out = run_plugin_cli(
        PluginApp::Mcode,
        paths,
        &["plugin", verb, &id, "--json"],
        TOGGLE_TIMEOUT,
    )?;
    if !out.success {
        return Err(check_mcode_auth(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

// ===========================================================================
// 5. OpenClaw (`openclaw plugins ...`)
// ===========================================================================

fn strip_npm_scope(pkg: &str) -> String {
    pkg.rsplit_once('/')
        .map(|(_, tail)| tail.to_string())
        .unwrap_or_else(|| pkg.to_string())
}

pub fn parse_openclaw_installed(val: &Value) -> Vec<PluginEntry> {
    let Some(arr) = val.get("plugins").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = str_field(item, &["id"])?.to_string();
            let origin = str_field(item, &["origin"]).unwrap_or("");
            let removable = origin == "global";
            let display_name = str_field(item, &["name"])
                .filter(|n| *n != id)
                .map(String::from);
            let caps = item
                .get("bundleCapabilities")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(|s| {
                            let lower = s.to_ascii_lowercase();
                            if lower == "mcpservers" {
                                "mcp".to_string()
                            } else {
                                lower
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(PluginEntry {
                id: id.clone(),
                name: id.clone(),
                marketplace: String::new(),
                display_name,
                version: str_field(item, &["version"]).map(String::from),
                description: str_field(item, &["description"]).map(String::from),
                category: None,
                installed: true,
                enabled: item
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                scope: None,
                project_path: None,
                manageable: true,
                removable,
                installable: false,
                installed_id: None,
                catalog_id: None,
                install_path: str_field(item, &["rootDir", "source"]).map(String::from),
                updated_at: None,
                capabilities: caps,
            })
        })
        .collect()
}

pub fn parse_openclaw_catalog(val: &Value) -> Vec<PluginEntry> {
    let Some(arr) = val.get("entries").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = str_field(item, &["id"])?.to_string();
            let display_name = str_field(item, &["label", "name"])
                .filter(|n| *n != id)
                .map(String::from);
            let installed_id = Some(strip_npm_scope(&id)).filter(|r| r != &id);
            Some(PluginEntry {
                id: id.clone(),
                name: id,
                marketplace: "clawhub".into(),
                display_name,
                version: str_field(item, &["version"]).map(String::from),
                description: str_field(item, &["description"]).map(String::from),
                category: None,
                installed: false,
                enabled: false,
                scope: None,
                project_path: None,
                manageable: true,
                removable: false,
                installable: true,
                installed_id,
                catalog_id: None,
                install_path: None,
                updated_at: None,
                capabilities: Vec::new(),
            })
        })
        .collect()
}

pub fn openclaw_list_installed(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(
        PluginApp::OpenClaw,
        paths,
        &["plugins", "list", "--json"],
        LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    Ok(parse_openclaw_installed(&val))
}

pub fn openclaw_list_catalog(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(
        PluginApp::OpenClaw,
        paths,
        &["plugins", "marketplace", "entries", "--json"],
        LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    Ok(parse_openclaw_catalog(&val))
}

pub fn openclaw_install(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let spec = if id.starts_with("clawhub:") {
        id
    } else {
        format!("clawhub:{id}")
    };
    let out = run_plugin_cli(
        PluginApp::OpenClaw,
        paths,
        &["plugins", "install", &spec, "--accept-capabilities"],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn openclaw_uninstall(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let out = run_plugin_cli(
        PluginApp::OpenClaw,
        paths,
        &["plugins", "uninstall", &id, "--force"],
        TOGGLE_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn openclaw_set_enabled(
    paths: &Paths,
    id: &str,
    enabled: bool,
) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let verb = if enabled { "enable" } else { "disable" };
    let out = run_plugin_cli(
        PluginApp::OpenClaw,
        paths,
        &["plugins", verb, &id],
        TOGGLE_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn openclaw_update(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "插件 ID")?;
    let out = run_plugin_cli(
        PluginApp::OpenClaw,
        paths,
        &["plugins", "update", &id],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let lower = out.stdout.to_ascii_lowercase();
    if lower.contains("skipping") || lower.contains("up to date") || lower.contains("already") {
        return Ok(PluginActionOutcome::unchanged());
    }
    Ok(PluginActionOutcome::changed())
}

pub fn openclaw_refresh_marketplaces(paths: &Paths) -> Result<PluginActionOutcome, String> {
    let out = run_plugin_cli(
        PluginApp::OpenClaw,
        paths,
        &["plugins", "marketplace", "refresh", "--json"],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}
