//! Local environment & CLI tool detection page matching GPUI layout:
//! Unified 4-column bordered table card (`App | Version | Action | Visible`) with bare Apple toggles.

use aitoolplus_core::{ToolId, local_env};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store::AppStore;
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

pub fn render_local_env_page(app: AppStore) -> View {
    view().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
        scroll().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
            view().w_full().items_center().child(
                view()
                    .w_full()
                    .max_w(px(960.0))
                    .min_w(px(0.0))
                    .p(px(24.0))
                    .pb(px(32.0))
                    .child(render_local_env_content(app)),
            ),
        ),
    )
}

pub fn render_local_env_content(app: AppStore) -> View {
    view()
        .w_full()
        .min_w(px(0.0))
        .gap(px(16.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    text(move || {
                        app.raw(
                            "检测本机已安装的 AI CLI 工具版本并控制侧边栏显示",
                            "Inspect installed AI CLI versions and toggle sidebar visibility",
                        )
                    })
                    .flex_1()
                    .min_w(px(220.0))
                    .text_size(px(12.5))
                    .text_color(move || theme().muted_foreground),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(8.0))
                        .child(dynamic(move || {
                            let updatable: Vec<String> = app
                                .local_env_tools
                                .get()
                                .into_iter()
                                .filter(|s| {
                                    s.version
                                        .as_deref()
                                        .zip(s.latest_version.as_deref())
                                        .is_some_and(|(l, r)| local_env::update_available(l, r))
                                })
                                .map(|s| s.id)
                                .collect();
                            let count = updatable.len();
                            if count == 0 {
                                return untracked(view);
                            }
                            untracked(|| {
                                view().child(
                                    ui::app_button_icon_loading(
                                        icons::DOWNLOAD_SVG,
                                        move || app.raw(&format!("全部更新 ({count})"), &format!("Update All ({count})")),
                                        ButtonVariant::Primary,
                                        ButtonSize::Md,
                                        move || app.local_env_busy.with(|b| b.as_deref() == Some("__all__")),
                                        move || run_update_all(app, updatable.clone()),
                                    )
                                    .disabled(move || app.local_env_busy.with(Option::is_some) || app.local_env_loading.get()),
                                )
                            })
                        }))
                        .child(
                            ui::app_button_icon_loading(
                                icons::REFRESH_SVG,
                                move || {
                                    if app.local_env_loading.get() {
                                        app.raw("扫描中…", "Checking…")
                                    } else {
                                        app.raw("检查更新", "Check Updates")
                                    }
                                },
                                ButtonVariant::Secondary,
                                ButtonSize::Md,
                                move || app.local_env_loading.get(),
                                move || app.refresh_local_env(),
                            )
                            .disabled(move || app.local_env_loading.get() || app.local_env_busy.with(Option::is_some)),
                        ),
                ),
        )
        .child(dynamic(move || {
            let list = app.local_env_tools.get();
            let header = view()
                .w_full()
                .h(px(36.0))
                .px(px(16.0))
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    text(move || app.raw("应用", "App"))
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(move || theme().secondary),
                )
                .child(
                    text(move || app.raw("版本", "Version"))
                        .w(px(170.0))
                        .flex_shrink_0()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(move || theme().secondary),
                )
                .child(
                    text(move || app.raw("操作", "Action"))
                        .w(px(110.0))
                        .flex_shrink_0()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(move || theme().secondary),
                )
                .child(
                    view()
                        .w(px(64.0))
                        .flex_shrink_0()
                        .flex_row()
                        .justify_end()
                        .child(
                            text(move || app.raw("侧栏显示", "Visible"))
                                .text_size(px(11.5))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(move || theme().secondary),
                        ),
                );

            let rows: Vec<View> = if list.is_empty() {
                // Show ToolId::ALL + Antigravity immediately even before scan finishes (GPUI parity)
                let mut entries = Vec::new();
                for tool in ToolId::ALL {
                    entries.push(fallback_row(app, tool.key(), app.tool_name(tool).to_string(), icons::tool_icon(tool)));
                    if tool == ToolId::Codex {
                        entries.push(fallback_row(app, "antigravity", "Antigravity".into(), icons::GEMINI_SVG));
                    }
                }
                entries
            } else {
                let has_desktop = list
                    .iter()
                    .any(|s| s.id == "claude_desktop" || s.id == ToolId::ClaudeDesktop.key());
                let mut entries: Vec<View> =
                    list.into_iter().map(|s| status_row(app, s)).collect();
                if !has_desktop {
                    entries.push(desktop_app_row(app));
                }
                entries
            };

            untracked(|| ui::table_card(header, rows))
        }))
}

fn desktop_app_row(app: AppStore) -> View {
    let key_owned = ToolId::ClaudeDesktop.key().to_owned();
    let key_chk = key_owned.clone();
    let name = app.tool_name(ToolId::ClaudeDesktop).to_string();
    view()
        .w_full()
        .min_h(px(56.0))
        .px(px(16.0))
        .py(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .transition()
        .duration(150.0)
        .ease_out()
        .hover(|s| s.bg(ut::card_hover))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    view()
                        .size(px(30.0))
                        .flex_shrink_0()
                        .rounded(px(7.0))
                        .bg(move || theme().sidebar)
                        .border_1()
                        .border_color(move || theme().border)
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icons::tool_icon(ToolId::ClaudeDesktop), 15.0, || theme().secondary)),
                )
                .child(
                    text(move || app.tool_name(ToolId::ClaudeDesktop))
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground)
                        .number_of_lines(1),
                ),
        )
        .child(
            view()
                .w(px(170.0))
                .flex_shrink_0()
                .items_start()
                .child(ui::badge(move || app.raw("桌面应用", "Desktop App"), BadgeTone::Neutral)),
        )
        .child(
            view()
                .w(px(110.0))
                .flex_shrink_0()
                .items_start()
                .child(
                    text("—")
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .w(px(64.0))
                .flex_shrink_0()
                .items_end()
                .child(ui::app_switch(
                    move || app.is_tool_visible(&key_chk),
                    format!("Toggle {name} in sidebar"),
                    move |_| app.toggle_tool_visibility(&key_owned),
                )),
        )
}

fn fallback_row(app: AppStore, key: &'static str, name: String, icon_markup: &'static str) -> View {
    let key_owned = key.to_owned();
    let key_chk = key_owned.clone();
    view()
        .w_full()
        .min_h(px(56.0))
        .px(px(16.0))
        .py(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .transition()
        .duration(150.0)
        .ease_out()
        .hover(|s| s.bg(ut::card_hover))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    view()
                        .size(px(30.0))
                        .flex_shrink_0()
                        .rounded(px(7.0))
                        .bg(move || theme().sidebar)
                        .border_1()
                        .border_color(move || theme().border)
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icon_markup, 15.0, || theme().secondary)),
                )
                .child(
                    text(name.clone())
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground)
                        .number_of_lines(1),
                ),
        )
        .child(
            view()
                .w(px(170.0))
                .flex_shrink_0()
                .items_start()
                .child(
                    text(move || {
                        if app.local_env_loading.get() {
                            app.raw("检测中…", "Checking…")
                        } else {
                            app.raw("未检测", "Not scanned")
                        }
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .w(px(110.0))
                .flex_shrink_0()
                .items_start()
                .child(
                    text("—")
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .w(px(64.0))
                .flex_shrink_0()
                .items_end()
                .child(ui::app_switch(
                    move || app.is_tool_visible(&key_chk),
                    format!("Toggle {name} in sidebar"),
                    move |_| app.toggle_tool_visibility(&key_owned),
                )),
        )
}

fn status_row(app: AppStore, status: local_env::ToolStatus) -> View {
    let has_update = status
        .version
        .as_deref()
        .zip(status.latest_version.as_deref())
        .is_some_and(|(local, latest)| local_env::update_available(local, latest));
    let installed = status.version.is_some();
    let display_name = status.name.to_owned();
    let path_text = status.path.clone().unwrap_or_default();
    let sidebar_key = match status.id.as_str() {
        "claude" => "claude_code",
        "antigravity" | "agy" => "antigravity",
        other => other,
    }
    .to_owned();
    let icon_markup = ToolId::from_key(&sidebar_key)
        .map(icons::tool_icon)
        .unwrap_or(if sidebar_key == "antigravity" {
            icons::GEMINI_SVG
        } else {
            icons::TERMINAL_SVG
        });
    let key_chk = sidebar_key.clone();
    let tool_id_act = status.id.clone();
    let tool_id_busy = status.id.clone();
    let source_tag = status.source.trim().to_owned();
    let show_source_tag = !source_tag.is_empty()
        && !matches!(
            source_tag.to_lowercase().as_str(),
            "未安装" | "未知" | "unknown" | "not installed"
        );
    let is_broken = status.installed_but_broken;
    let err_note = status.error.clone();

    view()
        .w_full()
        .min_h(px(58.0))
        .px(px(16.0))
        .py(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .transition()
        .duration(150.0)
        .ease_out()
        .hover(|s| s.bg(ut::card_hover))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    view()
                        .size(px(30.0))
                        .flex_shrink_0()
                        .rounded(px(7.0))
                        .bg(move || theme().sidebar)
                        .border_1()
                        .border_color(move || theme().border)
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icon_markup, 15.0, move || {
                            if installed { theme().foreground } else { theme().muted_foreground }
                        })),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    text(display_name.clone())
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground)
                                        .number_of_lines(1),
                                )
                                .child(show_source_tag.then(|| ui::badge(source_tag, BadgeTone::Neutral))),
                        )
                        .child((!path_text.is_empty()).then(|| {
                            text(path_text)
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground)
                                .number_of_lines(1)
                        }))
                        .child(err_note.filter(|e| !e.trim().is_empty()).map(|e| {
                            text(e)
                                .text_size(px(11.0))
                                .text_color(ut::warning)
                                .number_of_lines(1)
                        })),
                ),
        )
        .child(
            view()
                .w(px(170.0))
                .flex_shrink_0()
                .items_start()
                .gap(px(3.0))
                .child(if is_broken {
                    ui::status_dot_badge(app.raw("已安装但异常", "Broken"), ut::warning)
                } else if let Some(v) = status.version {
                    ui::status_dot_badge(v, ut::success)
                } else {
                    ui::status_dot_badge(app.raw("未安装", "Not installed"), || theme().muted_foreground)
                })
                .child(has_update.then(|| {
                    ui::badge(
                        format!("→ {}", status.latest_version.unwrap_or_default()),
                        BadgeTone::Accent,
                    )
                })),
        )
        .child(
            view()
                .w(px(110.0))
                .flex_shrink_0()
                .items_start()
                .child(dynamic(move || {
                    let any_busy = app.local_env_busy.with(Option::is_some);
                    let is_busy = app.local_env_busy.with(|b| {
                        b.as_deref() == Some(tool_id_busy.as_str()) || b.as_deref() == Some("__all__")
                    });
                    let id_run = tool_id_act.clone();
                    if is_broken {
                        untracked(|| {
                            ui::app_button_icon_loading(
                                icons::REFRESH_SVG,
                                move || {
                                    if is_busy {
                                        app.raw("检测中…", "Checking…")
                                    } else {
                                        app.raw("重试检测", "Retry")
                                    }
                                },
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || is_busy,
                                move || reprobe_single_tool(app, id_run.clone()),
                            )
                            .disabled(any_busy)
                            .into_element()
                        })
                    } else if has_update {
                        untracked(|| {
                            ui::app_button_icon_loading(
                                icons::DOWNLOAD_SVG,
                                move || {
                                    if is_busy {
                                        app.raw("更新中…", "Updating…")
                                    } else {
                                        app.raw("更新", "Update")
                                    }
                                },
                                ButtonVariant::Primary,
                                ButtonSize::Sm,
                                move || is_busy,
                                move || run_single_tool_action(app, id_run.clone(), false),
                            )
                            .disabled(any_busy)
                            .into_element()
                        })
                    } else if !installed {
                        untracked(|| {
                            ui::app_button_icon_loading(
                                icons::DOWNLOAD_SVG,
                                move || {
                                    if is_busy {
                                        app.raw("安装中…", "Installing…")
                                    } else {
                                        app.raw("安装", "Install")
                                    }
                                },
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || is_busy,
                                move || run_single_tool_action(app, id_run.clone(), true),
                            )
                            .disabled(any_busy)
                            .into_element()
                        })
                    } else {
                        untracked(|| {
                            text(move || app.raw("已是最新", "Up to date"))
                                .text_size(px(11.5))
                                .text_color(move || theme().muted_foreground)
                                .into_element()
                        })
                    }
                })),
        )
        .child(
            view()
                .w(px(64.0))
                .flex_shrink_0()
                .items_end()
                .child(ui::app_switch(
                    move || app.is_tool_visible(&key_chk),
                    format!("Toggle {display_name} in sidebar"),
                    move |_| app.toggle_tool_visibility(&sidebar_key),
                )),
        )
}

fn reprobe_single_tool(app: AppStore, id: String) {
    if app.local_env_busy.with_untracked(Option::is_some) {
        return;
    }
    app.local_env_busy.set(Some(id.clone()));
    let busy_sig = app.local_env_busy;
    let tools_sig = app.local_env_tools;
    app.spawn_app(async move {
        let id_c = id.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let res = blocking(move || local_env::check_one_id(&id_c)).await;
        #[cfg(target_arch = "wasm32")]
        let res: Result<Option<local_env::ToolStatus>, _> = Ok(None);
        busy_sig.set(None);
        match res {
            Ok(Some(updated)) => {
                tools_sig.update(|list| {
                    if let Some(slot) = list.iter_mut().find(|t| t.id == updated.id) {
                        *slot = updated;
                    }
                });
                app.show_toast(
                    app.raw(&format!("{id} 已重新检测"), &format!("{id} re-checked")),
                    false,
                );
            }
            Ok(None) => app.show_toast(
                app.raw(&format!("未能检测 {id}"), &format!("Could not detect {id}")),
                true,
            ),
            Err(e) => app.show_toast(format!("{e}"), true),
        }
    });
}

fn run_single_tool_action(app: AppStore, id: String, install: bool) {
    if app.local_env_busy.with_untracked(Option::is_some) {
        return;
    }
    app.local_env_busy.set(Some(id.clone()));
    let busy_sig = app.local_env_busy;
    app.spawn_app(async move {
        let id_c = id.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let res = blocking(move || local_env::run_action(&id_c, install)).await;
        #[cfg(target_arch = "wasm32")]
        let res: Result<Result<(), String>, _> = Ok(Err("unsupported".into()));
        busy_sig.set(None);
        match res {
            Ok(Ok(())) => {
                app.show_toast(
                    if install {
                        app.raw(&format!("{id} 安装完成"), &format!("{id} installed"))
                    } else {
                        app.raw(&format!("{id} 更新完成"), &format!("{id} updated"))
                    },
                    false,
                );
                app.refresh_local_env();
            }
            Ok(Err(e)) => app.show_toast(e, true),
            Err(e) => app.show_toast(format!("{e}"), true),
        }
    });
}

fn run_update_all(app: AppStore, ids: Vec<String>) {
    if app.local_env_busy.with_untracked(Option::is_some) || ids.is_empty() {
        return;
    }
    app.local_env_busy.set(Some("__all__".into()));
    let busy_sig = app.local_env_busy;
    app.spawn_app(async move {
        #[cfg(not(target_arch = "wasm32"))]
        let res = blocking(move || {
            let mut ok = 0usize;
            let mut fail = 0usize;
            for id in ids {
                if local_env::run_action(&id, false).is_ok() {
                    ok += 1;
                } else {
                    fail += 1;
                }
            }
            (ok, fail)
        })
        .await;
        #[cfg(target_arch = "wasm32")]
        let res: Result<(usize, usize), _> = Ok((0, 0));
        busy_sig.set(None);
        if let Ok((ok, fail)) = res {
            app.show_toast(
                app.raw(
                    &format!("批量更新完成：{ok} 成功 / {fail} 失败"),
                    &format!("Batch update: {ok} ok / {fail} failed"),
                ),
                fail > 0 && ok == 0,
            );
            app.refresh_local_env();
        }
    });
}
