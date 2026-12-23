//! Per-tool plugin & marketplace tabs delegating to the unified `plugins_page` engine,
//! plus Kimi's read-only global plugins scanner mirroring `ai-toolbox`.

use aitoolplus_core::ToolId;
use aitoolplus_core::plugin_manager::{self, PluginApp};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store::AppStore;
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons};

pub fn plugins_section(app: AppStore, tool: ToolId, marketplace: bool) -> View {
    if tool == ToolId::Kimi {
        return kimi_plugins_section(app);
    }
    match PluginApp::from_tool_id(tool) {
        Some(papp) => crate::pages::plugins_page::embedded_tool_plugins(app, papp, marketplace),
        None => view(),
    }
}

fn kimi_plugins_section(app: AppStore) -> View {
    let rev = signal(0u32);

    view()
        .w_full()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    text(move || app.raw("Kimi 已安装插件", "Kimi Installed Plugins"))
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            ui::app_button_icon(
                                icons::REFRESH_SVG,
                                move || app.raw("刷新", "Refresh"),
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || rev.update(|v| *v += 1),
                            )
                            .test_id("kimi-plugins-refresh"),
                        )
                        .child(
                            ui::app_button_icon(
                                icons::FOLDER_SVG,
                                move || app.raw("打开目录", "Open Folder"),
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || {
                                    let paths = app.paths();
                                    let pdir = plugin_manager::kimi_plugins_dir(&paths);
                                    let target = if pdir.exists() {
                                        pdir
                                    } else {
                                        let root = paths.tool_root(ToolId::Kimi);
                                        let _ = std::fs::create_dir_all(&pdir);
                                        if pdir.exists() { pdir } else { root }
                                    };
                                    let _ = opener::open(&target);
                                },
                            )
                            .test_id("kimi-plugins-open-dir"),
                        ),
                ),
        )
        .child(
            view()
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(move || theme().sidebar)
                .border_l_1()
                .border_color(move || theme().border)
                .child(
                    text(move || {
                        app.raw(
                            "插件位于全局目录（不随供应商切换）；Kimi CLI 仅支持在 TUI 内执行 /plugins 安装或管理。",
                            "Plugins live in the global directory; Kimi CLI manages them interactively via /plugins inside the TUI.",
                        )
                    })
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground),
                ),
        )
        .child(dynamic(move || {
            let _ = rev.get();
            let list = plugin_manager::list_kimi_plugins(&app.paths());
            if list.is_empty() {
                return untracked(|| {
                    ui::empty_state(
                        icons::PUZZLE_SVG,
                        move || app.raw("暂未检测到 Kimi 插件", "No Kimi plugins detected"),
                        move || {
                            app.raw(
                                "可在 Kimi TUI 中运行 /plugins 安装，或点击上方「打开目录」检查 plugins/",
                                "Run /plugins inside Kimi TUI or open the plugins/ folder above",
                            )
                        },
                    )
                });
            }
            untracked(|| {
                let mut card = ui::card().p(px(0.0)).gap(px(0.0)).overflow_hidden();
                for (idx, item) in list.into_iter().enumerate() {
                    let enabled = item.enabled != Some(false);
                    card = card.child(
                        view()
                            .w_full()
                            .px(px(14.0))
                            .py(px(11.0))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .style_when(move || idx > 0, |s| {
                                s.border_t_1().border_color(move || theme().border)
                            })
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .gap(px(3.0))
                                    .child(
                                        view()
                                            .flex_row()
                                            .flex_wrap()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                text(item.name)
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(move || theme().foreground),
                                            )
                                            .child(
                                                item.version
                                                    .map(|v| ui::badge(v, BadgeTone::Accent)),
                                            )
                                            .child(ui::badge(
                                                if enabled {
                                                    app.raw("已启用", "Enabled")
                                                } else {
                                                    app.raw("已停用", "Disabled")
                                                },
                                                if enabled {
                                                    BadgeTone::Success
                                                } else {
                                                    BadgeTone::Neutral
                                                },
                                            )),
                                    )
                                    .child(item.description.map(|d| {
                                        text(d)
                                            .text_size(px(11.5))
                                            .text_color(move || theme().muted_foreground)
                                            .number_of_lines(2)
                                    })),
                            ),
                    );
                }
                card
            })
        }))
}
