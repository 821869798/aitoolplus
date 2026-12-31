//! Live AppStore dispatcher for AI ToolPlus local HTTP API (`/api/ai/scope`, `/api/ai/invoke`).
//!
//! Runs a single lightweight async loop ONLY while the HTTP server is enabled and running.
//! Heavy disk, SQLite, Git, and network calls run inside `blocking(...)` so the UI stays crisp.

use aitoolplus_core::ToolId;
use aitoolplus_core::adapters;
use aitoolplus_core::antigravity;
use aitoolplus_core::api_hub;
use aitoolplus_core::gateway::{GatewayCliKey, RequestLogStore};
use aitoolplus_core::local_env;
use aitoolplus_core::mcp::{self, McpServer, McpServerType};
use aitoolplus_core::opencode_addons;
use aitoolplus_core::pi_extensions;
use aitoolplus_core::pi_runtime;
use aitoolplus_core::plugin_manager::{self, PluginApp};
use aitoolplus_core::prompt;
use aitoolplus_core::providers;
use aitoolplus_core::session;
use aitoolplus_core::session_search;
use aitoolplus_core::settings::{Language, ProxyMode, ProxyType, ThemeMode, apply_proxy_env};
use aitoolplus_core::skill_git;
use aitoolplus_core::skills;
use aitoolplus_core::usage::{LogFilters, ModelPricingInfo, UsageDb};
use nsh_core::prelude::*;
use serde_json::{Map, Value, json};

use crate::store::{AppStore, Page, SessionScope, SettingsTab, ToolTab, UsageRangeSelection};

use std::sync::atomic::{AtomicBool, Ordering};

use super::{AgentApiRequest, is_server_running, pop_next_request_blocking, respond};

/// Process-level guard matching the singleton HTTP server so teardown never touches
/// a destroyed reactive runtime (`Stored<bool>`).
static DISPATCHER_ACTIVE: AtomicBool = AtomicBool::new(false);

struct DispatcherGuard;

impl Drop for DispatcherGuard {
    fn drop(&mut self) {
        DISPATCHER_ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// Start the request dispatcher loop if the server is running and no loop is already active.
pub fn start_dispatcher(app: AppStore) {
    if !is_server_running() {
        return;
    }
    if DISPATCHER_ACTIVE
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let guard = DispatcherGuard;
    app.spawn_app(async move {
        let _guard = guard;
        while is_server_running() {
            let next = blocking(pop_next_request_blocking).await.ok().flatten();
            if let Some(req) = next {
                dispatch_request(app, req).await;
            }
        }
    });
}

fn ok_json(val: Value) -> (bool, u16, String, String) {
    (true, 200, String::new(), val.to_string())
}

fn err_json(status: u16, code: &str, msg: impl Into<String>) -> (bool, u16, String, String) {
    (false, status, code.to_owned(), msg.into())
}

fn dry_run_json(capability: &str, dangerous: bool, would_change: bool, preview: Value) -> (bool, u16, String, String) {
    ok_json(json!({
        "dry_run": true,
        "capability": capability,
        "dangerous": dangerous,
        "would_change": would_change,
        "preview": preview
    }))
}

fn str_arg<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn bool_arg(args: &Map<String, Value>, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

fn u64_arg(args: &Map<String, Value>, key: &str) -> Option<u64> {
    args.get(key).and_then(Value::as_u64)
}

fn parse_tool(raw: &str) -> Result<ToolId, String> {
    ToolId::from_key(raw.trim()).ok_or_else(|| format!("未知工具 key: {raw}"))
}

fn parse_page(raw: &str) -> Result<Page, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "claude_code" | "claude" => Ok(Page::Tool(ToolId::ClaudeCode)),
        "claude_desktop" => Ok(Page::Tool(ToolId::ClaudeDesktop)),
        "codex" => Ok(Page::Tool(ToolId::Codex)),
        "opencode" => Ok(Page::Tool(ToolId::OpenCode)),
        "openclaw" => Ok(Page::Tool(ToolId::OpenClaw)),
        "pi" => Ok(Page::Tool(ToolId::Pi)),
        "mcode" => Ok(Page::Tool(ToolId::Mcode)),
        "grok" => Ok(Page::Tool(ToolId::Grok)),
        "kimi" => Ok(Page::Tool(ToolId::Kimi)),
        "hermes" => Ok(Page::Tool(ToolId::Hermes)),
        "dsh" => Ok(Page::Tool(ToolId::Dsh)),
        "antigravity" | "agy" => Ok(Page::Antigravity),
        "gateway" => Ok(Page::Gateway),
        "mcp" => Ok(Page::Mcp),
        "skills" => Ok(Page::Skills),
        "usage" => Ok(Page::Usage),
        "apps" | "local_env" => Ok(Page::Apps),
        "settings" => Ok(Page::Settings),
        other => Err(format!("未知页面: {other}")),
    }
}

fn parse_tool_tab(raw: &str) -> Result<ToolTab, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "providers" => Ok(ToolTab::Providers),
        "prompts" => Ok(ToolTab::Prompts),
        "runtime" => Ok(ToolTab::Runtime),
        "extensions" => Ok(ToolTab::Extensions),
        "common" => Ok(ToolTab::Common),
        "plugins" => Ok(ToolTab::Plugins),
        "marketplace" => Ok(ToolTab::Marketplace),
        "addons" => Ok(ToolTab::Addons),
        "sessions" => Ok(ToolTab::Sessions),
        other => Err(format!("未知工具页签: {other}")),
    }
}

fn parse_settings_tab(raw: &str) -> Result<SettingsTab, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "general" => Ok(SettingsTab::General),
        "data_import" | "import" => Ok(SettingsTab::DataImport),
        "usage" => Ok(SettingsTab::Usage),
        "backup" => Ok(SettingsTab::Backup),
        "advanced" => Ok(SettingsTab::Advanced),
        "local_env" | "env" => Ok(SettingsTab::LocalEnv),
        "ai_agent" | "ai" => Ok(SettingsTab::AiAgent),
        "about" => Ok(SettingsTab::About),
        other => Err(format!("未知设置页签: {other}")),
    }
}

fn parse_usage_range(raw: Option<&str>) -> UsageRangeSelection {
    match raw.unwrap_or("today").trim().to_ascii_lowercase().as_str() {
        "24h" | "1d" => UsageRangeSelection::Hours24,
        "7d" => UsageRangeSelection::Days7,
        "14d" => UsageRangeSelection::Days14,
        "30d" => UsageRangeSelection::Days30,
        "all" => UsageRangeSelection::All,
        _ => UsageRangeSelection::Today,
    }
}

fn parse_session_scope(raw: &str) -> Result<SessionScope, String> {
    let low = raw.trim().to_ascii_lowercase();
    if low == "antigravity" || low == "agy" {
        Ok(SessionScope::Antigravity)
    } else {
        Ok(SessionScope::Tool(parse_tool(raw)?))
    }
}

fn build_scope_snapshot(app: AppStore) -> Value {
    let page = untracked(|| app.page()).key().to_owned();
    let window_open = app.window_open().get_untracked();
    let gw_running = app.gw_status.with_untracked(|s| s.as_ref().is_some_and(|x| x.running));
    let gw_port = app.gw_status.with_untracked(|s| s.as_ref().map(|x| x.port));
    let ag_count = app
        .ag_store
        .with_untracked(|st| st.as_ref().map(|s| s.accounts.len()).unwrap_or(0));
    let (provider_counts, mcp_count, skill_count) = app.with_store(|store| {
        let mut counts = serde_json::Map::new();
        for tool in ToolId::ALL {
            counts.insert(tool.key().to_owned(), json!(store.tool(tool).providers.len()));
        }
        (counts, store.mcp.servers.len(), store.skills.skills.len())
    });
    let today_summary = app
        .usage_today_summary
        .with_untracked(|s| s.as_ref().and_then(|v| serde_json::to_value(v).ok()));

    json!({
        "service": "aitoolplus",
        "page": page,
        "window_open": window_open,
        "providers_by_tool": provider_counts,
        "mcp_count": mcp_count,
        "skill_count": skill_count,
        "gateway": {
            "running": gw_running,
            "port": gw_port
        },
        "antigravity_accounts_loaded": ag_count,
        "today_usage": today_summary
    })
}

fn provider_summary_json(p: &providers::ProviderRecord) -> Value {
    let parsed_settings: Value = serde_json::from_str(&p.settings_config).unwrap_or(Value::Null);
    json!({
        "id": p.id,
        "name": p.name,
        "category": p.category,
        "is_applied": p.is_applied,
        "is_disabled": p.is_disabled,
        "sort_index": p.sort_index,
        "notes": p.notes,
        "website_url": p.website_url,
        "settings": super::redact_value(&parsed_settings),
        "updated_at": p.updated_at
    })
}

fn find_provider(
    list: &[providers::ProviderRecord],
    args: &Map<String, Value>,
) -> Result<providers::ProviderRecord, String> {
    if let Some(id) = str_arg(args, "provider_id") {
        return list
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or_else(|| format!("未找到 provider_id={id}"));
    }
    if let Some(name) = str_arg(args, "name") {
        return list
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or_else(|| format!("未找到名称为「{name}」的供应商"));
    }
    Err("请提供 provider_id 或 name".to_owned())
}

fn find_prompt(
    list: &[prompt::PromptRecord],
    args: &Map<String, Value>,
) -> Result<prompt::PromptRecord, String> {
    if let Some(id) = str_arg(args, "prompt_id") {
        return list
            .iter()
            .find(|p| p.id == id)
            .cloned()
            .ok_or_else(|| format!("未找到 prompt_id={id}"));
    }
    if let Some(name) = str_arg(args, "name") {
        return list
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or_else(|| format!("未找到名称为「{name}」的提示词"));
    }
    Err("请提供 prompt_id 或 name".to_owned())
}

fn find_mcp(list: &[McpServer], args: &Map<String, Value>) -> Result<McpServer, String> {
    if let Some(id) = str_arg(args, "server_id") {
        return list
            .iter()
            .find(|s| s.id == id)
            .cloned()
            .ok_or_else(|| format!("未找到 server_id={id}"));
    }
    if let Some(name) = str_arg(args, "name") {
        return list
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or_else(|| format!("未找到名称为「{name}」的 MCP 服务器"));
    }
    Err("请提供 server_id 或 name".to_owned())
}

fn find_skill(list: &[skills::Skill], args: &Map<String, Value>) -> Result<skills::Skill, String> {
    if let Some(id) = str_arg(args, "skill_id") {
        return list
            .iter()
            .find(|s| s.id == id)
            .cloned()
            .ok_or_else(|| format!("未找到 skill_id={id}"));
    }
    if let Some(name) = str_arg(args, "name") {
        return list
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or_else(|| format!("未找到名称为「{name}」的 Skill"));
    }
    Err("请提供 skill_id 或 name".to_owned())
}

fn find_ag_account(
    st: &antigravity::AntigravityStore,
    args: &Map<String, Value>,
) -> Result<antigravity::AntigravityAccount, String> {
    if let Some(id) = str_arg(args, "account_id") {
        return st
            .accounts
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .ok_or_else(|| format!("未找到 account_id={id}"));
    }
    if let Some(email) = str_arg(args, "email") {
        return st
            .accounts
            .iter()
            .find(|a| a.email.eq_ignore_ascii_case(email))
            .cloned()
            .ok_or_else(|| format!("未找到邮箱为 {email} 的 Antigravity 账号"));
    }
    Err("请提供 account_id 或 email".to_owned())
}

async fn dispatch_request(app: AppStore, req: AgentApiRequest) {
    let args: Map<String, Value> = serde_json::from_str::<Value>(&req.args_json)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let dry_run = req.mode.eq_ignore_ascii_case("dryRun");

    let (ok, status, err_code, payload) = match req.tool.as_str() {
        "__scope" | "get_status" => ok_json(build_scope_snapshot(app)),

        "navigate_ui" => {
            let page = match str_arg(&args, "page") {
                Some(p) => match parse_page(p) {
                    Ok(v) => Some(v),
                    Err(e) => {
                        respond(req.id, false, 400, "validation_error".into(), e);
                        return;
                    }
                },
                None => None,
            };
            let tool_tab = match str_arg(&args, "tool_tab") {
                Some(t) => match parse_tool_tab(t) {
                    Ok(v) => Some(v),
                    Err(e) => {
                        respond(req.id, false, 400, "validation_error".into(), e);
                        return;
                    }
                },
                None => None,
            };
            let settings_tab = match str_arg(&args, "settings_tab") {
                Some(t) => match parse_settings_tab(t) {
                    Ok(v) => Some(v),
                    Err(e) => {
                        respond(req.id, false, 400, "validation_error".into(), e);
                        return;
                    }
                },
                None => None,
            };
            let show_win = bool_arg(&args, "show_window");
            if dry_run {
                dry_run_json(
                    "navigate_ui",
                    false,
                    true,
                    json!({
                        "page": page.map(|p| p.key()),
                        "tool_tab": str_arg(&args, "tool_tab"),
                        "settings_tab": str_arg(&args, "settings_tab"),
                        "show_window": show_win
                    }),
                )
            } else {
                if show_win == Some(true) {
                    app.show_main_window();
                }
                if let Some(p) = page {
                    app.navigate(p);
                }
                if let Some(tt) = tool_tab {
                    app.set_tool_tab(tt);
                }
                if let Some(st) = settings_tab {
                    app.set_settings_tab(st);
                }
                ok_json(build_scope_snapshot(app))
            }
        }

        "get_settings" => {
            let s = app.settings_snapshot();
            let val = serde_json::to_value(&s).unwrap_or_else(|_| json!({}));
            ok_json(super::redact_value(&val))
        }

        "update_settings" => {
            let mut preview = Map::new();
            let mut changed = false;
            for key in [
                "theme_mode",
                "language",
                "minimize_to_tray_on_close",
                "start_minimized",
                "visible_tools",
                "proxy_mode",
                "proxy_type",
                "proxy_host",
                "proxy_port",
                "proxy_url",
                "usage_currency",
                "usage_rate_source",
                "usage_manual_rates",
                "antigravity_auto_refresh",
                "antigravity_refresh_interval_minutes",
                "antigravity_mask_email",
                "usage_auto_scan_sessions",
                "usage_refresh_interval_secs",
            ] {
                if let Some(v) = args.get(key) {
                    preview.insert(key.to_owned(), v.clone());
                    changed = true;
                }
            }
            if dry_run {
                dry_run_json("update_settings", false, changed, Value::Object(preview))
            } else {
                let parsed_visible_tools: Option<Vec<String>> = if let Some(arr) = args.get("visible_tools").and_then(Value::as_array) {
                    let mut list = Vec::new();
                    for item in arr {
                        if let Some(k) = item.as_str() {
                            match parse_tool(k) {
                                Ok(t) => {
                                    let key = t.key().to_owned();
                                    if !list.contains(&key) {
                                        list.push(key);
                                    }
                                }
                                Err(e) => {
                                    respond(req.id, false, 400, "validation_error".into(), e);
                                    return;
                                }
                            }
                        }
                    }
                    if list.is_empty() {
                        respond(req.id, false, 400, "validation_error".into(), "visible_tools 至少保留 1 个有效工具".into());
                        return;
                    }
                    Some(list)
                } else {
                    None
                };

                if let Some(mode_str) = str_arg(&args, "theme_mode") {
                    let mode = match mode_str.to_ascii_lowercase().as_str() {
                        "light" => ThemeMode::Light,
                        "dark" => ThemeMode::Dark,
                        _ => ThemeMode::System,
                    };
                    app.set_theme_mode(mode);
                }
                if let Some(lang_str) = str_arg(&args, "language") {
                    let lang = match lang_str.to_ascii_lowercase().as_str() {
                        "zh" | "zh-cn" => Language::Zh,
                        "en" => Language::En,
                        _ => Language::System,
                    };
                    app.set_language(lang);
                }
                let mut touched_proxy = false;
                app.update_settings(|s| {
                    if let Some(v) = bool_arg(&args, "minimize_to_tray_on_close") {
                        s.minimize_to_tray_on_close = v;
                    }
                    if let Some(v) = bool_arg(&args, "start_minimized") {
                        s.start_minimized = v;
                    }
                    if let Some(vt) = &parsed_visible_tools {
                        s.visible_tools = vt.clone();
                    }
                    if let Some(pm) = str_arg(&args, "proxy_mode") {
                        s.proxy_mode = match pm.to_ascii_lowercase().as_str() {
                            "direct" => ProxyMode::Direct,
                            "custom" => ProxyMode::Custom,
                            _ => ProxyMode::System,
                        };
                        touched_proxy = true;
                    }
                    if let Some(pt) = str_arg(&args, "proxy_type") {
                        s.proxy_type = match pt.to_ascii_lowercase().as_str() {
                            "direct" => ProxyType::Direct,
                            "http" => ProxyType::Http,
                            "https" => ProxyType::Https,
                            "socks5" => ProxyType::Socks5,
                            "socks4" => ProxyType::Socks4,
                            _ => ProxyType::System,
                        };
                        touched_proxy = true;
                    }
                    if let Some(h) = args.get("proxy_host").and_then(Value::as_str) {
                        s.proxy_host = h.trim().to_owned();
                        touched_proxy = true;
                    }
                    if let Some(p) = args.get("proxy_port").and_then(Value::as_str) {
                        s.proxy_port = p.trim().to_owned();
                        touched_proxy = true;
                    }
                    if let Some(u) = args.get("proxy_url").and_then(Value::as_str) {
                        s.proxy_url = u.trim().to_owned();
                        touched_proxy = true;
                    }
                    if let Some(cur) = str_arg(&args, "usage_currency") {
                        s.usage_currency = cur.to_ascii_uppercase();
                    }
                    if let Some(rs) = str_arg(&args, "usage_rate_source") {
                        s.usage_rate_source = if rs.eq_ignore_ascii_case("manual") {
                            "manual".to_owned()
                        } else {
                            "auto".to_owned()
                        };
                    }
                    if let Some(rates) = args.get("usage_manual_rates").and_then(Value::as_object) {
                        for (k, v) in rates {
                            if let Some(num) = v.as_f64()
                                && num.is_finite()
                                && num > 0.0
                            {
                                s.usage_manual_rates.insert(k.to_ascii_uppercase(), num);
                            }
                        }
                    }
                    if let Some(v) = bool_arg(&args, "antigravity_auto_refresh") {
                        s.antigravity_auto_refresh = v;
                    }
                    if let Some(v) = u64_arg(&args, "antigravity_refresh_interval_minutes") {
                        s.antigravity_refresh_interval_minutes = v.clamp(1, 1440) as u32;
                    }
                    if let Some(v) = bool_arg(&args, "antigravity_mask_email") {
                        s.antigravity_mask_email = v;
                    }
                    if let Some(v) = bool_arg(&args, "usage_auto_scan_sessions") {
                        s.usage_auto_scan_sessions = v;
                    }
                    if let Some(v) = u64_arg(&args, "usage_refresh_interval_secs") {
                        s.usage_refresh_interval_secs = if v == 0 { 0 } else { v.clamp(10, 3600) };
                    }
                });
                let s = app.settings_snapshot();
                if touched_proxy {
                    apply_proxy_env(&s);
                }
                ok_json(super::redact_value(&serde_json::to_value(s).unwrap_or_default()))
            }
        }

        "check_app_updates" => {
            app.check_updates();
            ok_json(json!({
                "current_version": env!("CARGO_PKG_VERSION"),
                "started": true
            }))
        }

        "list_local_env" => match blocking(local_env::check_all).await {
            Ok(list) => {
                let items: Vec<Value> = list
                    .into_iter()
                    .map(|t| {
                        json!({
                            "id": t.id,
                            "name": t.name,
                            "version": t.version,
                            "latest_version": t.latest_version,
                            "source": t.source,
                            "path": t.path,
                            "error": t.error,
                            "installed_but_broken": t.installed_but_broken
                        })
                    })
                    .collect();
                ok_json(Value::Array(items))
            }
            Err(e) => err_json(500, "internal_error", e.to_string()),
        },

        // --- Providers ---
        "list_providers" => {
            if let Some(tool_raw) = str_arg(&args, "tool") {
                match parse_tool(tool_raw) {
                    Ok(tool) => {
                        let items: Vec<Value> = app.with_store(|st| {
                            providers::list(&st.tool(tool).providers)
                                .iter()
                                .map(provider_summary_json)
                                .collect()
                        });
                        ok_json(json!({ "tool": tool.key(), "providers": items }))
                    }
                    Err(e) => err_json(400, "validation_error", e),
                }
            } else {
                let mut map = Map::new();
                app.with_store(|st| {
                    for tool in ToolId::ALL {
                        let items: Vec<Value> = providers::list(&st.tool(tool).providers)
                            .iter()
                            .map(provider_summary_json)
                            .collect();
                        map.insert(tool.key().to_owned(), Value::Array(items));
                    }
                });
                ok_json(json!({ "providers_by_tool": map }))
            }
        }

        "apply_provider" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let target = app.with_store(|st| find_provider(&st.tool(tool).providers, &args));
            match target {
                Ok(p) => {
                    if dry_run {
                        dry_run_json(
                            "apply_provider",
                            false,
                            !p.is_applied,
                            json!({ "tool": tool.key(), "provider": provider_summary_json(&p) }),
                        )
                    } else {
                        app.apply_provider(tool, &p.id);
                        ok_json(json!({ "tool": tool.key(), "applied": p.name, "provider_id": p.id }))
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        "create_provider" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let Some(name) = str_arg(&args, "name") else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 name 缺失".into());
                return;
            };
            let category = str_arg(&args, "category").unwrap_or("custom").to_owned();
            let settings_val = args
                .get("settings")
                .cloned()
                .unwrap_or_else(|| providers::default_settings_for(tool));
            let notes = str_arg(&args, "notes").map(str::to_owned);
            let apply_now = bool_arg(&args, "apply").unwrap_or(false);
            if dry_run {
                dry_run_json(
                    "create_provider",
                    false,
                    true,
                    json!({ "tool": tool.key(), "name": name, "category": category, "apply": apply_now }),
                )
            } else {
                let mut created_rec = None;
                app.mutate_store(|st| {
                    let sec = st.tool_mut(tool);
                    let mut rec = providers::create(&mut sec.providers, name, &category);
                    rec.settings_config = settings_val.to_string();
                    rec.notes = notes.clone();
                    if let Some(slot) = sec.providers.iter_mut().find(|p| p.id == rec.id) {
                        slot.settings_config = rec.settings_config.clone();
                        slot.notes = rec.notes.clone();
                    }
                    created_rec = Some(rec);
                });
                let rec = created_rec.unwrap();
                if apply_now {
                    app.apply_provider(tool, &rec.id);
                }
                ok_json(json!({ "tool": tool.key(), "provider": provider_summary_json(&rec) }))
            }
        }

        "update_provider" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let target = app.with_store(|st| find_provider(&st.tool(tool).providers, &args));
            match target {
                Ok(p) => {
                    let new_name = str_arg(&args, "new_name").map(str::to_owned);
                    let category = str_arg(&args, "category").map(str::to_owned);
                    let notes = args.get("notes").and_then(Value::as_str).map(str::to_owned);
                    let is_disabled = bool_arg(&args, "is_disabled");
                    let settings_val = args.get("settings").cloned();
                    if dry_run {
                        dry_run_json(
                            "update_provider",
                            false,
                            true,
                            json!({ "tool": tool.key(), "provider_id": p.id, "name": p.name, "is_disabled": is_disabled }),
                        )
                    } else {
                        let pid = p.id.clone();
                        let mut updated_out = None;
                        app.mutate_store(|st| {
                            updated_out = providers::update(&mut st.tool_mut(tool).providers, &pid, |rec| {
                                if let Some(n) = &new_name {
                                    rec.name = n.clone();
                                }
                                if let Some(c) = &category {
                                    rec.category = c.clone();
                                }
                                if let Some(no) = &notes {
                                    rec.notes = if no.is_empty() { None } else { Some(no.clone()) };
                                }
                                if let Some(d) = is_disabled {
                                    rec.is_disabled = d;
                                }
                                if let Some(sv) = &settings_val {
                                    rec.settings_config = sv.to_string();
                                }
                            });
                        });
                        match updated_out {
                            Some(u) => {
                                if u.is_applied {
                                    app.apply_provider(tool, &u.id);
                                }
                                ok_json(json!({ "tool": tool.key(), "provider": provider_summary_json(&u) }))
                            }
                            None => err_json(404, "not_found", "供应商不存在"),
                        }
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        "delete_provider" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let target = app.with_store(|st| find_provider(&st.tool(tool).providers, &args));
            match target {
                Ok(p) => {
                    if dry_run {
                        dry_run_json(
                            "delete_provider",
                            true,
                            true,
                            json!({ "tool": tool.key(), "provider_id": p.id, "name": p.name }),
                        )
                    } else {
                        let pid = p.id.clone();
                        let mut removed = false;
                        app.mutate_store(|st| {
                            removed = providers::delete(&mut st.tool_mut(tool).providers, &pid);
                        });
                        ok_json(json!({ "tool": tool.key(), "deleted": removed, "provider_id": pid }))
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        "test_provider" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let target = app.with_store(|st| find_provider(&st.tool(tool).providers, &args));
            match target {
                Ok(p) => {
                    let settings = p.settings();
                    match blocking(move || api_hub::test_connectivity(&settings)).await {
                        Ok(res) => ok_json(json!({
                            "tool": tool.key(),
                            "provider_id": p.id,
                            "name": p.name,
                            "ok": res.ok,
                            "latency_ms": res.latency_ms,
                            "status": res.status,
                            "models_count": res.models_count,
                            "message": res.message
                        })),
                        Err(e) => err_json(500, "internal_error", e.to_string()),
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        // --- Prompts ---
        "list_prompts" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let list = app.with_store(|st| prompt::list(&st.tool(tool).prompts));
            ok_json(json!({ "tool": tool.key(), "prompts": list }))
        }

        "apply_prompt" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            if bool_arg(&args, "unapply").unwrap_or(false) {
                if dry_run {
                    dry_run_json("apply_prompt", false, true, json!({ "tool": tool.key(), "unapply": true }))
                } else {
                    let applied_ids: Vec<String> = app.with_store(|st| {
                        st.tool(tool)
                            .prompts
                            .iter()
                            .filter(|p| p.is_applied)
                            .map(|p| p.id.clone())
                            .collect()
                    });
                    for pid in applied_ids {
                        app.unapply_prompt(tool, &pid);
                    }
                    ok_json(json!({ "tool": tool.key(), "applied": Value::Null }))
                }
            } else {
                let target = app.with_store(|st| find_prompt(&st.tool(tool).prompts, &args));
                match target {
                    Ok(p) => {
                        if dry_run {
                            dry_run_json("apply_prompt", false, !p.is_applied, json!({ "tool": tool.key(), "prompt_id": p.id, "name": p.name }))
                        } else {
                            let pid = p.id.clone();
                            app.activate_prompt(tool, &pid);
                            ok_json(json!({ "tool": tool.key(), "applied_prompt_id": pid, "name": p.name }))
                        }
                    }
                    Err(e) => err_json(404, "not_found", e),
                }
            }
        }

        "save_prompt" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let Some(name) = str_arg(&args, "name") else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 name 缺失".into());
                return;
            };
            let content = args.get("content").and_then(Value::as_str).unwrap_or("").to_owned();
            let prompt_id = str_arg(&args, "prompt_id").map(str::to_owned);
            if dry_run {
                dry_run_json(
                    "save_prompt",
                    false,
                    true,
                    json!({ "tool": tool.key(), "prompt_id": prompt_id, "name": name, "content_len": content.len() }),
                )
            } else {
                let mut saved = None;
                app.mutate_store(|st| {
                    let list = &mut st.tool_mut(tool).prompts;
                    if let Some(id) = &prompt_id {
                        saved = prompt::update(list, id, |rec| {
                            rec.name = name.to_owned();
                            rec.content = content.clone();
                        });
                    } else {
                        saved = Some(prompt::create(list, name, &content));
                    }
                });
                match saved {
                    Some(rec) => {
                        if prompt_id.is_some() && rec.is_applied {
                            app.activate_prompt(tool, &rec.id);
                        }
                        ok_json(json!({ "tool": tool.key(), "prompt": rec }))
                    }
                    None => err_json(404, "not_found", "指定的 prompt_id 不存在"),
                }
            }
        }

        "delete_prompt" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let target = app.with_store(|st| find_prompt(&st.tool(tool).prompts, &args));
            match target {
                Ok(p) => {
                    if dry_run {
                        dry_run_json("delete_prompt", true, true, json!({ "tool": tool.key(), "prompt_id": p.id, "name": p.name }))
                    } else {
                        let pid = p.id.clone();
                        let mut removed = false;
                        app.mutate_store(|st| {
                            removed = prompt::delete(&mut st.tool_mut(tool).prompts, &pid);
                        });
                        ok_json(json!({ "tool": tool.key(), "deleted": removed, "prompt_id": pid }))
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        // --- MCP ---
        "list_mcp_servers" => {
            let servers = app.with_store(|st| mcp::list(&st.mcp));
            ok_json(json!({ "servers": super::redact_value(&serde_json::to_value(servers).unwrap_or_default()) }))
        }

        "save_mcp_server" => {
            let Some(name) = str_arg(&args, "name") else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 name 缺失".into());
                return;
            };
            let stype = match str_arg(&args, "server_type").unwrap_or("stdio").to_ascii_lowercase().as_str() {
                "sse" => McpServerType::Sse,
                "http" => McpServerType::Http,
                _ => McpServerType::Stdio,
            };
            let config = args.get("config").cloned().unwrap_or_else(|| json!({}));
            let enabled = bool_arg(&args, "enabled").unwrap_or(true);
            let server_id = str_arg(&args, "server_id").map(str::to_owned);
            let tools_opt: Option<Vec<String>> = args
                .get("tools")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect());
            if dry_run {
                dry_run_json(
                    "save_mcp_server",
                    false,
                    true,
                    json!({ "server_id": server_id, "name": name, "server_type": stype.as_str(), "enabled": enabled }),
                )
            } else {
                let paths = app.paths();
                let mut saved = None;
                app.mutate_store(|st| {
                    let mut srv = server_id
                        .as_deref()
                        .and_then(|id| mcp::get(&st.mcp, id).cloned())
                        .unwrap_or_else(|| McpServer::new(name, stype, config.clone()));
                    srv.name = name.to_owned();
                    srv.server_type = stype;
                    srv.server_config = config.clone();
                    srv.management_enabled = enabled;
                    if let Some(ts) = &tools_opt {
                        srv.enabled_tools = ts.clone();
                    }
                    mcp::upsert(&mut st.mcp, srv.clone());
                    let _ = mcp::sync_all_enabled(&paths, &mut st.mcp);
                    saved = Some(srv);
                });
                ok_json(json!({ "server": super::redact_value(&serde_json::to_value(saved).unwrap_or_default()) }))
            }
        }

        "toggle_mcp_server" => {
            let target = app.with_store(|st| find_mcp(&st.mcp.servers, &args));
            match target {
                Ok(srv) => {
                    if let Some(tool_raw) = str_arg(&args, "tool") {
                        match parse_tool(tool_raw) {
                            Ok(tool) => {
                                if dry_run {
                                    dry_run_json("toggle_mcp_server", false, true, json!({ "server_id": srv.id, "name": srv.name, "tool": tool.key() }))
                                } else {
                                    app.toggle_mcp_tool(&srv.id, tool);
                                    ok_json(json!({ "server_id": srv.id, "tool": tool.key() }))
                                }
                            }
                            Err(e) => err_json(400, "validation_error", e),
                        }
                    } else {
                        let next_enabled = bool_arg(&args, "enabled").unwrap_or(!srv.management_enabled);
                        if dry_run {
                            dry_run_json("toggle_mcp_server", false, next_enabled != srv.management_enabled, json!({ "server_id": srv.id, "name": srv.name, "enabled": next_enabled }))
                        } else {
                            app.toggle_mcp_management(&srv.id, next_enabled);
                            ok_json(json!({ "server_id": srv.id, "enabled": next_enabled }))
                        }
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        "delete_mcp_server" => {
            let target = app.with_store(|st| find_mcp(&st.mcp.servers, &args));
            match target {
                Ok(srv) => {
                    if dry_run {
                        dry_run_json("delete_mcp_server", true, true, json!({ "server_id": srv.id, "name": srv.name }))
                    } else {
                        app.delete_mcp_server(&srv.id);
                        ok_json(json!({ "deleted": true, "server_id": srv.id, "name": srv.name }))
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        // --- Skills ---
        "list_skills" => {
            let q = str_arg(&args, "query").map(|s| s.to_ascii_lowercase());
            let items: Vec<skills::Skill> = app.with_store(|st| {
                skills::list(&st.skills)
                    .into_iter()
                    .filter(|sk| {
                        let Some(ref query) = q else { return true };
                        sk.name.to_ascii_lowercase().contains(query)
                            || sk
                                .description
                                .as_deref()
                                .is_some_and(|d| d.to_ascii_lowercase().contains(query))
                            || sk.tags.iter().any(|t| t.to_ascii_lowercase().contains(query))
                    })
                    .collect()
            });
            ok_json(json!({ "skills": items }))
        }

        "sync_skills" => {
            let import_existing = bool_arg(&args, "import_existing").unwrap_or(false);
            if dry_run {
                dry_run_json(
                    "sync_skills",
                    false,
                    true,
                    json!({
                        "action": if import_existing { "import_existing_skills" } else { "scan_and_sync_skills" },
                        "import_existing": import_existing
                    }),
                )
            } else {
                if import_existing {
                    app.import_existing_skills();
                } else {
                    app.scan_and_sync_skills();
                }
                for _ in 0..120 {
                    if !app.skills_busy.get_untracked() {
                        break;
                    }
                    let _ = blocking(|| std::thread::sleep(std::time::Duration::from_millis(25))).await;
                }
                let count = app.with_store(|st| st.skills.skills.len());
                ok_json(json!({ "started": true, "import_existing": import_existing, "skill_count": count }))
            }
        }

        "toggle_skill_tool" => {
            let target = app.with_store(|st| find_skill(&st.skills.skills, &args));
            match target {
                Ok(sk) => {
                    if let Some(tool_raw) = str_arg(&args, "tool") {
                        match parse_tool(tool_raw) {
                            Ok(tool) => {
                                if dry_run {
                                    dry_run_json("toggle_skill_tool", false, true, json!({ "skill_id": sk.id, "name": sk.name, "tool": tool.key() }))
                                } else {
                                    app.toggle_skill_tool(&sk.id, tool);
                                    ok_json(json!({ "skill_id": sk.id, "tool": tool.key() }))
                                }
                            }
                            Err(e) => err_json(400, "validation_error", e),
                        }
                    } else {
                        let next_enabled = bool_arg(&args, "enabled").unwrap_or(!sk.management_enabled);
                        if dry_run {
                            dry_run_json("toggle_skill_tool", false, next_enabled != sk.management_enabled, json!({ "skill_id": sk.id, "name": sk.name, "enabled": next_enabled }))
                        } else {
                            app.toggle_skill_management(&sk.id, next_enabled);
                            ok_json(json!({ "skill_id": sk.id, "enabled": next_enabled }))
                        }
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        "install_skill_git" => {
            let Some(git_url) = str_arg(&args, "git_url").map(str::to_owned) else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 git_url 缺失".into());
                return;
            };
            if dry_run {
                dry_run_json("install_skill_git", false, true, json!({ "git_url": git_url }))
            } else {
                let paths = app.paths();
                let mut skills_store = app.with_store(|st| st.skills.clone());
                match blocking(move || {
                    let installed = skill_git::install(&mut skills_store, &paths, &git_url, None)?;
                    Ok::<_, String>((installed, skills_store))
                })
                .await
                {
                    Ok(Ok((installed_name, updated_skills))) => {
                        app.mutate_store(|st| st.skills = updated_skills);
                        ok_json(json!({ "installed": installed_name }))
                    }
                    Ok(Err(e)) => err_json(400, "install_failed", e),
                    Err(e) => err_json(500, "internal_error", e.to_string()),
                }
            }
        }

        "delete_skill" => {
            let target = app.with_store(|st| find_skill(&st.skills.skills, &args));
            match target {
                Ok(sk) => {
                    if dry_run {
                        dry_run_json("delete_skill", true, true, json!({ "skill_id": sk.id, "name": sk.name }))
                    } else {
                        app.delete_skill(&sk.id);
                        ok_json(json!({ "deleted": true, "skill_id": sk.id, "name": sk.name }))
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        // --- Gateway ---
        "get_gateway_status" => {
            let status = app.gw_status.get_untracked();
            let settings = app.gw_settings.get_untracked();
            let takeovers = app.gw_takeovers.get_untracked();
            ok_json(json!({
                "status": status,
                "settings": super::redact_value(&serde_json::to_value(settings).unwrap_or_default()),
                "takeovers": takeovers
            }))
        }

        "set_gateway_state" => {
            let running_arg = bool_arg(&args, "running");
            let port_arg = u64_arg(&args, "port").map(|p| p.clamp(1024, 65535) as u16);
            let failover_arg = bool_arg(&args, "failover_enabled");
            let retryable_arg = args
                .get("retryable_status_codes")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_owned());
            let req_log_arg = bool_arg(&args, "request_log_enabled");
            let priorities_arg = args.get("failover_priorities").and_then(Value::as_object).cloned();
            if dry_run {
                dry_run_json(
                    "set_gateway_state",
                    false,
                    true,
                    json!({
                        "running": running_arg,
                        "port": port_arg,
                        "failover_enabled": failover_arg,
                        "retryable_status_codes": retryable_arg,
                        "request_log_enabled": req_log_arg,
                        "failover_priorities": priorities_arg
                    }),
                )
            } else {
                if port_arg.is_some()
                    || failover_arg.is_some()
                    || retryable_arg.is_some()
                    || req_log_arg.is_some()
                    || priorities_arg.is_some()
                {
                    let mut next = app.gw_settings.get_untracked();
                    if let Some(p) = port_arg {
                        next.port = p;
                    }
                    if let Some(f) = failover_arg {
                        next.failover_enabled = f;
                    }
                    if let Some(r) = retryable_arg {
                        next.retryable_status_codes = r;
                    }
                    if let Some(rl) = req_log_arg {
                        next.request_log_enabled = rl;
                    }
                    if let Some(pmap) = priorities_arg {
                        for (k, v) in pmap {
                            if let Some(arr) = v.as_array() {
                                let ids: Vec<String> = arr
                                    .iter()
                                    .filter_map(|x| x.as_str().map(str::to_owned))
                                    .collect();
                                let norm_key = match k.to_ascii_lowercase().as_str() {
                                    "claude" | "claude_code" => "claude_code".to_owned(),
                                    "codex" => "codex".to_owned(),
                                    other => other.to_owned(),
                                };
                                next.failover_priorities.insert(norm_key, ids);
                            }
                        }
                    }
                    app.save_gateway_settings(next);
                }
                if let Some(run) = running_arg {
                    if run {
                        app.start_gateway();
                        // Wait briefly for the background start task to finish so immediate
                        // callers (and subsequent `get_gateway_status`) observe live state.
                        for _ in 0..120 {
                            if !app.gw_busy.get_untracked()
                                && app.gw_status.with_untracked(|s| s.as_ref().is_some_and(|x| x.running))
                            {
                                break;
                            }
                            if !app.gw_busy.get_untracked() {
                                break;
                            }
                            let _ = blocking(|| std::thread::sleep(std::time::Duration::from_millis(25))).await;
                        }
                    } else {
                        app.stop_gateway();
                    }
                }
                let status = app.gw_status.get_untracked();
                ok_json(json!({
                    "running": status.as_ref().is_some_and(|s| s.running),
                    "port": port_arg.or_else(|| status.as_ref().map(|s| s.port)),
                    "failover_enabled": failover_arg,
                    "status": status
                }))
            }
        }

        "set_gateway_primary" => {
            let cli = match str_arg(&args, "cli").unwrap_or("").to_ascii_lowercase().as_str() {
                "claude" | "claude_code" => GatewayCliKey::Claude,
                "codex" => GatewayCliKey::Codex,
                other => {
                    respond(req.id, false, 400, "validation_error".into(), format!("未知 cli: {other}（支持 claude / codex）"));
                    return;
                }
            };
            let Some(pid) = str_arg(&args, "provider_id").map(str::to_owned) else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 provider_id 缺失".into());
                return;
            };
            if dry_run {
                dry_run_json("set_gateway_primary", false, true, json!({ "cli": format!("{cli:?}"), "provider_id": pid }))
            } else {
                app.set_gateway_primary_provider(cli, &pid);
                ok_json(json!({ "cli": format!("{cli:?}"), "provider_id": pid }))
            }
        }

        "set_cli_takeover" => {
            let cli = match str_arg(&args, "cli").unwrap_or("").to_ascii_lowercase().as_str() {
                "claude" | "claude_code" => GatewayCliKey::Claude,
                "codex" => GatewayCliKey::Codex,
                other => {
                    respond(req.id, false, 400, "validation_error".into(), format!("未知 cli: {other}（支持 claude / codex）"));
                    return;
                }
            };
            let Some(enabled) = bool_arg(&args, "enabled") else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 enabled 缺失".into());
                return;
            };
            if dry_run {
                dry_run_json("set_cli_takeover", true, true, json!({ "cli": format!("{cli:?}"), "enabled": enabled }))
            } else {
                if enabled {
                    app.engage_cli_takeover(cli);
                    for _ in 0..80 {
                        let done = app.gw_takeovers.with_untracked(|ts| {
                            ts.iter().any(|t| t.cli_key == cli && t.enabled)
                        });
                        if done {
                            break;
                        }
                        let _ = blocking(|| std::thread::sleep(std::time::Duration::from_millis(25))).await;
                    }
                } else {
                    app.restore_cli_takeover(cli);
                    let _ = blocking(|| std::thread::sleep(std::time::Duration::from_millis(50))).await;
                }
                let takeovers = app.gw_takeovers.get_untracked();
                ok_json(json!({ "cli": format!("{cli:?}"), "enabled": enabled, "takeovers": takeovers }))
            }
        }

        "list_gateway_requests" => {
            let limit = u64_arg(&args, "limit").unwrap_or(50).clamp(1, 200) as usize;
            let paths = app.paths();
            match blocking(move || RequestLogStore::list(&paths, limit, 0)).await {
                Ok(Ok(rows)) => ok_json(json!({ "requests": rows })),
                Ok(Err(e)) => err_json(500, "db_error", e),
                Err(e) => err_json(500, "internal_error", e.to_string()),
            }
        }

        // --- Antigravity ---
        "list_antigravity_accounts" => {
            let paths = app.paths();
            let st_opt = app.ag_store.get_untracked();
            let st = match st_opt {
                Some(s) => s,
                None => match blocking(move || antigravity::load_store(&paths.app_data)).await {
                    Ok(s) => s,
                    Err(e) => {
                        respond(req.id, false, 500, "internal_error".into(), e.to_string());
                        return;
                    }
                },
            };
            let accounts: Vec<Value> = st
                .accounts
                .iter()
                .map(|a| {
                    json!({
                        "id": a.id,
                        "email": a.email,
                        "custom_label": a.custom_label,
                        "disabled": a.disabled,
                        "last_used": a.last_used,
                        "quota": a.quota
                    })
                })
                .collect();
            ok_json(json!({
                "active_account_id": st.active_account_id,
                "current_classic_account_id": st.current_classic_account_id,
                "current_ide_account_id": st.current_ide_account_id,
                "current_agy_account_id": st.current_agy_account_id,
                "accounts": accounts
            }))
        }

        "refresh_antigravity_quotas" => {
            let account_id = str_arg(&args, "account_id").map(str::to_owned);
            if dry_run {
                dry_run_json("refresh_antigravity_quotas", false, true, json!({ "account_id": account_id }))
            } else {
                if let Some(id) = account_id {
                    app.refresh_antigravity_account(id);
                } else {
                    app.refresh_all_antigravity();
                }
                ok_json(json!({ "started": true }))
            }
        }

        "switch_antigravity_account" => {
            let target_client: &'static str = match str_arg(&args, "target").unwrap_or("").to_ascii_lowercase().as_str() {
                "classic" | "app" => "classic",
                "ide" => "ide",
                "agy" | "cli" => "agy",
                other => {
                    respond(req.id, false, 400, "validation_error".into(), format!("未知 target: {other}（支持 classic / ide / agy）"));
                    return;
                }
            };
            let paths = app.paths();
            let st = match app.ag_store.get_untracked() {
                Some(s) => s,
                None => match blocking(move || antigravity::load_store(&paths.app_data)).await {
                    Ok(s) => s,
                    Err(e) => {
                        respond(req.id, false, 500, "internal_error".into(), e.to_string());
                        return;
                    }
                },
            };
            match find_ag_account(&st, &args) {
                Ok(acc) => {
                    if dry_run {
                        dry_run_json("switch_antigravity_account", false, true, json!({ "account_id": acc.id, "email": acc.email, "target": target_client }))
                    } else {
                        app.switch_antigravity_target(acc.id.clone(), target_client);
                        ok_json(json!({ "account_id": acc.id, "email": acc.email, "target": target_client }))
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        "toggle_antigravity_account" => {
            let paths = app.paths();
            let st = match app.ag_store.get_untracked() {
                Some(s) => s,
                None => match blocking(move || antigravity::load_store(&paths.app_data)).await {
                    Ok(s) => s,
                    Err(e) => {
                        respond(req.id, false, 500, "internal_error".into(), e.to_string());
                        return;
                    }
                },
            };
            match find_ag_account(&st, &args) {
                Ok(acc) => {
                    if dry_run {
                        dry_run_json("toggle_antigravity_account", false, true, json!({ "account_id": acc.id, "email": acc.email, "next_disabled": !acc.disabled }))
                    } else {
                        let aid = acc.id.clone();
                        let next_disabled = !acc.disabled;
                        let save_paths = app.paths();
                        match blocking(move || -> Result<antigravity::AntigravityStore, String> {
                            let mut st = antigravity::load_store(&save_paths.app_data);
                            if let Some(a) = st.get_account_mut(&aid) {
                                a.disabled = !a.disabled;
                            }
                            antigravity::save_store(&save_paths.app_data, &st)?;
                            Ok(st)
                        })
                        .await
                        {
                            Ok(Ok(updated)) => {
                                app.ag_store.set(Some(updated));
                                ok_json(json!({ "account_id": acc.id, "email": acc.email, "disabled": next_disabled }))
                            }
                            Ok(Err(e)) => err_json(500, "internal_error", e),
                            Err(e) => err_json(500, "internal_error", e.to_string()),
                        }
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        "update_antigravity_account" => {
            let Some(raw_label) = args.get("custom_label").and_then(Value::as_str) else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 custom_label 缺失".into());
                return;
            };
            let trimmed_label = raw_label.trim().to_owned();
            let paths = app.paths();
            let st = match app.ag_store.get_untracked() {
                Some(s) => s,
                None => match blocking(move || antigravity::load_store(&paths.app_data)).await {
                    Ok(s) => s,
                    Err(e) => {
                        respond(req.id, false, 500, "internal_error".into(), e.to_string());
                        return;
                    }
                },
            };
            match find_ag_account(&st, &args) {
                Ok(acc) => {
                    if dry_run {
                        dry_run_json("update_antigravity_account", false, true, json!({ "account_id": acc.id, "email": acc.email, "custom_label": trimmed_label }))
                    } else {
                        let aid = acc.id.clone();
                        let save_label = trimmed_label.clone();
                        let save_paths = app.paths();
                        match blocking(move || -> Result<antigravity::AntigravityStore, String> {
                            let mut st = antigravity::load_store(&save_paths.app_data);
                            if let Some(a) = st.get_account_mut(&aid) {
                                a.custom_label = if save_label.is_empty() { None } else { Some(save_label) };
                            }
                            antigravity::save_store(&save_paths.app_data, &st)?;
                            Ok(st)
                        })
                        .await
                        {
                            Ok(Ok(updated)) => {
                                app.ag_store.set(Some(updated));
                                ok_json(json!({ "account_id": acc.id, "email": acc.email, "custom_label": trimmed_label }))
                            }
                            Ok(Err(e)) => err_json(500, "internal_error", e),
                            Err(e) => err_json(500, "internal_error", e.to_string()),
                        }
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        "delete_antigravity_account" => {
            let paths = app.paths();
            let st = match app.ag_store.get_untracked() {
                Some(s) => s,
                None => match blocking(move || antigravity::load_store(&paths.app_data)).await {
                    Ok(s) => s,
                    Err(e) => {
                        respond(req.id, false, 500, "internal_error".into(), e.to_string());
                        return;
                    }
                },
            };
            match find_ag_account(&st, &args) {
                Ok(acc) => {
                    if dry_run {
                        dry_run_json("delete_antigravity_account", true, true, json!({ "account_id": acc.id, "email": acc.email }))
                    } else {
                        let aid = acc.id.clone();
                        let save_paths = app.paths();
                        match blocking(move || -> Result<antigravity::AntigravityStore, String> {
                            let mut st = antigravity::load_store(&save_paths.app_data);
                            st.remove_account(&aid);
                            antigravity::save_store(&save_paths.app_data, &st)?;
                            Ok(st)
                        })
                        .await
                        {
                            Ok(Ok(updated)) => {
                                app.ag_store.set(Some(updated));
                                ok_json(json!({ "deleted": true, "account_id": acc.id, "email": acc.email }))
                            }
                            Ok(Err(e)) => err_json(500, "internal_error", e),
                            Err(e) => err_json(500, "internal_error", e.to_string()),
                        }
                    }
                }
                Err(e) => err_json(404, "not_found", e),
            }
        }

        "set_antigravity_cli_lock" => {
            let Some(enabled) = bool_arg(&args, "enabled") else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 enabled 缺失".into());
                return;
            };
            let current = app.with_settings(|s| s.antigravity_lock_cli);
            if dry_run {
                dry_run_json("set_antigravity_cli_lock", false, current != enabled, json!({ "current": current, "enabled": enabled }))
            } else {
                if current != enabled {
                    app.toggle_antigravity_cli_lock();
                }
                let after = app.with_settings(|s| s.antigravity_lock_cli);
                ok_json(json!({ "enabled": after }))
            }
        }

        // --- Usage Analytics ---
        "get_usage_summary" => {
            let (start_ts, end_ts) = parse_usage_range(str_arg(&args, "range")).timestamps();
            let app_type = str_arg(&args, "app_type").map(str::to_owned);
            let paths = app.paths();
            match blocking(move || {
                let db = UsageDb::open(&paths)?;
                db.get_usage_summary_scoped(start_ts, end_ts, app_type.as_deref(), None, None, None)
            })
            .await
            {
                Ok(Ok(summary)) => ok_json(serde_json::to_value(summary).unwrap_or_default()),
                Ok(Err(e)) => err_json(500, "db_error", e),
                Err(e) => err_json(500, "internal_error", e.to_string()),
            }
        }

        "get_usage_breakdown" => {
            let group_by = str_arg(&args, "group_by").unwrap_or("model").to_ascii_lowercase();
            let (start_ts, end_ts) = parse_usage_range(str_arg(&args, "range")).timestamps();
            let paths = app.paths();
            match blocking(move || {
                let db = UsageDb::open(&paths)?;
                if group_by == "provider" {
                    let rows = db.get_provider_stats_scoped(start_ts, end_ts, None, None, None, None)?;
                    Ok::<_, String>(json!({ "group_by": "provider", "items": rows }))
                } else {
                    let rows = db.get_model_stats_scoped(start_ts, end_ts, None, None, None, None)?;
                    Ok::<_, String>(json!({ "group_by": "model", "items": rows }))
                }
            })
            .await
            {
                Ok(Ok(val)) => ok_json(val),
                Ok(Err(e)) => err_json(500, "db_error", e),
                Err(e) => err_json(500, "internal_error", e.to_string()),
            }
        }

        "list_usage_logs" => {
            let (start_ts, end_ts) = parse_usage_range(str_arg(&args, "range")).timestamps();
            let page = u64_arg(&args, "page").unwrap_or(0) as u32;
            let page_size = u64_arg(&args, "page_size").unwrap_or(20).clamp(1, 100) as u32;
            let paths = app.paths();
            match blocking(move || {
                let db = UsageDb::open(&paths)?;
                let filters = LogFilters {
                    start_date: start_ts,
                    end_date: end_ts,
                    ..LogFilters::default()
                };
                db.get_request_logs(&filters, page, page_size)
            })
            .await
            {
                Ok(Ok(logs)) => ok_json(serde_json::to_value(logs).unwrap_or_default()),
                Ok(Err(e)) => err_json(500, "db_error", e),
                Err(e) => err_json(500, "internal_error", e.to_string()),
            }
        }

        "sync_usage_sessions" => {
            if dry_run {
                dry_run_json("sync_usage_sessions", false, true, json!({ "action": "sync_usage_sessions" }))
            } else {
                app.sync_usage_sessions();
                ok_json(json!({ "started": true }))
            }
        }

        // --- Sessions ---
        "list_sessions" => {
            let scope = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_session_scope) {
                Ok(s) => s,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let limit = u64_arg(&args, "limit").unwrap_or(30).clamp(1, 200) as usize;
            let paths = app.paths();
            match blocking(move || match scope {
                SessionScope::Tool(tool) => session::scan_sessions(&paths, tool, limit),
                SessionScope::Antigravity => antigravity::scan_antigravity_sessions(&paths.home, limit)
                    .into_iter()
                    .map(session::SessionMeta::from)
                    .collect(),
            })
            .await
            {
                Ok(list) => ok_json(json!({ "sessions": list })),
                Err(e) => err_json(500, "internal_error", e.to_string()),
            }
        }

        "search_sessions" => {
            let Some(query) = str_arg(&args, "query").map(str::to_owned) else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 query 缺失".into());
                return;
            };
            let limit = u64_arg(&args, "limit").unwrap_or(20).clamp(1, 100) as usize;
            let scopes = match str_arg(&args, "tool") {
                Some(t) => match parse_session_scope(t) {
                    Ok(sc) => Some(sc.search_scopes()),
                    Err(e) => {
                        respond(req.id, false, 400, "validation_error".into(), e);
                        return;
                    }
                },
                None => None,
            };
            let paths = app.paths();
            match blocking(move || {
                session_search::search_sessions_content(&paths, scopes.as_deref(), &query, limit)
            })
            .await
            {
                Ok(Ok(hits)) => ok_json(json!({ "hits": hits })),
                Ok(Err(e)) => err_json(500, "search_error", e),
                Err(e) => err_json(500, "internal_error", e.to_string()),
            }
        }

        "get_session_messages" => {
            let scope = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_session_scope) {
                Ok(s) => s,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let Some(sid) = str_arg(&args, "session_id").map(str::to_owned) else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 session_id 缺失".into());
                return;
            };
            let max_msgs = u64_arg(&args, "max_messages").unwrap_or(40).clamp(1, 200) as usize;
            let paths = app.paths();
            match blocking(move || {
                let list = match scope {
                    SessionScope::Tool(tool) => session::scan_all_sessions(&paths, tool),
                    SessionScope::Antigravity => {
                        antigravity::scan_antigravity_sessions(&paths.home, usize::MAX)
                            .into_iter()
                            .map(session::SessionMeta::from)
                            .collect()
                    }
                };
                let Some(meta) = list.into_iter().find(|m| m.session_id == sid) else {
                    return Err(format!("未找到 session_id={sid}"));
                };
                let mut msgs = session::load_messages(&paths, &meta)?;
                if msgs.len() > max_msgs {
                    msgs.truncate(max_msgs);
                }
                Ok::<_, String>((meta, msgs))
            })
            .await
            {
                Ok(Ok((meta, msgs))) => ok_json(json!({ "session": meta, "messages": msgs })),
                Ok(Err(e)) => err_json(404, "not_found", e),
                Err(e) => err_json(500, "internal_error", e.to_string()),
            }
        }

        "delete_sessions" => {
            let scope = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_session_scope) {
                Ok(s) => s,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let ids: Vec<String> = args
                .get("session_ids")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let older_than_days = u64_arg(&args, "older_than_days");
            if ids.is_empty() && older_than_days.is_none() {
                respond(
                    req.id,
                    false,
                    400,
                    "validation_error".into(),
                    "请至少提供 session_ids 或 older_than_days".into(),
                );
                return;
            }
            let paths = app.paths();
            match blocking(move || {
                let all = match scope {
                    SessionScope::Tool(tool) => session::scan_all_sessions(&paths, tool),
                    SessionScope::Antigravity => {
                        antigravity::scan_antigravity_sessions(&paths.home, usize::MAX)
                            .into_iter()
                            .map(session::SessionMeta::from)
                            .collect()
                    }
                };
                let targets: Vec<session::SessionMeta> = if !ids.is_empty() {
                    all.into_iter()
                        .filter(|m| ids.iter().any(|id| id == &m.session_id))
                        .collect()
                } else {
                    let days = older_than_days.unwrap_or(30) as u32;
                    session::filter_stale_sessions(&all, days, chrono::Utc::now().timestamp_millis())
                };
                if dry_run {
                    let sample: Vec<String> = targets.iter().take(10).map(|m| m.session_id.clone()).collect();
                    return Ok::<_, String>(json!({
                        "dry_run": true,
                        "capability": "delete_sessions",
                        "dangerous": true,
                        "would_change": !targets.is_empty(),
                        "preview": { "count": targets.len(), "sample_ids": sample }
                    }));
                }
                let (deleted, failed) = session::delete_sessions_batch_with_paths(&paths, &targets);
                Ok::<_, String>(json!({ "deleted": deleted, "failed": failed }))
            })
            .await
            {
                Ok(Ok(val)) => {
                    if !dry_run
                        && val.get("deleted").and_then(Value::as_u64).unwrap_or(0) > 0
                    {
                        app.load_sessions(scope);
                    }
                    ok_json(val)
                }
                Ok(Err(e)) => err_json(500, "internal_error", e),
                Err(e) => err_json(500, "internal_error", e.to_string()),
            }
        }

        "export_session_markdown" => {
            let scope = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_session_scope) {
                Ok(s) => s,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let Some(sid) = str_arg(&args, "session_id").map(str::to_owned) else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 session_id 缺失".into());
                return;
            };
            let paths = app.paths();
            match blocking(move || {
                let list = match scope {
                    SessionScope::Tool(tool) => session::scan_all_sessions(&paths, tool),
                    SessionScope::Antigravity => {
                        antigravity::scan_antigravity_sessions(&paths.home, usize::MAX)
                            .into_iter()
                            .map(session::SessionMeta::from)
                            .collect()
                    }
                };
                let Some(meta) = list.into_iter().find(|m| m.session_id == sid) else {
                    return Err(format!("未找到 session_id={sid}"));
                };
                let md = session::export_session_markdown(&paths, &meta)?;
                Ok::<_, String>(json!({ "session_id": sid, "markdown": md }))
            })
            .await
            {
                Ok(Ok(val)) => ok_json(val),
                Ok(Err(e)) => err_json(404, "not_found", e),
                Err(e) => err_json(500, "internal_error", e.to_string()),
            }
        }

        // --- Tool Common Config & Runtime Files ---
        "get_tool_common_config" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let raw = app.with_store(|st| st.tool(tool).common_config.clone());
            let (value, is_json) = match serde_json::from_str::<Value>(&raw) {
                Ok(v) => (super::redact_value(&v), true),
                Err(_) => (Value::String(raw), false),
            };
            ok_json(json!({ "tool": tool.key(), "is_json": is_json, "common_config": value }))
        }

        "save_tool_common_config" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let Some(raw) = args.get("common_config").and_then(Value::as_str).map(str::to_owned) else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 common_config 缺失（字符串）".into());
                return;
            };
            let apply_current = bool_arg(&args, "apply_current").unwrap_or(false);
            if dry_run {
                dry_run_json("save_tool_common_config", false, true, json!({ "tool": tool.key(), "len": raw.len(), "apply_current": apply_current }))
            } else {
                let mut applied_id: Option<String> = None;
                app.mutate_store(|st| {
                    let sec = st.tool_mut(tool);
                    sec.common_config = raw.clone();
                    applied_id = sec.providers.iter().find(|p| p.is_applied).map(|p| p.id.clone());
                });
                if apply_current
                    && let Some(pid) = applied_id.as_deref()
                {
                    app.apply_provider(tool, pid);
                }
                ok_json(json!({ "tool": tool.key(), "saved": true, "reapplied": apply_current && applied_id.is_some() }))
            }
        }

        "list_runtime_files" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let paths = app.paths();
            let files = adapters::adapter_for(tool).runtime_files(&paths);
            let items: Vec<Value> = files
                .into_iter()
                .map(|(label, p)| {
                    let meta = std::fs::metadata(&p).ok();
                    json!({
                        "label": label,
                        "path": p.to_string_lossy(),
                        "exists": meta.is_some(),
                        "size_bytes": meta.map(|m| m.len()).unwrap_or(0)
                    })
                })
                .collect();
            ok_json(json!({ "tool": tool.key(), "files": items }))
        }

        "read_runtime_file" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let label_opt = str_arg(&args, "label").map(str::to_owned);
            let path_opt = str_arg(&args, "path").map(str::to_owned);
            if label_opt.is_none() && path_opt.is_none() {
                respond(req.id, false, 400, "validation_error".into(), "请提供 label 或 path".into());
                return;
            }
            let paths = app.paths();
            let files = adapters::adapter_for(tool).runtime_files(&paths);
            let matched = files.into_iter().find(|(lbl, p)| {
                label_opt.as_deref().is_some_and(|want| lbl.eq_ignore_ascii_case(want))
                    || path_opt.as_deref().is_some_and(|want| p.to_string_lossy().eq_ignore_ascii_case(want))
            });
            let Some((label, target_path)) = matched else {
                respond(req.id, false, 404, "not_found".into(), "指定文件不在该工具的运行时白名单内".into());
                return;
            };
            let exists = target_path.exists();
            let raw = if exists {
                match std::fs::read_to_string(&target_path) {
                    Ok(c) => c,
                    Err(e) => {
                        respond(req.id, false, 500, "io_error".into(), e.to_string());
                        return;
                    }
                }
            } else {
                String::new()
            };
            let (content, is_json) = if !raw.is_empty()
                && let Ok(v) = serde_json::from_str::<Value>(&raw)
            {
                (super::redact_value(&v), true)
            } else {
                (Value::String(raw), false)
            };
            ok_json(json!({
                "tool": tool.key(),
                "label": label,
                "path": target_path.to_string_lossy(),
                "exists": exists,
                "is_json": is_json,
                "content": content
            }))
        }

        "write_runtime_file" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let label_opt = str_arg(&args, "label").map(str::to_owned);
            let path_opt = str_arg(&args, "path").map(str::to_owned);
            if label_opt.is_none() && path_opt.is_none() {
                respond(req.id, false, 400, "validation_error".into(), "请提供 label 或 path".into());
                return;
            }
            let Some(content) = args.get("content").and_then(Value::as_str).map(str::to_owned) else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 content 缺失（字符串）".into());
                return;
            };
            let paths = app.paths();
            let files = adapters::adapter_for(tool).runtime_files(&paths);
            let matched = files.into_iter().find(|(lbl, p)| {
                label_opt.as_deref().is_some_and(|want| lbl.eq_ignore_ascii_case(want))
                    || path_opt.as_deref().is_some_and(|want| p.to_string_lossy().eq_ignore_ascii_case(want))
            });
            let Some((label, target_path)) = matched else {
                respond(req.id, false, 404, "not_found".into(), "指定文件不在该工具的运行时白名单内".into());
                return;
            };
            if dry_run {
                dry_run_json("write_runtime_file", true, true, json!({
                    "tool": tool.key(),
                    "label": label,
                    "path": target_path.to_string_lossy(),
                    "content_len": content.len()
                }))
            } else {
                if let Some(parent) = target_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                match adapters::write_atomic(&target_path, &content) {
                    Ok(()) => {
                        app.runtime_rev.update(|r| *r = r.wrapping_add(1));
                        ok_json(json!({
                            "tool": tool.key(),
                            "label": label,
                            "path": target_path.to_string_lossy(),
                            "written_bytes": content.len()
                        }))
                    }
                    Err(e) => err_json(500, "io_error", e.to_string()),
                }
            }
        }

        // --- Plugins & Extensions ---
        "list_plugins" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let paths = app.paths();
            match tool {
                ToolId::ClaudeCode => match blocking(move || plugin_manager::list_installed(PluginApp::Claude, &paths)).await {
                    Ok(Ok(list)) => ok_json(json!({ "tool": tool.key(), "plugins": list })),
                    Ok(Err(e)) => err_json(500, "plugin_error", e),
                    Err(e) => err_json(500, "internal_error", e.to_string()),
                },
                ToolId::Codex => match blocking(move || plugin_manager::list_installed(PluginApp::Codex, &paths)).await {
                    Ok(Ok(list)) => ok_json(json!({ "tool": tool.key(), "plugins": list })),
                    Ok(Err(e)) => err_json(500, "plugin_error", e),
                    Err(e) => err_json(500, "internal_error", e.to_string()),
                },
                ToolId::OpenCode => match blocking(move || opencode_addons::list_opencode_plugins(&paths)).await {
                    Ok(Ok(list)) => ok_json(json!({ "tool": tool.key(), "plugins": list })),
                    Ok(Err(e)) => err_json(500, "plugin_error", e),
                    Err(e) => err_json(500, "internal_error", e.to_string()),
                },
                ToolId::Kimi => {
                    let list = blocking(move || plugin_manager::list_kimi_plugins(&paths))
                        .await
                        .unwrap_or_default();
                    ok_json(json!({ "tool": tool.key(), "plugins": list }))
                }
                ToolId::Pi => {
                    let enabled_keys = app.with_settings(|s| s.enabled_builtin_extensions.clone());
                    let res = blocking(move || {
                        let ext_dir = pi_extensions::extensions_path(&paths);
                        let locals = pi_extensions::scan_local_extensions(&ext_dir).unwrap_or_default();
                        let builtins: Vec<Value> = pi_runtime::builtin_pi_extensions_status(&paths, &enabled_keys)
                            .into_iter()
                            .map(|b| json!({
                                "id": b.id,
                                "setting_key": b.setting_key,
                                "title": b.title_zh,
                                "enabled": b.enabled,
                                "installed": b.installed,
                                "bundled_version": b.bundled_version
                            }))
                            .collect();
                        json!({ "tool": tool.key(), "builtin": builtins, "local": locals })
                    })
                    .await;
                    match res {
                        Ok(val) => ok_json(val),
                        Err(e) => err_json(500, "internal_error", e.to_string()),
                    }
                }
                other => err_json(400, "unsupported_tool", format!("{} 暂不支持插件列表 API", other.key())),
            }
        }

        "toggle_plugin" => {
            let tool = match str_arg(&args, "tool").ok_or_else(|| "必填参数 tool 缺失".to_owned()).and_then(parse_tool) {
                Ok(t) => t,
                Err(e) => {
                    respond(req.id, false, 400, "validation_error".into(), e);
                    return;
                }
            };
            let Some(plugin_id) = str_arg(&args, "plugin_id").or_else(|| str_arg(&args, "name")).map(str::to_owned) else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 plugin_id 缺失".into());
                return;
            };
            let Some(enabled) = bool_arg(&args, "enabled") else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 enabled 缺失".into());
                return;
            };
            if dry_run {
                dry_run_json("toggle_plugin", false, true, json!({ "tool": tool.key(), "plugin_id": plugin_id, "enabled": enabled }))
            } else {
                let paths = app.paths();
                match tool {
                    ToolId::ClaudeCode => match blocking(move || plugin_manager::set_plugin_enabled(PluginApp::Claude, &paths, &plugin_id, enabled)).await {
                        Ok(Ok(out)) => ok_json(json!({ "tool": tool.key(), "enabled": enabled, "outcome": out })),
                        Ok(Err(e)) => err_json(500, "plugin_error", e),
                        Err(e) => err_json(500, "internal_error", e.to_string()),
                    },
                    ToolId::Codex => match blocking(move || plugin_manager::set_plugin_enabled(PluginApp::Codex, &paths, &plugin_id, enabled)).await {
                        Ok(Ok(out)) => ok_json(json!({ "tool": tool.key(), "enabled": enabled, "outcome": out })),
                        Ok(Err(e)) => err_json(500, "plugin_error", e),
                        Err(e) => err_json(500, "internal_error", e.to_string()),
                    },
                    ToolId::OpenCode => {
                        let pid = plugin_id.clone();
                        match blocking(move || {
                            if enabled {
                                opencode_addons::add_opencode_plugin(&paths, &pid)
                            } else {
                                opencode_addons::remove_opencode_plugin(&paths, &pid)
                            }
                        })
                        .await
                        {
                            Ok(Ok(plugins)) => {
                                app.runtime_rev.update(|r| *r = r.wrapping_add(1));
                                ok_json(json!({ "tool": tool.key(), "plugin_id": plugin_id, "enabled": enabled, "plugins": plugins }))
                            }
                            Ok(Err(e)) => err_json(500, "plugin_error", e),
                            Err(e) => err_json(500, "internal_error", e.to_string()),
                        }
                    }
                    ToolId::Pi => {
                        let pid = plugin_id.clone();
                        app.update_settings(|s| {
                            if enabled {
                                if !s.enabled_builtin_extensions.iter().any(|k| k == &pid) {
                                    s.enabled_builtin_extensions.push(pid.clone());
                                }
                                s.disabled_builtin_extensions.retain(|k| k != &pid);
                            } else {
                                s.enabled_builtin_extensions.retain(|k| k != &pid);
                                if !s.disabled_builtin_extensions.iter().any(|k| k == &pid) {
                                    s.disabled_builtin_extensions.push(pid.clone());
                                }
                            }
                        });
                        app.load_pi_extensions();
                        ok_json(json!({ "tool": tool.key(), "plugin_id": plugin_id, "enabled": enabled }))
                    }
                    other => err_json(400, "unsupported_tool", format!("{} 暂不支持插件开关 API", other.key())),
                }
            }
        }

        // --- Usage Pricing ---
        "list_model_pricing" => {
            let paths = app.paths();
            match blocking(move || {
                let db = UsageDb::open(&paths)?;
                db.get_model_pricing()
            })
            .await
            {
                Ok(Ok(items)) => ok_json(json!({ "pricing": items })),
                Ok(Err(e)) => err_json(500, "db_error", e),
                Err(e) => err_json(500, "internal_error", e.to_string()),
            }
        }

        "save_model_pricing" => {
            fn price_str(args: &Map<String, Value>, key: &str) -> Option<String> {
                match args.get(key)? {
                    Value::String(s) => {
                        let t = s.trim();
                        if t.is_empty() { None } else { Some(t.to_owned()) }
                    }
                    Value::Number(n) => Some(n.to_string()),
                    _ => None,
                }
            }
            let Some(model_id) = str_arg(&args, "model_id").map(str::to_owned) else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 model_id 缺失".into());
                return;
            };
            let Some(input_cost) = price_str(&args, "input_cost_per_million") else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 input_cost_per_million 缺失".into());
                return;
            };
            let Some(output_cost) = price_str(&args, "output_cost_per_million") else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 output_cost_per_million 缺失".into());
                return;
            };
            let display_name = str_arg(&args, "display_name").unwrap_or(&model_id).to_owned();
            let cache_read = price_str(&args, "cache_read_cost_per_million").unwrap_or_else(|| "0".to_owned());
            let cache_creation = price_str(&args, "cache_creation_cost_per_million").unwrap_or_else(|| "0".to_owned());
            let info = ModelPricingInfo {
                model_id: model_id.clone(),
                display_name,
                input_cost_per_million: input_cost,
                output_cost_per_million: output_cost,
                cache_read_cost_per_million: cache_read,
                cache_creation_cost_per_million: cache_creation,
            };
            if dry_run {
                dry_run_json("save_model_pricing", false, true, serde_json::to_value(&info).unwrap_or_default())
            } else {
                let paths = app.paths();
                let info_save = info.clone();
                match blocking(move || {
                    let db = UsageDb::open(&paths)?;
                    db.update_model_pricing(&info_save)
                })
                .await
                {
                    Ok(Ok(())) => {
                        app.load_pricing_catalog(true);
                        ok_json(json!({ "pricing": info }))
                    }
                    Ok(Err(e)) => err_json(500, "db_error", e),
                    Err(e) => err_json(500, "internal_error", e.to_string()),
                }
            }
        }

        "delete_model_pricing" => {
            let Some(model_id) = str_arg(&args, "model_id").map(str::to_owned) else {
                respond(req.id, false, 400, "validation_error".into(), "必填参数 model_id 缺失".into());
                return;
            };
            if dry_run {
                dry_run_json("delete_model_pricing", true, true, json!({ "model_id": model_id }))
            } else {
                let paths = app.paths();
                let mid = model_id.clone();
                match blocking(move || {
                    let db = UsageDb::open(&paths)?;
                    db.delete_model_pricing(&mid)
                })
                .await
                {
                    Ok(Ok(())) => {
                        app.load_pricing_catalog(true);
                        ok_json(json!({ "deleted": true, "model_id": model_id }))
                    }
                    Ok(Err(e)) => err_json(500, "db_error", e),
                    Err(e) => err_json(500, "internal_error", e.to_string()),
                }
            }
        }

        other => err_json(404, "capability_not_found", format!("未知能力: {other}")),
    };

    respond(req.id, ok, status, err_code, payload);
    app.spawn_app(async move {
        let _ = blocking(|| std::thread::sleep(std::time::Duration::from_millis(40))).await;
        app.sync_agent_api_history_counts();
    });
}
