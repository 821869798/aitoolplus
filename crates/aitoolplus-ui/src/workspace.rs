//! The root workspace view: owns all app state, routes pages, hosts modals.

use std::sync::Arc;

use aitoolplus_core::adapters::{ApplyCtx, adapter_for};
use aitoolplus_core::config::MergeStrategy;
use aitoolplus_core::paths::Paths;
use aitoolplus_core::providers::ProviderRecord;
use aitoolplus_core::settings::{AppSettings, Language as CoreLanguage};
use aitoolplus_core::store::{Store, StoreHandle};
use aitoolplus_core::tools::ToolId;
use gpui::{Context, MouseButton, Render, Window, div, prelude::*, px};

use crate::i18n::I18n;
use crate::pages::{self, Page, WorkspaceState};
use crate::text_input::TextInput;
use crate::theme::Theme;

/// Callbacks the host binary provides to persist state.
pub struct WorkspaceCallbacks {
    /// Persist app settings (language/theme/etc.).
    pub save_settings: Box<dyn Fn(&AppSettings)>,
    /// Persist the store after a mutation.
    pub save_store: Box<dyn Fn(&Store)>,
    /// Show a toast/banner message.
    pub notify: Box<dyn Fn(String)>,
    /// Notify the host that the store changed (e.g. tray menu refresh).
    /// Receives the just-saved store so the host can snapshot it directly.
    pub store_changed: Box<dyn Fn(&Store)>,
}

pub struct Workspace {
    pub paths: Arc<Paths>,
    pub store: StoreHandle,
    pub settings: AppSettings,
    pub theme: Theme,
    pub i18n: I18n,
    pub page: Page,
    /// UI page state (tabs, dialogs, dirty text buffers).
    pub ui: WorkspaceState,
    pub callbacks: WorkspaceCallbacks,
    /// Root focus handle for window focus requests.
    root_focus: gpui::FocusHandle,
    pub gateway_handle: Option<Arc<aitoolplus_core::gateway::GatewayServerHandle>>,
}

impl Workspace {
    pub fn new(
        paths: Arc<Paths>,
        mut store: StoreHandle,
        settings: AppSettings,
        callbacks: WorkspaceCallbacks,
        cx: &mut Context<Self>,
    ) -> Self {
        // Discover the user's existing live configurations before the first
        // render. This is cc-switch first-run parity: already-working CLI
        // configs appear as applied providers instead of empty pages.
        let claude_taken_over = aitoolplus_core::gateway::get_cli_takeover_status(
            &paths,
            aitoolplus_core::gateway::GatewayCliKey::Claude,
        )
        .enabled;
        let codex_taken_over = aitoolplus_core::gateway::get_cli_takeover_status(
            &paths,
            aitoolplus_core::gateway::GatewayCliKey::Codex,
        )
        .enabled;

        let _ = store.update(|db| {
            // Parity with cc-switch `should_import_default_config_on_startup`:
            // Only import initial live config on first run when NO providers exist for the tool.
            // Once providers exist in store.json, store.json is the Single Source of Truth (SSOT).
            if db.tool(ToolId::ClaudeCode).providers.is_empty() && !claude_taken_over {
                let _ = aitoolplus_core::import_current::import_claude_current(
                    &paths,
                    &mut db.tool_mut(ToolId::ClaudeCode).providers,
                );
            }
            if db.tool(ToolId::Codex).providers.is_empty() && !codex_taken_over {
                let _ = aitoolplus_core::import_current::import_codex_current(
                    &paths,
                    &mut db.tool_mut(ToolId::Codex).providers,
                );
            }
            if db.tool(ToolId::OpenCode).providers.is_empty() {
                let _ = aitoolplus_core::import_current::import_opencode_current(
                    &paths,
                    &mut db.tool_mut(ToolId::OpenCode).providers,
                );
            }
            if db.tool(ToolId::Grok).providers.is_empty() {
                let _ = aitoolplus_core::import_current::import_grok_current(
                    &paths,
                    &mut db.tool_mut(ToolId::Grok).providers,
                );
            }

            // Import Claude Desktop runtime BEFORE ensuring official persistent providers
            // so an active 3P profile isn't shadowed by claude-desktop-official.
            let _ = aitoolplus_core::adapters::claude_desktop::import_into(
                &mut db.tool_mut(ToolId::ClaudeDesktop).providers,
                &paths,
            );

            // Ensure cc-switch parity official persistent providers.
            for tool in [
                ToolId::ClaudeCode,
                ToolId::Codex,
                ToolId::Grok,
                ToolId::ClaudeDesktop,
            ] {
                aitoolplus_core::providers::ensure_official_provider(
                    tool,
                    &mut db.tool_mut(tool).providers,
                );
            }

            // Runtime-native provider catalogs.
            let _ = aitoolplus_core::pi_runtime::import_runtime(
                &paths,
                &mut db.tool_mut(ToolId::Pi).providers,
            );
            let _ = aitoolplus_core::adapters::mcode::import_into(
                &paths,
                &mut db.tool_mut(ToolId::Mcode).providers,
            );
            let _ = aitoolplus_core::adapters::hermes::import_into(
                &mut db.tool_mut(ToolId::Hermes).providers,
                &paths,
            );
            let _ = aitoolplus_core::adapters::dsh::import_into(
                &mut db.tool_mut(ToolId::Dsh).providers,
                &paths,
            );

            // Sanitize single-provider tools: if non-live applied providers exist,
            // remove stale live:* records and ensure strictly at most one applied provider.
            for tool in [
                ToolId::ClaudeCode,
                ToolId::Codex,
                ToolId::Grok,
                ToolId::Kimi,
                ToolId::ClaudeDesktop,
            ] {
                let section = db.tool_mut(tool);
                let has_real_applied = section.providers.iter().any(|p| !p.id.starts_with("live:") && p.is_applied);
                if has_real_applied {
                    section.providers.retain(|p| !p.id.starts_with("live:"));
                }
                let mut seen = false;
                for p in section.providers.iter_mut() {
                    if p.is_applied {
                        if seen {
                            p.is_applied = false;
                        } else {
                            seen = true;
                        }
                    }
                }
            }
        });
        let _ = store.save();
        let _ = aitoolplus_core::pi_runtime::sync_builtin_pi_extensions(
            &paths,
            &settings.enabled_builtin_extensions,
        );
        let requested_theme = std::env::var("AITOOLPLUS_THEME_MODE")
            .ok()
            .and_then(|v| match v.to_lowercase().as_str() {
                "dark" => Some(crate::theme::ThemeMode::Dark),
                "light" => Some(crate::theme::ThemeMode::Light),
                _ => None,
            })
            .unwrap_or(settings.theme_mode);
        let theme = Theme::for_mode(requested_theme, system_prefers_dark());
        let kit_mode = if theme.is_dark {
            gpui_kit::component::ThemeMode::Dark
        } else {
            gpui_kit::component::ThemeMode::Light
        };
        gpui_kit::component::Theme::change(kit_mode, None, cx);
        let i18n = I18n::new(settings.language);
        let mut ui = pages::WorkspaceState::new(cx);
        if !settings.proxy_url.is_empty() {
            ui.proxy_url_input.update(cx, |input, cx| {
                input.set_text_silent(settings.proxy_url.clone(), cx)
            });
        }
        let host_val = if settings.proxy_host.trim().is_empty() {
            "127.0.0.1".to_string()
        } else {
            settings.proxy_host.clone()
        };
        ui.proxy_host_input.update(cx, |input, cx| {
            input.set_text_silent(host_val, cx);
        });
        let port_val = if settings.proxy_port.trim().is_empty() {
            "7890".to_string()
        } else {
            settings.proxy_port.clone()
        };
        ui.proxy_port_input.update(cx, |input, cx| {
            input.set_text_silent(port_val, cx);
        });
        aitoolplus_core::settings::apply_proxy_env(&settings);
        if !settings.custom_update_mirror_url.is_empty() {
            ui.custom_mirror_input.update(cx, |input, cx| {
                input.set_text_silent(settings.custom_update_mirror_url.clone(), cx)
            });
        }
        if !settings.custom_update_api_url.is_empty() {
            ui.custom_api_input.update(cx, |input, cx| {
                input.set_text_silent(settings.custom_update_api_url.clone(), cx)
            });
        }

        // Restore the last page; test automation may override it explicitly.
        let requested_page = std::env::var("AITOOLPLUS_START_PAGE")
            .or_else(|_| std::env::var("AITOOLPLUS_PAGE"))
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| settings.last_page.clone());
        tracing::info!(
            start_page = %requested_page,
            start_tab = ?std::env::var("AITOOLPLUS_START_TAB").ok(),
            "resolved workspace start route"
        );
        let requested_tab = std::env::var("AITOOLPLUS_START_TAB")
            .or_else(|_| std::env::var("AITOOLPLUS_TAB"))
            .ok();
        let page = match requested_page.as_str() {
            "apps" | "local_env" => Page::Apps,
            "mcp" => Page::Mcp,
            "skills" => Page::Skills,
            "usage" | "stats" => Page::Usage,
            "antigravity" => Page::Antigravity,
            "gateway" => Page::Gateway,
            "settings"
                if matches!(requested_tab.as_deref(), Some("usage" | "stats")) =>
            {
                Page::Usage
            }
            "settings" => Page::Settings,
            key => ToolId::from_key(key)
                .map(Page::Tool)
                .unwrap_or(Page::Tool(ToolId::ClaudeCode)),
        };
        if let Some(tab) = requested_tab {
            ui.tool_tab = match tab.as_str() {
                "common" => pages::ToolTab::Common,
                "prompts" => pages::ToolTab::Prompts,
                "runtime" => pages::ToolTab::Runtime,
                "extensions" => pages::ToolTab::Extensions,
                "plugins" => pages::ToolTab::Plugins,
                "marketplace" => pages::ToolTab::Marketplace,
                "sessions" => pages::ToolTab::Sessions,
                "addons" => pages::ToolTab::Addons,
                _ => pages::ToolTab::Providers,
            };
            if page == Page::Settings {
                ui.settings_tab = match tab.as_str() {
                    "data_import" | "import" => pages::SettingsTab::DataImport,
                    "usage" | "stats" => pages::SettingsTab::Usage,
                    "backup" => pages::SettingsTab::Backup,
                    "advanced" => pages::SettingsTab::Advanced,
                    "about" => pages::SettingsTab::About,
                    _ => pages::SettingsTab::General,
                };
            }
            if page == Page::Skills {
                ui.skills_page_tab = match tab.as_str() {
                    "store" => pages::SkillsPageTab::Store,
                    _ => pages::SkillsPageTab::Installed,
                };
            }
            if page == Page::Gateway {
                ui.gateway_tab = match tab.as_str() {
                    "failover" | "queue" => pages::GatewayTab::Failover,
                    "requests" | "logs" | "audit" => pages::GatewayTab::Requests,
                    "settings" => pages::GatewayTab::Settings,
                    _ => pages::GatewayTab::Overview,
                };
            }
        }
        if let Ok(req_id) = std::env::var("AITOOLPLUS_OPEN_GATEWAY_REQUEST") {
            ui.gateway_selected_request = aitoolplus_core::gateway::RequestLogStore::get_detail(&paths, &req_id).unwrap_or(None);
        }
        if let Ok(sess_id) = std::env::var("AITOOLPLUS_START_SESSION") {
            match page {
                Page::Tool(tool) => ui.open_session = Some((tool, sess_id)),
                Page::Antigravity => {
                    let sessions = aitoolplus_core::antigravity::scan_antigravity_sessions(&paths.home, usize::MAX);
                    if let Some(s) = sessions.iter().find(|s| s.session_id == sess_id).cloned() {
                        ui.antigravity_tab = pages::AntigravityPageTab::Sessions;
                        ui.antigravity_open_session = Some(s);
                    }
                }
                _ => {}
            }
        }

        if let Ok(subtab) = std::env::var("AITOOLPLUS_USAGE_SUBTAB") {
            ui.usage_subtab = match subtab.as_str() {
                "pricing" | "price" => pages::UsageSubTab::Pricing,
                "providers" | "provider" => pages::UsageSubTab::Providers,
                "models" | "model" => pages::UsageSubTab::Models,
                _ => pages::UsageSubTab::Logs,
            };
        }

        ui.gateway_settings = aitoolplus_core::gateway::GatewaySettings::load(&paths);

        cx.set_global(crate::pages::ModalFocusHandle(cx.focus_handle()));
        cx.set_global(crate::pages::DrawerFocusHandle(cx.focus_handle()));
        let root_focus = cx.focus_handle();
        let mut ws = Self {
            paths,
            store,
            settings,
            theme,
            i18n,
            page,
            ui,
            callbacks,
            root_focus,
            gateway_handle: None,
        };

        if let Ok(skill_name_or_id) = std::env::var("AITOOLPLUS_OPEN_SKILL") {
            if skill_name_or_id == "first" {
                if let Some(s) = ws.store.store().skills.skills.first() {
                    ws.ui.selected_skill_id = Some(s.id.clone());
                }
            } else if let Some(s) = ws.store.store().skills.skills.iter().find(|s| s.id == skill_name_or_id || s.name == skill_name_or_id) {
                ws.ui.selected_skill_id = Some(s.id.clone());
            }
        }

        if std::env::var("AITOOLPLUS_SKILLS_MORE_ACTIONS").ok().as_deref() == Some("1") {
            ws.ui.skills_more_actions_open = true;
        }

        if std::env::var("AITOOLPLUS_TEST_UPDATE").is_ok() {
            let ver = std::env::var("AITOOLPLUS_CURRENT_VERSION").unwrap_or_else(|_| "0.0.1".into());
            if let Ok(info) = aitoolplus_core::updater::check_latest(&ver) {
                ws.ui.update_info = Some(info);
            }
        }

        if std::env::var("AITOOLPLUS_TEST_UPDATE_CONFIRM_MODAL").is_ok() {
            ws.ui.update_install_confirm_dialog =
                Some(ws.paths.app_data.join("updates").join("aitoolplus-windows-x64-setup.exe"));
        }

        if let Ok(mcp_name_or_id) = std::env::var("AITOOLPLUS_OPEN_MCP") {
            if mcp_name_or_id == "first" {
                if let Some(s) = ws.store.store().mcp.servers.first() {
                    ws.ui.selected_mcp_id = Some(s.id.clone());
                }
            } else if let Some(s) = ws.store.store().mcp.servers.iter().find(|s| s.id == mcp_name_or_id || s.name == mcp_name_or_id) {
                ws.ui.selected_mcp_id = Some(s.id.clone());
            }
        }

        if std::env::var("AITOOLPLUS_OPEN_MCP_IMPORT_JSON").ok().as_deref() == Some("1") {
            let default_json = if std::env::var("AITOOLPLUS_TEST_INVALID_JSON").ok().as_deref() == Some("1") {
                "{\n  \"mcpServers\": {\n    \"server1\": {\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"server\"]\n    },\n  }\n}"
            } else if std::env::var("AITOOLPLUS_TEST_LONG_JSON").ok().as_deref() == Some("1") {
                "{\n  \"mcpServers\": {\n    \"server1\": {\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"@modelcontextprotocol/server-filesystem\", \"/path/to/dir\"]\n    },\n    \"server2\": {\n      \"command\": \"docker\",\n      \"args\": [\"run\", \"-i\", \"--rm\", \"mcp/fetch\"]\n    },\n    \"server3\": {\n      \"command\": \"python\",\n      \"args\": [\"-m\", \"mcp_server_git\"]\n    },\n    \"server4\": {\n      \"command\": \"node\",\n      \"args\": [\"dist/index.js\"]\n    },\n    \"server5\": {\n      \"command\": \"uvx\",\n      \"args\": [\"mcp-server-sqlite\", \"--db-path\", \"test.db\"]\n    },\n    \"server6\": {\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"@modelcontextprotocol/server-postgres\", \"postgresql://localhost/db\"]\n    },\n    \"server7\": {\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"@modelcontextprotocol/server-memory\"]\n    },\n    \"server8\": {\n      \"command\": \"npx\",\n      \"args\": [\"-y\", \"@modelcontextprotocol/server-brave-search\"]\n    }\n  }\n}"
            } else {
                "{\n  \"mcpServers\": {\n    \n  }\n}"
            };
            let editor = cx.new(|cx| {
                let mut ta = crate::text_area::TextArea::new("{}", cx);
                ta.set_syntax_mode(crate::text_area::SyntaxMode::Json, cx);
                ta.set_text_silent(default_json, cx);
                ta
            });
            ws.ui.mcp_import_json_modal = Some(editor);
        }

        if std::env::var("AITOOLPLUS_OPEN_SKILL_GIT_MODAL").ok().as_deref() == Some("1") {
            let git_input = cx.new(|cx| TextInput::new("https://github.com/owner/repo 或 .../tree/branch/skills/xxx", cx));
            ws.ui.skill_git_modal = Some(git_input);
        }

        if std::env::var("AITOOLPLUS_OPEN_SKILL_REPO_MANAGER").ok().as_deref() == Some("1") {
            ws.ui.skill_store_repo_manager_open = true;
        }

        if let Ok(src) = std::env::var("AITOOLPLUS_SKILL_STORE_SOURCE") {
            ws.ui.skill_store_source = match src.as_str() {
                "skillssh" => pages::SkillStoreSource::SkillsSh,
                _ => pages::SkillStoreSource::Repos,
            };
        }

        if let Ok(q) = std::env::var("AITOOLPLUS_SKILL_STORE_SEARCH") {
            if ws.ui.skill_store_source == pages::SkillStoreSource::SkillsSh {
                ws.ui.skill_store_search.update(cx, |inp, cx| inp.set_text_silent(q.clone(), cx));
                crate::pages::skills_page::trigger_store_search(&mut ws, q, cx);
            } else {
                ws.ui.skill_store_repos_search.update(cx, |inp, cx| inp.set_text_silent(q, cx));
            }
        }

        if let Ok(rf) = std::env::var("AITOOLPLUS_SKILL_REPO_FILTER") {
            ws.ui.skill_store_repo_filter = rf;
        }

        if std::env::var("AITOOLPLUS_OPEN_SKILL_REPO_DROPDOWN").ok().as_deref() == Some("1") {
            ws.ui.skill_store_repo_dropdown_open = true;
        }

        if std::env::var("AITOOLPLUS_OPEN_SESSION_ACTIONS").ok().as_deref() == Some("1") {
            ws.ui.session_actions_menu_open = true;
        }

        if let Ok(toast_msg) = std::env::var("AITOOLPLUS_TEST_TOAST") {
            let is_error = std::env::var("AITOOLPLUS_TEST_TOAST_ERROR").ok().as_deref() == Some("1");
            ws.ui.toast(toast_msg, is_error);
        }

        if std::env::var("AITOOLPLUS_OPEN_ANTIGRAVITY_DIALOG").ok().as_deref() == Some("1") {
            let refresh_token = cx.new(|cx| {
                let mut ta = crate::text_area::TextArea::new(
                    "在此处粘贴您的 Refresh Token 或凭证 JSON (支持批量)\n\n支持格式:\n1. 单个 Token (1//...)\n2. RT JSON 凭证文件内容 (含 refresh_token 字段)\n3. JSON 数组 (含 refresh_token 字段)\n4. 任意包含 Token 的文本 (自动提取)",
                    cx,
                );
                ta.set_syntax_mode(crate::text_area::SyntaxMode::Json, cx);
                ta.set_max_lines(12, cx);
                ta
            });
            if let Ok(prefill) = std::env::var("AITOOLPLUS_TEST_ANTIGRAVITY_TOKEN") {
                refresh_token.update(cx, |ta, cx| {
                    ta.set_text_silent(prefill, cx);
                });
            }
            let custom_label = cx.new(|cx| TextInput::new("自定义备注（可选）…", cx));
            let active_tab = match std::env::var("AITOOLPLUS_ANTIGRAVITY_TAB").ok().as_deref() {
                Some("token") => pages::antigravity_page::AntigravityDialogTab::Token,
                Some("import") => pages::antigravity_page::AntigravityDialogTab::Import,
                _ => pages::antigravity_page::AntigravityDialogTab::OAuth,
            };
            let manual_code = cx.new(|cx| TextInput::new("粘贴回调链接或 Code…", cx));
            let mut state = pages::antigravity_page::AntigravityDialogState {
                active_tab,
                oauth_url: None,
                redirect_uri: None,
                oauth_url_copied: false,
                manual_code,
                refresh_token,
                custom_label,
                auth_status: None,
                is_authorizing: false,
                error_message: None,
                session: None,
            };
            if active_tab == pages::antigravity_page::AntigravityDialogTab::OAuth {
                if let Ok(s) = aitoolplus_core::antigravity::OAuthServerSession::start() {
                    state.oauth_url = Some(s.auth_url.clone());
                    state.redirect_uri = Some(s.redirect_uri.clone());
                    let session_arc = std::sync::Arc::new(s);
                    state.session = Some(session_arc.clone());
                }
            }
            ws.ui.antigravity_dialog = Some(state);
        }

        if let Ok(email) = std::env::var("AITOOLPLUS_OPEN_ANTIGRAVITY_DETAILS") {
            let store = aitoolplus_core::antigravity::load_store(&ws.paths.app_data);
            if let Some(acc) = store.accounts.iter().find(|a| a.email == email).or_else(|| store.accounts.first()).cloned() {
                ws.ui.antigravity_details_account = Some(acc);
            }
        }

        if let Ok(email) = std::env::var("AITOOLPLUS_OPEN_ANTIGRAVITY_DEVICE") {
            let store = aitoolplus_core::antigravity::load_store(&ws.paths.app_data);
            if let Some(acc) = store.accounts.iter().find(|a| a.email == email).or_else(|| store.accounts.first()).cloned() {
                let prof = acc.device_profile.clone().unwrap_or_else(aitoolplus_core::antigravity::DeviceProfile::generate_random);
                ws.ui.antigravity_device_account = Some((acc, prof));
            }
        }

        if let Ok(email) = std::env::var("AITOOLPLUS_OPEN_ANTIGRAVITY_LABEL") {
            let store = aitoolplus_core::antigravity::load_store(&ws.paths.app_data);
            if let Some(acc) = store.accounts.iter().find(|a| a.email == email).or_else(|| store.accounts.first()).cloned() {
                let initial = acc.custom_label.clone().unwrap_or_default();
                let input = cx.new(|cx| {
                    let mut inp = TextInput::new("输入自定义备注/标签…", cx);
                    inp.set_text_silent(initial, cx);
                    inp
                });
                ws.ui.antigravity_editing_label = Some((acc.id, input));
            }
        }

        if let Ok(target_tool) = std::env::var("AITOOLPLUS_OPEN_PROVIDER") {
            tracing::info!(open_provider = %target_tool, "open provider requested");
            if let Some(tool) = ToolId::from_key(&target_tool) {
                let existing_id = std::env::var("AITOOLPLUS_PROVIDER_ID")
                    .ok()
                    .filter(|s| !s.trim().is_empty());
                tracing::info!(?tool, ?existing_id, "calling open_provider_dialog");
                pages::tool_page::open_provider_dialog(existing_id, tool, &mut ws, cx);
                tracing::info!(has_dialog = ws.ui.provider_dialog.is_some(), "dialog state after open");
                if std::env::var("AITOOLPLUS_FETCH_MODELS").ok().as_deref() == Some("1") {
                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                        d.fetched_models = vec![
                            aitoolplus_core::api_hub::FetchedModel {
                                id: "claude-3-7-sonnet-20250219".to_string(),
                                display_name: Some("Claude 3.7 Sonnet".to_string()),
                                owned_by: Some("Anthropic".to_string()),
                                context_length: Some(200000),
                                ..Default::default()
                            },
                            aitoolplus_core::api_hub::FetchedModel {
                                id: "claude-3-5-sonnet-20241022".to_string(),
                                display_name: Some("Claude 3.5 Sonnet".to_string()),
                                owned_by: Some("Anthropic".to_string()),
                                context_length: Some(200000),
                                ..Default::default()
                            },
                            aitoolplus_core::api_hub::FetchedModel {
                                id: "claude-3-opus-20240229".to_string(),
                                display_name: Some("Claude 3 Opus".to_string()),
                                owned_by: Some("Anthropic".to_string()),
                                context_length: Some(200000),
                                ..Default::default()
                            },
                            aitoolplus_core::api_hub::FetchedModel {
                                id: "claude-3-5-haiku-20241022".to_string(),
                                display_name: Some("Claude 3.5 Haiku".to_string()),
                                owned_by: Some("Anthropic".to_string()),
                                context_length: Some(200000),
                                ..Default::default()
                            },
                            aitoolplus_core::api_hub::FetchedModel {
                                id: "deepseek-ai/DeepSeek-V3".to_string(),
                                display_name: Some("DeepSeek V3".to_string()),
                                owned_by: Some("DeepSeek".to_string()),
                                context_length: Some(64000),
                                ..Default::default()
                            },
                            aitoolplus_core::api_hub::FetchedModel {
                                id: "deepseek-ai/DeepSeek-R1".to_string(),
                                display_name: Some("DeepSeek R1".to_string()),
                                owned_by: Some("DeepSeek".to_string()),
                                context_length: Some(64000),
                                ..Default::default()
                            },
                        ];
                        if let Some(active_dd) = std::env::var("AITOOLPLUS_ACTIVE_DROPDOWN")
                            .ok()
                            .filter(|s| !s.trim().is_empty())
                        {
                            d.active_model_dropdown = Some(active_dd);
                        }
                    }
                }
                if std::env::var("AITOOLPLUS_EXPAND_PI").ok().as_deref() == Some("1") {
                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                        for m in &mut d.pi_models {
                            m.is_expanded = true;
                        }
                    }
                }
                if let Ok(dialog_tab) = std::env::var("AITOOLPLUS_DIALOG_TAB") {
                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                        if dialog_tab == "advanced" {
                            d.active_tab = pages::ProviderDialogTab::Advanced;
                        }
                    }
                }
                if std::env::var("AITOOLPLUS_SEED_ADVANCED").ok().as_deref() == Some("1") {
                    if let Some(d) = ws.ui.provider_dialog.as_mut() {
                        d.custom_user_agent.update(cx, |inp, cx| {
                            inp.set_text_silent("claude-cli/2.1.322 (external, cli)", cx);
                        });
                        let k1 = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 名称", cx);
                            inp.set_text_silent("HTTP-Referer", cx);
                            inp
                        });
                        let v1 = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 对应值", cx);
                            inp.set_text_silent("https://github.com/aitoolplus", cx);
                            inp
                        });
                        let k2 = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 名称", cx);
                            inp.set_text_silent("X-Title", cx);
                            inp
                        });
                        let v2 = cx.new(|cx| {
                            let mut inp = TextInput::new("Header 对应值", cx);
                            inp.set_text_silent("MyProject", cx);
                            inp
                        });
                        d.custom_headers_list = vec![
                            crate::pages::CustomHeaderDraft { key: k1, value: v1 },
                            crate::pages::CustomHeaderDraft { key: k2, value: v2 },
                        ];
                        d.billing_enabled = true;
                        d.cost_multiplier.update(cx, |inp, cx| {
                            inp.set_text_silent("1.5", cx);
                        });
                        d.pricing_model_source = "request".to_string();
                        let f1 = cx.new(|cx| {
                            let mut inp = TextInput::new("From", cx);
                            inp.set_text_silent("claude-3-5-haiku-20241022", cx);
                            inp
                        });
                        let t1 = cx.new(|cx| {
                            let mut inp = TextInput::new("To", cx);
                            inp.set_text_silent("deepseek-chat", cx);
                            inp
                        });
                        d.model_rewrites = vec![
                            crate::pages::ModelRewriteDraft { from: f1, to: t1 },
                        ];
                    }
                }
            }
        }

        if std::env::var("AITOOLPLUS_OPEN_PROMPT_DIALOG").ok().as_deref() == Some("1") {
            if let Page::Tool(tool) = ws.page {
                let editing_id = std::env::var("AITOOLPLUS_PROMPT_ID")
                    .ok()
                    .filter(|s| !s.trim().is_empty());
                pages::tool_page::open_prompt_dialog(editing_id, tool, &mut ws, cx);
                if let Ok(long_p) = std::env::var("AITOOLPLUS_TEST_LONG_PROMPT") {
                    if let Some(ref dlg) = ws.ui.prompt_dialog {
                        let text = long_p.replace("\\n", "\n");
                        dlg.content.update(cx, |ta, cx| ta.set_text_silent(text, cx));
                    }
                }
            }
        }
        if let Ok(pid) = std::env::var("AITOOLPLUS_EXPAND_PROMPT") {
            ws.ui.expanded_prompts.insert(pid);
        }

        if let Ok(dd) = std::env::var("AITOOLPLUS_OPEN_PI_DROPDOWN") {
            ws.ui.pi_dropdown_open = match dd.as_str() {
                "prov" => Some(pages::PiDropdownField::Provider),
                "model" => Some(pages::PiDropdownField::Model),
                "think" => Some(pages::PiDropdownField::Thinking),
                _ => None,
            };
        }

        if let Ok(target) = std::env::var("AITOOLPLUS_OPEN_CODEX_UNIFY_DIALOG") {
            let next = target == "1" || target == "true" || target == "enable";
            ws.open_codex_unify_dialog(next, cx);
        }

        // Startup + periodic auto-update check driven by `updater::drive_auto_update_loop`.
        {
            let weak_upd = cx.entity().downgrade();
            cx.spawn(async move |_this, cx| {
                let mut host = WorkspaceUpdateHost { weak: weak_upd, cx };
                aitoolplus_core::updater::drive_auto_update_loop(
                    aitoolplus_core::updater::AutoUpdateSchedule::production(),
                    &mut host,
                )
                .await;
            })
            .detach();
        }

        // Only pre-warm the 9 usage dashboard SQL queries immediately when starting visibly on Usage.
        // Otherwise defer until the user opens the Usage page to save startup & tray memory.
        if ws.page == Page::Usage && !ws.settings.start_minimized {
            ws.refresh_usage_data(cx);
        } else {
            ws.ui.usage_data_dirty = true;
        }

        // Session log usage & dashboard foreground refresh worker:
        // Skips all disk/SQL work while minimized to tray or off the Usage page,
        // and catches up immediately upon returning to foreground / Usage page.
        let weak_sync = cx.entity().downgrade();
        cx.spawn(async move |_this, cx| {
            // Initial sync 3 seconds after startup when visible:
            // - on Usage page: sync immediately
            // - off Usage page: only catch up if last sync is older than STARTUP_OFF_PAGE_USAGE_SYNC_COOLDOWN_SECS
            cx.background_executor()
                .timer(std::time::Duration::from_secs(3))
                .await;
            if crate::window_on_screen() {
                let check_db = weak_sync
                    .update(cx, |ws, cx| {
                        if !ws.settings.usage_auto_scan_sessions {
                            return None;
                        }
                        if ws.page == Page::Usage {
                            ws.trigger_session_sync(cx, false);
                            None
                        } else {
                            ws.ensure_usage_db()
                        }
                    })
                    .ok()
                    .flatten();
                if let Some(db) = check_db {
                    let last_ts = cx
                        .background_spawn(async move { db.get_last_session_sync_at() })
                        .await;
                    let now_secs = chrono::Local::now().timestamp();
                    let _ = weak_sync.update(cx, |ws, cx| {
                        if decide_startup_usage_sync(
                            crate::window_on_screen(),
                            ws.page,
                            ws.settings.usage_auto_scan_sessions,
                            last_ts,
                            now_secs,
                            STARTUP_OFF_PAGE_USAGE_SYNC_COOLDOWN_SECS,
                        ) {
                            ws.trigger_session_sync(cx, false);
                        }
                    });
                }
            }

            // Wake every 10s so Usage Auto: 10s / 30s / 60s all work when foregrounded,
            // while remaining zero-cost (without even touching UI context) in tray.
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(10))
                    .await;
                if !crate::window_on_screen() {
                    continue;
                }
                let active = weak_sync
                    .update(cx, |ws, cx| {
                        let now = std::time::Instant::now();
                        let decision = decide_periodic_usage_tick(
                            crate::window_on_screen(),
                            ws.page,
                            ws.settings.usage_auto_scan_sessions,
                            ws.ui.usage_refresh_interval,
                            ws.ui.usage_last_sync_at,
                            ws.ui.usage_last_refresh_at,
                            now,
                        );
                        if decision.run_session_sync {
                            ws.trigger_session_sync(cx, false);
                        } else if decision.run_dashboard_refresh {
                            ws.refresh_usage_data(cx);
                        }
                    })
                    .is_ok();
                if !active {
                    break;
                }
            }
        })
        .detach();

        // Parity with cc-switch restore_proxy_state_on_startup & cleanup_takeover_placeholders_in_live:
        let mut apps_to_takeover = Vec::new();
        for (app_key, setting) in &ws.ui.gateway_settings.takeover_apps {
            if setting.enabled {
                if let Some(cli) = match app_key.as_str() {
                    "claude_code" | "claude" => Some(aitoolplus_core::gateway::GatewayCliKey::Claude),
                    "codex" => Some(aitoolplus_core::gateway::GatewayCliKey::Codex),
                    _ => None,
                } {
                    apps_to_takeover.push((cli, setting.mode, setting.primary_provider_id.clone()));
                }
            }
        }

        let should_start_gateway = ws.ui.gateway_settings.enabled || !apps_to_takeover.is_empty();
        if should_start_gateway {
            ws.start_gateway_server(cx);
            let port = ws.ui.gateway_status.as_ref().map(|s| s.port).unwrap_or(15721);
            let paths = (*ws.paths).clone();
            for (cli, mode, primary_id) in apps_to_takeover {
                let _ = aitoolplus_core::gateway::engage_cli_proxy(&paths, cli, port, mode, primary_id, None);
            }
        } else {
            // Clean up any stale takeover placeholders from a prior force quit / crash
            aitoolplus_core::gateway::cleanup_takeover_placeholders_in_live(&ws.paths, aitoolplus_core::gateway::GatewayCliKey::Claude);
            aitoolplus_core::gateway::cleanup_takeover_placeholders_in_live(&ws.paths, aitoolplus_core::gateway::GatewayCliKey::Codex);
        }

        ws
    }

    // -- navigation ---------------------------------------------------------

    pub fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        self.page = page;
        self.settings.last_page = page.key().to_string();
        (self.callbacks.save_settings)(&self.settings);
        self.ui.on_page_change(page, cx);
        if page == Page::Usage {
            self.ui.usage_load_failed = false;
            self.catch_up_usage_if_due(cx, true);
        }
        if page == Page::Antigravity {
            self.catch_up_antigravity_if_due(cx);
        }
        cx.notify();
    }

    pub fn catch_up_usage_if_due(&mut self, cx: &mut Context<Self>, is_page_entry: bool) {
        let now = std::time::Instant::now();
        let decision = decide_usage_catchup(
            self.page,
            is_page_entry,
            self.ui.usage_summary.is_some(),
            self.ui.usage_data_dirty,
            self.settings.usage_auto_scan_sessions,
            self.ui.usage_refresh_interval,
            self.ui.usage_last_sync_at,
            self.ui.usage_last_refresh_at,
            now,
        );
        if decision.run_dashboard_refresh {
            self.refresh_usage_data(cx);
        }
        if decision.run_session_sync {
            self.trigger_session_sync(cx, false);
        }
    }

    pub fn catch_up_antigravity_if_due(&mut self, cx: &mut Context<Self>) {
        let now = std::time::Instant::now();
        let decision = decide_antigravity_catchup(
            self.page,
            self.settings.antigravity_auto_sync,
            self.settings.antigravity_auto_refresh,
            self.ui.antigravity_refreshing_all,
            self.ui.antigravity_last_sync_at,
            self.settings.last_antigravity_refresh_time.as_deref(),
            self.settings.antigravity_refresh_interval_minutes,
            now,
        );
        if decision.run_active_sync {
            self.trigger_antigravity_active_sync(cx);
        }
        if decision.run_quota_refresh {
            self.trigger_antigravity_quota_refresh_if_due(cx);
        }
    }

    /// Called when the window becomes active / restored from tray to immediately
    /// catch up any overdue refresh for the currently visible page.
    pub fn on_foreground_activated(&mut self, cx: &mut Context<Self>) {
        match self.page {
            Page::Usage => self.catch_up_usage_if_due(cx, false),
            Page::Antigravity => self.catch_up_antigravity_if_due(cx),
            _ => {}
        }
    }

    pub fn trigger_antigravity_quota_refresh_if_due(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.settings.antigravity_auto_refresh || self.ui.antigravity_refreshing_all {
            return false;
        }
        if !aitoolplus_core::antigravity::is_auto_refresh_due(
            self.settings.last_antigravity_refresh_time.as_deref(),
            self.settings.antigravity_refresh_interval_minutes,
        ) {
            return false;
        }
        let accounts = if let Some(ref s) = self.ui.antigravity_store {
            s.accounts.clone()
        } else {
            let mut store = aitoolplus_core::antigravity::load_store(&self.paths.app_data);
            aitoolplus_core::antigravity::sync_store_active_flags(&self.paths.home, &mut store);
            let acc = store.accounts.clone();
            self.ui.antigravity_store = Some(store);
            acc
        };
        if accounts.is_empty() {
            return false;
        }

        self.ui.antigravity_refreshing_all = true;
        let app_data = self.paths.app_data.clone();
        let home_dir = self.paths.home.clone();
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_this, cx| {
            let updated_accounts = cx
                .background_spawn(async move {
                    let mut s = aitoolplus_core::antigravity::AntigravityStore {
                        accounts,
                        ..Default::default()
                    };
                    aitoolplus_core::antigravity::refresh_all_quotas(&mut s);
                    s.accounts
                })
                .await;

            let _ = weak.update(cx, |ws: &mut Workspace, cx| {
                ws.ui.antigravity_refreshing_all = false;
                if let Some(s) = &mut ws.ui.antigravity_store {
                    s.accounts = updated_accounts;
                    aitoolplus_core::antigravity::sync_store_active_flags(&home_dir, s);
                    let _ = aitoolplus_core::antigravity::save_store(&app_data, s);
                }
                ws.settings.last_antigravity_refresh_time =
                    Some(chrono::Utc::now().to_rfc3339());
                (ws.callbacks.save_settings)(&ws.settings);
                if crate::window_on_screen() {
                    cx.notify();
                }
            });
        })
        .detach();
        true
    }

    pub fn trigger_antigravity_active_sync(&mut self, cx: &mut Context<Self>) {
        self.ui.antigravity_last_sync_at = Some(std::time::Instant::now());
        let app_data = self.paths.app_data.clone();
        let home_dir = self.paths.home.clone();
        let lock_cli = self.settings.antigravity_lock_cli;
        let locked_cli_id = self.settings.antigravity_locked_cli_account_id.clone();
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_this, cx| {
            let synced = cx
                .background_spawn(async move {
                    let mut store = aitoolplus_core::antigravity::load_store(&app_data);
                    let mut restored = false;
                    if lock_cli {
                        if let Some(ref lid) = locked_cli_id {
                            restored = aitoolplus_core::antigravity::enforce_locked_cli_keyring(
                                &home_dir,
                                &store,
                                lid,
                            )
                            .unwrap_or(false);
                        }
                    }
                    let changed = aitoolplus_core::antigravity::auto_sync_active_account(
                        &home_dir,
                        &mut store,
                    );
                    if changed || restored {
                        let _ = aitoolplus_core::antigravity::save_store(&app_data, &store);
                    }
                    store
                })
                .await;
            let _ = weak.update(cx, |ws, cx| {
                ws.ui.antigravity_store = Some(synced);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        self.settings.theme_mode = match self.settings.theme_mode {
            aitoolplus_core::settings::ThemeMode::System => {
                aitoolplus_core::settings::ThemeMode::Dark
            }
            aitoolplus_core::settings::ThemeMode::Dark => {
                aitoolplus_core::settings::ThemeMode::Light
            }
            aitoolplus_core::settings::ThemeMode::Light => {
                aitoolplus_core::settings::ThemeMode::System
            }
        };
        self.apply_theme(cx);
    }

    pub fn cycle_language(&mut self, cx: &mut Context<Self>) {
        self.settings.language = match self.settings.language {
            CoreLanguage::System => CoreLanguage::Zh,
            CoreLanguage::Zh => CoreLanguage::En,
            CoreLanguage::En => CoreLanguage::System,
        };
        self.i18n = I18n::new(self.settings.language);
        (self.callbacks.save_settings)(&self.settings);
        cx.refresh_windows();
        cx.notify();
    }

    pub fn apply_theme(&mut self, cx: &mut Context<Self>) {
        self.theme = Theme::for_mode(self.settings.theme_mode, system_prefers_dark());
        let kit_mode = if self.theme.is_dark {
            gpui_kit::component::ThemeMode::Dark
        } else {
            gpui_kit::component::ThemeMode::Light
        };
        gpui_kit::component::Theme::change(kit_mode, None, cx);
        (self.callbacks.save_settings)(&self.settings);
        cx.notify();
    }

    // -- store helpers -----------------------------------------------------

    pub fn tool_providers(&self, tool: ToolId) -> Vec<ProviderRecord> {
        aitoolplus_core::providers::list(&self.store.store().tool(tool).providers)
    }

    pub fn persist_store(&self) {
        if let Err(e) = self.store.save() {
            tracing::error!("failed to save store: {e}");
            (self.callbacks.notify)(format!("save failed: {e}"));
        }
        (self.callbacks.store_changed)(self.store.store());
    }

    /// The scrollable content area for the current page.
    pub(crate) fn page_content(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let is_session_open = self.ui.open_session.is_some() || self.ui.antigravity_open_session.is_some();
        let is_custom_scroll = is_session_open
            || (matches!(self.page, Page::Tool(_))
                && matches!(self.ui.tool_tab, pages::ToolTab::Marketplace | pages::ToolTab::Sessions))
            || matches!(self.page, Page::Skills)
            || matches!(self.page, Page::Mcp)
            || (matches!(self.page, Page::Antigravity)
                && matches!(self.ui.antigravity_tab, pages::AntigravityPageTab::Sessions));

        let pane = if is_session_open {
            div()
                .id("page-scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .overflow_hidden()
                .px(px(14.0))
                .py(px(10.0))
                .items_center()
                .child(
                    div()
                        .w_full()
                        .h_full()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .flex()
                        .flex_col()
                        .child(pages::render_page(self, cx)),
                )
        } else if is_custom_scroll {
            div()
                .id("page-scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .overflow_hidden()
                .px(px(24.0))
                .py(px(20.0))
                .items_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(1120.0))
                        .h_full()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .flex()
                        .flex_col()
                        .child(pages::render_page(self, cx)),
                )
        } else {
            div()
                .id("page-scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .overflow_x_hidden()
                .overflow_y_scroll()
                .px(px(24.0))
                .py(px(20.0))
                .items_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(1120.0))
                        .min_w(px(0.0))
                        .child(pages::render_page(self, cx)),
                )
        };

        pane.into_any_element()
    }

    /// Apply the selected provider of `tool` to its real config files.
    pub fn apply_provider(&mut self, tool: ToolId, provider_id: &str, cx: &mut Context<Self>) {
        let i = self.i18n;
        let result = self.store.update(|store| {
            let section = store.tool_mut(tool);
            // mark applied
            aitoolplus_core::providers::select(&mut section.providers, provider_id);
        });
        if let Err(e) = result {
            let msg = format!("{e}");
            (self.callbacks.notify)(msg);
            cx.notify();
            return;
        }

        let common = self.store.store().tool(tool).common_config.clone();
        let provider = self
            .store
            .store()
            .tool(tool)
            .providers
            .iter()
            .find(|p| p.id == provider_id)
            .cloned();

        let Some(provider) = provider else {
            let msg = i.t("workspace.provider_not_found").to_string();
            (self.callbacks.notify)(msg);
            cx.notify();
            return;
        };

        let cli_key = match tool {
            ToolId::ClaudeCode => Some(aitoolplus_core::gateway::GatewayCliKey::Claude),
            ToolId::Codex => Some(aitoolplus_core::gateway::GatewayCliKey::Codex),
            _ => None,
        };
        let takeover_status = cli_key.map(|k| aitoolplus_core::gateway::get_cli_takeover_status(&self.paths, k));
        let is_taken_over = takeover_status.as_ref().map(|s| s.enabled).unwrap_or(false);

        if is_taken_over {
            // Parity with cc-switch `sync_live_for_provider_respecting_takeover`:
            // 1) Update restore snapshot with the provider's direct settings
            let _ = aitoolplus_core::gateway::update_live_backup_from_provider(
                &self.paths,
                cli_key.unwrap(),
                &provider,
                &common,
            );
            // 2) Project proxy settings on the live file
            if tool == ToolId::ClaudeCode {
                let settings_path = self.paths.tool_root(ToolId::ClaudeCode).join("settings.json");
                let port = self.ui.gateway_status.as_ref().map(|s| s.port).unwrap_or(15721);
                let endpoint = aitoolplus_core::gateway::cli_proxy::cli_gateway_endpoint(aitoolplus_core::gateway::GatewayCliKey::Claude, port);
                let _ = aitoolplus_core::gateway::cli_proxy::claude::patch_claude_settings(
                    &settings_path,
                    &endpoint,
                    Some(&provider),
                );
            } else if tool == ToolId::Codex {
                let config_path = self.paths.tool_root(ToolId::Codex).join("config.toml");
                let auth_path = self.paths.tool_root(ToolId::Codex).join("auth.json");
                let port = self.ui.gateway_status.as_ref().map(|s| s.port).unwrap_or(15721);
                let endpoint = aitoolplus_core::gateway::cli_proxy::cli_gateway_endpoint(aitoolplus_core::gateway::GatewayCliKey::Codex, port);
                let is_aggregate = takeover_status.as_ref().map(|s| s.mode == aitoolplus_core::gateway::GatewayProxyMode::Aggregate).unwrap_or(false);
                let _ = aitoolplus_core::gateway::cli_proxy::codex::patch_codex_config(
                    &config_path,
                    &auth_path,
                    &endpoint,
                    is_aggregate,
                );
            }
            let msg = i.raw(
                &format!("已切换至 {}（网关接管中）", provider.name),
                &format!("switched to {} (gateway takeover active)", provider.name),
            );
            (self.callbacks.notify)(msg.to_string());
        } else {
            let adapter = adapter_for(tool);
            let ctx = ApplyCtx {
                paths: &self.paths,
                common_config: &common,
                provider: &provider,
                strategy: MergeStrategy::default(),
                provider_optional: false,
            };
            match adapter.apply(&ctx) {
                Ok(report) => {
                    let msg = i.raw(
                        &format!("已应用 {}（{} 个文件）", provider.name, report.files.len()),
                        &format!("applied {} ({} files)", provider.name, report.files.len()),
                    );
                    (self.callbacks.notify)(msg.to_string());
                }
                Err(e) => {
                    let msg = i.raw(&format!("应用失败：{e}"), &format!("apply failed: {e}"));
                    (self.callbacks.notify)(msg.to_string());
                }
            }
        }
        self.persist_store();
        cx.notify();
    }

    /// Toggle or set a Pi provider's enabled state in models.json and auth.json.
    pub fn set_pi_provider_enabled(&mut self, provider_id: &str, enabled: bool, cx: &mut Context<Self>) {
        let i = self.i18n;
        let provider = self
            .store
            .store()
            .tool(ToolId::Pi)
            .providers
            .iter()
            .find(|p| p.id == provider_id)
            .cloned();

        let Some(provider) = provider else {
            let msg = i.t("workspace.provider_not_found").to_string();
            (self.callbacks.notify)(msg);
            cx.notify();
            return;
        };

        match aitoolplus_core::pi_runtime::set_provider_enabled(&self.paths, &provider, enabled) {
            Ok(files) => {
                let _ = self.store.update(|store| {
                    let section = store.tool_mut(ToolId::Pi);
                    if let Some(p) = section.providers.iter_mut().find(|p| p.id == provider_id) {
                        p.is_applied = enabled;
                    }
                });
                self.persist_store();
                self.ui.pi_extensions = None;
                let msg = if enabled {
                    i.t("workspace.provider_enabled").to_string()
                } else {
                    i.t("workspace.provider_disabled").to_string()
                };
                self.ui.toast(msg, false);
                for f in files {
                    (self.callbacks.notify)(format!("runtime updated: {}", f.display()));
                }
            }
            Err(e) => {
                let msg = format!("{e}");
                self.ui.toast(msg, true);
            }
        }
        cx.notify();
    }

    /// Toggle or set an OpenCode provider's enabled state in `opencode.json` / `opencode.jsonc`.
    pub fn set_opencode_provider_enabled(
        &mut self,
        provider_id: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let i = self.i18n;
        let provider = self
            .store
            .store()
            .tool(ToolId::OpenCode)
            .providers
            .iter()
            .find(|p| p.id == provider_id)
            .cloned();

        let Some(provider) = provider else {
            let msg = i.t("workspace.provider_not_found").to_string();
            (self.callbacks.notify)(msg);
            cx.notify();
            return;
        };

        match aitoolplus_core::adapters::opencode::set_provider_enabled(&self.paths, &provider, enabled)
        {
            Ok(files) => {
                let _ = self.store.update(|store| {
                    let section = store.tool_mut(ToolId::OpenCode);
                    if let Some(p) = section.providers.iter_mut().find(|p| p.id == provider_id) {
                        p.is_applied = enabled;
                    }
                });
                self.persist_store();
                self.ui.opencode_ms_initialized = false;
                let msg = if enabled {
                    i.t("workspace.provider_enabled").to_string()
                } else {
                    i.t("workspace.provider_disabled").to_string()
                };
                self.ui.toast(msg, false);
                for f in files {
                    (self.callbacks.notify)(format!("runtime updated: {}", f.display()));
                }
            }
            Err(e) => {
                let msg = format!("{e}");
                self.ui.toast(msg, true);
            }
        }
        cx.notify();
    }

    /// Toggle or set an OpenClaw provider's enabled state in `openclaw.json`.
    pub fn set_openclaw_provider_enabled(
        &mut self,
        provider_id: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let i = self.i18n;
        let provider = self
            .store
            .store()
            .tool(ToolId::OpenClaw)
            .providers
            .iter()
            .find(|p| p.id == provider_id)
            .cloned();

        let Some(provider) = provider else {
            let msg = i.t("workspace.provider_not_found").to_string();
            (self.callbacks.notify)(msg);
            cx.notify();
            return;
        };

        match aitoolplus_core::adapters::openclaw::set_provider_enabled(&self.paths, &provider, enabled)
        {
            Ok(files) => {
                let _ = self.store.update(|store| {
                    let section = store.tool_mut(ToolId::OpenClaw);
                    if let Some(p) = section.providers.iter_mut().find(|p| p.id == provider_id) {
                        p.is_applied = enabled;
                    }
                });
                self.persist_store();
                self.ui.openclaw_ms_initialized = false;
                let msg = if enabled {
                    i.t("workspace.provider_enabled").to_string()
                } else {
                    i.t("workspace.provider_disabled").to_string()
                };
                self.ui.toast(msg, false);
                for f in files {
                    (self.callbacks.notify)(format!("runtime updated: {}", f.display()));
                }
            }
            Err(e) => {
                self.ui.toast(format!("{e}"), true);
            }
        }
        cx.notify();
    }

    /// Toggle or set a MiniMax Code provider's enabled state in `config.yaml`.
    pub fn set_mcode_provider_enabled(
        &mut self,
        provider_id: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let i = self.i18n;
        let provider = self
            .store
            .store()
            .tool(ToolId::Mcode)
            .providers
            .iter()
            .find(|p| p.id == provider_id)
            .cloned();

        let Some(provider) = provider else {
            let msg = i.t("workspace.provider_not_found").to_string();
            (self.callbacks.notify)(msg);
            cx.notify();
            return;
        };

        match aitoolplus_core::adapters::mcode::set_provider_enabled(&self.paths, &provider, enabled) {
            Ok(files) => {
                let _ = self.store.update(|store| {
                    let section = store.tool_mut(ToolId::Mcode);
                    if let Some(p) = section.providers.iter_mut().find(|p| p.id == provider_id) {
                        p.is_applied = enabled;
                    }
                });
                self.persist_store();
                let msg = if enabled {
                    i.t("workspace.provider_enabled").to_string()
                } else {
                    i.t("workspace.provider_disabled").to_string()
                };
                self.ui.toast(msg, false);
                for f in files {
                    (self.callbacks.notify)(format!("runtime updated: {}", f.display()));
                }
            }
            Err(e) => {
                self.ui.toast(format!("{e}"), true);
            }
        }
        cx.notify();
    }

    /// Toggle or set a Hermes Agent provider's enabled state in `config.yaml`.
    pub fn set_hermes_provider_enabled(
        &mut self,
        provider_id: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let i = self.i18n;
        let provider = self
            .store
            .store()
            .tool(ToolId::Hermes)
            .providers
            .iter()
            .find(|p| p.id == provider_id)
            .cloned();

        let Some(provider) = provider else {
            let msg = i.t("workspace.provider_not_found").to_string();
            (self.callbacks.notify)(msg);
            cx.notify();
            return;
        };

        let h_paths = aitoolplus_core::hermes::HermesRuntimePaths::from_paths(&self.paths);
        match aitoolplus_core::hermes::set_provider_enabled(&h_paths, &provider, enabled) {
            Ok(files) => {
                let _ = self.store.update(|store| {
                    let section = store.tool_mut(ToolId::Hermes);
                    if let Some(p) = section.providers.iter_mut().find(|p| p.id == provider_id) {
                        p.is_applied = enabled;
                    }
                });
                self.persist_store();
                let msg = if enabled {
                    i.t("workspace.provider_enabled").to_string()
                } else {
                    i.t("workspace.provider_disabled").to_string()
                };
                self.ui.toast(msg, false);
                for f in files {
                    (self.callbacks.notify)(format!("runtime updated: {}", f.display()));
                }
            }
            Err(e) => {
                self.ui.toast(format!("{e}"), true);
            }
        }
        cx.notify();
    }

    /// Toggle or set a DSH provider's enabled state in `settings.yaml`.
    pub fn set_dsh_provider_enabled(
        &mut self,
        provider_id: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let i = self.i18n;
        let provider = self
            .store
            .store()
            .tool(ToolId::Dsh)
            .providers
            .iter()
            .find(|p| p.id == provider_id)
            .cloned();

        let Some(provider) = provider else {
            let msg = i.t("workspace.provider_not_found").to_string();
            (self.callbacks.notify)(msg);
            cx.notify();
            return;
        };

        let d_paths = aitoolplus_core::dsh::DshRuntimePaths::from_paths(&self.paths);
        match aitoolplus_core::dsh::set_provider_enabled(&d_paths, &provider, enabled) {
            Ok(files) => {
                let _ = self.store.update(|store| {
                    let section = store.tool_mut(ToolId::Dsh);
                    if let Some(p) = section.providers.iter_mut().find(|p| p.id == provider_id) {
                        p.is_applied = enabled;
                    }
                });
                self.persist_store();
                let msg = if enabled {
                    i.t("workspace.provider_enabled").to_string()
                } else {
                    i.t("workspace.provider_disabled").to_string()
                };
                self.ui.toast(msg, false);
                for f in files {
                    (self.callbacks.notify)(format!("runtime updated: {}", f.display()));
                }
            }
            Err(e) => {
                self.ui.toast(format!("{e}"), true);
            }
        }
        cx.notify();
    }

    /// Sync all tools' configured providers from store to their live runtime files.
    /// Parity with cc-switch sync_current_to_live.
    pub fn sync_all_tools_to_live(&mut self) {
        let port = self.ui.gateway_status.as_ref().map(|s| s.port);
        aitoolplus_core::providers::sync_all_to_live(&self.paths, self.store.store(), port);
    }

    pub fn current_pi_dropdown_options(&self) -> Vec<String> {
        let Some(field) = self.ui.pi_dropdown_open else {
            return Vec::new();
        };
        let catalog = aitoolplus_core::pi_pages::models_catalog(&self.paths).unwrap_or_default();
        match field {
            crate::pages::PiDropdownField::Provider => catalog.keys().cloned().collect(),
            crate::pages::PiDropdownField::Model => {
                if let Some(p) = &self.ui.pi_ms_provider {
                    catalog.get(p).cloned().unwrap_or_default()
                } else {
                    Vec::new()
                }
            }
            crate::pages::PiDropdownField::Thinking => aitoolplus_core::pi_pages::KNOWN_THINKING_LEVELS
                .iter()
                .map(|s| s.to_string())
                .collect(),
        }
    }

    pub fn step_pi_dropdown(&mut self, delta: isize, cx: &mut Context<Self>) {
        let options = self.current_pi_dropdown_options();
        let query = self.ui.pi_dropdown_search.read(cx).text().trim().to_string();
        let ranked = crate::components::filter_indices(&query, &options);
        self.ui.pi_dropdown_active_index = crate::components::menu_step(self.ui.pi_dropdown_active_index, ranked.len(), delta);
        cx.notify();
    }

    pub fn confirm_pi_dropdown(&mut self, cx: &mut Context<Self>) {
        let Some(field) = self.ui.pi_dropdown_open else {
            return;
        };
        let options = self.current_pi_dropdown_options();
        let query = self.ui.pi_dropdown_search.read(cx).text().trim().to_string();
        let ranked = crate::components::filter_indices(&query, &options);
        if let Some(active) = self.ui.pi_dropdown_active_index {
            if let Some(&opt_idx) = ranked.get(active) {
                if let Some(val) = options.get(opt_idx) {
                    let val = val.clone();
                    match field {
                        crate::pages::PiDropdownField::Provider => {
                            self.ui.pi_ms_provider = Some(val);
                            self.ui.pi_ms_model = None;
                        }
                        crate::pages::PiDropdownField::Model => {
                            self.ui.pi_ms_model = Some(val);
                        }
                        crate::pages::PiDropdownField::Thinking => {
                            self.ui.pi_ms_thinking = Some(val);
                        }
                    }
                    self.ui.pi_dropdown_open = None;
                    self.ui.pi_dropdown_active_index = None;
                    cx.notify();
                }
            }
        }
    }

    pub fn current_opencode_dropdown_options(
        &self,
        query: &str,
    ) -> Vec<aitoolplus_core::adapters::opencode::OpenCodeModelOption> {
        let mut options =
            aitoolplus_core::adapters::opencode::models_catalog_entries(&self.paths)
                .unwrap_or_default();
        let trimmed = query.trim();
        if let Some((prov, model)) = aitoolplus_core::adapters::opencode::split_model_value(trimmed)
            && !options.iter().any(|o| o.value == trimmed)
        {
            let prov_name = options
                .iter()
                .find(|o| o.provider_key == prov)
                .map(|o| o.provider_name.clone())
                .unwrap_or(prov.clone());
            options.push(aitoolplus_core::adapters::opencode::OpenCodeModelOption {
                value: trimmed.to_string(),
                provider_key: prov,
                provider_name: prov_name,
                model_id: model.clone(),
                model_name: model,
            });
        }
        options
    }

    pub fn step_opencode_dropdown(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.ui.opencode_dropdown_open.is_none() {
            return;
        }
        let query = self
            .ui
            .opencode_dropdown_search
            .read(cx)
            .text()
            .trim()
            .to_string();
        let options = self.current_opencode_dropdown_options(&query);
        let search_strings: Vec<String> = options.iter().map(|o| o.search_text()).collect();
        let ranked = crate::components::filter_indices(&query, &search_strings);
        self.ui.opencode_dropdown_active_index =
            crate::components::menu_step(self.ui.opencode_dropdown_active_index, ranked.len(), delta);
        cx.notify();
    }

    pub fn confirm_opencode_dropdown(&mut self, cx: &mut Context<Self>) {
        let Some(field) = self.ui.opencode_dropdown_open else {
            return;
        };
        let query = self
            .ui
            .opencode_dropdown_search
            .read(cx)
            .text()
            .trim()
            .to_string();
        let options = self.current_opencode_dropdown_options(&query);
        let search_strings: Vec<String> = options.iter().map(|o| o.search_text()).collect();
        let ranked = crate::components::filter_indices(&query, &search_strings);
        if let Some(active) = self.ui.opencode_dropdown_active_index
            && let Some(&opt_idx) = ranked.get(active)
            && let Some(opt) = options.get(opt_idx)
        {
            let val = opt.value.clone();
            match field {
                crate::pages::OpenCodeDropdownField::Model => {
                    self.ui.opencode_ms_model = Some(val);
                }
                crate::pages::OpenCodeDropdownField::SmallModel => {
                    self.ui.opencode_ms_small_model = Some(val);
                }
            }
            self.ui.opencode_dropdown_open = None;
            self.ui.opencode_dropdown_active_index = None;
            cx.notify();
        }
    }

    pub fn openclaw_store_provider_names(&self) -> std::collections::HashMap<String, String> {
        self.store
            .store()
            .tool(ToolId::OpenClaw)
            .providers
            .iter()
            .filter(|p| !p.name.trim().is_empty())
            .map(|p| {
                (
                    aitoolplus_core::adapters::openclaw::provider_key_for(p),
                    p.name.trim().to_string(),
                )
            })
            .collect()
    }

    pub fn current_openclaw_dropdown_options(
        &self,
        query: &str,
    ) -> Vec<aitoolplus_core::adapters::openclaw::OpenClawModelOption> {
        let names = self.openclaw_store_provider_names();
        let mut options =
            aitoolplus_core::adapters::openclaw::models_catalog_entries(&self.paths, &names)
                .unwrap_or_default();
        let trimmed = query.trim();
        if let Some((prov, model)) = aitoolplus_core::adapters::openclaw::split_model_value(trimmed)
            && !options.iter().any(|o| o.value == trimmed)
        {
            let prov_name = options
                .iter()
                .find(|o| o.provider_key == prov)
                .map(|o| o.provider_name.clone())
                .or_else(|| names.get(&prov).cloned())
                .unwrap_or(prov.clone());
            options.push(aitoolplus_core::adapters::openclaw::OpenClawModelOption {
                value: trimmed.to_string(),
                provider_key: prov,
                provider_name: prov_name,
                model_id: model.clone(),
                model_name: model,
            });
        }
        options
    }

    pub fn step_openclaw_dropdown(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.ui.openclaw_dropdown_open.is_none() {
            return;
        }
        let query = self
            .ui
            .openclaw_dropdown_search
            .read(cx)
            .text()
            .trim()
            .to_string();
        let options = self.current_openclaw_dropdown_options(&query);
        let search_strings: Vec<String> = options.iter().map(|o| o.search_text()).collect();
        let ranked = crate::components::filter_indices(&query, &search_strings);
        self.ui.openclaw_dropdown_active_index =
            crate::components::menu_step(self.ui.openclaw_dropdown_active_index, ranked.len(), delta);
        cx.notify();
    }

    pub fn confirm_openclaw_dropdown(&mut self, cx: &mut Context<Self>) {
        let Some(field) = self.ui.openclaw_dropdown_open else {
            return;
        };
        let query = self
            .ui
            .openclaw_dropdown_search
            .read(cx)
            .text()
            .trim()
            .to_string();
        let options = self.current_openclaw_dropdown_options(&query);
        let search_strings: Vec<String> = options.iter().map(|o| o.search_text()).collect();
        let ranked = crate::components::filter_indices(&query, &search_strings);
        if let Some(active) = self.ui.openclaw_dropdown_active_index
            && let Some(&opt_idx) = ranked.get(active)
            && let Some(opt) = options.get(opt_idx)
        {
            let val = opt.value.clone();
            match field {
                crate::pages::OpenClawDropdownField::Primary => {
                    self.ui.openclaw_ms_primary = Some(val);
                }
                crate::pages::OpenClawDropdownField::Fallback => {
                    self.ui.openclaw_ms_fallbacks.retain(|v| v != &val);
                    self.ui.openclaw_ms_fallbacks.insert(0, val);
                }
            }
            self.ui.openclaw_dropdown_open = None;
            self.ui.openclaw_dropdown_active_index = None;
            cx.notify();
        }
    }

    pub fn get_ranked_provider_models<'a>(
        fetched_models: &'a [aitoolplus_core::api_hub::FetchedModel],
        query: &str,
    ) -> (
        Vec<String>,
        std::collections::HashMap<String, Vec<&'a aitoolplus_core::api_hub::FetchedModel>>,
        Vec<&'a aitoolplus_core::api_hub::FetchedModel>,
    ) {
        let filtered = crate::components::filter_models(query, fetched_models);
        let mut vendor_order: Vec<String> = Vec::new();
        let mut grouped: std::collections::HashMap<String, Vec<&aitoolplus_core::api_hub::FetchedModel>> =
            std::collections::HashMap::new();
        for m in &filtered {
            let vendor = m.owned_by.clone().unwrap_or_else(|| "Other".to_string());
            if !grouped.contains_key(&vendor) {
                vendor_order.push(vendor.clone());
            }
            grouped.entry(vendor).or_default().push(m);
        }
        let mut flat: Vec<&aitoolplus_core::api_hub::FetchedModel> = Vec::new();
        for v in &vendor_order {
            if let Some(models) = grouped.get(v) {
                for m in models {
                    flat.push(*m);
                }
            }
        }
        (vendor_order, grouped, flat)
    }

    pub fn step_provider_model_dropdown(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(dialog) = self.ui.provider_dialog.as_mut() else { return; };
        if dialog.active_model_dropdown.is_none() { return; };
        let query = dialog.model_search.read(cx).text().trim().to_string();
        let (_, _, flat) = Self::get_ranked_provider_models(&dialog.fetched_models, &query);
        dialog.model_dropdown_active_index =
            crate::components::menu_step(dialog.model_dropdown_active_index, flat.len(), delta);
        cx.notify();
    }

    pub fn apply_provider_model_selection(
        &mut self,
        target_id: &str,
        selected_id: &str,
        selected_disp: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = self.ui.provider_dialog.as_mut() else { return; };
        let matched_cl = dialog
            .fetched_models
            .iter()
            .find(|m| m.id == selected_id)
            .and_then(|m| m.context_length);

        let new_disp_name = selected_disp
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(selected_id);

        if target_id == "claude_model"
            || target_id == "default_model"
            || target_id == "codex_default_model"
            || target_id == "primary"
        {
            dialog.model.update(cx, |inp, cx| inp.set_text(selected_id, cx));
        } else if target_id == "sonnet" {
            dialog.sonnet_model.update(cx, |inp, cx| inp.set_text(selected_id, cx));
            dialog.sonnet_name.update(cx, |inp, cx| inp.set_text(new_disp_name, cx));
        } else if target_id == "opus" {
            dialog.opus_model.update(cx, |inp, cx| inp.set_text(selected_id, cx));
            dialog.opus_name.update(cx, |inp, cx| inp.set_text(new_disp_name, cx));
        } else if target_id == "haiku" {
            dialog.haiku_model.update(cx, |inp, cx| inp.set_text(selected_id, cx));
            dialog.haiku_name.update(cx, |inp, cx| inp.set_text(new_disp_name, cx));
        } else if target_id == "fable" {
            dialog.fable_model.update(cx, |inp, cx| inp.set_text(selected_id, cx));
            dialog.fable_name.update(cx, |inp, cx| inp.set_text(new_disp_name, cx));
        } else if target_id == "subagent" {
            dialog.subagent_model.update(cx, |inp, cx| inp.set_text(selected_id, cx));
        } else if let Some(idx_str) = target_id.strip_prefix("pi_") {
            if let Ok(idx) = idx_str.parse::<usize>() {
                let api_fmt = dialog.pi_api_format.clone();
                if let Some(pi_m) = dialog.pi_models.get_mut(idx) {
                    pi_m.id.update(cx, |inp, cx| inp.set_text(selected_id, cx));
                    pi_m.name.update(cx, |inp, cx| inp.set_text(new_disp_name, cx));
                    if let Some(cl) = matched_cl {
                        pi_m.context_window.update(cx, |inp, cx| inp.set_text(cl.to_string(), cx));
                    }
                    if let Some((inferred_map, adaptive)) =
                        crate::pages::tool_page::infer_pi_thinking_profile(&selected_id, &api_fmt)
                    {
                        pi_m.reasoning = true;
                        if adaptive {
                            pi_m.force_adaptive_thinking = true;
                        }
                        if pi_m.raw_thinking_level_map.as_ref().map(|m| m.is_empty()).unwrap_or(true) {
                            crate::pages::tool_page::sync_pi_thinking_level_inputs(
                                &pi_m.thinking_level_inputs,
                                Some(&inferred_map),
                                cx,
                            );
                            pi_m.raw_thinking_level_map = Some(inferred_map);
                        }
                    }
                }
            }
        } else if let Some(idx_str) = target_id
            .strip_prefix("codex_row_")
            .or_else(|| target_id.strip_prefix("codex_"))
        {
            if let Ok(idx) = idx_str.parse::<usize>() {
                if let Some(cdx_m) = dialog.codex_catalog_models.get_mut(idx) {
                    let inferred_levels =
                        crate::pages::tool_page::infer_codex_reasoning_levels(&selected_id);
                    cdx_m.model.update(cx, |inp, cx| inp.set_text(selected_id, cx));
                    cdx_m.display_name.update(cx, |inp, cx| inp.set_text(new_disp_name, cx));
                    if let Some(cl) = matched_cl {
                        cdx_m.context_window.update(cx, |inp, cx| inp.set_text(cl.to_string(), cx));
                    }
                    if cdx_m.reasoning_levels.trim().is_empty() && !inferred_levels.is_empty() {
                        cdx_m.reasoning_levels = inferred_levels;
                    }
                }
            }
        } else if let Some(idx_str) = target_id.strip_prefix("rewrite_req_") {
            if let Ok(idx) = idx_str.parse::<usize>() {
                if let Some(rw) = dialog.model_rewrites.get_mut(idx) {
                    rw.from.update(cx, |inp, cx| inp.set_text(selected_id, cx));
                }
            }
        } else if let Some(idx_str) = target_id.strip_prefix("rewrite_target_") {
            if let Ok(idx) = idx_str.parse::<usize>() {
                if let Some(rw) = dialog.model_rewrites.get_mut(idx) {
                    rw.to.update(cx, |inp, cx| inp.set_text(selected_id, cx));
                }
            }
        }
        dialog.active_model_dropdown = None;
        dialog.model_dropdown_active_index = None;
        let msg = self.i18n.raw(
            &format!("已选择模型: {selected_id}"),
            &format!("Selected model: {selected_id}"),
        ).to_string();
        self.ui.toast(msg, false);
        cx.notify();
    }

    pub fn confirm_provider_model_dropdown(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.ui.provider_dialog.as_ref() else { return; };
        let Some(target_id) = dialog.active_model_dropdown.clone() else { return; };
        let query = dialog.model_search.read(cx).text().trim().to_string();
        let (_, _, flat) = Self::get_ranked_provider_models(&dialog.fetched_models, &query);
        let Some(active_idx) = dialog.model_dropdown_active_index else { return; };
        let Some(m) = flat.get(active_idx) else { return; };
        let selected_id = m.id.clone();
        let selected_disp = m.display_name.clone();

        self.apply_provider_model_selection(&target_id, &selected_id, selected_disp.as_deref(), cx);
    }

    pub fn open_codex_unify_dialog(&mut self, target_state: bool, cx: &mut Context<Self>) {
        if target_state {
            self.ui.codex_unify_dialog = Some(pages::CodexUnifyDialogState::Enable {
                migrate_existing: false,
                busy: false,
            });
        } else {
            let has_backup =
                aitoolplus_core::codex_history::has_codex_official_history_unify_backup(&self.paths)
                || self.settings.codex_unify_migrate_existing;
            self.ui.codex_unify_dialog = Some(pages::CodexUnifyDialogState::Disable {
                has_backup,
                restore_backup: true,
                busy: false,
            });
        }
        cx.notify();
    }

    pub fn enable_codex_unified_history(
        &mut self,
        migrate_existing: bool,
        cx: &mut Context<Self>,
    ) {
        if migrate_existing {
            if let Some(pages::CodexUnifyDialogState::Enable { ref mut busy, .. }) =
                self.ui.codex_unify_dialog
            {
                *busy = true;
                cx.notify();
            }

            let paths = self.paths.clone();
            let weak = cx.entity().downgrade();
            cx.spawn(async move |_this, cx| {
                let res = cx
                    .background_spawn(async move {
                        aitoolplus_core::codex_history::migrate_codex_official_history_unify(&paths)
                    })
                    .await;

                let _ = weak.update(cx, |ws: &mut Workspace, cx| {
                    ws.ui.codex_unify_dialog = None;
                    ws.settings.codex_unify_session_history = true;
                    ws.settings.codex_unify_migrate_existing = true;
                    unsafe {
                        std::env::set_var("AITOOLPLUS_CODEX_UNIFY_HISTORY", "1");
                    }
                    ws.reapply_active_codex_provider();

                    let i = ws.i18n;
                    match res {
                        Ok(outcome) => {
                            ws.settings.codex_official_history_unify_migration = Some(
                                aitoolplus_core::codex_history::CodexOfficialHistoryUnifyMigration {
                                    completed_at: chrono::Utc::now().to_rfc3339(),
                                    target_provider_id:
                                        aitoolplus_core::codex_history::UNIFIED_CODEX_MODEL_PROVIDER_ID
                                            .to_string(),
                                    migrated_jsonl_files: outcome.migrated_jsonl_files,
                                    migrated_state_rows: outcome.migrated_state_rows,
                                    codex_config_dir: Some(
                                        aitoolplus_core::codex_history::canonical_dir_string(
                                            &ws.paths.tool_root(ToolId::Codex),
                                        ),
                                    ),
                                },
                            );
                            (ws.callbacks.save_settings)(&ws.settings);
                            let msg = i.raw(
                                format!(
                                    "已开启统一会话历史（迁入 {} 个会话文件、{} 条索引记录）",
                                    outcome.migrated_jsonl_files, outcome.migrated_state_rows
                                ),
                                format!(
                                    "Unified session history enabled (migrated {} session files, {} index records)",
                                    outcome.migrated_jsonl_files, outcome.migrated_state_rows
                                ),
                            );
                            (ws.callbacks.notify)(msg.to_string());
                        }
                        Err(err) => {
                            (ws.callbacks.save_settings)(&ws.settings);
                            let msg = i.raw(format!("操作失败: {err}"), format!("Operation failed: {err}"));
                            (ws.callbacks.notify)(msg.to_string());
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            self.ui.codex_unify_dialog = None;
            self.settings.codex_unify_session_history = true;
            self.settings.codex_unify_migrate_existing = false;
            unsafe {
                std::env::set_var("AITOOLPLUS_CODEX_UNIFY_HISTORY", "1");
            }
            (self.callbacks.save_settings)(&self.settings);
            self.reapply_active_codex_provider();
            let msg = self.i18n.t("settings_import.unify_codex_session_history");
            (self.callbacks.notify)(format!("已开启 {}", msg));
            cx.notify();
        }
    }

    pub fn disable_codex_unified_history(
        &mut self,
        restore_backup: bool,
        cx: &mut Context<Self>,
    ) {
        if restore_backup {
            if let Some(pages::CodexUnifyDialogState::Disable { ref mut busy, .. }) =
                self.ui.codex_unify_dialog
            {
                *busy = true;
                cx.notify();
            }

            let paths = self.paths.clone();
            let weak = cx.entity().downgrade();
            cx.spawn(async move |_this, cx| {
                let res = cx
                    .background_spawn(async move {
                        aitoolplus_core::codex_history::restore_codex_official_history_from_backups(
                            &paths,
                        )
                    })
                    .await;

                let _ = weak.update(cx, |ws: &mut Workspace, cx| {
                    ws.ui.codex_unify_dialog = None;
                    ws.settings.codex_unify_session_history = false;
                    ws.settings.codex_unify_migrate_existing = false;
                    ws.settings.codex_official_history_unify_migration = None;
                    unsafe {
                        std::env::set_var("AITOOLPLUS_CODEX_UNIFY_HISTORY", "0");
                    }
                    (ws.callbacks.save_settings)(&ws.settings);
                    ws.reapply_active_codex_provider();

                    let i = ws.i18n;
                    match res {
                        Ok(outcome) => {
                            if outcome.skipped_reason.as_deref() == Some("nothing_to_restore")
                                || outcome.skipped_reason.as_deref() == Some("no_backup_ledger")
                            {
                                let msg = i.t("settings_import.unify_codex_restore_nothing");
                                (ws.callbacks.notify)(msg.to_string());
                            } else {
                                let msg = i.raw(
                                    format!(
                                        "已按备份还原官方会话历史（{} 个会话文件、{} 条索引记录）",
                                        outcome.restored_jsonl_files, outcome.restored_state_rows
                                    ),
                                    format!(
                                        "Restored official history from backup ({} session files, {} index records)",
                                        outcome.restored_jsonl_files, outcome.restored_state_rows
                                    ),
                                );
                                (ws.callbacks.notify)(msg.to_string());
                            }
                        }
                        Err(err) => {
                            let msg = i.raw(format!("操作失败: {err}"), format!("Operation failed: {err}"));
                            (ws.callbacks.notify)(msg.to_string());
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            self.ui.codex_unify_dialog = None;
            self.settings.codex_unify_session_history = false;
            self.settings.codex_unify_migrate_existing = false;
            self.settings.codex_official_history_unify_migration = None;
            unsafe {
                std::env::set_var("AITOOLPLUS_CODEX_UNIFY_HISTORY", "0");
            }
            (self.callbacks.save_settings)(&self.settings);
            self.reapply_active_codex_provider();
            let msg = self.i18n.t("settings_import.unify_codex_session_history");
            (self.callbacks.notify)(format!("已关闭 {}", msg));
            cx.notify();
        }
    }

    pub fn reapply_active_codex_provider(&mut self) {
        let applied_provider = self
            .store
            .store()
            .tool(ToolId::Codex)
            .providers
            .iter()
            .find(|p| p.is_applied && !p.is_disabled)
            .cloned();
        if let Some(p) = applied_provider {
            let common = self.store.store().tool(ToolId::Codex).common_config.clone();
            let adapter = aitoolplus_core::adapters::adapter_for(ToolId::Codex);
            let ctx = aitoolplus_core::adapters::ApplyCtx {
                paths: &self.paths,
                common_config: &common,
                provider: &p,
                strategy: aitoolplus_core::config::MergeStrategy::default(),
                provider_optional: false,
            };
            let _ = adapter.apply(&ctx);
        }
    }
}

#[allow(dead_code)]
fn parse_macos_interface_style_is_dark(output: &str) -> bool {
    output.trim().eq_ignore_ascii_case("dark")
}

#[allow(dead_code)]
fn parse_xdg_portal_color_scheme_is_dark(output: &str) -> Option<bool> {
    let tokens: Vec<&str> = output.split_whitespace().collect();
    for pair in tokens.windows(2) {
        if pair[0] == "uint32" {
            match pair[1] {
                "1" => return Some(true),
                "2" => return Some(false),
                "0" => return None,
                _ => {}
            }
        }
    }
    None
}

#[allow(dead_code)]
fn parse_gsettings_color_scheme_is_dark(output: &str) -> Option<bool> {
    let lower = output
        .trim()
        .trim_matches('\'')
        .trim_matches('"')
        .to_ascii_lowercase();
    if lower.contains("prefer-dark") {
        Some(true)
    } else if lower.contains("prefer-light") {
        Some(false)
    } else {
        None
    }
}

#[allow(dead_code)]
fn parse_gtk_theme_name_is_dark(theme: &str) -> Option<bool> {
    let cleaned = theme.trim().trim_matches('\'').trim_matches('"').trim();
    if cleaned.is_empty() {
        return None;
    }
    let lower = cleaned.to_ascii_lowercase();
    if lower.contains("-dark") || lower.contains(":dark") || lower.ends_with("dark") {
        Some(true)
    } else {
        Some(false)
    }
}

#[allow(dead_code)]
fn parse_kdeglobals_is_dark(content: &str) -> Option<bool> {
    let mut look_and_feel: Option<bool> = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
            continue;
        }
        if let Some(val) = trimmed.strip_prefix("ColorScheme=") {
            let val = val.trim();
            if !val.is_empty() {
                return Some(val.to_ascii_lowercase().contains("dark"));
            }
        } else if let Some(val) = trimmed.strip_prefix("LookAndFeelPackage=") {
            let val = val.trim();
            if !val.is_empty() {
                look_and_feel = Some(val.to_ascii_lowercase().contains("dark"));
            }
        }
    }
    look_and_feel
}

/// Whether the OS prefers dark mode across Windows, macOS, and Linux desktops.
fn system_prefers_dark() -> bool {
    #[cfg(target_os = "windows")]
    {
        // AppsUseLightTheme == 0 means dark
        use windows::Win32::System::Registry::RegGetValueW;
        use windows::core::PCWSTR;
        let key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let value: Vec<u16> = "AppsUseLightTheme"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut data: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let ok = unsafe {
            RegGetValueW(
                windows::Win32::System::Registry::HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
                windows::Win32::System::Registry::REG_ROUTINE_FLAGS(2), // RRF_RT_REG_DWORD
                None,
                Some(&mut data as *mut u32 as _),
                Some(&mut size),
            )
        };
        ok == windows::Win32::Foundation::ERROR_SUCCESS && data == 0
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleInterfaceStyle"])
            .output()
            && out.status.success()
        {
            return parse_macos_interface_style_is_dark(&String::from_utf8_lossy(&out.stdout));
        }
        false
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        if let Ok(out) = std::process::Command::new("dbus-send")
            .args([
                "--session",
                "--print-reply=literal",
                "--dest=org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Settings.Read",
                "string:org.freedesktop.appearance",
                "string:color-scheme",
            ])
            .output()
            && out.status.success()
            && let Some(is_dark) =
                parse_xdg_portal_color_scheme_is_dark(&String::from_utf8_lossy(&out.stdout))
        {
            return is_dark;
        }

        if let Ok(out) = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "color-scheme"])
            .output()
            && out.status.success()
            && let Some(is_dark) =
                parse_gsettings_color_scheme_is_dark(&String::from_utf8_lossy(&out.stdout))
        {
            return is_dark;
        }

        if let Ok(out) = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "gtk-theme"])
            .output()
            && out.status.success()
            && let Some(is_dark) =
                parse_gtk_theme_name_is_dark(&String::from_utf8_lossy(&out.stdout))
        {
            return is_dark;
        }

        let kdeglobals_path = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .map(|h| std::path::PathBuf::from(h).join(".config"))
            })
            .map(|dir| dir.join("kdeglobals"));
        if let Some(path) = kdeglobals_path
            && let Ok(content) = std::fs::read_to_string(path)
            && let Some(is_dark) = parse_kdeglobals_is_dark(&content)
        {
            return is_dark;
        }

        if let Ok(gtk_theme) = std::env::var("GTK_THEME")
            && let Some(is_dark) = parse_gtk_theme_name_is_dark(&gtk_theme)
        {
            return is_dark;
        }

        false
    }
}

struct WorkspaceUpdateHost<'a> {
    weak: gpui::WeakEntity<Workspace>,
    cx: &'a mut gpui::AsyncApp,
}

impl aitoolplus_core::updater::AutoUpdateHost for WorkspaceUpdateHost<'_> {
    fn sleep(&mut self, duration: std::time::Duration) -> impl std::future::Future<Output = ()> {
        self.cx.background_executor().timer(duration)
    }

    async fn run_check(&mut self) -> aitoolplus_core::updater::AutoUpdateStep {
        match perform_background_update_check(&self.weak, self.cx).await {
            Ok(true) => aitoolplus_core::updater::AutoUpdateStep::Handled,
            Ok(false) => aitoolplus_core::updater::AutoUpdateStep::RetryableFailure,
            Err(()) => aitoolplus_core::updater::AutoUpdateStep::Stop,
        }
    }

    async fn should_poll(&mut self, check_interval: chrono::Duration) -> Option<bool> {
        self.weak
            .update(self.cx, |ws, _cx| {
                ws.settings.auto_update_check_enabled
                    && !ws.ui.update_checking
                    && aitoolplus_core::updater::is_auto_update_check_due_duration(
                        ws.settings.last_update_check_time.as_deref(),
                        chrono::Utc::now(),
                        check_interval,
                    )
            })
            .ok()
    }
}

/// Run one background update check obeying the user's mirror & custom API settings.
/// Returns `Ok(true)` if handled (or disabled), `Ok(false)` on transient network failure,
/// and `Err(())` if the `Workspace` entity was dropped.
async fn perform_background_update_check(
    weak_upd: &gpui::WeakEntity<Workspace>,
    cx: &mut gpui::AsyncApp,
) -> Result<bool, ()> {
    let params = weak_upd
        .update(cx, |ws, _cx| {
            if !ws.settings.auto_update_check_enabled {
                return None;
            }
            Some((
                ws.settings.custom_update_api_url.clone(),
                ws.settings.update_mirror,
                ws.settings.custom_update_mirror_url.clone(),
            ))
        })
        .map_err(|_| ())?;

    let Some((custom_api, mirror, custom_prefix)) = params else {
        return Ok(true);
    };

    let result = cx
        .background_spawn(async move {
            if !custom_api.trim().is_empty() {
                aitoolplus_core::updater::check_latest_at(
                    &custom_api,
                    env!("CARGO_PKG_VERSION"),
                )
            } else {
                aitoolplus_core::updater::check_latest_with_mirror(
                    env!("CARGO_PKG_VERSION"),
                    mirror,
                    &custom_prefix,
                )
            }
        })
        .await;

    match result {
        Ok(info) => {
            weak_upd
                .update(cx, |ws, cx| {
                    ws.settings.last_update_check_time = Some(chrono::Utc::now().to_rfc3339());
                    (ws.callbacks.save_settings)(&ws.settings);
                    if info.update_available
                        && ws.settings.dismissed_update_version.as_deref()
                            != Some(&info.latest_version)
                    {
                        ws.ui.update_info = Some(info);
                        cx.notify();
                    }
                })
                .map_err(|_| ())?;
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}

/// Public re-export for pages modules.
pub fn system_prefers_dark_pub() -> bool {
    system_prefers_dark()
}

impl gpui::Focusable for Workspace {
    fn focus_handle(&self, _cx: &gpui::App) -> gpui::FocusHandle {
        // The workspace delegates focus to whichever page input is active;
        // a root handle keeps window focus requests valid.
        self.root_focus.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar = self.sidebar(window, cx);
        let is_session_open = self.ui.open_session.is_some() || self.ui.antigravity_open_session.is_some();
        let topbar = if is_session_open {
            self.compact_window_bar(window)
        } else {
            Some(self.topbar(window, cx))
        };
        let content = self.page_content(cx);

        let mut right_col = div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_col();

        if let Some(tb) = topbar {
            right_col = right_col.child(tb);
        }
        right_col = right_col.child(content);

        let base = div()
            .size_full()
            .flex()
            .bg(self.theme.bg)
            .text_color(self.theme.text_primary)
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|ws, _, _, cx| {
                    if let Some(dragging) = ws.ui.drag_reorder.take() {
                        match dragging {
                            crate::pages::DragReorderState::Provider { tool, from_index, hover_index } => {
                                if let Some(to) = hover_index {
                                    ws.reorder_provider(tool, from_index, to, cx);
                                }
                            }
                            crate::pages::DragReorderState::GatewayFailover { cli, from_pos, hover_pos } => {
                                if let Some(to) = hover_pos {
                                    ws.reorder_gateway_failover_candidate(cli, from_pos, to, cx);
                                }
                            }
                            crate::pages::DragReorderState::AntigravityAccount { from_index, hover_index } => {
                                if let Some(to) = hover_index {
                                    ws.reorder_antigravity_account(from_index, to, cx);
                                }
                            }
                        }
                        cx.notify();
                    }
                }),
            )
            .child(sidebar)
            .child(right_col);

        // Modals render at the root as overlays (flyclip GPUI guideline #3).
        let modal_open = self.ui.modal_active();
        let modals = if modal_open {
            // clone dialog states so they persist across frames until explicitly closed
            let dialogs = self.ui.provider_dialog.clone();
            let prompts = self.ui.prompt_dialog.clone();
            let mcps = self.ui.mcp_dialog.clone();
            let confirms = self.ui.confirm.clone();
            let renames = self.ui.rename_dialog.clone();
            let session_cleanups = self.ui.session_cleanup_dialog.clone();
            let backup_renames = self.ui.backup_rename_dialog.clone();
            let runtime_edits = self.ui.runtime_edit_dialog.clone();
            let skill_details = self.ui.skill_detail_dialog.clone();
            let selected_skill_id = self.ui.selected_skill_id.clone();
            let skill_editing_metadata = self.ui.skill_editing_metadata.clone();
            let skill_adding_tag = self.ui.skill_adding_tag.clone();
            let skill_git_modal = self.ui.skill_git_modal.clone();
            let skill_multi_select_modal = self.ui.skill_multi_select_modal.clone();
            let skill_store_repo_manager_open = self.ui.skill_store_repo_manager_open;
            let selected_mcp_id = self.ui.selected_mcp_id.clone();
            let mcp_import_json = self.ui.mcp_import_json_modal.clone();
            let mcp_import_existing = self.ui.mcp_import_existing_modal;
            let mcp_editing_metadata = self.ui.mcp_editing_metadata.clone();
            let mcp_adding_tag = self.ui.mcp_adding_tag.clone();
            let antigravity_dialog = self.ui.antigravity_dialog.clone();
            let antigravity_details = self.ui.antigravity_details_account.clone();
            let antigravity_device = self.ui.antigravity_device_account.clone();
            let antigravity_label_edit = self.ui.antigravity_editing_label.clone();
            let update_install_confirm = self.ui.update_install_confirm_dialog.clone();
            let codex_unify = self.ui.codex_unify_dialog.clone();
            let gateway_selected_req = self.ui.gateway_selected_request.clone();
            let usage_editing_pricing = self.ui.usage_editing_pricing.clone();
            let mut out = vec![];
            if let Some(d) = dialogs {
                out.push(pages::tool_page::render_provider_dialog(d, self, cx));
            }
            if let Some(d) = prompts {
                out.push(pages::tool_page::render_prompt_dialog(d, self, cx));
            }
            if let Some(d) = mcps {
                out.push(pages::mcp_page::render_mcp_dialog(d, self, cx));
            }
            if let Some(d) = confirms {
                out.push(pages::render_confirm_dialog(d, self, cx));
            }
            if let Some(d) = codex_unify {
                out.push(pages::render_codex_unify_dialog(d, self, cx));
            }
            if let Some((meta, input)) = renames {
                out.push(pages::tool_page::render_rename_dialog(
                    meta, input, self, cx,
                ));
            }
            if let Some(cleanup_state) = session_cleanups {
                out.push(pages::tool_page::render_session_cleanup_dialog(
                    cleanup_state,
                    self,
                    cx,
                ));
            }
            if let Some((path, input)) = backup_renames {
                out.push(pages::settings_page::render_backup_rename_dialog(
                    path, input, self, cx,
                ));
            }
            if let Some((path, editor)) = runtime_edits {
                out.push(pages::tool_page::render_runtime_edit_dialog(
                    path, editor, self, cx,
                ));
            }
            if let Some(detail) = skill_details {
                out.push(pages::skills_page::render_skill_detail_dialog(
                    detail, self, cx,
                ));
            }
            if let Some(selected_id) = selected_skill_id {
                out.push(pages::skills_page::render_skill_detail_drawer(
                    &selected_id, self, cx,
                ));
            }
            if let Some((skill_id, group_input, note_input)) = skill_editing_metadata {
                out.push(pages::skills_page::render_skill_metadata_modal(
                    skill_id, group_input, note_input, self, cx,
                ));
            }
            if let Some((skill_id, tag_input)) = skill_adding_tag {
                out.push(pages::skills_page::render_skill_add_tag_modal(
                    skill_id, tag_input, self, cx,
                ));
            }
            if let Some(input) = skill_git_modal {
                out.push(pages::skills_page::render_skill_git_modal(
                    input, self, cx,
                ));
            }
            if let Some(multi_modal) = skill_multi_select_modal {
                out.push(pages::skills_page::render_skill_multi_select_modal(
                    multi_modal, self, cx,
                ));
            }
            if skill_store_repo_manager_open {
                out.push(pages::skills_page::render_skill_repo_manager_modal(
                    self, cx,
                ));
            }
            if let Some(mcp_id) = selected_mcp_id {
                out.push(pages::mcp_page::render_mcp_detail_drawer(
                    &mcp_id, self, cx,
                ));
            }
            if let Some(json_editor) = mcp_import_json {
                out.push(pages::mcp_page::render_mcp_import_json_modal(
                    json_editor, self, cx,
                ));
            }
            if mcp_import_existing {
                out.push(pages::mcp_page::render_mcp_import_existing_modal(
                    self, cx,
                ));
            }
            if let Some((mcp_id, group_input, note_input)) = mcp_editing_metadata {
                out.push(pages::mcp_page::render_mcp_metadata_modal(
                    mcp_id, group_input, note_input, self, cx,
                ));
            }
            if let Some((mcp_id, tag_input)) = mcp_adding_tag {
                out.push(pages::mcp_page::render_mcp_add_tag_modal(
                    mcp_id, tag_input, self, cx,
                ));
            }
            if let Some(d) = antigravity_dialog {
                out.push(pages::antigravity_page::render_add_account_dialog(&d, self, cx));
            }
            if let Some(acc) = antigravity_details {
                out.push(pages::antigravity_page::render_account_details_dialog(&acc, self, cx));
            }
            if let Some((acc, prof)) = antigravity_device {
                out.push(pages::antigravity_page::render_device_fingerprint_dialog(&acc, prof, self, cx));
            }
            if let Some((id, input)) = antigravity_label_edit {
                out.push(pages::antigravity_page::render_label_edit_dialog(&id, input, self, cx));
            }
            if let Some(path) = update_install_confirm {
                out.push(pages::render_update_install_dialog(path, self, cx));
            }
            if let Some(req_detail) = gateway_selected_req {
                out.push(pages::gateway_page::render_request_detail_modal(&req_detail, self, cx));
            }
            if let Some(d) = usage_editing_pricing {
                out.push(pages::usage_page::render_usage_pricing_dialog(d, self, cx));
            }
            out
        } else {
            vec![]
        };
        let toast_el = pages::render_toast(self, cx);
        let mut root = div().relative().size_full().child(base);
        if modal_open {
            root = root.children(modals);
        }
        if let Some(toast) = toast_el {
            root = root.child(toast);
        }
        root
    }
}

struct UsageSnapshot {
    summary: Option<aitoolplus_core::usage::UsageSummary>,
    apps: Option<Vec<aitoolplus_core::usage::UsageSummaryByApp>>,
    trends: Option<Vec<aitoolplus_core::usage::DailyStats>>,
    providers: Option<Vec<aitoolplus_core::usage::ProviderStats>>,
    provider_options: Option<Vec<aitoolplus_core::usage::ProviderStats>>,
    models: Option<Vec<aitoolplus_core::usage::ModelStats>>,
    model_options: Option<Vec<aitoolplus_core::usage::ModelStats>>,
    logs: Option<aitoolplus_core::usage::PaginatedLogs>,
    pricing: Option<Vec<aitoolplus_core::usage::ModelPricingInfo>>,
    configs: Option<Vec<aitoolplus_core::usage::AppPricingConfig>>,
    unpriced_models: Option<Vec<String>>,
}

impl Workspace {
    pub fn ensure_usage_db(&mut self) -> Option<aitoolplus_core::usage::UsageDb> {
        if self.ui.usage_db.is_none() {
            match aitoolplus_core::usage::UsageDb::open(&self.paths) {
                Ok(db) => {
                    self.ui.usage_db = Some(db);
                }
                Err(e) => {
                    tracing::error!("Failed to open usage database: {e}");
                    return None;
                }
            }
        }
        self.ui.usage_db.clone()
    }

    pub fn refresh_usage_data(&mut self, cx: &mut Context<Self>) {
        if self.ui.usage_refreshing {
            self.ui.usage_refresh_pending = true;
            return;
        }
        self.ui.usage_refresh_pending = false;
        self.ui.usage_data_dirty = false;
        self.ui.usage_last_refresh_at = Some(std::time::Instant::now());
        let Some(db) = self.ensure_usage_db() else {
            return;
        };
        let (start_ts, end_ts) = self.ui.usage_range.timestamps();
        let allowed_apps =
            aitoolplus_core::usage::usage_app_types_for_visible_tools(&self.settings.visible_tools);
        if self
            .ui
            .usage_app_filter
            .as_deref()
            .is_some_and(|cur| !allowed_apps.iter().any(|a| a == cur))
        {
            self.ui.usage_app_filter = None;
            self.ui.usage_provider_filter = None;
            self.ui.usage_model_filter = None;
            self.ui.usage_page = 0;
        }
        let app_type = self.ui.usage_app_filter.clone();
        let provider_name = self.ui.usage_provider_filter.clone();
        let model = self.ui.usage_model_filter.clone();
        let status_code = self.ui.usage_status_filter;
        let page = self.ui.usage_page;
        self.ui.usage_refresh_gen = self.ui.usage_refresh_gen.wrapping_add(1);
        let generation = self.ui.usage_refresh_gen;
        self.ui.usage_refreshing = true;
        cx.notify();
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_this, cx| {
            let snap = cx
                .background_spawn(async move {
                    let app = app_type.as_deref();
                    let allowed = Some(allowed_apps.as_slice());
                    let provider = provider_name.as_deref();
                    let model_filter = model.as_deref();
                    let providers = db
                        .get_provider_stats_scoped(
                            start_ts,
                            end_ts,
                            app,
                            allowed,
                            provider,
                            model_filter,
                        )
                        .ok();
                    let provider_options = if provider.is_none() && model_filter.is_none() {
                        providers.clone()
                    } else {
                        db.get_provider_stats_scoped(start_ts, end_ts, app, allowed, None, None)
                            .ok()
                    };
                    let models = db
                        .get_model_stats_scoped(
                            start_ts,
                            end_ts,
                            app,
                            allowed,
                            provider,
                            model_filter,
                        )
                        .ok();
                    let model_options = if model_filter.is_none() {
                        models.clone()
                    } else {
                        db.get_model_stats_scoped(start_ts, end_ts, app, allowed, provider, None)
                            .ok()
                    };
                    UsageSnapshot {
                        summary: db
                            .get_usage_summary_scoped(
                                start_ts,
                                end_ts,
                                app,
                                allowed,
                                provider,
                                model_filter,
                            )
                            .ok(),
                        apps: db
                            .get_usage_summary_by_app_scoped(
                                start_ts,
                                end_ts,
                                allowed,
                                provider,
                                model_filter,
                            )
                            .ok(),
                        trends: db
                            .get_daily_trends_scoped(
                                start_ts,
                                end_ts,
                                app,
                                allowed,
                                provider,
                                model_filter,
                            )
                            .ok(),
                        providers,
                        provider_options,
                        models,
                        model_options,
                        logs: db
                            .get_request_logs(
                                &aitoolplus_core::usage::LogFilters {
                                    app_type,
                                    allowed_apps: Some(allowed_apps),
                                    provider_name,
                                    model,
                                    status_code,
                                    start_date: start_ts,
                                    end_date: end_ts,
                                },
                                page,
                                20,
                            )
                            .ok(),
                        pricing: db.get_model_pricing().ok(),
                        configs: db.get_app_pricing_configs().ok(),
                        unpriced_models: db.get_unpriced_used_models().ok(),
                    }
                })
                .await;
            let _ = weak.update(cx, |ws, cx| {
                if ws.ui.usage_refresh_gen != generation {
                    return;
                }
                let rerun = ws.ui.usage_refresh_pending;
                ws.ui.usage_refreshing = false;
                ws.ui.usage_refresh_pending = false;
                if rerun {
                    ws.refresh_usage_data(cx);
                    return;
                }
                if snap.summary.is_none() && ws.ui.usage_summary.is_none() {
                    ws.ui.usage_load_failed = true;
                    ws.ui.toast("用量统计查询失败，请稍后重试".to_string(), true);
                    cx.notify();
                    return;
                }
                ws.ui.usage_load_failed = false;
                if let Some(summary) = snap.summary {
                    ws.ui.usage_summary = Some(summary);
                }
                if let Some(apps) = snap.apps {
                    ws.ui.usage_apps_summary = apps;
                }
                if let Some(trends) = snap.trends {
                    ws.ui.usage_trends = trends;
                }
                if let Some(provs) = snap.providers {
                    ws.ui.usage_provider_stats = provs;
                }
                if let Some(options) = snap.provider_options {
                    ws.ui.usage_provider_options = options;
                }
                if let Some(models) = snap.models {
                    ws.ui.usage_model_stats = models;
                }
                if let Some(options) = snap.model_options {
                    ws.ui.usage_model_options = options;
                }
                if let Some(logs) = snap.logs {
                    ws.ui.usage_logs = logs;
                }
                if let Some(pricing) = snap.pricing {
                    ws.ui.usage_pricing = pricing;
                }
                if let Some(configs) = snap.configs {
                    ws.ui.usage_app_pricing_configs = configs;
                }
                if let Some(unpriced) = snap.unpriced_models {
                    ws.ui.usage_unpriced_models = unpriced;
                }
                if ws.settings.usage_models_dev_auto_sync && !ws.ui.usage_models_dev_syncing {
                    let now = chrono::Utc::now().timestamp();
                    if now.saturating_sub(ws.settings.usage_models_dev_last_sync_at) >= 6 * 3600 {
                        ws.trigger_models_dev_sync(cx, false);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn persist_settings(&mut self) {
        (self.callbacks.save_settings)(&self.settings);
    }

    pub fn trigger_session_sync(&mut self, cx: &mut Context<Self>, notify_toast: bool) {
        if self.ui.usage_syncing {
            return;
        }
        self.ui.usage_syncing = true;
        self.ui.usage_last_sync_at = Some(std::time::Instant::now());
        if notify_toast || (crate::window_on_screen() && self.page == Page::Usage) {
            cx.notify();
        }

        let paths = self.paths.clone();
        let db_opt = self.ensure_usage_db();

        let weak = cx.entity().downgrade();
        cx.spawn(async move |_this, cx| {
            // Scanning session logs can take minutes. cx.spawn runs on the UI
            // thread, so the scan itself has to stay on a background worker
            // or Windows marks the window "Not Responding".
            let res = cx
                .background_spawn(async move {
                    if let Some(db) = db_opt {
                        db.sync_session_usage(&paths)
                    } else {
                        Err("数据库未初始化".to_string())
                    }
                })
                .await;

            let _ = weak.update(cx, |ws: &mut Workspace, cx| {
                ws.ui.usage_syncing = false;
                let window_visible = crate::window_on_screen();
                let show_usage_ui = notify_toast || (window_visible && ws.page == Page::Usage);
                let mut should_notify = show_usage_ui;
                match res {
                    Ok(rep) => {
                        let refresh_overdue = show_usage_ui
                            && ws.ui.usage_refresh_interval > 0
                            && is_interval_elapsed(
                                ws.ui.usage_last_refresh_at,
                                std::time::Instant::now(),
                                ws.ui.usage_refresh_interval as u64,
                            );
                        if notify_toast
                            || (rep.imported > 0 && show_usage_ui)
                            || (show_usage_ui && ws.ui.usage_summary.is_none())
                            || refresh_overdue
                        {
                            ws.refresh_usage_data(cx);
                        } else if rep.imported > 0 {
                            ws.ui.usage_data_dirty = true;
                        }
                        if notify_toast || (rep.imported > 0 && window_visible) {
                            let msg = format!(
                                "会话用量同步完成：扫描 {} 个文件，新增入库 {} 条记录",
                                rep.files_scanned, rep.imported
                            );
                            ws.ui.toast(msg, false);
                            should_notify = true;
                        }
                    }
                    Err(e) => {
                        if notify_toast {
                            ws.ui.toast(format!("同步失败: {e}"), true);
                            should_notify = true;
                        }
                    }
                }
                if should_notify {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn trigger_models_dev_sync(&mut self, cx: &mut Context<Self>, notify_toast: bool) {
        if self.ui.usage_models_dev_syncing {
            return;
        }
        self.ui.usage_models_dev_syncing = true;
        cx.notify();

        let db_opt = self.ensure_usage_db();
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_this, cx| {
            let res = cx
                .background_spawn(async move {
                    if let Some(db) = db_opt {
                        db.sync_from_models_dev()
                    } else {
                        Err("数据库未初始化".to_string())
                    }
                })
                .await;

            let _ = weak.update(cx, |ws: &mut Workspace, cx| {
                ws.ui.usage_models_dev_syncing = false;
                match res {
                    Ok((rep, _entries)) => {
                        ws.settings.usage_models_dev_last_sync_at = chrono::Utc::now().timestamp();
                        ws.persist_settings();
                        if notify_toast || rep.added_models > 0 || rep.updated_models > 0 || rep.backfilled_rows > 0 {
                            ws.refresh_usage_data(cx);
                        }
                        if notify_toast || rep.added_models > 0 || rep.backfilled_rows > 0 {
                            let msg = ws.i18n.raw(
                                &format!(
                                    "models.dev 定价同步完成：新增 {} 个模型，更新 {} 个模型，回填 {} 条历史零成本记录",
                                    rep.added_models, rep.updated_models, rep.backfilled_rows
                                ),
                                &format!(
                                    "models.dev pricing synced: +{} added, {} updated, {} historical $0 rows backfilled",
                                    rep.added_models, rep.updated_models, rep.backfilled_rows
                                ),
                            ).to_string();
                            ws.ui.toast(msg, false);
                        }
                    }
                    Err(e) => {
                        if notify_toast {
                            ws.ui.toast(format!("models.dev 同步失败: {e}"), true);
                        } else {
                            tracing::warn!("Auto models.dev pricing sync failed: {e}");
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_gateway_data(&mut self, cx: &mut Context<Self>) {
        let paths = (*self.paths).clone();
        let takeovers = aitoolplus_core::gateway::list_all_takeover_statuses(&paths);
        let requests = aitoolplus_core::gateway::RequestLogStore::list(&paths, 50, 0).unwrap_or_default();
        self.ui.gateway_takeovers = takeovers;
        self.ui.gateway_requests = requests;

        if let Some(h) = &self.gateway_handle {
            self.ui.gateway_status = Some(h.status());
        } else {
            self.ui.gateway_status = Some(aitoolplus_core::gateway::GatewayStatus {
                running: false,
                host: "127.0.0.1".into(),
                port: self.ui.gateway_settings.port,
                ..Default::default()
            });
        }
        cx.notify();
    }

    pub fn start_gateway_server(&mut self, cx: &mut Context<Self>) {
        if self.gateway_handle.is_some() {
            return;
        }
        self.ui.gateway_busy = true;
        if !self.ui.gateway_settings.enabled {
            self.ui.gateway_settings.enabled = true;
            self.persist_gateway_settings(cx);
        }
        cx.notify();

        let paths = (*self.paths).clone();
        let settings = self.ui.gateway_settings.clone();
        let weak = cx.entity().downgrade();

        cx.spawn(async move |_this, cx| {
            let res = cx
                .background_spawn(async move {
                    aitoolplus_core::gateway::GatewayServer::start_sync(paths, settings)
                })
                .await;

            let _ = weak.update(cx, |ws: &mut Workspace, cx| {
                ws.ui.gateway_busy = false;
                match res {
                    Ok(handle) => {
                        ws.ui.gateway_status = Some(handle.status());
                        ws.gateway_handle = Some(Arc::new(handle));
                        ws.ui.toast("本地网关已启动", false);
                    }
                    Err(e) => {
                        ws.ui.toast(format!("启动网关失败: {e}"), true);
                    }
                }
                ws.refresh_gateway_data(cx);
            });
        })
        .detach();
    }

    pub fn stop_gateway_server(&mut self, cx: &mut Context<Self>) {
        // Preflight check: are any CLIs currently taken over?
        let paths = (*self.paths).clone();
        let taken_over_clis = [
            aitoolplus_core::gateway::GatewayCliKey::Claude,
            aitoolplus_core::gateway::GatewayCliKey::Codex,
        ]
        .into_iter()
        .filter(|&cli| {
            let manifest_active = aitoolplus_core::gateway::CliProxyManifest::read(&paths, cli)
                .map(|m| m.enabled)
                .unwrap_or(false);
            let takeover_key = match cli {
                aitoolplus_core::gateway::GatewayCliKey::Claude => "claude_code",
                aitoolplus_core::gateway::GatewayCliKey::Codex => "codex",
                _ => cli.key(),
            };
            let setting_active = self
                .ui
                .gateway_settings
                .takeover_apps
                .get(takeover_key)
                .map(|s| s.enabled)
                .unwrap_or(false);
            manifest_active || setting_active
        })
        .collect::<Vec<_>>();

        if !taken_over_clis.is_empty() {
            // Auto-restore direct mode for all taken over CLIs to protect the user
            for cli in &taken_over_clis {
                let _ = aitoolplus_core::gateway::restore_cli_direct(&paths, *cli);
            }
            let names = taken_over_clis
                .iter()
                .map(|c| c.display_name())
                .collect::<Vec<_>>()
                .join(", ");
            self.ui.toast(
                format!("网关已停止，并已自动将 {} 恢复为直连模式以防止断网", names),
                false,
            );
        } else {
            self.ui.toast("本地网关已停止", false);
        }

        aitoolplus_core::gateway::cleanup_takeover_placeholders_in_live(&paths, aitoolplus_core::gateway::GatewayCliKey::Claude);
        aitoolplus_core::gateway::cleanup_takeover_placeholders_in_live(&paths, aitoolplus_core::gateway::GatewayCliKey::Codex);

        // Mark all takeover apps as disabled and clear startup flag so next launch remembers stopped state
        for setting in self.ui.gateway_settings.takeover_apps.values_mut() {
            setting.enabled = false;
        }
        self.ui.gateway_settings.enabled = false;
        self.persist_gateway_settings(cx);

        if let Some(handle) = self.gateway_handle.take() {
            handle.stop();
        }
        self.refresh_gateway_data(cx);
    }

    pub fn set_gateway_primary_provider(
        &mut self,
        cli: aitoolplus_core::gateway::GatewayCliKey,
        provider_id: &str,
        cx: &mut Context<Self>,
    ) {
        let tool = match cli {
            aitoolplus_core::gateway::GatewayCliKey::Claude => ToolId::ClaudeCode,
            aitoolplus_core::gateway::GatewayCliKey::Codex => ToolId::Codex,
            _ => return,
        };
        let _ = self.store.update(|store| {
            let section = store.tool_mut(tool);
            aitoolplus_core::providers::select(&mut section.providers, provider_id);
        });
        self.persist_store();

        // If currently in takeover mode, update manifest primary_provider_id
        let paths = (*self.paths).clone();
        if let Some(mut manifest) = aitoolplus_core::gateway::CliProxyManifest::read(&paths, cli) {
            if manifest.enabled {
                manifest.primary_provider_id = provider_id.to_string();
                let _ = manifest.write(&paths);
            }
        }

        self.refresh_gateway_data(cx);
        self.ui.toast("已成功设为 P0 主渠道", false);
        cx.notify();
    }

    pub fn move_gateway_failover_provider(
        &mut self,
        cli: aitoolplus_core::gateway::GatewayCliKey,
        provider_id: &str,
        up: bool,
        cx: &mut Context<Self>,
    ) {
        let tool = match cli {
            aitoolplus_core::gateway::GatewayCliKey::Claude => ToolId::ClaudeCode,
            aitoolplus_core::gateway::GatewayCliKey::Codex => ToolId::Codex,
            _ => return,
        };
        let paths = (*self.paths).clone();
        let candidates = aitoolplus_core::gateway::GatewayRouter::resolve_candidates(
            &paths,
            cli,
            aitoolplus_core::gateway::GatewayProxyMode::Failover,
            None,
        );

        let Some(pos) = candidates.iter().position(|c| c.provider_id == provider_id) else {
            return;
        };

        let target_pos = if up && pos > 1 {
            pos - 1
        } else if !up && pos > 0 && pos + 1 < candidates.len() {
            pos + 1
        } else {
            return;
        };

        let other_id = candidates[target_pos].provider_id.clone();

        let _ = self.store.update(|store| {
            let section = store.tool_mut(tool);
            // Reindex non-P0 candidates first
            for (idx, cand) in candidates.iter().enumerate() {
                if let Some(p) = section.providers.iter_mut().find(|p| p.id == cand.provider_id) {
                    p.sort_index = idx as i32;
                }
            }
            // Swap sort_index of the two providers
            let idx_a = section.providers.iter().position(|p| p.id == provider_id);
            let idx_b = section.providers.iter().position(|p| p.id == other_id);
            if let (Some(ia), Some(ib)) = (idx_a, idx_b) {
                let temp = section.providers[ia].sort_index;
                section.providers[ia].sort_index = section.providers[ib].sort_index;
                section.providers[ib].sort_index = temp;
            }
        });

        self.persist_store();
        self.refresh_gateway_data(cx);
        cx.notify();
    }

    pub fn reorder_provider(&mut self, tool: ToolId, from: usize, to: usize, cx: &mut Context<Self>) {
        if from == to {
            return;
        }
        let mut moved_name = String::new();
        let result = self.store.update(|store| {
            let providers = &mut store.tool_mut(tool).providers;
            if from < providers.len() && to <= providers.len() {
                moved_name = providers[from].name.clone();
                let item = providers.remove(from);
                let insert_idx = to.min(providers.len());
                providers.insert(insert_idx, item);
                aitoolplus_core::providers::reindex(providers);
            }
        });
        if result.is_ok() {
            self.persist_store();
            if !moved_name.is_empty() {
                self.ui.toast(format!("已调整「{}」的顺序", moved_name), false);
            }
            self.refresh_gateway_data(cx);
            cx.notify();
        }
    }

    pub fn reorder_antigravity_account(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from == to {
            return;
        }
        let mut moved_email = String::new();
        if let Some(store) = &mut self.ui.antigravity_store {
            let accounts = &mut store.accounts;
            if from < accounts.len() && to <= accounts.len() {
                moved_email = accounts[from].email.clone();
                let item = accounts.remove(from);
                let insert_idx = to.min(accounts.len());
                accounts.insert(insert_idx, item);
                let _ = aitoolplus_core::antigravity::save_store(&self.paths.app_data, store);
            }
        }
        if !moved_email.is_empty() {
            let display = if self.settings.antigravity_mask_email {
                crate::pages::antigravity_page::mask_email(&moved_email)
            } else {
                moved_email
            };
            self.ui.toast(format!("已调整「{}」的顺序", display), false);
            self.refresh_gateway_data(cx);
            cx.notify();
        }
    }

    pub fn reorder_gateway_failover_candidate(
        &mut self,
        cli: aitoolplus_core::gateway::GatewayCliKey,
        from_pos: usize,
        to_pos: usize,
        cx: &mut Context<Self>,
    ) {
        if from_pos == to_pos {
            return;
        }
        let tool = match cli {
            aitoolplus_core::gateway::GatewayCliKey::Claude => ToolId::ClaudeCode,
            aitoolplus_core::gateway::GatewayCliKey::Codex => ToolId::Codex,
            _ => return,
        };
        let paths = (*self.paths).clone();
        let candidates = aitoolplus_core::gateway::GatewayRouter::resolve_candidates(
            &paths,
            cli,
            aitoolplus_core::gateway::GatewayProxyMode::Failover,
            None,
        );
        if from_pos >= candidates.len() || to_pos >= candidates.len() {
            return;
        }
        let from_name = candidates[from_pos].provider_name.clone();

        let mut ordered_ids: Vec<String> = candidates.iter().map(|c| c.provider_id.clone()).collect();
        let item = ordered_ids.remove(from_pos);
        let insert_idx = to_pos.min(ordered_ids.len());
        ordered_ids.insert(insert_idx, item);

        let new_p0_id = ordered_ids[0].clone();
        let old_p0_id = candidates.first().map(|c| c.provider_id.clone());
        let p0_changed = old_p0_id.as_deref() != Some(&new_p0_id);

        let new_p0_name = candidates
            .iter()
            .find(|c| c.provider_id == new_p0_id)
            .map(|c| c.provider_name.clone())
            .unwrap_or_else(|| "提供商".to_string());

        let _ = self.store.update(|store| {
            let section = store.tool_mut(tool);
            // 1. If P0 changed, mark the new provider at position 0 as selected/applied
            if p0_changed {
                aitoolplus_core::providers::select(&mut section.providers, &new_p0_id);
            }

            // 2. Set sort_index for all candidates according to new failover order
            for (idx, id) in ordered_ids.iter().enumerate() {
                if let Some(p) = section.providers.iter_mut().find(|p| p.id == *id) {
                    p.sort_index = idx as i32;
                }
            }
            section.providers.sort_by_key(|p| p.sort_index);
            aitoolplus_core::providers::reindex(&mut section.providers);
        });

        self.persist_store();

        // 3. If currently in takeover mode and P0 changed, update manifest primary_provider_id
        if p0_changed {
            if let Some(mut manifest) = aitoolplus_core::gateway::CliProxyManifest::read(&paths, cli) {
                if manifest.enabled {
                    manifest.primary_provider_id = new_p0_id.clone();
                    let _ = manifest.write(&paths);
                }
            }
        }

        self.refresh_gateway_data(cx);
        if p0_changed {
            self.ui.toast(format!("已将「{}」设为 P0 主渠道", new_p0_name), false);
        } else {
            self.ui.toast(format!("已调整「{}」故障转移顺序", from_name), false);
        }
        cx.notify();
    }

    pub fn engage_cli_takeover(&mut self, cli: aitoolplus_core::gateway::GatewayCliKey, cx: &mut Context<Self>) {
        self.engage_cli_takeover_with_mode(cli, aitoolplus_core::gateway::GatewayProxyMode::Failover, cx);
    }

    pub fn engage_cli_takeover_with_mode(
        &mut self,
        cli: aitoolplus_core::gateway::GatewayCliKey,
        mode: aitoolplus_core::gateway::GatewayProxyMode,
        cx: &mut Context<Self>,
    ) {
        let paths = (*self.paths).clone();
        let port = self.ui.gateway_status.as_ref().map(|s| s.port).unwrap_or(15721);

        // Auto-start gateway if not already running
        if self.gateway_handle.is_none() {
            self.start_gateway_server(cx);
        }

        let mode_desc = match mode {
            aitoolplus_core::gateway::GatewayProxyMode::Aggregate => " (聚合模式)",
            aitoolplus_core::gateway::GatewayProxyMode::Failover => " (故障转移)",
            aitoolplus_core::gateway::GatewayProxyMode::Single => " (单站点)",
        };

        let tool_id = match cli {
            aitoolplus_core::gateway::GatewayCliKey::Claude => ToolId::ClaudeCode,
            aitoolplus_core::gateway::GatewayCliKey::Codex => ToolId::Codex,
            _ => ToolId::ClaudeCode,
        };
        let store = self.store.store();
        let tool_section = store.tool(tool_id);
        let primary_provider = tool_section.providers.iter()
            .find(|p| p.is_applied && !p.is_disabled)
            .or_else(|| tool_section.providers.iter().find(|p| !p.is_disabled));
        let primary_id = primary_provider.map(|p| p.id.clone());
        let primary_name = primary_provider.map(|p| p.name.clone());

        match aitoolplus_core::gateway::engage_cli_proxy(&paths, cli, port, mode, primary_id.clone(), primary_name) {
            Ok(_) => {
                let app_key = match cli {
                    aitoolplus_core::gateway::GatewayCliKey::Claude => "claude_code".to_string(),
                    aitoolplus_core::gateway::GatewayCliKey::Codex => "codex".to_string(),
                    _ => cli.key().to_string(),
                };
                self.ui.gateway_settings.takeover_apps.insert(
                    app_key,
                    aitoolplus_core::gateway::settings::GatewayCliTakeoverSetting {
                        enabled: true,
                        mode,
                        primary_provider_id: primary_id,
                    },
                );
                self.persist_gateway_settings(cx);
                self.ui.toast(format!("已成功接管 {} 配置{}", cli.display_name(), mode_desc), false);
                self.refresh_gateway_data(cx);
            }
            Err(e) => {
                self.ui.toast(format!("接管失败: {e}"), true);
            }
        }
    }

    pub fn switch_gateway_cli_mode(
        &mut self,
        cli: aitoolplus_core::gateway::GatewayCliKey,
        new_mode: aitoolplus_core::gateway::GatewayProxyMode,
        cx: &mut Context<Self>,
    ) {
        let paths = (*self.paths).clone();
        let port = self.ui.gateway_status.as_ref().map(|s| s.port).unwrap_or(15721);
        let manifest = aitoolplus_core::gateway::cli_proxy::manifest::CliProxyManifest::read(&paths, cli);
        let primary_id = manifest.as_ref().map(|m| m.primary_provider_id.clone());

        let mode_desc = match new_mode {
            aitoolplus_core::gateway::GatewayProxyMode::Aggregate => "聚合模式",
            aitoolplus_core::gateway::GatewayProxyMode::Failover => "故障转移模式",
            aitoolplus_core::gateway::GatewayProxyMode::Single => "单站点模式",
        };

        match aitoolplus_core::gateway::engage_cli_proxy(&paths, cli, port, new_mode, primary_id.clone(), None) {
            Ok(_) => {
                let app_key = match cli {
                    aitoolplus_core::gateway::GatewayCliKey::Claude => "claude_code".to_string(),
                    aitoolplus_core::gateway::GatewayCliKey::Codex => "codex".to_string(),
                    _ => cli.key().to_string(),
                };
                if let Some(entry) = self.ui.gateway_settings.takeover_apps.get_mut(&app_key) {
                    entry.mode = new_mode;
                    if primary_id.is_some() {
                        entry.primary_provider_id = primary_id;
                    }
                }
                self.persist_gateway_settings(cx);
                self.ui.toast(format!("{} 已切换为 {}", cli.display_name(), mode_desc), false);
                self.refresh_gateway_data(cx);
            }
            Err(e) => {
                self.ui.toast(format!("模式切换失败: {e}"), true);
            }
        }
    }

    pub fn restore_cli_takeover(&mut self, cli: aitoolplus_core::gateway::GatewayCliKey, cx: &mut Context<Self>) {
        let paths = (*self.paths).clone();
        match aitoolplus_core::gateway::restore_cli_direct(&paths, cli) {
            Ok(_) => {
                let app_key = match cli {
                    aitoolplus_core::gateway::GatewayCliKey::Claude => "claude_code".to_string(),
                    aitoolplus_core::gateway::GatewayCliKey::Codex => "codex".to_string(),
                    _ => cli.key().to_string(),
                };
                if let Some(entry) = self.ui.gateway_settings.takeover_apps.get_mut(&app_key) {
                    entry.enabled = false;
                }
                self.persist_gateway_settings(cx);
                self.ui.toast(format!("已恢复 {} 官方直连", cli.display_name()), false);
                self.refresh_gateway_data(cx);
            }
            Err(e) => {
                self.ui.toast(format!("恢复失败: {e}"), true);
            }
        }
    }

    pub fn refresh_gateway_requests(&mut self, cx: &mut Context<Self>) {
        let paths = (*self.paths).clone();
        self.ui.gateway_requests = aitoolplus_core::gateway::RequestLogStore::list(&paths, 50, 0).unwrap_or_default();
        cx.notify();
    }

    pub fn inspect_gateway_request(&mut self, id: &str, cx: &mut Context<Self>) {
        let paths = (*self.paths).clone();
        self.ui.gateway_selected_request = aitoolplus_core::gateway::RequestLogStore::get_detail(&paths, id).unwrap_or(None);
        cx.notify();
    }

    pub fn clear_gateway_logs(&mut self, cx: &mut Context<Self>) {
        let paths = (*self.paths).clone();
        let _ = aitoolplus_core::gateway::RequestLogStore::clear(&paths);
        self.ui.gateway_requests.clear();
        self.ui.gateway_selected_request = None;
        self.ui.toast("网关请求日志已清空", false);
        cx.notify();
    }

    pub fn persist_gateway_settings(&mut self, cx: &mut Context<Self>) {
        let _ = self.ui.gateway_settings.save(&self.paths);
        cx.notify();
    }
}

pub fn is_interval_elapsed(
    last: Option<std::time::Instant>,
    now: std::time::Instant,
    interval_secs: u64,
) -> bool {
    if interval_secs == 0 {
        return false;
    }
    match last {
        None => true,
        Some(prev) => now.saturating_duration_since(prev) >= std::time::Duration::from_secs(interval_secs),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UsageRefreshDecision {
    pub run_session_sync: bool,
    pub run_dashboard_refresh: bool,
}

pub const STARTUP_OFF_PAGE_USAGE_SYNC_COOLDOWN_SECS: i64 = 60 * 60;

pub fn decide_startup_usage_sync(
    window_visible: bool,
    page: Page,
    auto_scan_sessions: bool,
    last_synced_at: Option<i64>,
    now_unix_secs: i64,
    cooldown_secs: i64,
) -> bool {
    if !window_visible || !auto_scan_sessions {
        return false;
    }
    if page == Page::Usage {
        return true;
    }
    last_synced_at.is_none_or(|ts| now_unix_secs.saturating_sub(ts) >= cooldown_secs)
}

pub fn decide_periodic_usage_tick(
    window_visible: bool,
    page: Page,
    auto_scan_sessions: bool,
    refresh_interval_secs: u32,
    last_sync_at: Option<std::time::Instant>,
    last_refresh_at: Option<std::time::Instant>,
    now: std::time::Instant,
) -> UsageRefreshDecision {
    if !window_visible || page != Page::Usage || refresh_interval_secs == 0 {
        return UsageRefreshDecision::default();
    }
    let interval = refresh_interval_secs as u64;
    UsageRefreshDecision {
        run_session_sync: auto_scan_sessions && is_interval_elapsed(last_sync_at, now, interval),
        run_dashboard_refresh: is_interval_elapsed(last_refresh_at, now, interval),
    }
}

pub fn decide_usage_catchup(
    page: Page,
    is_page_entry: bool,
    has_summary: bool,
    data_dirty: bool,
    auto_scan_sessions: bool,
    refresh_interval_secs: u32,
    last_sync_at: Option<std::time::Instant>,
    last_refresh_at: Option<std::time::Instant>,
    now: std::time::Instant,
) -> UsageRefreshDecision {
    if page != Page::Usage {
        return UsageRefreshDecision::default();
    }
    let run_dashboard_refresh = !has_summary
        || data_dirty
        || (refresh_interval_secs > 0
            && is_interval_elapsed(last_refresh_at, now, refresh_interval_secs as u64));
    let run_session_sync = if !auto_scan_sessions {
        false
    } else if refresh_interval_secs > 0 {
        is_interval_elapsed(last_sync_at, now, refresh_interval_secs as u64)
    } else {
        is_page_entry && is_interval_elapsed(last_sync_at, now, 60)
    };
    UsageRefreshDecision {
        run_session_sync,
        run_dashboard_refresh,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AntigravityRefreshDecision {
    pub run_active_sync: bool,
    pub run_quota_refresh: bool,
}

pub fn should_run_antigravity_periodic(window_visible: bool, page: Page) -> bool {
    window_visible && page == Page::Antigravity
}

pub fn decide_antigravity_catchup(
    page: Page,
    auto_sync: bool,
    auto_refresh: bool,
    refreshing_all: bool,
    last_sync_at: Option<std::time::Instant>,
    last_quota_refresh_rfc3339: Option<&str>,
    quota_interval_minutes: u32,
    now: std::time::Instant,
) -> AntigravityRefreshDecision {
    if page != Page::Antigravity {
        return AntigravityRefreshDecision::default();
    }
    AntigravityRefreshDecision {
        run_active_sync: auto_sync && is_interval_elapsed(last_sync_at, now, 5),
        run_quota_refresh: auto_refresh
            && !refreshing_all
            && aitoolplus_core::antigravity::is_auto_refresh_due(
                last_quota_refresh_rfc3339,
                quota_interval_minutes,
            ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periodic_usage_tick_skips_in_tray_and_off_page() {
        let now = std::time::Instant::now();
        // Hidden in tray -> must skip both scan and dashboard SQL
        assert_eq!(
            decide_periodic_usage_tick(false, Page::Usage, true, 10, None, None, now),
            UsageRefreshDecision::default()
        );
        // Visible but on another page -> must skip both
        assert_eq!(
            decide_periodic_usage_tick(true, Page::Antigravity, true, 10, None, None, now),
            UsageRefreshDecision::default()
        );
        // Visible on Usage, Auto Off -> must skip periodic ticks
        assert_eq!(
            decide_periodic_usage_tick(true, Page::Usage, true, 0, None, None, now),
            UsageRefreshDecision::default()
        );
    }

    #[test]
    fn periodic_usage_tick_respects_10s_30s_60s_and_cooldown() {
        let t0 = std::time::Instant::now();
        let t_9s = t0 + std::time::Duration::from_secs(9);
        let t_10s = t0 + std::time::Duration::from_secs(10);
        let t_30s = t0 + std::time::Duration::from_secs(30);

        // At 9s for a 10s interval -> still fresh, skip
        assert_eq!(
            decide_periodic_usage_tick(true, Page::Usage, true, 10, Some(t0), Some(t0), t_9s),
            UsageRefreshDecision::default()
        );
        // At 10s for a 10s interval -> fires both
        assert_eq!(
            decide_periodic_usage_tick(true, Page::Usage, true, 10, Some(t0), Some(t0), t_10s),
            UsageRefreshDecision {
                run_session_sync: true,
                run_dashboard_refresh: true,
            }
        );
        // At 10s for a 30s interval -> fresh; at 30s with auto_scan=false -> only dashboard
        assert_eq!(
            decide_periodic_usage_tick(true, Page::Usage, false, 30, Some(t0), Some(t0), t_10s),
            UsageRefreshDecision::default()
        );
        assert_eq!(
            decide_periodic_usage_tick(true, Page::Usage, false, 30, Some(t0), Some(t0), t_30s),
            UsageRefreshDecision {
                run_session_sync: false,
                run_dashboard_refresh: true,
            }
        );
    }

    #[test]
    fn usage_foreground_catchup_fires_when_overdue_and_skips_when_fresh() {
        let t0 = std::time::Instant::now();
        let t_5s = t0 + std::time::Duration::from_secs(5);
        let t_35s = t0 + std::time::Duration::from_secs(35);

        // Fresh (5s < 30s) returning to foreground -> skip
        assert_eq!(
            decide_usage_catchup(Page::Usage, false, true, false, true, 30, Some(t0), Some(t0), t_5s),
            UsageRefreshDecision::default()
        );
        // Overdue (35s >= 30s) returning from tray -> immediate catch-up
        assert_eq!(
            decide_usage_catchup(Page::Usage, false, true, false, true, 30, Some(t0), Some(t0), t_35s),
            UsageRefreshDecision {
                run_session_sync: true,
                run_dashboard_refresh: true,
            }
        );
        // Dirty data even before interval -> dashboard refresh fires immediately
        assert_eq!(
            decide_usage_catchup(Page::Usage, false, true, true, true, 30, Some(t0), Some(t0), t_5s),
            UsageRefreshDecision {
                run_session_sync: false,
                run_dashboard_refresh: true,
            }
        );
        // Auto Off on page entry respects 60s cooldown, and skips on plain focus
        assert_eq!(
            decide_usage_catchup(Page::Usage, false, true, false, true, 0, None, None, t_5s),
            UsageRefreshDecision::default()
        );
        assert_eq!(
            decide_usage_catchup(Page::Usage, true, true, false, true, 0, None, None, t_5s),
            UsageRefreshDecision {
                run_session_sync: true,
                run_dashboard_refresh: false,
            }
        );
    }

    #[test]
    fn antigravity_periodic_gate_and_foreground_catchup_overdue_vs_fresh() {
        assert!(!should_run_antigravity_periodic(false, Page::Antigravity));
        assert!(!should_run_antigravity_periodic(true, Page::Usage));
        assert!(should_run_antigravity_periodic(true, Page::Antigravity));

        let t0 = std::time::Instant::now();
        let t_2s = t0 + std::time::Duration::from_secs(2);
        let t_10s = t0 + std::time::Duration::from_secs(10);
        let recent_quota = chrono::Utc::now().to_rfc3339();
        let old_quota = (chrono::Utc::now() - chrono::Duration::minutes(20)).to_rfc3339();

        // Wrong page -> nothing runs
        assert_eq!(
            decide_antigravity_catchup(Page::Usage, true, true, false, None, None, 15, t_10s),
            AntigravityRefreshDecision::default()
        );
        // Fresh sync (2s < 5s) and recent quota -> both skipped
        assert_eq!(
            decide_antigravity_catchup(
                Page::Antigravity,
                true,
                true,
                false,
                Some(t0),
                Some(&recent_quota),
                15,
                t_2s
            ),
            AntigravityRefreshDecision::default()
        );
        // Overdue sync (10s >= 5s) + overdue quota (20m >= 15m) on tray restore -> both fire immediately
        assert_eq!(
            decide_antigravity_catchup(
                Page::Antigravity,
                true,
                true,
                false,
                Some(t0),
                Some(&old_quota),
                15,
                t_10s
            ),
            AntigravityRefreshDecision {
                run_active_sync: true,
                run_quota_refresh: true,
            }
        );
        // Already refreshing_all -> do not double-trigger quota refresh
        assert_eq!(
            decide_antigravity_catchup(
                Page::Antigravity,
                true,
                true,
                true,
                Some(t0),
                Some(&old_quota),
                15,
                t_10s
            ),
            AntigravityRefreshDecision {
                run_active_sync: true,
                run_quota_refresh: false,
            }
        );
    }

    #[test]
    fn test_system_dark_mode_parsers_macos_and_linux() {
        assert!(parse_macos_interface_style_is_dark("Dark\n"));
        assert!(!parse_macos_interface_style_is_dark("Light\n"));
        assert!(!parse_macos_interface_style_is_dark(""));

        assert_eq!(
            parse_xdg_portal_color_scheme_is_dark("   variant       uint32 1\n"),
            Some(true)
        );
        assert_eq!(
            parse_xdg_portal_color_scheme_is_dark("   variant       uint32 2\n"),
            Some(false)
        );
        assert_eq!(
            parse_xdg_portal_color_scheme_is_dark("   variant       uint32 0\n"),
            None
        );

        assert_eq!(
            parse_gsettings_color_scheme_is_dark("'prefer-dark'\n"),
            Some(true)
        );
        assert_eq!(
            parse_gsettings_color_scheme_is_dark("'prefer-light'\n"),
            Some(false)
        );
        assert_eq!(parse_gsettings_color_scheme_is_dark("'default'\n"), None);

        assert_eq!(parse_gtk_theme_name_is_dark("'Adwaita-dark'\n"), Some(true));
        assert_eq!(parse_gtk_theme_name_is_dark("Adwaita:dark"), Some(true));
        assert_eq!(parse_gtk_theme_name_is_dark("'Adwaita'\n"), Some(false));
        assert_eq!(parse_gtk_theme_name_is_dark(""), None);

        assert_eq!(
            parse_kdeglobals_is_dark("[General]\nColorScheme=BreezeDark\n"),
            Some(true)
        );
        assert_eq!(
            parse_kdeglobals_is_dark("[General]\nColorScheme=BreezeLight\n"),
            Some(false)
        );
        assert_eq!(
            parse_kdeglobals_is_dark("[KDE]\nLookAndFeelPackage=org.kde.breezedark.desktop\n"),
            Some(true)
        );
        assert_eq!(parse_kdeglobals_is_dark(""), None);
    }

    #[test]
    fn startup_off_page_usage_sync_respects_cooldown_and_visibility() {
        let now = 1_800_000_000i64;
        let cooldown = STARTUP_OFF_PAGE_USAGE_SYNC_COOLDOWN_SECS;

        // Tray / hidden window or disabled auto-scan -> never sync
        assert!(!decide_startup_usage_sync(false, Page::Usage, true, None, now, cooldown));
        assert!(!decide_startup_usage_sync(false, Page::Antigravity, true, None, now, cooldown));
        assert!(!decide_startup_usage_sync(true, Page::Usage, false, None, now, cooldown));
        assert!(!decide_startup_usage_sync(true, Page::Antigravity, false, None, now, cooldown));

        // On Usage page while visible -> always sync even if synced 10s ago
        assert!(decide_startup_usage_sync(true, Page::Usage, true, Some(now - 10), now, cooldown));

        // Off Usage page while visible -> skip within cooldown, sync once cooldown elapsed or never synced
        assert!(!decide_startup_usage_sync(true, Page::Antigravity, true, Some(now - 60), now, cooldown));
        assert!(!decide_startup_usage_sync(true, Page::Antigravity, true, Some(now - cooldown + 1), now, cooldown));
        assert!(decide_startup_usage_sync(true, Page::Antigravity, true, Some(now - cooldown), now, cooldown));
        assert!(decide_startup_usage_sync(true, Page::Antigravity, true, None, now, cooldown));
    }
}
