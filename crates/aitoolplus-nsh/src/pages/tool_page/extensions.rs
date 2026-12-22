//! Pi Extensions, Pi Other Settings JSON editor, and OpenCode Addons (2 dedicated cards).

use aitoolplus_core::opencode_addons::{self, AddonKind, AddonProfile};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store::AppStore;
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons};

pub fn pi_extensions_section(app: AppStore) -> View {
    if app.pi_extensions.with_untracked(Option::is_none)
        && !app.pi_extensions_loading.get_untracked()
    {
        app.load_pi_extensions();
    }

    view()
        .w_full()
        .gap(px(14.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    view()
                        .gap(px(2.0))
                        .child(
                            text(move || app.raw("Pi 扩展管理", "Pi Extensions"))
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || app.raw("管理已安装的 npm / Git / 本地扩展包", "Manage installed npm, Git, and local extensions"))
                                .text_size(px(11.5))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(ui::app_button_icon_loading(
                    icons::REFRESH_SVG,
                    move || {
                        if app.pi_extensions_loading.get() {
                            app.raw("刷新中…", "Refreshing…")
                        } else {
                            app.raw("刷新", "Refresh")
                        }
                    },
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || app.pi_extensions_loading.get(),
                    move || app.load_pi_extensions(),
                )),
        )
        .child(builtin_pi_extensions_section(app))
        .child(dynamic(move || {
            let loading = app.pi_extensions_loading.get();
            let res = app.pi_extensions.get();
            if loading && res.is_none() {
                return untracked(|| {
                    ui::empty_state_loading(
                        move || app.raw("正在读取扩展列表…", "Loading extensions…"),
                        move || app.raw("检查 Pi CLI 已安装的扩展包", "Inspecting installed Pi extensions"),
                    )
                });
            }
            match res {
                Some(Ok(data)) => untracked(|| {
                    let mut col = view().w_full().gap(px(10.0));
                    if data.cli_path.is_some() || data.cli_version.is_some() {
                        col = col.child(
                            view()
                                .w_full()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(move || theme().sidebar)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(
                                    text(app.raw(
                                        &format!(
                                            "CLI 路径: {}  ·  版本: {}",
                                            data.cli_path.clone().unwrap_or_else(|| "自动检测".into()),
                                            data.cli_version.clone().unwrap_or_else(|| "未知".into()),
                                        ),
                                        &format!(
                                            "CLI: {}  ·  version: {}",
                                            data.cli_path.unwrap_or_else(|| "auto".into()),
                                            data.cli_version.unwrap_or_else(|| "unknown".into()),
                                        ),
                                    ))
                                    .text_size(px(11.5))
                                    .text_color(move || theme().muted_foreground)
                                    .number_of_lines(1),
                                ),
                        );
                    }
                    if data.extensions.is_empty() {
                        col = col.child(ui::empty_state(
                            icons::SPARKLES_SVG,
                            move || app.raw("暂无已安装的 Pi 扩展", "No Pi extensions installed"),
                            move || app.raw("在下方输入包名或 Git 地址即可安装", "Enter a package or Git URL below to install"),
                        ));
                    } else {
                        for ext in data.extensions {
                            let source_rm = ext.source.clone();
                            let kind_label = match ext.kind {
                                aitoolplus_core::pi_extensions::PiExtensionKind::Package => app.raw("扩展包", "pkg"),
                                aitoolplus_core::pi_extensions::PiExtensionKind::LocalFile => SharedString::from(".ts"),
                                _ => app.raw("目录", "dir"),
                            };
                            let scope_label = match ext.scope {
                                aitoolplus_core::pi_extensions::PiExtensionScope::User => app.raw("用户", "user"),
                                aitoolplus_core::pi_extensions::PiExtensionScope::Project => app.raw("项目", "project"),
                                _ => app.raw("未知", "unknown"),
                            };
                            col = col.child(
                                ui::card().p(px(13.0)).child(
                                    view()
                                        .w_full()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(10.0))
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
                                                        .child(ui::badge(kind_label, BadgeTone::Neutral))
                                                        .child(ui::badge(scope_label, BadgeTone::Neutral))
                                                        .child(
                                                            text(ext.source)
                                                                .text_size(px(13.0))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(move || theme().foreground)
                                                                .number_of_lines(1),
                                                        )
                                                        .child(ext.current_version.map(|v| ui::badge(v, BadgeTone::Accent)))
                                                        .child(ext.update_available.then(|| {
                                                            ui::badge(move || app.raw("可更新", "Update"), BadgeTone::Warning)
                                                        })),
                                                )
                                                .child(ext.path.map(|p| {
                                                    text(p)
                                                        .text_size(px(11.0))
                                                        .text_color(move || theme().muted_foreground)
                                                        .number_of_lines(1)
                                                })),
                                        )
                                        .child(
                                            (!ext.built_in).then(|| {
                                                ui::app_icon_button(
                                                    icons::TRASH_SVG,
                                                    "Remove extension",
                                                    true,
                                                    move || app.remove_pi_extension(source_rm.clone()),
                                                )
                                            }),
                                        ),
                                ),
                            );
                        }
                    }
                    col
                }),
                Some(Err(e)) => untracked(|| {
                    ui::empty_state(
                        icons::ALERT_SVG,
                        move || app.raw("读取 Pi 扩展失败", "Failed to load Pi extensions"),
                        SharedString::from(e),
                    )
                }),
                None => untracked(|| {
                    ui::empty_state(
                        icons::SPARKLES_SVG,
                        move || app.raw("暂无已安装的 Pi 扩展", "No Pi extensions installed"),
                        move || app.raw("在下方输入包名或 Git 地址即可安装", "Enter a package or Git URL below to install"),
                    )
                }),
            }
        }))
        // Bottom inline install bar matching GPUI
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
                            "npm:package-name or https://github.com/...",
                            move |v| app.pi_ext_input.set(v.to_owned()),
                        )
                        .on_submit(move |v: &str| app.install_pi_extension(v.to_owned()))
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
                        move || app.install_pi_extension(app.pi_ext_input.get_untracked()),
                    )),
            ),
        )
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
                            ButtonSize::Sm,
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
                            ButtonSize::Sm,
                            move || {
                                let val = aitoolplus_core::pi_pages::read_other_settings(&app.paths())
                                    .unwrap_or_else(|_| serde_json::json!({}));
                                app.pi_other_json.set(serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".into()));
                            },
                        ))
                        .child(ui::app_button(
                            move || app.raw("保存设置", "Save Settings"),
                            ButtonVariant::Primary,
                            ButtonSize::Sm,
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
        ))
        .child(
            text(move || {
                app.raw(
                    "注：packages 字段由「扩展管理」标签页独立维护，保存时自动保留。",
                    "Note: The packages field is managed separately in the Extensions tab and preserved automatically.",
                )
            })
            .text_size(px(11.5))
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
                    ui::card().p(px(13.0)).child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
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
                                                text(title)
                                                    .text_size(px(13.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(move || theme().foreground),
                                            )
                                            .child(ui::badge(move || app.raw("内置", "Built-in"), BadgeTone::Accent))
                                            .child(ui::badge(
                                                ver_text,
                                                if item.update_available { BadgeTone::Warning } else { BadgeTone::Neutral },
                                            ))
                                            .child(ui::badge(
                                                if is_on { app.raw("已启用", "Enabled") } else { app.raw("已停用", "Disabled") },
                                                if is_on { BadgeTone::Success } else { BadgeTone::Neutral },
                                            )),
                                    )
                                    .child(
                                        text(desc)
                                            .text_size(px(11.5))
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
        .child(addon_kind_card(app, AddonKind::OhMyOpenAgent, "Oh My OpenAgent"))
        .child(addon_kind_card(app, AddonKind::OhMyOpenCodeSlim, "Oh My OpenCode Slim"))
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
        ))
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
                    ButtonSize::Sm,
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
                    ButtonSize::Sm,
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
                    ButtonSize::Sm,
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
