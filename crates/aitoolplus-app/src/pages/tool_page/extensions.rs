//! Pi Extensions, Pi Other Settings JSON editor, and OpenCode Addons (2 dedicated cards).

use aitoolplus_core::opencode_addons::{self, AddonKind, AddonProfile};
use nsh_base::{button, theme};
use nsh_core::prelude::*;

use crate::store::AppStore;
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

pub fn pi_extensions_section(app: AppStore) -> View {
    use aitoolplus_core::plugin_manager::PluginApp;

    view()
        .w_full()
        .gap(px(14.0))
        .child(builtin_pi_extensions_section(app))
        // Unified Pi package manager (shares cache & controls with Pi's Marketplace tab)
        .child(crate::pages::plugins_page::embedded_tool_plugins(
            app,
            PluginApp::Pi,
            false,
        ))
        // Local `.ts` / `<dir>/index.ts` extensions (excluding built-ins already shown above)
        .child(local_pi_extensions_section(app))
        // Bottom manual install bar matching GPUI
        .child(
            ui::card().p(px(12.0)).child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        ui::app_input(
                            move || app.pi_ext_input.get(),
                            "npm:package-name or git:github.com/owner/repo",
                            move |v| app.pi_ext_input.set(v.to_owned()),
                        )
                        .on_submit(move |v: &str| app.install_pi_manual_package(v.to_owned()))
                        .flex_1()
                        .min_w(px(0.0)),
                    )
                    .child(ui::app_button_icon_loading(
                        icons::PLUS_SVG,
                        move || {
                            if app.pi_ext_installing.get() {
                                app.raw("安装中…", "Installing…")
                            } else {
                                app.raw("安装扩展", "Install")
                            }
                        },
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || app.pi_ext_installing.get(),
                        move || app.install_pi_manual_package(app.pi_ext_input.get_untracked()),
                    )),
            ),
        )
}

fn local_pi_extensions_section(app: AppStore) -> impl IntoElement {
    let rev = signal(0u32);
    dynamic(move || {
        let _ = rev.get();
        let ext_dir = aitoolplus_core::pi_extensions::extensions_path(&app.paths());
        let locals: Vec<_> = aitoolplus_core::pi_extensions::scan_local_extensions(&ext_dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| aitoolplus_core::pi_runtime::find_builtin_pi_extension(&e.source).is_none())
            .collect();
        if locals.is_empty() {
            return untracked(view);
        }
        untracked(|| {
            let mut col = view().w_full().gap(px(8.0)).child(
                text(move || app.raw("本地扩展脚本", "Local Extension Scripts"))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().secondary),
            );
            let mut card = ui::card().p(px(0.0)).gap(px(0.0)).overflow_hidden();
            for (idx, ext) in locals.into_iter().enumerate() {
                let source_rm = ext.source.clone();
                let kind_label = match ext.kind {
                    aitoolplus_core::pi_extensions::PiExtensionKind::LocalFile => {
                        SharedString::from(".ts")
                    }
                    _ => app.raw("目录", "dir"),
                };
                card = card.child(
                    view()
                        .w_full()
                        .px(px(14.0))
                        .py(px(10.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .style_when(move || idx > 0, |s| {
                            s.border_t_1().border_color(move || theme().border)
                        })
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
                                            text(ext.source)
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(move || theme().foreground)
                                                .number_of_lines(1),
                                        )
                                        .child(ui::badge(kind_label, BadgeTone::Neutral)),
                                )
                                .child(ext.path.map(|p| {
                                    text(p)
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground)
                                        .number_of_lines(1)
                                })),
                        )
                        .child((!ext.built_in).then(|| {
                            ui::app_icon_button(
                                icons::TRASH_SVG,
                                "Remove local extension",
                                true,
                                move || {
                                    let paths = app.paths();
                                    let src = source_rm.clone();
                                    app.spawn_app(async move {
                                        let res = blocking(move || {
                                            aitoolplus_core::pi_extensions::remove_extension(
                                                &paths, &src,
                                            )
                                        })
                                        .await;
                                        match res {
                                            Ok(Ok(_)) => {
                                                rev.update(|v| *v += 1);
                                                app.show_toast(
                                                    app.raw("本地扩展已移除", "Local extension removed"),
                                                    false,
                                                );
                                            }
                                            Ok(Err(e)) => app.show_toast(e, true),
                                            Err(e) => app.show_toast(format!("{e}"), true),
                                        }
                                    });
                                },
                            )
                        })),
                );
            }
            col = col.child(card);
            col
        })
    })
}

pub fn pi_other_settings_section(app: AppStore) -> View {
    if !app.pi_other_loaded.get_untracked() {
        let val = aitoolplus_core::pi_pages::read_other_settings(&app.paths())
            .unwrap_or_else(|_| serde_json::json!({}));
        let content = serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".into());
        app.pi_other_json.set(content);
        app.pi_other_loaded.set(true);
    }

    ui::card()
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || app.raw("Pi 其它设置", "Pi Other Settings"))
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(ui::badge("JSON", BadgeTone::Accent)),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(ui::app_button(
                            move || app.raw("格式化", "Format JSON"),
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || {
                                let raw = app.pi_other_json.get_untracked();
                                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                                    app.pi_other_json.set(serde_json::to_string_pretty(&v).unwrap_or(raw));
                                } else {
                                    app.show_toast(app.raw("JSON 格式无效", "Invalid JSON"), true);
                                }
                            },
                        ))
                        .child(ui::app_button(
                            move || app.raw("重载", "Reload"),
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || {
                                let val = aitoolplus_core::pi_pages::read_other_settings(&app.paths())
                                    .unwrap_or_else(|_| serde_json::json!({}));
                                app.pi_other_json.set(serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".into()));
                            },
                        ))
                        .child(ui::app_button(
                            move || app.raw("保存设置", "Save Settings"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || {
                                let raw = app.pi_other_json.get_untracked();
                                let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                                    app.show_toast(app.raw("JSON 格式无效", "Invalid JSON"), true);
                                    return;
                                };
                                match aitoolplus_core::pi_pages::write_other_settings(&app.paths(), &val) {
                                    Ok(_) => app.show_toast(app.raw("Pi 设置已保存", "Pi settings saved"), false),
                                    Err(e) => app.show_toast(e, true),
                                }
                            },
                        )),
                ),
        )
        .child(ui::app_textarea(
            move || app.pi_other_json.get(),
            "{}",
            360.0,
            move |v| app.pi_other_json.set(v.to_owned()),
        )
        .font_family(ui::mono_font_family()))
        .child(
            text(move || {
                app.raw(
                    "注：packages 字段由“扩展管理”标签页独立维护，保存时自动保留",
                    "Note: The packages field is managed separately in the Extensions tab and preserved automatically",
                )
            })
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground),
        )
}

fn builtin_pi_extensions_section(app: AppStore) -> impl IntoElement {
    let rev = signal(0u32);
    dynamic(move || {
        let _ = rev.get();
        let enabled_keys = app.with_settings(|s| s.enabled_builtin_extensions.clone());
        let list = aitoolplus_core::pi_runtime::builtin_pi_extensions_status(&app.paths(), &enabled_keys);
        if list.is_empty() {
            return untracked(view);
        }
        untracked(|| {
            let mut col = view().w_full().gap(px(8.0)).child(
                text(move || app.raw("内置 Pi 扩展", "Built-in Extensions"))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().secondary),
            );
            for item in list {
                let key = item.setting_key;
                let id = item.id;
                let is_on = item.enabled;
                let title = app.raw(item.title_zh, item.title_en);
                let desc = app.raw(item.description_zh, item.description_en);
                let ver_text = match item.installed_version {
                    Some(v) if item.update_available => format!("v{v} → v{}", item.bundled_version),
                    Some(v) => format!("v{v}"),
                    None => format!("v{}", item.bundled_version),
                };
                col = col.child(
                    ui::card().p(px(12.0)).child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .gap(px(4.0))
                                    .child(
                                        view()
                                            .flex_row()
                                            .flex_wrap()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                text(title)
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(move || theme().foreground),
                                            )
                                            .child(ui::badge(move || app.raw("内置", "Built-in"), BadgeTone::Accent))
                                            .child(if item.update_available {
                                                ui::badge(ver_text, BadgeTone::Warning)
                                            } else {
                                                view().child(
                                                    text(ver_text)
                                                        .font_family(ui::mono_font_family())
                                                        .text_size(px(11.0))
                                                        .text_color(move || theme().muted_foreground),
                                                )
                                            }),
                                    )
                                    .child(
                                        text(desc)
                                            .text_size(px(12.0))
                                            .text_color(move || theme().muted_foreground)
                                            .number_of_lines(2),
                                    ),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(is_on.then(|| {
                                        ui::app_button(
                                            move || {
                                                if item.update_available {
                                                    app.raw("升级脚本", "Upgrade")
                                                } else {
                                                    app.raw("重新同步", "Re-sync")
                                                }
                                            },
                                            ButtonVariant::Secondary,
                                            ButtonSize::Sm,
                                            move || {
                                                match aitoolplus_core::pi_runtime::set_builtin_pi_extension_enabled(&app.paths(), id, true) {
                                                    Ok(_) => {
                                                        rev.update(|v| *v += 1);
                                                        app.show_toast(app.raw("内置扩展已同步", "Built-in extension synced"), false);
                                                    }
                                                    Err(e) => app.show_toast(e, true),
                                                }
                                            },
                                        )
                                    }))
                                    .child(ui::app_switch(
                                        move || is_on,
                                        format!("Toggle built-in extension {id}"),
                                        move |next| {
                                            match aitoolplus_core::pi_runtime::set_builtin_pi_extension_enabled(&app.paths(), id, next) {
                                                Ok(_) => {
                                                    app.update_settings(|s| s.set_builtin_extension_enabled(key, next));
                                                    rev.update(|v| *v += 1);
                                                    app.load_pi_extensions();
                                                    app.show_toast(
                                                        if next {
                                                            app.raw("已启用内置扩展", "Built-in extension enabled")
                                                        } else {
                                                            app.raw("已停用内置扩展", "Built-in extension disabled")
                                                        },
                                                        false,
                                                    );
                                                }
                                                Err(e) => app.show_toast(e, true),
                                            }
                                        },
                                    )),
                            ),
                    ),
                );
            }
            col
        })
    })
}

pub fn opencode_addons_section(app: AppStore) -> View {
    view()
        .w_full()
        .gap(px(16.0))
        .child(opencode_plugins_card(app))
        .child(addon_kind_card(app, AddonKind::OhMyOpenAgent, "Oh My OpenAgent"))
        .child(addon_kind_card(app, AddonKind::OhMyOpenCodeSlim, "Oh My OpenCode Slim"))
}

fn opencode_plugins_card(app: AppStore) -> View {
    let rev = signal(0u32);
    let draft = signal(String::new());
    let presets = ["oh-my-openagent@latest", "oh-my-opencode-slim@latest"];

    let add_one = move |raw: String| {
        let name = raw.trim().to_owned();
        if name.is_empty() {
            return;
        }
        match opencode_addons::add_opencode_plugin(&app.paths(), &name) {
            Ok(_) => {
                draft.set(String::new());
                rev.update(|v| *v += 1);
                app.show_toast(app.raw("OpenCode 插件已添加", "OpenCode plugin added"), false);
            }
            Err(e) => app.show_toast(e, true),
        }
    };

    ui::card()
        .test_id("opencode-plugins-card")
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
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || app.raw("OpenCode 插件列表", "OpenCode Plugins"))
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(ui::badge("opencode.json", BadgeTone::Accent)),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(ui::app_button_icon(
                            icons::REFRESH_SVG,
                            move || app.raw("刷新", "Refresh"),
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || rev.update(|v| *v += 1),
                        ))
                        .child(ui::app_button_icon(
                            icons::FOLDER_SVG,
                            move || app.raw("打开目录", "Open Folder"),
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || {
                                let paths = app.paths();
                                let pdir = opencode_addons::opencode_plugins_dir(&paths);
                                let target = if pdir.exists() {
                                    pdir
                                } else {
                                    let _ = std::fs::create_dir_all(&pdir);
                                    if pdir.exists() {
                                        pdir
                                    } else {
                                        paths.tool_root(aitoolplus_core::ToolId::OpenCode)
                                    }
                                };
                                let _ = opener::open(&target);
                            },
                        )),
                ),
        )
        .child(dynamic(move || {
            let _ = rev.get();
            let _ = app.runtime_rev.get();
            let list_res = opencode_addons::list_opencode_plugins(&app.paths());
            match list_res {
                Err(err) => untracked(|| {
                    view()
                        .w_full()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(move || theme().sidebar)
                        .child(
                            text(err)
                                .text_size(px(12.0))
                                .text_color(move || theme().destructive),
                        )
                }),
                Ok(items) => untracked(|| {
                    let mut col = view().w_full().gap(px(10.0));
                    if items.is_empty() {
                        col = col.child(
                            view()
                                .w_full()
                                .p(px(10.0))
                                .rounded(px(8.0))
                                .bg(move || theme().sidebar)
                                .child(
                                    text(move || {
                                        app.raw(
                                            "opencode.json 中尚未配置 plugin 列表",
                                            "No plugins configured in opencode.json",
                                        )
                                    })
                                    .text_size(px(12.0))
                                    .text_color(move || theme().muted_foreground),
                                ),
                        );
                    } else {
                        let mut chips = view().w_full().flex_row().flex_wrap().gap(px(6.0));
                        for (idx, item) in items.iter().enumerate() {
                            let rm_name = item.name.clone();
                            chips = chips.child(
                                view()
                                    .h(px(28.0))
                                    .pl(px(10.0))
                                    .pr(px(4.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .rounded(px(7.0))
                                    .bg(ut::accent_subtle)
                                    .border_1()
                                    .border_color(ut::accent_border)
                                    .child(
                                        text(item.name.clone())
                                            .text_size(px(12.0))
                                            .line_height(ui::safe_line_height(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(ut::accent_text),
                                    )
                                    .child(item.has_options.then(|| {
                                        ui::badge(app.raw("配置", "opts"), BadgeTone::Neutral)
                                    }))
                                    .child(
                                        button()
                                            .test_id(&format!("opencode-plugin-remove-{idx}"))
                                            .tooltip(ui::app_tooltip(move || app.raw("移除插件", "Remove plugin")))
                                            .on_press(move || {
                                                match opencode_addons::remove_opencode_plugin(
                                                    &app.paths(),
                                                    &rm_name,
                                                ) {
                                                    Ok(_) => {
                                                        rev.update(|v| *v += 1);
                                                        app.show_toast(
                                                            app.raw("OpenCode 插件已移除", "OpenCode plugin removed"),
                                                            false,
                                                        );
                                                    }
                                                    Err(e) => app.show_toast(e, true),
                                                }
                                            })
                                            .size(px(20.0))
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(5.0))
                                            .hover(|s| s.bg(ut::row_hover))
                                            .child(icons::icon(icons::X_SVG, 11.0, ut::accent_text)),
                                    ),
                            );
                        }
                        col = col.child(chips);
                    }

                    // Quick preset switcher chips (respecting OMO vs OMO-Slim mutual exclusivity)
                    let mut preset_row = view()
                        .w_full()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            text(move || app.raw("常用插件：", "Presets:"))
                                .text_size(px(11.5))
                                .text_color(move || theme().muted_foreground),
                        );
                    for preset in presets {
                        let is_active = items
                            .iter()
                            .any(|it| opencode_addons::is_opencode_plugin_equivalent(&it.name, preset));
                        let is_exclusive = !is_active
                            && items.iter().any(|it| {
                                opencode_addons::is_opencode_plugin_mutually_exclusive(
                                    &it.name, preset,
                                )
                            });
                        preset_row = preset_row.child(
                            button()
                                .on_press(move || {
                                    let res = if is_active {
                                        opencode_addons::remove_opencode_plugin(&app.paths(), preset)
                                    } else {
                                        opencode_addons::add_opencode_plugin(&app.paths(), preset)
                                    };
                                    match res {
                                        Ok(_) => {
                                            rev.update(|v| *v += 1);
                                            app.show_toast(
                                                if is_active {
                                                    app.raw("已移除预设插件", "Preset plugin removed")
                                                } else if is_exclusive {
                                                    app.raw("已切换互斥预设插件", "Switched mutually exclusive preset")
                                                } else {
                                                    app.raw("已添加预设插件", "Preset plugin added")
                                                },
                                                false,
                                            );
                                        }
                                        Err(e) => app.show_toast(e, true),
                                    }
                                })
                                .h(px(26.0))
                                .px(px(9.0))
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(move || {
                                    if is_active {
                                        ut::accent_border()
                                    } else {
                                        theme().border
                                    }
                                })
                                .bg(move || {
                                    if is_active {
                                        ut::accent_subtle()
                                    } else {
                                        theme().sidebar
                                    }
                                })
                                .hover(|s| s.bg(ut::row_hover))
                                .child(
                                    text(preset)
                                        .text_size(px(11.5))
                                        .line_height(ui::safe_line_height(11.5))
                                        .text_color(move || {
                                            if is_active {
                                                ut::accent_text()
                                            } else if is_exclusive {
                                                theme().muted_foreground
                                            } else {
                                                theme().secondary
                                            }
                                        }),
                                ),
                        );
                    }
                    col.child(preset_row)
                }),
            }
        }))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    ui::app_input(
                        move || draft.get(),
                        "oh-my-openagent@latest or @scope/plugin",
                        move |v| draft.set(v.to_owned()),
                    )
                    .test_id("opencode-plugin-input")
                    .on_submit(move |v: &str| add_one(v.to_owned()))
                    .flex_1()
                    .min_w(px(0.0)),
                )
                .child(
                    ui::app_button_icon(
                        icons::PLUS_SVG,
                        move || app.raw("添加插件", "Add Plugin"),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || add_one(draft.get_untracked()),
                    )
                    .test_id("opencode-plugin-add-btn"),
                ),
        )
}

fn addon_kind_card(app: AppStore, kind: AddonKind, title: &'static str) -> View {
    let draft_name = signal(String::new());
    let initial_json = opencode_addons::load_local(&app.paths(), kind)
        .ok()
        .flatten()
        .and_then(|v| serde_json::to_string_pretty(&v).ok())
        .unwrap_or_else(|| "{}".to_owned());
    let draft_json = signal(initial_json);
    let runtime_path = opencode_addons::config_path(&app.paths(), kind)
        .display()
        .to_string();

    ui::card()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            text(title)
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(app.raw(
                                &format!("运行路径：{runtime_path}"),
                                &format!("Runtime: {runtime_path}"),
                            ))
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground)
                                .number_of_lines(1),
                        ),
                )
                .child(ui::badge(kind.key(), BadgeTone::Accent)),
        )
        .child(dynamic(move || {
            let list: Vec<AddonProfile> = app.with_store(|st| {
                opencode_addons::list(&st.opencode_addons, kind)
                    .into_iter()
                    .cloned()
                    .collect()
            });
            if list.is_empty() {
                return untracked(|| {
                    view()
                        .w_full()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(move || theme().sidebar)
                        .child(
                            text(move || app.raw("暂无已保存配置档案", "No saved profiles yet"))
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                        )
                });
            }
            untracked(|| {
                let mut col = view().w_full().gap(px(6.0));
                for p in list {
                    let apply_id = p.id.clone();
                    let del_id = p.id.clone();
                    let cfg_load = serde_json::to_string_pretty(&p.config).unwrap_or_else(|_| "{}".into());
                    col = col.child(
                        view()
                            .w_full()
                            .px(px(12.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .bg(move || theme().sidebar)
                            .border_1()
                            .border_color(move || theme().border)
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        text(p.name)
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::NORMAL)
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(p.is_applied.then(|| ui::badge(move || app.raw("已启用", "Active"), BadgeTone::Success))),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(ui::app_button(
                                        move || app.raw("应用", "Apply"),
                                        if p.is_applied { ButtonVariant::Secondary } else { ButtonVariant::Primary },
                                        ButtonSize::Sm,
                                        move || {
                                            let paths = app.paths();
                                            let mut snap = app.store_snapshot();
                                            match opencode_addons::apply(&paths, &mut snap.opencode_addons, &apply_id) {
                                                Ok(_) => {
                                                    app.mutate_store(|st| st.opencode_addons = snap.opencode_addons);
                                                    app.show_toast(app.raw("伴生配置已应用到磁盘", "Addon profile applied"), false);
                                                }
                                                Err(e) => app.show_toast(e, true),
                                            }
                                        },
                                    ))
                                    .child(ui::app_button(
                                        move || app.raw("载入", "Load"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Sm,
                                        move || draft_json.set(cfg_load.clone()),
                                    ))
                                    .child(ui::app_icon_button(
                                        icons::TRASH_SVG,
                                        "Delete addon",
                                        true,
                                        move || {
                                            let id = del_id.clone();
                                            app.mutate_store(|st| {
                                                opencode_addons::delete(&mut st.opencode_addons, &id);
                                            });
                                        },
                                    )),
                            ),
                    );
                }
                col
            })
        }))
        .child(ui::field_group(
            move || app.raw("新档案名称", "Profile Name"),
            ui::app_input(
                move || draft_name.get(),
                "default",
                move |v| draft_name.set(v.to_owned()),
            )
            .on_submit(move |_: &str| {
                let name = draft_name.get_untracked();
                let raw = draft_json.get_untracked();
                if name.trim().is_empty() {
                    app.show_toast(app.raw("请输入档案名称", "Enter a profile name"), true);
                    return;
                }
                let Ok(cfg) = serde_json::from_str::<serde_json::Value>(&raw) else {
                    app.show_toast(app.raw("JSON 格式无效", "Invalid JSON"), true);
                    return;
                };
                let profile = AddonProfile::new(name.trim(), kind, cfg);
                app.mutate_store(|st| opencode_addons::upsert(&mut st.opencode_addons, profile));
                draft_name.set(String::new());
                app.show_toast(app.raw("伴生配置已保存", "Addon profile saved"), false);
            }),
        ))
        .child(ui::app_textarea(
            move || draft_json.get(),
            "{}",
            150.0,
            move |v| draft_json.set(v.to_owned()),
        )
        .font_family(ui::mono_font_family()))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .justify_end()
                .gap(px(8.0))
                .child(ui::app_button(
                    move || app.raw("清空运行时", "Clear Runtime"),
                    ButtonVariant::Danger,
                    ButtonSize::Md,
                    move || {
                        let paths = app.paths();
                        let mut snap = app.store_snapshot();
                        match opencode_addons::clear_applied(&paths, &mut snap.opencode_addons, kind) {
                            Ok(_) => {
                                app.mutate_store(|st| st.opencode_addons = snap.opencode_addons);
                                app.show_toast(app.raw("已清空伴生运行时配置", "Cleared runtime addon config"), false);
                            }
                            Err(e) => app.show_toast(e, true),
                        }
                    },
                ))
                .child(ui::app_button(
                    move || app.raw("直接应用", "Apply Directly"),
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || {
                        let raw = draft_json.get_untracked();
                        let Ok(cfg) = serde_json::from_str::<serde_json::Value>(&raw) else {
                            app.show_toast(app.raw("JSON 格式无效", "Invalid JSON"), true);
                            return;
                        };
                        let path = opencode_addons::config_path(&app.paths(), kind);
                        if let Some(parent) = path.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        let pretty = serde_json::to_string_pretty(&cfg).unwrap_or(raw);
                        match aitoolplus_core::adapters::write_atomic(&path, &pretty) {
                            Ok(()) => app.show_toast(app.raw("已直接写入运行时文件", "Applied directly to runtime file"), false),
                            Err(e) => app.show_toast(format!("{e}"), true),
                        }
                    },
                ))
                .child(ui::app_button(
                    move || app.raw("保存为档案", "Save as Profile"),
                    ButtonVariant::Primary,
                    ButtonSize::Md,
                    move || {
                        let name = draft_name.get_untracked();
                        let raw = draft_json.get_untracked();
                        if name.trim().is_empty() {
                            app.show_toast(app.raw("请输入档案名称", "Enter a profile name"), true);
                            return;
                        }
                        let Ok(cfg) = serde_json::from_str::<serde_json::Value>(&raw) else {
                            app.show_toast(app.raw("JSON 格式无效", "Invalid JSON"), true);
                            return;
                        };
                        let profile = AddonProfile::new(name.trim(), kind, cfg);
                        app.mutate_store(|st| opencode_addons::upsert(&mut st.opencode_addons, profile));
                        draft_name.set(String::new());
                        app.show_toast(app.raw("已保存伴生档案", "Addon profile saved"), false);
                    },
                )),
        )
}
