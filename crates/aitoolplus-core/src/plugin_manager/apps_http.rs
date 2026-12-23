//! Hybrid CLI + HTTP catalog plugin managers for Pi (`pi` + npm registry)
//! and Antigravity (`agy` + `gstatic.com` official/partner marketplaces).

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

use serde_json::{Map, Value};

use crate::paths::Paths;

use super::runner::{
    CATALOG_TIMEOUT_SECS, LIST_TIMEOUT, NETWORK_TIMEOUT, TOGGLE_TIMEOUT, app_config_dir,
    failure_detail, is_safe_tool_command_arg, parse_json_payload, read_json_with_json5_fallback,
    run_plugin_cli, strip_ansi, validate_safe_arg,
};
use super::types::{
    ERR_IN_USE, ERR_UPDATE_NEEDS_REINSTALL, ERR_UPDATE_UNSUPPORTED_SOURCE, PluginActionOutcome,
    PluginApp, PluginEntry,
};

const PI_NPM_SEARCH_URL: &str = "https://registry.npmjs.org/-/v1/search?text=keywords:pi-package";
const PI_CATALOG_MAX: usize = 2000;
const AGY_OFFICIAL_MKT_URL: &str = "https://www.gstatic.com/antigravity/plugins/marketplace.json";
const AGY_PARTNERS_MKT_URL: &str =
    "https://www.gstatic.com/antigravity/plugins-partners/marketplace.json";
const MAX_CATALOG_BYTES: usize = 8 * 1024 * 1024;
const PI_FILTER_KEYS: &[&str] = &["extensions", "skills", "prompts", "themes"];

fn is_name_segment(segment: &str) -> bool {
    let mut chars = segment.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn name_from_source(source: &str) -> String {
    if let Some(pkg) = source.trim().strip_prefix("npm:").map(str::trim) {
        let version_at = if let Some(rest) = pkg.strip_prefix('@') {
            rest.find('@').map(|i| i + 1)
        } else {
            pkg.find('@')
        };
        let name = version_at.map_or(pkg, |i| &pkg[..i]);
        if !name.is_empty() {
            return name.to_string();
        }
    }
    let lower = source.trim().to_ascii_lowercase();
    let is_git = lower.starts_with("git:")
        || ["http://", "https://", "ssh://", "git://"]
            .iter()
            .any(|s| lower.starts_with(s));
    let trimmed = source
        .trim()
        .trim_start_matches("git:")
        .trim_end_matches(['/', '\\']);
    let last = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    let last = if is_git {
        last.split('@').next().unwrap_or(last)
    } else {
        last
    };
    let last = last.trim_end_matches(".git");
    if last.is_empty() {
        source.to_string()
    } else {
        last.to_string()
    }
}

pub fn pi_can_pass_to_cli(source: &str) -> bool {
    !source.starts_with('-')
        && !matches!(source, "pi" | "self")
        && is_safe_tool_command_arg(source)
}

fn http_get_json(url: &str) -> Result<Value, String> {
    let agent = crate::skills::skills_http_agent(CATALOG_TIMEOUT_SECS);
    let resp = agent
        .get(url)
        .set("Accept", "application/json")
        .set("User-Agent", "AIToolPlus-PluginManager")
        .call()
        .map_err(|e| crate::skills::map_skills_request_error(&e, "拉取插件目录"))?;
    let mut buf = Vec::new();
    resp.into_reader()
        .take((MAX_CATALOG_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取插件目录响应失败: {e}"))?;
    if buf.len() > MAX_CATALOG_BYTES {
        return Err("插件目录响应体积超过上限".into());
    }
    let body = String::from_utf8(buf).map_err(|e| format!("插件目录响应非 UTF-8: {e}"))?;
    serde_json::from_str::<Value>(&body).map_err(|e| format!("解析插件目录 JSON 失败: {e}"))
}

// ===========================================================================
// 6. Pi (`pi list/install/remove/update` + npm registry + `settings.json`)
// ===========================================================================

fn pi_settings_path(paths: &Paths) -> std::path::PathBuf {
    app_config_dir(PluginApp::Pi, paths).join("settings.json")
}

fn pi_entry_source(entry: &Value) -> Option<&str> {
    match entry {
        Value::String(s) => Some(s.as_str()),
        Value::Object(o) => o.get("source").and_then(Value::as_str),
        _ => None,
    }
}

fn pi_entry_is_disabled(entry: &Value) -> bool {
    let Some(obj) = entry.as_object() else {
        return false;
    };
    PI_FILTER_KEYS
        .iter()
        .all(|k| obj.get(*k).and_then(Value::as_array).is_some_and(Vec::is_empty))
}

fn pi_catalog_id_for(source: &str) -> Option<String> {
    let rest = source.strip_prefix("npm:")?;
    // Strip trailing `@version` while preserving `@scope/`
    let pkg = if let Some(after_scope) = rest.strip_prefix('@') {
        match after_scope.find('@') {
            Some(pos) => format!("@{}", &after_scope[..pos]),
            None => rest.to_string(),
        }
    } else {
        match rest.find('@') {
            Some(pos) => rest[..pos].to_string(),
            None => rest.to_string(),
        }
    };
    Some(format!("npm:{pkg}"))
}

pub fn parse_pi_list_output(stdout: &str) -> Result<Vec<(String, Option<String>)>, String> {
    let clean = strip_ansi(stdout);
    let recognized = clean.lines().any(|l| {
        let t = l.trim();
        t == "User packages:" || t == "Project packages:" || t == "No packages installed."
    });
    if !recognized {
        return Err(format!(
            "无法识别 `pi list` 输出（可能命中了非 Pi 的 `pi` 命令）：{}",
            clean.lines().next().unwrap_or("").trim()
        ));
    }
    let mut items: Vec<(String, Option<String>)> = Vec::new();
    let mut in_user = false;
    let mut last_idx: Option<usize> = None;
    for line in clean.lines() {
        let t = line.trim();
        if t == "User packages:" {
            in_user = true;
            last_idx = None;
            continue;
        }
        if t == "Project packages:" || t == "No packages installed." {
            in_user = false;
            last_idx = None;
            continue;
        }
        if !in_user || t.is_empty() {
            continue;
        }
        if line.starts_with("    ") && last_idx.is_some() {
            if let Some(i) = last_idx {
                items[i].1 = Some(t.to_string());
            }
        } else if line.starts_with("  ") {
            let src = t
                .strip_suffix(" (filtered)")
                .unwrap_or(t)
                .trim()
                .to_string();
            if !src.is_empty() {
                items.push((src, None));
                last_idx = Some(items.len() - 1);
            }
        }
    }
    Ok(items)
}

pub fn pi_list_installed(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(PluginApp::Pi, paths, &["list"], LIST_TIMEOUT)?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let raw_items = parse_pi_list_output(&out.stdout)?;
    let disabled_sources: HashSet<String> = read_json_with_json5_fallback(&pi_settings_path(paths))
        .and_then(|v| v.get("packages").and_then(Value::as_array).cloned())
        .map(|arr| {
            arr.iter()
                .filter(|e| pi_entry_is_disabled(e))
                .filter_map(|e| pi_entry_source(e).map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let mut entries = Vec::new();
    for (source, install_path) in raw_items {
        let pkg_json = install_path
            .as_deref()
            .map(|p| Path::new(p).join("package.json"))
            .and_then(|mp| read_json_with_json5_fallback(&mp));
        let name = pkg_json
            .as_ref()
            .and_then(|j| j.get("name").and_then(Value::as_str))
            .map(String::from)
            .unwrap_or_else(|| name_from_source(&source));
        let version = pkg_json
            .as_ref()
            .and_then(|j| j.get("version").and_then(Value::as_str))
            .map(String::from);
        let description = pkg_json
            .as_ref()
            .and_then(|j| j.get("description").and_then(Value::as_str))
            .map(String::from);
        let enabled = !disabled_sources.contains(&source);
        let catalog_id = pi_catalog_id_for(&source).filter(|c| c != &source);
        entries.push(PluginEntry {
            id: source.clone(),
            name,
            marketplace: String::new(),
            display_name: None,
            version,
            description,
            category: None,
            installed: true,
            enabled,
            scope: None,
            project_path: None,
            manageable: true,
            removable: true,
            installable: false,
            installed_id: None,
            catalog_id,
            install_path,
            updated_at: None,
            capabilities: Vec::new(),
        });
    }
    Ok(entries)
}

pub fn parse_pi_npm_catalog(val: &Value) -> Vec<PluginEntry> {
    let Some(objs) = val.get("objects").and_then(Value::as_array) else {
        return Vec::new();
    };
    objs.iter()
        .filter_map(|o| {
            let pkg = o.get("package")?;
            let name = pkg.get("name").and_then(Value::as_str)?.trim();
            if name.is_empty() || name == "pi" {
                return None;
            }
            let id = format!("npm:{name}");
            Some(PluginEntry {
                id,
                name: name.to_string(),
                marketplace: String::new(),
                display_name: None,
                version: pkg
                    .get("version")
                    .and_then(Value::as_str)
                    .map(String::from),
                description: pkg
                    .get("description")
                    .and_then(Value::as_str)
                    .map(String::from),
                category: None,
                installed: false,
                enabled: false,
                scope: None,
                project_path: None,
                manageable: true,
                removable: false,
                installable: true,
                installed_id: None,
                catalog_id: None,
                install_path: None,
                updated_at: pkg.get("date").and_then(Value::as_str).map(String::from),
                capabilities: Vec::new(),
            })
        })
        .collect()
}

pub fn pi_list_catalog() -> Result<Vec<PluginEntry>, String> {
    let mut all = Vec::new();
    let mut seen = HashSet::new();
    let mut from = 0usize;
    loop {
        let url = format!("{PI_NPM_SEARCH_URL}&size=250&from={from}");
        let val = match http_get_json(&url) {
            Ok(v) => v,
            Err(e) if !all.is_empty() => {
                tracing::warn!("pi npm catalog page at from={from} failed: {e}");
                break;
            }
            Err(e) => return Err(e),
        };
        let total = val.get("total").and_then(Value::as_u64).unwrap_or(0) as usize;
        let batch = parse_pi_npm_catalog(&val);
        let batch_len = batch.len();
        for entry in batch {
            if seen.insert(entry.id.clone()) {
                all.push(entry);
            }
        }
        from += batch_len;
        if batch_len == 0 || from >= total || from >= PI_CATALOG_MAX {
            break;
        }
    }
    Ok(all)
}

pub fn pi_set_enabled(
    paths: &Paths,
    source: &str,
    enabled: bool,
) -> Result<PluginActionOutcome, String> {
    let path = pi_settings_path(paths);
    let mut doc = read_json_with_json5_fallback(&path).unwrap_or_else(|| Value::Object(Map::new()));
    let Some(obj) = doc.as_object_mut() else {
        return Err("Pi settings.json 格式错误".into());
    };
    let pkgs = obj
        .entry("packages".to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(arr) = pkgs.as_array_mut() else {
        return Err("Pi settings.json 的 packages 字段不是数组".into());
    };
    let Some(idx) = arr.iter().position(|e| pi_entry_source(e) == Some(source)) else {
        return Err(format!("未在 Pi settings.json 中找到包：{source}"));
    };

    // Idempotent: avoid clobbering `ccSwitchFilters` on repeated disable/enable calls.
    let currently_disabled = pi_entry_is_disabled(&arr[idx]);
    if (!enabled && currently_disabled) || (enabled && !currently_disabled) {
        return Ok(PluginActionOutcome::unchanged());
    }

    let current = std::mem::replace(&mut arr[idx], Value::Null);
    arr[idx] = if enabled {
        let mut map = match current {
            Value::Object(m) => m,
            Value::String(s) => {
                let mut m = Map::new();
                m.insert("source".into(), Value::String(s));
                m
            }
            _ => Map::new(),
        };
        for k in PI_FILTER_KEYS {
            map.remove(*k);
        }
        if let Some(Value::Object(stashed)) = map.remove("ccSwitchFilters") {
            for (k, v) in stashed {
                map.insert(k, v);
            }
        }
        if map.len() == 1
            && let Some(Value::String(s)) = map.get("source")
        {
            Value::String(s.clone())
        } else {
            Value::Object(map)
        }
    } else {
        let mut map = match current {
            Value::Object(m) => m,
            Value::String(s) => {
                let mut m = Map::new();
                m.insert("source".into(), Value::String(s));
                m
            }
            _ => Map::new(),
        };
        let mut stashed = Map::new();
        for k in PI_FILTER_KEYS {
            if let Some(old) = map.remove(*k) {
                stashed.insert((*k).to_string(), old);
            }
            map.insert((*k).to_string(), Value::Array(Vec::new()));
        }
        if !stashed.is_empty() {
            map.insert("ccSwitchFilters".into(), Value::Object(stashed));
        }
        Value::Object(map)
    };

    crate::store::save_json_atomic(&path, &doc).map_err(|e| e.to_string())?;
    Ok(PluginActionOutcome::changed())
}

fn pi_remove_from_settings(paths: &Paths, source: &str) -> Result<bool, String> {
    let path = pi_settings_path(paths);
    let Some(mut doc) = read_json_with_json5_fallback(&path) else {
        return Ok(false);
    };
    let Some(arr) = doc.get_mut("packages").and_then(Value::as_array_mut) else {
        return Ok(false);
    };
    let before = arr.len();
    arr.retain(|e| pi_entry_source(e) != Some(source));
    if arr.len() != before {
        crate::store::save_json_atomic(&path, &doc).map_err(|e| e.to_string())?;
        return Ok(true);
    }
    Ok(false)
}

fn is_local_pi_source(src: &str) -> bool {
    src.starts_with("./")
        || src.starts_with("../")
        || src.starts_with("~/")
        || src.starts_with('/')
        || src.contains('\\')
        || (src.len() >= 2 && src.as_bytes()[1] == b':')
}

pub fn pi_install(paths: &Paths, source: &str) -> Result<PluginActionOutcome, String> {
    let src = source.trim();
    if src == "pi" || src == "self" {
        return Err("不允许通过插件管理器安装 pi 本身".into());
    }
    if !pi_can_pass_to_cli(src) {
        let _ = validate_safe_arg(src, "Pi 包来源")?;
        return Err(format!("无法安全传递该来源，请在终端执行：pi install {src}"));
    }
    let out = run_plugin_cli(PluginApp::Pi, paths, &["install", src], NETWORK_TIMEOUT)?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn pi_uninstall(paths: &Paths, source: &str) -> Result<PluginActionOutcome, String> {
    if !pi_can_pass_to_cli(source) {
        if is_local_pi_source(source) && pi_remove_from_settings(paths, source)? {
            return Ok(PluginActionOutcome::changed());
        }
        return Err(format!("该路径包含特殊字符，请在终端执行：pi remove {source}"));
    }
    let out = run_plugin_cli(PluginApp::Pi, paths, &["remove", source], NETWORK_TIMEOUT)?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn pi_update_changed(stdout: &str) -> bool {
    strip_ansi(stdout)
        .lines()
        .any(|l| l.trim_start().starts_with("Updating "))
}

pub fn pi_update(paths: &Paths, source: &str) -> Result<PluginActionOutcome, String> {
    if is_local_pi_source(source) {
        return Ok(PluginActionOutcome::unchanged());
    }
    let src = source.trim();
    if src == "pi" || src == "self" {
        return Err("请前往「应用」页更新 Pi CLI 本体".into());
    }
    if !pi_can_pass_to_cli(src) {
        return Err(format!("无法安全传递该来源，请在终端执行：pi update {src}"));
    }
    let out = run_plugin_cli(PluginApp::Pi, paths, &["update", src], NETWORK_TIMEOUT)?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    Ok(if pi_update_changed(&out.stdout) {
        PluginActionOutcome::changed()
    } else {
        PluginActionOutcome::unchanged()
    })
}

// ===========================================================================
// 7. Antigravity (`agy --gemini_dir=... plugin ...` + `gstatic.com` catalogs)
// ===========================================================================

fn is_legacy_numeric_dir(name: &str) -> bool {
    name.starts_with('-') && name.len() > 1 && name[1..].bytes().all(|b| b.is_ascii_digit())
}

pub fn parse_agy_installed(val: &Value) -> Vec<PluginEntry> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let dir_name = item.get("name").and_then(Value::as_str)?.trim();
            if dir_name.is_empty() {
                return None;
            }
            let raw_source = item
                .get("source")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let marketplace = match raw_source {
                "antigravity" | "claude" | "gemini" => String::new(),
                other => other.to_string(),
            };
            let path_str = item
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let is_builtin = path_str.as_deref().is_some_and(|p| {
                p.replace('\\', "/")
                    .to_ascii_lowercase()
                    .contains("/builtin/plugins/")
            });
            let manifest = path_str.as_deref().and_then(|p| {
                let root = Path::new(p);
                ["", ".antigravity-plugin", ".gemini-plugin", ".claude-plugin"]
                    .iter()
                    .map(|sub| {
                        if sub.is_empty() {
                            root.join("plugin.json")
                        } else {
                            root.join(sub).join("plugin.json")
                        }
                    })
                    .find(|mp| mp.is_file())
                    .and_then(|mp| read_json_with_json5_fallback(&mp))
            });
            let iface = manifest.as_ref().and_then(|m| m.get("interface"));
            let m_str = |obj: Option<&Value>, k: &str| {
                obj.and_then(|o| o.get(k))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
            };
            let manifest_name = m_str(manifest.as_ref(), "name");
            let display_name = m_str(manifest.as_ref(), "displayName")
                .or_else(|| m_str(iface, "displayName"))
                .or_else(|| manifest_name.clone())
                .filter(|d| d != dir_name);
            let version = item
                .get("version")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .or_else(|| m_str(manifest.as_ref(), "version"));
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .or_else(|| m_str(manifest.as_ref(), "description"))
                .or_else(|| m_str(iface, "shortDescription"));
            let category = item
                .get("category")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .or_else(|| m_str(manifest.as_ref(), "category"))
                .or_else(|| m_str(iface, "category"));
            let catalog_id = manifest_name
                .filter(|mn| mn != dir_name && is_name_segment(mn));
            let mut caps = Vec::new();
            if item
                .get("rules")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
            {
                caps.push("rules".into());
            }
            if item
                .get("skills")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
            {
                caps.push("skills".into());
            }
            if item
                .get("mcpServers")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
            {
                caps.push("mcp".into());
            }
            if item
                .get("hooks")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
            {
                caps.push("hooks".into());
            }
            Some(PluginEntry {
                id: dir_name.to_string(),
                name: dir_name.to_string(),
                marketplace,
                display_name,
                version,
                description,
                category,
                installed: true,
                enabled: item
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                scope: None,
                project_path: None,
                manageable: true,
                removable: !is_builtin,
                installable: false,
                installed_id: None,
                catalog_id,
                install_path: path_str,
                updated_at: None,
                capabilities: caps,
            })
        })
        .collect()
}

pub fn parse_agy_marketplace(val: &Value, default_marketplace: &str) -> Vec<PluginEntry> {
    let marketplace = val
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|m| is_name_segment(m))
        .unwrap_or(default_marketplace);
    let arr = val
        .get("plugins")
        .and_then(Value::as_array)
        .or_else(|| val.as_array());
    let Some(arr) = arr else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = item.get("name").and_then(Value::as_str)?.trim();
            if name.is_empty() || !is_name_segment(name) {
                return None;
            }
            let display_name = item
                .get("displayName")
                .or_else(|| item.get("interface").and_then(|i| i.get("displayName")))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|d| !d.is_empty() && *d != name)
                .map(String::from);
            Some(PluginEntry {
                id: format!("{name}@{marketplace}"),
                name: name.to_string(),
                marketplace: marketplace.to_string(),
                display_name,
                version: item
                    .get("version")
                    .and_then(Value::as_str)
                    .map(String::from),
                description: item
                    .get("description")
                    .and_then(Value::as_str)
                    .map(String::from),
                category: item
                    .get("category")
                    .and_then(Value::as_str)
                    .map(String::from),
                installed: false,
                enabled: false,
                scope: None,
                project_path: None,
                manageable: true,
                removable: false,
                installable: true,
                installed_id: Some(name.to_string()),
                catalog_id: None,
                install_path: None,
                updated_at: None,
                capabilities: Vec::new(),
            })
        })
        .collect()
}

pub fn agy_list_installed(paths: &Paths) -> Result<Vec<PluginEntry>, String> {
    let out = run_plugin_cli(
        PluginApp::Antigravity,
        paths,
        &["plugin", "list", "--json"],
        LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out.stdout, &out.stderr));
    }
    let val = parse_json_payload(&out.stdout)?;
    Ok(parse_agy_installed(&val))
}

fn dedup_agy_entries(entries: impl IntoIterator<Item = PluginEntry>) -> Vec<PluginEntry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for entry in entries {
        if seen.insert(entry.id.clone()) {
            out.push(entry);
        }
    }
    out
}

pub fn merge_agy_catalog_results(
    official: Result<Vec<PluginEntry>, String>,
    partners: Result<Vec<PluginEntry>, String>,
) -> Result<Vec<PluginEntry>, String> {
    match (official, partners) {
        (Ok(off), Ok(part)) => Ok(dedup_agy_entries(off.into_iter().chain(part))),
        (Ok(off), Err(e)) if !off.is_empty() => {
            tracing::warn!("Antigravity partners catalog unavailable, showing official only: {e}");
            Ok(dedup_agy_entries(off))
        }
        (Ok(_), Err(e)) => Err(e),
        (Err(e), Ok(part)) if !part.is_empty() => {
            tracing::warn!("Antigravity official catalog unavailable, showing partners only: {e}");
            Ok(dedup_agy_entries(part))
        }
        (Err(e), Ok(_)) => Err(e),
        (Err(e1), Err(e2)) => Err(format!("{e1}\n{e2}")),
    }
}

pub fn agy_list_catalog() -> Result<Vec<PluginEntry>, String> {
    let (off_res, part_res) = std::thread::scope(|s| {
        let h1 = s.spawn(|| {
            http_get_json(AGY_OFFICIAL_MKT_URL)
                .map(|v| parse_agy_marketplace(&v, "antigravity-plugins-official"))
        });
        let h2 = s.spawn(|| {
            http_get_json(AGY_PARTNERS_MKT_URL)
                .map(|v| parse_agy_marketplace(&v, "antigravity-plugins-partners"))
        });
        (
            h1.join().unwrap_or_else(|_| Err("official fetch panicked".into())),
            h2.join().unwrap_or_else(|_| Err("partners fetch panicked".into())),
        )
    });

    merge_agy_catalog_results(off_res, part_res)
}

fn check_agy_error(stdout: &str, stderr: &str) -> String {
    let combined = format!("{stdout}\n{stderr}").to_ascii_lowercase();
    if combined.contains("in use by another process") {
        ERR_IN_USE.to_string()
    } else {
        failure_detail(stdout, stderr)
    }
}

pub fn agy_install(paths: &Paths, id: &str) -> Result<PluginActionOutcome, String> {
    let id = validate_safe_arg(id, "Antigravity 插件 ID")?;
    let out = run_plugin_cli(
        PluginApp::Antigravity,
        paths,
        &["plugin", "install", &id],
        NETWORK_TIMEOUT,
    )?;
    if !out.success {
        return Err(check_agy_error(&out.stdout, &out.stderr));
    }
    let first_line = out.stdout.lines().next().unwrap_or("").to_ascii_lowercase();
    Ok(PluginActionOutcome {
        changed: true,
        message: None,
        needs_configuration: first_line.contains("disabled until"),
    })
}

pub fn agy_uninstall(paths: &Paths, dir_name: &str) -> Result<PluginActionOutcome, String> {
    let id = if is_legacy_numeric_dir(dir_name) {
        dir_name.to_string()
    } else {
        validate_safe_arg(dir_name, "Antigravity 插件目录名")?
    };
    let out = run_plugin_cli(
        PluginApp::Antigravity,
        paths,
        &["plugin", "uninstall", &id],
        TOGGLE_TIMEOUT,
    )?;
    if !out.success {
        return Err(check_agy_error(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

pub fn agy_set_enabled(
    paths: &Paths,
    dir_name: &str,
    enabled: bool,
) -> Result<PluginActionOutcome, String> {
    let id = if is_legacy_numeric_dir(dir_name) {
        dir_name.to_string()
    } else {
        validate_safe_arg(dir_name, "Antigravity 插件目录名")?
    };
    let verb = if enabled { "enable" } else { "disable" };
    let out = run_plugin_cli(
        PluginApp::Antigravity,
        paths,
        &["plugin", verb, &id],
        TOGGLE_TIMEOUT,
    )?;
    if !out.success {
        return Err(check_agy_error(&out.stdout, &out.stderr));
    }
    Ok(PluginActionOutcome::changed())
}

fn agy_catalog_url_for(marketplace: &str) -> Option<&'static str> {
    match marketplace {
        "antigravity-plugins-official" => Some(AGY_OFFICIAL_MKT_URL),
        "antigravity-plugins-partners" => Some(AGY_PARTNERS_MKT_URL),
        _ => None,
    }
}

pub fn agy_update_with(
    entry: &PluginEntry,
    remote_version: impl FnOnce(&str, &str) -> Option<String>,
    run_install: impl FnOnce(&str) -> Result<PluginActionOutcome, String>,
    after_version: impl FnOnce(&str) -> Option<String>,
) -> Result<PluginActionOutcome, String> {
    if is_legacy_numeric_dir(&entry.id) && !entry.marketplace.is_empty() {
        return Err(ERR_UPDATE_NEEDS_REINSTALL.to_string());
    }
    if !is_name_segment(&entry.id)
        || entry.marketplace.trim().is_empty()
        || !is_name_segment(&entry.marketplace)
    {
        return Err(ERR_UPDATE_UNSUPPORTED_SOURCE.to_string());
    }
    let catalog_id = format!("{}@{}", entry.id, entry.marketplace);
    if let Some(local) = entry.version.as_deref()
        && let Some(remote) = remote_version(&entry.marketplace, &entry.id)
        && remote == local
    {
        return Ok(PluginActionOutcome::unchanged());
    }
    let mut outcome = run_install(&catalog_id)?;
    let next_ver = after_version(&entry.id);
    outcome.changed = match (entry.version.as_deref(), next_ver.as_deref()) {
        (Some(a), Some(b)) => a != b,
        _ => true,
    };
    Ok(outcome)
}

pub fn agy_update(paths: &Paths, entry: &PluginEntry) -> Result<PluginActionOutcome, String> {
    agy_update_with(
        entry,
        |marketplace, name| {
            let url = agy_catalog_url_for(marketplace)?;
            let val = http_get_json(url).ok()?;
            parse_agy_marketplace(&val, marketplace)
                .into_iter()
                .find(|c| c.name == name)
                .and_then(|c| c.version)
        },
        |target| agy_install(paths, target),
        |id| {
            agy_list_installed(paths)
                .ok()
                .and_then(|list| list.into_iter().find(|e| e.id == id))
                .and_then(|e| e.version)
        },
    )
}
