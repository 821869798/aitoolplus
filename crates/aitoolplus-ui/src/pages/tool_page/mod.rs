//! Per-tool page, split by tab.
use aitoolplus_core::session::{self};
use aitoolplus_core::tools::ToolId;
use gpui::{Context, IntoElement, div, prelude::*, px};

use crate::workspace::Workspace;

use crate::pages::ToolTab;

mod common;
mod extensions;
mod plugins;
mod prompts;
pub(super) mod provider_dialog;
mod providers;
mod runtime;
mod sessions;

pub use prompts::{open_prompt_dialog, render_prompt_dialog};
pub use provider_dialog::{
    fetch_upstream_models_for_dialog, infer_codex_reasoning_levels, infer_pi_thinking_profile, open_provider_dialog, render_provider_dialog, sync_pi_thinking_level_inputs,
};
pub use runtime::render_runtime_edit_dialog;
pub use sessions::{load_agent_sessions, schedule_agent_session_search};
pub(crate) use sessions::{render_rename_dialog, render_session_cleanup_dialog, session_list_viewport};

pub fn render_tool_page(
    tool: ToolId,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    // If a session is open for this tool, directly render the full session detail view (covering tabs_bar)
    if let Some((open_tool, ref open_sid)) = ws.ui.open_session {
        if open_tool == tool {
            let meta_opt = ws.ui.agent_sessions.as_ref()
                .and_then(|(t, list)| if *t == tool { list.iter().find(|s| &s.session_id == open_sid).cloned() } else { None })
                .or_else(|| {
                    let sessions = session::cached_scan(&ws.paths, open_tool, session::DEFAULT_SESSION_PATH_LIMIT);
                    sessions.into_iter().find(|s| &s.session_id == open_sid)
                });
            if let Some(meta) = meta_opt {
                return crate::pages::session_detail::render_session_detail(Some(open_tool), &meta, ws, cx);
            }
        }
    }

    if let Some(ref open_ag) = ws.ui.antigravity_open_session.clone() {
        if tool == ToolId::Agents {
            let meta: aitoolplus_core::session::SessionMeta = open_ag.clone().into();
            return crate::pages::session_detail::render_session_detail(Some(tool), &meta, ws, cx);
        }
    }

    let _i = ws.i18n;
    let _t = ws.theme.clone();

    // Ensure active tool_tab is supported by this tool; fall back to Providers if not.
    let valid_tab = match ws.ui.tool_tab {
        ToolTab::Providers | ToolTab::Prompts | ToolTab::Runtime | ToolTab::Sessions => true,
        ToolTab::Common => tool == ToolId::Pi,
        ToolTab::Extensions => tool == ToolId::Pi,
        ToolTab::Plugins => matches!(tool, ToolId::ClaudeCode | ToolId::Codex | ToolId::Grok),
        ToolTab::Marketplace => matches!(tool, ToolId::ClaudeCode | ToolId::Codex | ToolId::Grok),
        ToolTab::Addons => tool == ToolId::OpenCode,
    };
    if !valid_tab {
        ws.ui.tool_tab = ToolTab::Providers;
    }

    let is_custom_scroll = matches!(ws.ui.tool_tab, ToolTab::Marketplace | ToolTab::Sessions);

    let mut col = div()
        .flex()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .gap(px(16.0));

    if is_custom_scroll {
        col = col.h_full().min_h(px(0.0));
    }

    col = col.child(tabs_bar(tool, ws, cx));

    match ws.ui.tool_tab {
        ToolTab::Providers => {
            if tool == ToolId::Pi {
                col = col.child(runtime::pi_model_settings_section(ws, cx));
            } else if tool == ToolId::OpenCode {
                col = col.child(runtime::opencode_model_settings_section(ws, cx));
            } else if tool == ToolId::OpenClaw {
                col = col.child(runtime::openclaw_model_settings_section(ws, cx));
            }
            col = col.child(providers::providers_section(tool, ws, cx));
        }
        ToolTab::Common => {
            if tool == ToolId::Pi {
                col = col.child(runtime::pi_other_settings_section(ws, cx));
            }
        }
        ToolTab::Prompts => col = col.child(prompts::prompts_section(tool, ws, cx)),
        ToolTab::Runtime => col = col.child(runtime::runtime_section(tool, ws, cx)),
        ToolTab::Extensions => {
            if tool == ToolId::Pi {
                col = col.child(extensions::extensions_section(tool, ws, cx));
            }
        }
        ToolTab::Plugins => {
            if tool == ToolId::ClaudeCode {
                col = col.child(plugins::claude_installed_plugins_section(ws, cx));
            } else if tool == ToolId::Codex {
                col = col.child(plugins::codex_installed_plugins_section(ws, cx));
            } else if tool == ToolId::Grok {
                col = col.child(plugins::grok_installed_plugins_section(ws, cx));
            }
        }
        ToolTab::Marketplace => {
            if tool == ToolId::ClaudeCode {
                col = col.child(plugins::claude_marketplace_section(ws, cx));
            } else if tool == ToolId::Codex {
                col = col.child(plugins::codex_marketplace_section(ws, cx));
            } else if tool == ToolId::Grok {
                col = col.child(plugins::grok_marketplace_section(ws, cx));
            }
        }
        ToolTab::Addons => {
            if tool == ToolId::OpenCode {
                col = col.child(extensions::opencode_addons_section(ws, cx));
            }
        }
        ToolTab::Sessions => {
            col = col.child(sessions::agent_sessions_section(tool, ws, cx));
        }
    }
    col.into_any_element()
}

fn tabs_bar(tool: ToolId, ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = &ws.theme;
    let i = ws.i18n;
    let current = ws.ui.tool_tab;

    let mut tabs = vec![
        (ToolTab::Providers, i.t("tool_page.providers")),
        (ToolTab::Prompts, i.t("tool_page.prompts")),
        (ToolTab::Runtime, i.t("tool_page.runtime_files")),
    ];
    if tool == ToolId::Pi {
        tabs.push((ToolTab::Extensions, i.t("tool_page.extensions")));
    }
    if tool == ToolId::Pi {
        tabs.push((ToolTab::Common, i.t("tool_page.other_settings")));
    }
    if tool == ToolId::ClaudeCode || tool == ToolId::Codex || tool == ToolId::Grok {
        tabs.push((ToolTab::Plugins, i.t("tool_page.installed_plugins")));
        tabs.push((ToolTab::Marketplace, i.t("tool_page.marketplace")));
    }
    if tool == ToolId::OpenCode {
        tabs.push((ToolTab::Addons, i.t("tool_page.add_ons")));
    }
    tabs.push((ToolTab::Sessions, i.t("tool_page.sessions")));

    crate::components::segmented_tab_bar(
        "tool",
        tabs,
        current,
        t,
        cx,
        |this, tab, _window, cx| {
            this.ui.tool_tab = tab;
            cx.notify();
        },
    )
}

// ---------------------------------------------------------------------------
// Providers tab
