//! Per-tool workbench page: Providers, Prompts, Runtime files, Extensions, Plugins, Addons, and Sessions.

use aitoolplus_core::ToolId;
use nsh_core::prelude::*;

use crate::store::{AppStore, ToolTab};
use crate::ui;

mod extensions;
pub(crate) mod model_helpers;
mod plugins;
mod prompts;
mod provider_dialog;
mod providers;
mod runtime;
mod sessions;

pub use prompts::prompt_dialog_overlay;
pub use provider_dialog::provider_dialog_overlay;
pub use runtime::runtime_edit_overlay;
pub use sessions::{sessions_modals_overlay, sessions_section_for_scope};

/// Additive tools keep multiple providers enabled simultaneously (Pi, OpenCode, OpenClaw, etc.).
pub(crate) fn is_additive_tool(tool: ToolId) -> bool {
    matches!(
        tool,
        ToolId::Pi
            | ToolId::OpenCode
            | ToolId::OpenClaw
            | ToolId::Mcode
            | ToolId::Hermes
            | ToolId::Dsh
    )
}

pub fn render_tool_page(app: AppStore, tool: ToolId) -> View {
    view().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(dynamic(move || {
        let tab = app.tool_tab();
        let pinned_tabs = matches!(tab, ToolTab::Sessions | ToolTab::Marketplace);
        untracked(|| {
            if pinned_tabs {
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .items_center()
                    .child(
                        view()
                            .flex_1()
                            .w_full()
                            .max_w(px(1120.0))
                            .min_w(px(0.0))
                            .min_h(px(0.0))
                            .px(px(20.0))
                            .pt(px(14.0))
                            .pb(px(16.0))
                            .gap(px(12.0))
                            .child(tabs_bar(app, tool))
                            .child(
                                scroll().flex_1().min_h(px(0.0)).child(
                                    view().w_full().min_w(px(0.0)).pb(px(20.0)).child(match tab {
                                        ToolTab::Sessions => sessions::sessions_section(app, tool),
                                        _ => plugins::plugins_section(app, tool, true),
                                    }),
                                ),
                            ),
                    )
            } else {
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .child(
                        scroll().flex_1().min_h(px(0.0)).child(
                            view()
                                .w_full()
                                .items_center()
                                .child(
                                    view()
                                        .w_full()
                                        .max_w(px(1120.0))
                                        .min_w(px(0.0))
                                        .px(px(20.0))
                                        .pt(px(14.0))
                                        .pb(px(28.0))
                                        .gap(px(12.0))
                                        .child(tabs_bar(app, tool))
                                        .child(match tab {
                                            ToolTab::Providers => providers::providers_section(app, tool),
                                            ToolTab::Prompts => prompts::prompts_section(app, tool),
                                            ToolTab::Runtime => runtime::runtime_section(app, tool),
                                            ToolTab::Extensions => extensions::pi_extensions_section(app),
                                            ToolTab::Common => extensions::pi_other_settings_section(app),
                                            ToolTab::Plugins => plugins::plugins_section(app, tool, false),
                                            ToolTab::Addons => extensions::opencode_addons_section(app),
                                            _ => view(),
                                        }),
                                ),
                        ),
                    )
            }
        })
    }))
}

fn tabs_bar(app: AppStore, tool: ToolId) -> impl IntoElement {
    let mut tabs = vec![
        (ToolTab::Providers, app.tr("tool_page.providers")),
        (ToolTab::Prompts, app.tr("tool_page.prompts")),
        (ToolTab::Runtime, app.tr("tool_page.runtime_files")),
    ];
    if tool == ToolId::Pi {
        tabs.push((ToolTab::Extensions, app.tr("tool_page.extensions")));
        tabs.push((ToolTab::Marketplace, app.tr("tool_page.marketplace")));
        tabs.push((ToolTab::Common, app.tr("tool_page.other_settings")));
    }
    if matches!(
        tool,
        ToolId::ClaudeCode | ToolId::Codex | ToolId::Grok | ToolId::Mcode | ToolId::OpenClaw
    ) {
        tabs.push((ToolTab::Plugins, app.tr("tool_page.installed_plugins")));
        tabs.push((ToolTab::Marketplace, app.tr("tool_page.marketplace")));
    }
    if tool == ToolId::Kimi {
        tabs.push((ToolTab::Plugins, app.tr("tool_page.installed_plugins")));
    }
    if tool == ToolId::OpenCode {
        tabs.push((ToolTab::Addons, app.tr("tool_page.add_ons")));
    }
    tabs.push((ToolTab::Sessions, app.tr("tool_page.sessions")));

    ui::segmented_tabs(
        "tool",
        tabs,
        move || app.tool_tab(),
        move |tab| app.set_tool_tab(tab),
    )
}
