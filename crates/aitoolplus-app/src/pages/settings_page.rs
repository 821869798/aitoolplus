//! Settings page matching GPUI layout:
//! - Constrained `max_w(880px)` workbench column
//! - GPUI 5-tab bar (`General | Data Import | Backup | Advanced | About` with update dot)
//! - Apple `settings_card`s with external titles/subtitles and hairline-divided `settings_row`s
//! - Backup transport selector (`Local | WebDAV | S3`) switching one clean panel

use aitoolplus_core::settings::{BackupType, Language, ProxyMode, ThemeMode};
use aitoolplus_core::updater::UpdateMirror;
use nsh_base::{button, dialog, link, progress, theme};
use nsh_core::element::ModalAnimation;
use nsh_core::prelude::*;

use crate::store::{AppStore, ConfirmAction, ConfirmModal, SettingsTab, UpdatePhase};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum BackupTransportTab {
    #[default]
    Local,
    WebDav,
    S3,
}

pub fn render_settings_page(app: AppStore) -> View {
    view().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
        scroll().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
            view()
                .w_full()
                .max_w(px(880.0))
                .min_w(px(0.0))
                .px(px(24.0))
                .pt(px(24.0))
                .pb(px(64.0))
                .gap(px(20.0))
                .child(dynamic(move || {
                    let _lang = app.language();
                    let has_update = app
                        .update_info
                        .with(|i| i.as_ref().is_some_and(|x| x.update_available));
                    untracked(|| settings_tabs_bar(app, has_update))
                }))
                .child(dynamic(move || {
                    let _lang = app.language();
                    let tab = app.settings_tab();
                    untracked(|| match tab {
                        SettingsTab::General => general_tab(app),
                        SettingsTab::DataImport => data_import_tab(app),
                        SettingsTab::Backup => backup_tab(app),
                        SettingsTab::Advanced => advanced_tab(app),
                        SettingsTab::AiAgent => ai_agent_tab(app),
                        SettingsTab::About => about_tab(app),
                        SettingsTab::Usage => general_tab(app),
                        SettingsTab::LocalEnv => crate::pages::local_env_page::render_local_env_content(app),
                    })
                })),
        ),
    )
}

fn settings_tabs_bar(app: AppStore, has_update: bool) -> impl IntoElement {
    let items = vec![
        (SettingsTab::General, None, app.raw("常规", "General"), false),
        (SettingsTab::DataImport, None, app.raw("数据导入", "Data Import"), false),
        (SettingsTab::Backup, None, app.raw("备份同步", "Backup"), false),
        (SettingsTab::Advanced, None, app.raw("高级", "Advanced"), false),
        (SettingsTab::AiAgent, None, app.raw("AI 代理", "AI Agent"), false),
        (SettingsTab::About, None, app.raw("关于", "About"), has_update),
    ];
    ui::segmented_tabs_icons(
        "settings",
        items,
        move || app.settings_tab(),
        move |tab| app.set_settings_tab(tab),
    )
}

fn general_tab(app: AppStore) -> View {
    let proxy_draft = signal(app.with_settings(|s| s.proxy_url.clone()));

    view()
        .w_full()
        .gap(px(20.0))
        .child(ui::settings_card(
            app.tr("settings_general.appearance_language"),
            Some(app.raw("界面外观主题与显示语言立即生效", "Theme appearance and language apply immediately")),
            vec![
                ui::settings_row(
                    app.tr("settings_general.theme_mode"),
                    app.raw("切换浅色、深色或跟随系统外观", "Switch light, dark, or follow system appearance"),
                    view().flex_row().justify_end().flex_shrink_0().child(ui::segmented_tabs_icons(
                        "theme-mode",
                        vec![
                            (ThemeMode::System, Some(icons::SUN_MOON_SVG), app.tr("settings_general.system"), false),
                            (ThemeMode::Light, Some(icons::SUN_SVG), app.tr("settings_general.light"), false),
                            (ThemeMode::Dark, Some(icons::MOON_SVG), app.tr("settings_general.dark"), false),
                        ],
                        move || app.with_settings(|s| s.theme_mode),
                        move |mode| app.set_theme_mode(mode),
                    )),
                ),
                ui::settings_row(
                    app.raw("界面语言", "Language"),
                    app.raw("切换中英文界面文案", "Switch interface display language"),
                    view().flex_row().justify_end().flex_shrink_0().child(ui::segmented_tabs_icons(
                        "language",
                        vec![
                            (Language::System, Some(icons::GLOBE_SVG), app.tr("settings_general.system"), false),
                            (Language::Zh, None, app.tr("settings_general.zh_cn"), false),
                            (Language::En, None, app.tr("settings_general.english"), false),
                        ],
                        move || app.language(),
                        move |lang| app.set_language(lang),
                    )),
                ),
            ],
        ))
        .child(ui::settings_card(
            app.raw("系统与启动行为", "System & Launch Behavior"),
            Some(app.raw("控制托盘常驻、关闭窗口行为与后台扫描", "Configure tray residency, close behavior, and auto scanning")),
            vec![
                ui::settings_row(
                    app.raw("开机自启动", "Launch at login"),
                    app.raw("系统登录后自动启动 AI ToolPlus", "Automatically launch AI ToolPlus on system login"),
                    ui::app_switch(
                        move || app.with_settings(|s| s.start_with_system),
                        "Launch at login",
                        move |v| app.set_start_with_system(v),
                    ),
                ),
                ui::settings_row(
                    app.raw("关闭按钮最小化到托盘", "Minimize to tray on close"),
                    app.raw("关闭主窗口时销毁 UI 并保留后台托盘与网关", "Destroy the UI window while keeping tray and gateway alive"),
                    ui::app_switch(
                        move || app.with_settings(|s| s.minimize_to_tray_on_close),
                        "Minimize to tray on close",
                        move |v| app.update_settings(|s| s.minimize_to_tray_on_close = v),
                    ),
                ),
                ui::settings_row(
                    app.raw("启动时最小化到托盘", "Start minimized"),
                    app.raw("开机或启动后不自动弹出主窗口", "Launch quietly in the system tray"),
                    ui::app_switch(
                        move || app.with_settings(|s| s.start_minimized),
                        "Start minimized",
                        move |v| app.update_settings(|s| s.start_minimized = v),
                    ),
                ),
                ui::settings_row(
                    app.raw("自动扫描本地会话用量", "Auto-scan local sessions"),
                    app.raw("定期索引本地 CLI 会话记录到统计数据库", "Periodically index local CLI transcripts into usage.db"),
                    ui::app_switch(
                        move || app.with_settings(|s| s.usage_auto_scan_sessions),
                        "Auto scan local sessions",
                        move |v| {
                            app.update_settings(|s| s.usage_auto_scan_sessions = v);
                            if v {
                                app.sync_usage_sessions();
                            }
                        },
                    ),
                ),
            ],
        ))
        .child(ui::settings_card(
            app.raw("Codex 增强", "Codex Enhancements"),
            None,
            vec![
                ui::settings_row(
                    app.raw("切换 Codex 时保留官方登录态", "Preserve Codex official auth"),
                    app.raw("切换到第三方供应商时不覆盖 OpenAI 官方认证", "Keep official OpenAI auth untouched when switching providers"),
                    ui::app_switch(
                        move || app.with_settings(|s| s.codex_preserve_official_auth_on_switch),
                        "Preserve Codex official auth",
                        move |v| app.update_settings(|s| s.codex_preserve_official_auth_on_switch = v),
                    ),
                ),
                ui::settings_row(
                    app.raw("统一 Codex 会话历史", "Unify Codex session history"),
                    app.raw("让不同供应商共享同一份 Codex 会话历史视图", "Share one unified Codex session history across providers"),
                    ui::app_switch(
                        move || app.with_settings(|s| s.codex_unify_session_history),
                        "Unify Codex session history",
                        move |v| app.update_settings(|s| s.codex_unify_session_history = v),
                    ),
                ),
            ],
        ))
        .child(ui::settings_card(
            app.raw("网络与代理", "Network & Proxy"),
            Some(app.raw("配置出站 HTTP/SOCKS 请求使用的代理策略", "Configure outbound proxy mode for API & update requests")),
            vec![
                ui::settings_row(
                    app.raw("代理模式", "Proxy Mode"),
                    app.raw("系统默认、直连或指定自定义代理地址", "Use system proxy, direct connection, or custom URL"),
                    ui::segmented_tabs(
                        "proxy-mode",
                        vec![
                            (ProxyMode::System, app.raw("系统", "System")),
                            (ProxyMode::Direct, app.raw("直连", "Direct")),
                            (ProxyMode::Custom, app.raw("自定义", "Custom")),
                        ],
                        move || app.with_settings(|s| s.proxy_mode),
                        move |mode| {
                            app.update_settings(|s| {
                                s.proxy_mode = mode;
                                s.sync_proxy();
                            });
                            aitoolplus_core::settings::apply_proxy_env(&app.settings_snapshot());
                        },
                    ),
                ),
                view()
                    .w_full()
                    .px(px(16.0))
                    .py(px(12.0))
                    .child(dynamic(move || {
                        if app.with_settings(|s| s.proxy_mode != ProxyMode::Custom) {
                            return untracked(|| {
                                view().child(
                                    text(move || app.raw("当前未启用自定义代理地址", "Custom proxy URL is disabled in the current mode"))
                                        .text_size(px(12.0))
                                        .text_color(move || theme().muted_foreground),
                                )
                            });
                        }
                        untracked(|| {
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    ui::app_input(
                                        move || proxy_draft.get(),
                                        "http://127.0.0.1:7890",
                                        move |t| proxy_draft.set(t.to_owned()),
                                    )
                                    .on_submit(move |v: &str| {
                                        let url = v.trim().to_owned();
                                        app.update_settings(|s| {
                                            s.proxy_url = url;
                                            s.sync_proxy();
                                        });
                                        aitoolplus_core::settings::apply_proxy_env(&app.settings_snapshot());
                                        app.show_toast(app.raw("代理设置已保存", "Proxy settings saved"), false);
                                    })
                                    .flex_1()
                                    .min_w(px(0.0)),
                                )
                                .child(ui::app_button(
                                    move || app.raw("保存代理", "Save Proxy"),
                                    ButtonVariant::Primary,
                                    ButtonSize::Md,
                                    move || {
                                        let url = proxy_draft.get_untracked().trim().to_owned();
                                        app.update_settings(|s| {
                                            s.proxy_url = url;
                                            s.sync_proxy();
                                        });
                                        aitoolplus_core::settings::apply_proxy_env(&app.settings_snapshot());
                                        app.show_toast(app.raw("代理设置已保存", "Proxy settings saved"), false);
                                    },
                                ))
                        })
                    })),
            ],
        ))
}

fn backup_tab(app: AppStore) -> View {
    let cur_transport = move || match app.with_settings(|s| s.backup_type) {
        BackupType::Local => BackupTransportTab::Local,
        BackupType::Webdav => BackupTransportTab::WebDav,
        BackupType::S3 => BackupTransportTab::S3,
    };

    view()
        .w_full()
        .gap(px(20.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    view()
                        .gap(px(2.0))
                        .child(
                            text(move || app.raw("备份与云同步", "Backup & Cloud Sync"))
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || app.raw("选择本地快照、WebDAV 或 S3 兼容对象存储", "Manage local snapshots, WebDAV, or S3-compatible sync"))
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(ui::segmented_tabs_icons(
                    "backup-transport",
                    vec![
                        (BackupTransportTab::Local, Some(icons::HARD_DRIVE_SVG), app.raw("本地快照", "Local"), false),
                        (BackupTransportTab::WebDav, Some(icons::CLOUD_UPLOAD_SVG), SharedString::from("WebDAV"), false),
                        (BackupTransportTab::S3, Some(icons::DATABASE_SVG), SharedString::from("S3"), false),
                    ],
                    cur_transport,
                    move |t| {
                        let bt = match t {
                            BackupTransportTab::Local => BackupType::Local,
                            BackupTransportTab::WebDav => BackupType::Webdav,
                            BackupTransportTab::S3 => BackupType::S3,
                        };
                        app.update_settings(|s| s.backup_type = bt);
                    },
                )),
        )
        .child(dynamic(move || {
            let t = cur_transport();
            untracked(|| {
                ui::card()
                    .w_full()
                    .p(px(16.0))
                    .gap(px(12.0))
                    .child(match t {
                        BackupTransportTab::Local => local_backup_panel(app),
                        BackupTransportTab::WebDav => webdav_panel(app),
                        BackupTransportTab::S3 => s3_panel(app),
                    })
            })
        }))
}

fn local_backup_panel(app: AppStore) -> View {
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
                .gap(px(10.0))
                .child(
                    text(move || app.raw("快照文件列表", "Local Snapshots"))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(ui::app_button_icon(
                            icons::FOLDER_SVG,
                            move || app.raw("打开目录", "Open Dir"),
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || {
                                let dir = app.paths().local_snapshots_dir();
                                let _ = std::fs::create_dir_all(&dir);
                                let _ = opener::open(&dir);
                            },
                        ))
                        .child(ui::app_button_icon(
                            icons::REFRESH_SVG,
                            move || app.raw("刷新", "Refresh"),
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || app.refresh_backup_files(),
                        ))
                        .child(
                            ui::app_button_icon_loading(
                                icons::PLUS_SVG,
                                move || {
                                    if app.backup_busy_action.get() == Some("local_create") {
                                        app.raw("备份中…", "Backing up…")
                                    } else {
                                        app.raw("立即备份", "Backup Now")
                                    }
                                },
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                                move || app.backup_busy_action.get() == Some("local_create"),
                                move || app.create_local_backup(),
                            )
                            .disabled(move || app.backup_busy.get()),
                        ),
                ),
        )
        .child(dynamic(move || {
            let files = app.backup_files.get();
            if files.is_empty() {
                return untracked(|| {
                    view()
                        .w_full()
                        .py(px(16.0))
                        .px(px(14.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .rounded(px(8.0))
                        .bg(move || theme().sidebar)
                        .border_1()
                        .border_color(move || theme().border)
                        .child(icons::icon(icons::HARD_DRIVE_SVG, 15.0, || theme().muted_foreground))
                        .child(
                            text(move || app.raw("暂无本地备份 — 点击右上角“立即备份”生成 zip 快照", "No local backups yet — click Backup Now to create a snapshot"))
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                        )
                });
            }
            untracked(|| {
                let mut col = view().w_full().gap(px(8.0));
                for f in files {
                    let path_restore = f.path.clone();
                    let path_del = f.path.clone();
                    let name_restore = f.name.clone();
                    let name_del = f.name.clone();
                    let size_kb = f.size_bytes as f64 / 1024.0;
                    col = col.child(
                        view()
                            .w_full()
                            .p(px(10.0))
                            .rounded(px(8.0))
                            .bg(move || theme().sidebar)
                            .border_1()
                            .border_color(move || theme().border)
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .gap(px(2.0))
                                    .child(text(f.name).text_size(px(12.5)).font_weight(FontWeight::NORMAL).text_color(move || theme().foreground).number_of_lines(1))
                                    .child(text(format!("{size_kb:.1} KB")).text_size(px(11.0)).text_color(move || theme().muted_foreground)),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        ui::app_button(
                                            move || app.raw("恢复", "Restore"),
                                            ButtonVariant::Secondary,
                                            ButtonSize::Sm,
                                            move || {
                                                app.confirm_modal.set(Some(ConfirmModal {
                                                    title: app.raw("恢复本地备份", "Restore Backup"),
                                                    message: app.raw(
                                                        &format!("确定从快照“{name_restore}”恢复配置吗？当前未备份的修改将被覆盖"),
                                                        &format!("Restore configuration from \"{name_restore}\"? Unsaved changes will be overwritten"),
                                                    ),
                                                    action: ConfirmAction::RestoreBackup(path_restore.clone()),
                                                }));
                                            },
                                        )
                                        .disabled(move || app.backup_busy.get()),
                                    )
                                    .child(ui::app_icon_button(icons::TRASH_SVG, "Delete backup", true, move || {
                                        app.confirm_modal.set(Some(ConfirmModal {
                                            title: app.raw("删除备份", "Delete Backup"),
                                            message: app.raw(&format!("确定要删除备份“{name_del}”吗？"), &format!("Delete backup \"{name_del}\"?")),
                                            action: ConfirmAction::DeleteBackupFile(path_del.clone()),
                                        }));
                                    })),
                            ),
                    );
                }
                col
            })
        }))
}

fn webdav_panel(app: AppStore) -> View {
    view()
        .w_full()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .gap(px(10.0))
                .child(view().flex_1().min_w(px(220.0)).child(ui::field_group(
                    move || app.raw("接口地址（URL）", "URL"),
                    ui::app_input(
                        move || app.webdav_cfg.with(|c| c.url.clone()),
                        "https://dav.example.com/dav",
                        move |v| app.webdav_cfg.update(|c| c.url = v.to_owned()),
                    )
                    .on_submit(move |_: &str| {
                        let cfg = app.webdav_cfg.get_untracked();
                        app.update_settings(|s| s.webdav = cfg);
                        app.show_toast(app.raw("WebDAV 配置已保存", "WebDAV config saved"), false);
                    }),
                )))
                .child(view().flex_1().min_w(px(160.0)).child(ui::field_group(
                    move || app.raw("远程目录", "Remote Directory"),
                    ui::app_input(
                        move || app.webdav_cfg.with(|c| c.remote_directory.clone()),
                        "aitoolplus",
                        move |v| app.webdav_cfg.update(|c| c.remote_directory = v.to_owned()),
                    )
                    .on_submit(move |_: &str| {
                        let cfg = app.webdav_cfg.get_untracked();
                        app.update_settings(|s| s.webdav = cfg);
                        app.show_toast(app.raw("WebDAV 配置已保存", "WebDAV config saved"), false);
                    }),
                ))),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .gap(px(10.0))
                .child(view().flex_1().min_w(px(160.0)).child(ui::field_group(
                    move || app.raw("用户名", "Username"),
                    ui::app_input(
                        move || app.webdav_cfg.with(|c| c.username.clone()),
                        move || app.raw("用户名", "user").to_string(),
                        move |v| app.webdav_cfg.update(|c| c.username = v.to_owned()),
                    )
                    .on_submit(move |_: &str| {
                        let cfg = app.webdav_cfg.get_untracked();
                        app.update_settings(|s| s.webdav = cfg);
                        app.show_toast(app.raw("WebDAV 配置已保存", "WebDAV config saved"), false);
                    }),
                )))
                .child(view().flex_1().min_w(px(160.0)).child(ui::field_group(
                    move || app.raw("密码", "Password"),
                    ui::app_input(
                        move || app.webdav_cfg.with(|c| c.password.clone()),
                        "••••••••",
                        move |v| app.webdav_cfg.update(|c| c.password = v.to_owned()),
                    )
                    .on_submit(move |_: &str| {
                        let cfg = app.webdav_cfg.get_untracked();
                        app.update_settings(|s| s.webdav = cfg);
                        app.show_toast(app.raw("WebDAV 配置已保存", "WebDAV config saved"), false);
                    })
                    .masked(true),
                ))),
        )
        .child(
            view()
                .w_full()
                .pt(px(12.0))
                .border_t_1()
                .border_color(move || theme().border)
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(
                    ui::app_button_loading(
                        move || {
                            if app.backup_busy_action.get() == Some("webdav_test") {
                                app.raw("测试中…", "Testing…")
                            } else {
                                app.raw("测试连接", "Test Connection")
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.backup_busy_action.get() == Some("webdav_test"),
                        move || app.test_webdav_connection(),
                    )
                    .disabled(move || app.backup_busy.get()),
                )
                .child(
                    ui::app_button_loading(
                        move || {
                            if app.backup_busy_action.get() == Some("webdav_upload") {
                                app.raw("上传中…", "Uploading…")
                            } else {
                                app.raw("上传备份", "Upload Backup")
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.backup_busy_action.get() == Some("webdav_upload"),
                        move || app.upload_webdav_backup(),
                    )
                    .disabled(move || app.backup_busy.get()),
                )
                .child(
                    ui::app_button_loading(
                        move || {
                            if app.backup_busy_action.get() == Some("webdav_restore") {
                                app.raw("恢复中…", "Restoring…")
                            } else {
                                app.raw("拉取最新并恢复", "Restore Latest")
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.backup_busy_action.get() == Some("webdav_restore"),
                        move || app.restore_latest_webdav_backup(),
                    )
                    .disabled(move || app.backup_busy.get()),
                )
                .child(ui::app_button(
                    move || app.raw("保存 WebDAV 配置", "Save WebDAV"),
                    ButtonVariant::Primary,
                    ButtonSize::Md,
                    move || {
                        let cfg = app.webdav_cfg.get_untracked();
                        app.update_settings(|s| s.webdav = cfg);
                        app.show_toast(app.raw("WebDAV 配置已保存", "WebDAV config saved"), false);
                    },
                )),
        )
}

fn s3_panel(app: AppStore) -> View {
    view()
        .w_full()
        .gap(px(12.0))
        .child(ui::field_group(
            move || app.raw("服务端点（Endpoint）", "Endpoint"),
            ui::app_input(
                move || app.s3_cfg.with(|c| c.endpoint.clone()),
                "https://s3.amazonaws.com",
                move |v| app.s3_cfg.update(|c| c.endpoint = v.to_owned()),
            )
            .on_submit(move |_: &str| {
                let cfg = app.s3_cfg.get_untracked();
                app.update_settings(|s| s.s3 = cfg);
                app.show_toast(app.raw("S3 配置已保存", "S3 config saved"), false);
            }),
        ))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .gap(px(10.0))
                .child(view().flex_1().min_w(px(150.0)).child(ui::field_group(
                    move || app.raw("区域（Region）", "Region"),
                    ui::app_input(
                        move || app.s3_cfg.with(|c| c.region.clone()),
                        "us-east-1",
                        move |v| app.s3_cfg.update(|c| c.region = v.to_owned()),
                    )
                    .on_submit(move |_: &str| {
                        let cfg = app.s3_cfg.get_untracked();
                        app.update_settings(|s| s.s3 = cfg);
                        app.show_toast(app.raw("S3 配置已保存", "S3 config saved"), false);
                    }),
                )))
                .child(view().flex_1().min_w(px(150.0)).child(ui::field_group(
                    move || app.raw("存储桶（Bucket）", "Bucket"),
                    ui::app_input(
                        move || app.s3_cfg.with(|c| c.bucket.clone()),
                        "my-bucket",
                        move |v| app.s3_cfg.update(|c| c.bucket = v.to_owned()),
                    )
                    .on_submit(move |_: &str| {
                        let cfg = app.s3_cfg.get_untracked();
                        app.update_settings(|s| s.s3 = cfg);
                        app.show_toast(app.raw("S3 配置已保存", "S3 config saved"), false);
                    }),
                ))),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .gap(px(10.0))
                .child(view().flex_1().min_w(px(150.0)).child(ui::field_group(
                    move || app.raw("访问密钥 ID（Access Key ID）", "Access Key ID"),
                    ui::app_input(
                        move || app.s3_cfg.with(|c| c.access_key_id.clone()),
                        "AKIA...",
                        move |v| app.s3_cfg.update(|c| c.access_key_id = v.to_owned()),
                    )
                    .on_submit(move |_: &str| {
                        let cfg = app.s3_cfg.get_untracked();
                        app.update_settings(|s| s.s3 = cfg);
                        app.show_toast(app.raw("S3 配置已保存", "S3 config saved"), false);
                    }),
                )))
                .child(view().flex_1().min_w(px(150.0)).child(ui::field_group(
                    move || app.raw("访问密钥（Secret Key）", "Secret Access Key"),
                    ui::app_input(
                        move || app.s3_cfg.with(|c| c.secret_access_key.clone()),
                        "••••••••",
                        move |v| app.s3_cfg.update(|c| c.secret_access_key = v.to_owned()),
                    )
                    .on_submit(move |_: &str| {
                        let cfg = app.s3_cfg.get_untracked();
                        app.update_settings(|s| s.s3 = cfg);
                        app.show_toast(app.raw("S3 配置已保存", "S3 config saved"), false);
                    })
                    .masked(true),
                ))),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_end()
                .gap(px(10.0))
                .child(view().flex_1().min_w(px(150.0)).child(ui::field_group(
                    move || app.raw("路径前缀（Prefix）", "Prefix"),
                    ui::app_input(
                        move || app.s3_cfg.with(|c| c.prefix.clone()),
                        "aitoolplus",
                        move |v| app.s3_cfg.update(|c| c.prefix = v.to_owned()),
                    )
                    .on_submit(move |_: &str| {
                        let cfg = app.s3_cfg.get_untracked();
                        app.update_settings(|s| s.s3 = cfg);
                        app.show_toast(app.raw("S3 配置已保存", "S3 config saved"), false);
                    }),
                )))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(150.0))
                        .h(px(32.0))
                        .px(px(10.0))
                        .rounded(px(7.0))
                        .bg(move || theme().sidebar)
                        .border_1()
                        .border_color(move || theme().border)
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            text(move || app.raw("使用 Path-Style URL", "Path-Style URL"))
                                .text_size(px(12.5))
                                .text_color(move || theme().foreground),
                        )
                        .child(ui::app_switch(
                            move || app.s3_cfg.with(|c| c.path_style),
                            "Use Path-Style URL",
                            move |v| app.s3_cfg.update(|c| c.path_style = v),
                        )),
                ),
        )
        .child(
            view()
                .w_full()
                .pt(px(12.0))
                .border_t_1()
                .border_color(move || theme().border)
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(
                    ui::app_button_loading(
                        move || {
                            if app.backup_busy_action.get() == Some("s3_test") {
                                app.raw("测试中…", "Testing…")
                            } else {
                                app.raw("测试连接", "Test Connection")
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.backup_busy_action.get() == Some("s3_test"),
                        move || app.test_s3_connection(),
                    )
                    .disabled(move || app.backup_busy.get()),
                )
                .child(
                    ui::app_button_loading(
                        move || {
                            if app.backup_busy_action.get() == Some("s3_upload") {
                                app.raw("上传中…", "Uploading…")
                            } else {
                                app.raw("上传备份", "Upload Backup")
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.backup_busy_action.get() == Some("s3_upload"),
                        move || app.upload_s3_backup(),
                    )
                    .disabled(move || app.backup_busy.get()),
                )
                .child(
                    ui::app_button_loading(
                        move || {
                            if app.backup_busy_action.get() == Some("s3_restore") {
                                app.raw("恢复中…", "Restoring…")
                            } else {
                                app.raw("拉取最新并恢复", "Restore Latest")
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.backup_busy_action.get() == Some("s3_restore"),
                        move || app.restore_latest_s3_backup(),
                    )
                    .disabled(move || app.backup_busy.get()),
                )
                .child(ui::app_button(
                    move || app.raw("保存 S3 配置", "Save S3"),
                    ButtonVariant::Primary,
                    ButtonSize::Md,
                    move || {
                        let cfg = app.s3_cfg.get_untracked();
                        app.update_settings(|s| s.s3 = cfg);
                        app.show_toast(app.raw("S3 配置已保存", "S3 config saved"), false);
                    },
                )),
        )
}

fn data_import_tab(app: AppStore) -> View {
    view()
        .w_full()
        .gap(px(20.0))
        .child(ui::settings_card(
            app.raw("CC-Switch 数据迁移", "CC-Switch Data Migration"),
            Some(app.raw("从历史 CC-Switch SQLite 数据库导入供应商与用量记录", "Migrate providers and usage logs from a CC-Switch SQLite database")),
            vec![
                view()
                    .w_full()
                    .p(px(16.0))
                    .gap(px(12.0))
                    .child(dynamic(move || {
                        let p = app.cc_switch_path.get();
                        let db_exists = std::path::PathBuf::from(p.trim()).is_file();
                        untracked(|| {
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(ui::status_dot_badge(
                                    if db_exists {
                                        app.raw("已检测到数据库", "Database detected")
                                    } else {
                                        app.raw("未检测到默认库", "Not detected")
                                    },
                                    if db_exists { ut::success } else { || theme().muted_foreground },
                                ))
                        })
                    }))
                    .child(ui::field_group(
                        move || app.raw("CC-Switch SQLite 数据库路径", "SQLite DB Path"),
                        ui::app_input(
                            move || app.cc_switch_path.get(),
                            "C:\\Users\\…\\cc-switch.db",
                            move |v| app.cc_switch_path.set(v.to_owned()),
                        )
                        .on_submit(move |_: &str| app.run_cc_switch_import(false)),
                    ))
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                ui::app_button_loading(
                                    move || {
                                        if app.cc_switch_busy_action.get() == Some("providers") {
                                            app.raw("导入中…", "Importing…")
                                        } else {
                                            app.raw("导入供应商", "Import Providers")
                                        }
                                    },
                                    ButtonVariant::Secondary,
                                    ButtonSize::Md,
                                    move || app.cc_switch_busy_action.get() == Some("providers"),
                                    move || app.run_cc_switch_import(false),
                                )
                                .disabled(move || app.cc_switch_busy.get()),
                            )
                            .child(
                                ui::app_button_loading(
                                    move || {
                                        if app.cc_switch_busy_action.get() == Some("usage") {
                                            app.raw("导入中…", "Importing…")
                                        } else {
                                            app.raw("导入用量记录", "Import Usage")
                                        }
                                    },
                                    ButtonVariant::Secondary,
                                    ButtonSize::Md,
                                    move || app.cc_switch_busy_action.get() == Some("usage"),
                                    move || app.run_cc_switch_import(true),
                                )
                                .disabled(move || app.cc_switch_busy.get()),
                            ),
                    ),
            ],
        ))
        .child(ui::settings_card(
            app.raw("Antigravity Manager 导入", "Antigravity Manager Import"),
            Some(app.raw("扫描本机 ~/.antigravity_tools 并批量导入已登录账号", "Import logged-in accounts from local ~/.antigravity_tools")),
            vec![ui::settings_row(
                app.raw("一键导入本地账号", "Import local accounts"),
                app.raw("重复邮箱会自动跳过，不会覆盖现有备注与指纹", "Duplicate emails are skipped safely without overwriting labels"),
                ui::app_button_loading(
                    move || {
                        if app.ag_import_busy.get() == Some("manager") {
                            app.raw("导入中…", "Importing…")
                        } else {
                            app.raw("开始导入", "Import Now")
                        }
                    },
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || app.ag_import_busy.get() == Some("manager"),
                    move || app.import_antigravity_manager(),
                )
                .disabled(move || app.ag_import_busy.with(Option::is_some)),
            )],
        ))
}

fn advanced_tab(app: AppStore) -> View {
    let app_data_str = app.paths().app_data.display().to_string();
    let app_data_open = app.paths().app_data.clone();

    view()
        .w_full()
        .gap(px(20.0))
        .child(ui::settings_card(
            app.raw("CLI 启动与兼容策略", "CLI Launch & Compatibility Policies"),
            Some(app.raw("针对 OpenCode / Claude Code 等工具的写入兼容选项", "Tool-specific config write compatibility toggles")),
            vec![
                ui::settings_row(
                    app.raw("Claude CLI 全权限启动", "Claude CLI full access launch"),
                    app.raw("从应用内启动 Claude Code 时附加 --dangerously-skip-permissions", "Pass --dangerously-skip-permissions when launching Claude Code"),
                    ui::app_switch(
                        move || app.with_settings(|s| s.claude_cli_launch_full_access),
                        "Claude CLI full access launch",
                        move |v| app.update_settings(|s| s.claude_cli_launch_full_access = v),
                    ),
                ),
                ui::settings_row(
                    app.raw("OpenCode 旧版 OMO 配置兼容", "OpenCode legacy OMO format"),
                    app.raw("使用兼容旧版 oh-my-opencode 的写入格式", "Write using legacy oh-my-opencode schema"),
                    ui::app_switch(
                        move || app.with_settings(|s| s.opencode_use_legacy_oh_my_config),
                        "OpenCode legacy OMO format",
                        move |v| app.update_settings(|s| s.opencode_use_legacy_oh_my_config = v),
                    ),
                ),
                ui::settings_row(
                    app.raw("允许清空已应用的 OMO 配置", "Allow clearing applied OMO config"),
                    app.raw("在 OpenCode 伴生配置页允许一键清空运行时文件", "Allow clearing applied runtime addon files on OpenCode"),
                    ui::app_switch(
                        move || app.with_settings(|s| s.opencode_allow_clear_applied_oh_my_config),
                        "Allow clearing OMO config",
                        move |v| app.update_settings(|s| s.opencode_allow_clear_applied_oh_my_config = v),
                    ),
                ),
                ui::settings_row(
                    app.raw("OpenCode 双写推理变体", "OpenCode dual reasoning variant"),
                    app.raw("同时写入新旧推理变体（reasoning variant）字段以提高兼容性", "Write both new and legacy reasoning variant fields"),
                    ui::app_switch(
                        move || app.with_settings(|s| s.opencode_dual_write_reasoning_variant),
                        "OpenCode dual reasoning variant",
                        move |v| app.update_settings(|s| s.opencode_dual_write_reasoning_variant = v),
                    ),
                ),
                ui::settings_row(
                    app.raw("备份包含 CLI 配置文件", "Include CLI config files in backup"),
                    app.raw("创建备份快照时一并打包各 CLI 工具的配置文件", "Include local CLI configuration files in backup snapshots"),
                    ui::app_switch(
                        move || app.with_settings(|s| s.backup_cli_config_files_enabled),
                        "Include CLI config files in backup",
                        move |v| app.update_settings(|s| s.backup_cli_config_files_enabled = v),
                    ),
                ),
            ],
        ))
        .child(ui::settings_card(
            app.raw("存储路径", "Storage Paths"),
            None,
            vec![ui::settings_row(
                app.raw("应用数据目录", "App Data Directory"),
                app_data_str,
                ui::app_button_icon(
                    icons::FOLDER_SVG,
                    move || app.raw("打开目录", "Open Folder"),
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    move || {
                        let _ = opener::open(&app_data_open);
                    },
                ),
            )],
        ))
}

fn about_tab(app: AppStore) -> View {
    let app_data_dir = app.paths().app_data.clone();
    let backups_dir = app.paths().local_snapshots_dir();
    let home_dir = app.paths().home.clone();

    view()
        .w_full()
        .gap(px(20.0))
        .child(
            ui::card().gap(px(16.0)).child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(12.0))
                            .child(
                                image(icons::app_icon())
                                    .test_id("settings-about-icon")
                                    .size(px(36.0))
                                    .rounded(px(8.0))
                                    .flex_shrink_0(),
                            )
                            .child(
                                view()
                                    .gap(px(4.0))
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                text("AI ToolPlus")
                                                    .text_size(px(16.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(move || theme().foreground),
                                            )
                                            .child(ui::badge(format!("v{} (NSH)", env!("CARGO_PKG_VERSION")), BadgeTone::Accent)),
                                    )
                                    .child(
                                        text(move || app.raw("本地 AI 编程工具配置、会话与用量管理台", "Desktop workbench for AI coding CLI configs, sessions, and usage"))
                                            .text_size(px(12.0))
                                            .text_color(move || theme().muted_foreground),
                                    ),
                            ),
                    )
                    .child(
                        link()
                            .href("https://github.com/821869798/aitoolplus")
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .hover(|s| s.opacity(0.8))
                            .child(icons::icon(icons::GITHUB_SVG, 14.0, || theme().primary))
                            .child(text("GitHub").text_size(px(12.0)).text_color(move || theme().primary)),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .p(px(12.0))
                    .gap(px(8.0))
                    .rounded(px(8.0))
                    .bg(move || theme().sidebar)
                    .border_1()
                    .border_color(move || theme().border)
                    .child(
                        text(move || app.raw("数据目录快捷入口", "Data Directory Shortcuts"))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || theme().secondary),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(ui::app_button_icon(icons::FOLDER_SVG, move || app.raw("应用数据", "AppData"), ButtonVariant::Secondary, ButtonSize::Md, move || { let _ = opener::open(&app_data_dir); }))
                            .child(ui::app_button_icon(icons::HARD_DRIVE_SVG, move || app.raw("备份快照", "Backups"), ButtonVariant::Secondary, ButtonSize::Md, move || { let _ = std::fs::create_dir_all(&backups_dir); let _ = opener::open(&backups_dir); }))
                            .child(ui::app_button_icon(icons::FOLDER_SVG, move || app.raw("用户根目录", "Config Root"), ButtonVariant::Secondary, ButtonSize::Md, move || { let _ = opener::open(&home_dir); })),
                    ),
            ),
        )
        .child(
            view()
                .w_full()
                .min_w(px(0.0))
                .gap(px(8.0))
                .child(
                    view().w_full().px(px(4.0)).child(
                        text(move || app.raw("软件更新", "Software Updates"))
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                    ),
                )
                .child(
                    ui::card()
                        .test_id("settings-update-card")
                        .p(px(0.0))
                        .gap(px(0.0))
                        .overflow_hidden()
                        .child(ui::settings_row(
                            app.raw("启动时自动检查更新", "Check for updates on startup"),
                            app.raw("启动应用时在后台静默检查新版本", "Silently check for new releases when app starts"),
                            ui::app_switch(
                                move || app.with_settings(|s| s.auto_update_check_enabled),
                                "Check for updates on startup",
                                move |v| app.update_settings(|s| s.auto_update_check_enabled = v),
                            ),
                        ))
                        .child(view().w_full().h(px(1.0)).bg(move || theme().border))
                        .child(ui::settings_row(
                            app.raw("更新来源", "Update Source"),
                            app.raw(
                                "自动在加速镜像与 GitHub 直连之间按优先级切换兜底",
                                "Automatically fails over between mirrors and GitHub direct",
                            ),
                            ui::segmented_tabs(
                                "update-mirror",
                                vec![
                                    (UpdateMirror::GhProxy, app.raw("加速镜像优先", "Mirrors first")),
                                    (UpdateMirror::Official, app.raw("GitHub 直连优先", "GitHub first")),
                                ],
                                move || app.with_settings(|s| s.update_mirror),
                                move |m| app.update_settings(|s| s.update_mirror = m),
                            ),
                        ))
                        .child(view().w_full().h(px(1.0)).bg(move || theme().border))
                        .child(view().w_full().px(px(16.0)).py(px(14.0)).child(dynamic(move || {
                    let phase = app.update_phase.get();
                    let source = app.update_source.get();
                    let info = app.update_info.get();
                    let err = app.update_error.get();
                    let is_scoop = aitoolplus_core::updater::is_scoop_install();
                    let can_in_app = aitoolplus_core::updater::supports_in_app_update() && !is_scoop;
                    let has_update = info.as_ref().is_some_and(|i| i.update_available);
                    let latest_ver = info
                        .as_ref()
                        .filter(|i| i.update_available)
                        .map(|i| i.latest_version.clone());
                    let release_url = info
                        .as_ref()
                        .map(|i| i.release_url.clone())
                        .unwrap_or_default();
                    let notes: String = info
                        .as_ref()
                        .filter(|i| i.update_available)
                        .map(|i| i.release_notes.trim().chars().take(600).collect())
                        .unwrap_or_default();

                    untracked(|| {
                        let status_title = match phase {
                            UpdatePhase::Idle => app.raw("等待检查", "Ready to check"),
                            UpdatePhase::Checking => app.raw("正在检查更新…", "Checking for updates…"),
                            UpdatePhase::Current => app.raw("已是最新版本", "Up to date"),
                            UpdatePhase::Available => app.raw("发现新版本", "Update available"),
                            UpdatePhase::Downloading => app.raw("正在下载更新…", "Downloading update…"),
                            UpdatePhase::Ready => app.raw("更新已验证，重启后生效", "Verified and ready to install"),
                            UpdatePhase::Installing => app.raw("正在安装并重启…", "Installing and restarting…"),
                            UpdatePhase::Failed => app.raw("更新失败", "Update failed"),
                        };

                        let last_check_sub = app.with_settings(|s| {
                            s.last_update_check_time.as_deref().map(|ts| {
                                format!(
                                    "{} {}",
                                    app.raw("上次检查", "Last checked"),
                                    ts.split('T').next().unwrap_or(ts)
                                )
                            })
                        });
                        let raw_sub = match phase {
                            UpdatePhase::Idle => last_check_sub.unwrap_or_else(|| {
                                app.raw("点击右侧按钮从 GitHub Releases 检查更新", "Click to check latest release on GitHub")
                                    .to_string()
                            }),
                            UpdatePhase::Current => last_check_sub.unwrap_or_else(|| {
                                format!("v{}", env!("CARGO_PKG_VERSION"))
                            }),
                            _ => app.update_status.get_untracked().unwrap_or_default(),
                        };
                        let subtitle = match (source.as_deref().filter(|s| !s.is_empty()), phase) {
                            (
                                Some(src),
                                UpdatePhase::Idle
                                | UpdatePhase::Current
                                | UpdatePhase::Available
                                | UpdatePhase::Ready,
                            ) if !raw_sub.is_empty() => format!("{src} · {raw_sub}"),
                            (
                                Some(src),
                                UpdatePhase::Idle
                                | UpdatePhase::Current
                                | UpdatePhase::Available
                                | UpdatePhase::Ready,
                            ) => src.to_owned(),
                            _ => raw_sub,
                        };

                        let show_check = matches!(
                            phase,
                            UpdatePhase::Idle
                                | UpdatePhase::Current
                                | UpdatePhase::Available
                                | UpdatePhase::Failed
                        );

                        view()
                            .w_full()
                            .gap(px(10.0))
                            .child(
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
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .child(has_update.then(|| {
                                                        view()
                                                            .size(px(7.0))
                                                            .rounded_full()
                                                            .bg(move || theme().destructive)
                                                    }))
                                                    .child(
                                                        text(status_title)
                                                            .text_size(px(13.5))
                                                            .line_height(ui::safe_line_height(13.5))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(move || theme().foreground),
                                                    )
                                                    .child(latest_ver.map(|v| {
                                                        ui::badge(format!("v{v}"), BadgeTone::Accent)
                                                    })),
                                            )
                                            .child(
                                                (!subtitle.is_empty()).then(|| {
                                                    text(subtitle)
                                                        .text_size(px(12.0))
                                                        .line_height(ui::safe_line_height(12.0))
                                                        .text_color(move || theme().muted_foreground)
                                                        .number_of_lines(2)
                                                }),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.0))
                                            .flex_shrink_0()
                                            .child(show_check.then(|| {
                                                ui::app_button_icon_loading(
                                                    icons::REFRESH_SVG,
                                                    move || {
                                                        if app.update_checking.get() {
                                                            app.raw("检查中…", "Checking…")
                                                        } else {
                                                            app.raw("检查更新", "Check Updates")
                                                        }
                                                    },
                                                    if has_update && can_in_app {
                                                        ButtonVariant::Secondary
                                                    } else {
                                                        ButtonVariant::Primary
                                                    },
                                                    ButtonSize::Md,
                                                    move || app.update_checking.get(),
                                                    move || app.check_updates(),
                                                )
                                                .test_id("settings-check-updates-btn")
                                            }))
                                            .child((phase == UpdatePhase::Available && can_in_app).then(|| {
                                                ui::app_button_icon(
                                                    icons::DOWNLOAD_SVG,
                                                    move || app.raw("下载更新", "Download"),
                                                    ButtonVariant::Primary,
                                                    ButtonSize::Md,
                                                    move || app.download_update(),
                                                )
                                                .test_id("settings-download-update-btn")
                                            }))
                                            .child((phase == UpdatePhase::Downloading).then(|| {
                                                ui::app_button(
                                                    move || app.raw("取消下载", "Cancel"),
                                                    ButtonVariant::Secondary,
                                                    ButtonSize::Md,
                                                    move || app.cancel_update_download(),
                                                )
                                                .test_id("settings-cancel-update-btn")
                                            }))
                                            .child((phase == UpdatePhase::Ready).then(|| {
                                                ui::app_button_icon(
                                                    icons::REFRESH_SVG,
                                                    move || app.raw("安装并重启", "Install & Restart"),
                                                    ButtonVariant::Primary,
                                                    ButtonSize::Md,
                                                    move || app.install_downloaded_update(),
                                                )
                                                .test_id("settings-install-update-btn")
                                            }))
                                            .child((has_update && !release_url.trim().is_empty()).then(|| {
                                                let url_open = release_url.clone();
                                                ui::app_button_icon(
                                                    icons::EXTERNAL_LINK_SVG,
                                                    move || app.raw("发布页", "Release"),
                                                    ButtonVariant::Secondary,
                                                    ButtonSize::Md,
                                                    move || {
                                                        let _ = nsh_core::prelude::open_url(&url_open);
                                                    },
                                                )
                                            })),
                                    ),
                            )
                            .child((is_scoop && has_update).then(|| {
                                text(move || {
                                    app.raw(
                                        "检测到 Scoop 安装，请运行 `scoop update aitoolplus` 升级。",
                                        "Scoop installation detected. Run `scoop update aitoolplus` to update.",
                                    )
                                })
                                .text_size(px(12.0))
                                .line_height(ui::safe_line_height(12.0))
                                .text_color(move || theme().muted_foreground)
                            }))
                            .child((phase == UpdatePhase::Downloading).then(|| {
                                let mb = |n: u64| format!("{:.1} MB", n as f64 / 1_048_576.0);
                                view()
                                    .w_full()
                                    .gap(px(6.0))
                                    .child(
                                        progress()
                                            .value(move || {
                                                let Some((recv, total)) = app.update_progress.get() else {
                                                    return 0.0;
                                                };
                                                let t = total.unwrap_or(0);
                                                if t > 0 {
                                                    ((recv as f64 / t as f64) * 100.0).clamp(0.0, 100.0) as f32
                                                } else {
                                                    0.0
                                                }
                                            })
                                            .accessibility_label(Some(app.raw("更新下载进度", "Update progress")))
                                            .track_style(|s| s.h_2().rounded_full().bg(move || theme().muted))
                                            .indicator_style(|s| s.h_full().rounded_full().bg(move || theme().primary)),
                                    )
                                    .child(
                                        text(move || {
                                            let Some((recv, total)) = app.update_progress.get() else {
                                                return app.raw("正在连接…", "Connecting…");
                                            };
                                            let t = total.unwrap_or(0);
                                            if t > 0 {
                                                let pct = (recv * 100).checked_div(t).map_or(0, |p| p.min(100));
                                                SharedString::from(format!("{} / {} · {pct}%", mb(recv), mb(t)))
                                            } else if recv > 0 {
                                                SharedString::from(mb(recv))
                                            } else {
                                                app.raw("正在连接…", "Connecting…")
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .line_height(ui::safe_line_height(12.0))
                                        .text_color(move || theme().muted_foreground),
                                    )
                            }))
                            .child(err.filter(|s| !s.is_empty()).map(|e| {
                                text(e)
                                    .text_size(px(12.0))
                                    .line_height(ui::safe_line_height(12.0))
                                    .text_color(move || theme().destructive)
                            }))
                            .child((has_update && !notes.is_empty()).then(|| {
                                view()
                                    .w_full()
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(move || theme().border)
                                    .bg(move || theme().sidebar)
                                    .p(px(10.0))
                                    .gap(px(4.0))
                                    .child(
                                        text(move || app.raw("更新日志", "Release Notes"))
                                            .text_size(px(11.5))
                                            .line_height(ui::safe_line_height(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(move || theme().secondary),
                                    )
                                    .child(
                                        text(notes)
                                            .text_size(px(11.5))
                                            .line_height(ui::safe_line_height(11.5))
                                            .text_color(move || theme().foreground),
                                    )
                            }))
                    })
                }))),
                ),
        )
}

fn skill_state_badge(app: AppStore, state: &str) -> View {
    let (label, tone) = match state {
        "current" => (app.raw("已安装（最新）", "Current"), BadgeTone::Success),
        "outdated" => (app.raw("可更新", "Outdated"), BadgeTone::Warning),
        "unmanaged" => (app.raw("同名冲突", "Unmanaged"), BadgeTone::Warning),
        _ => (app.raw("未安装", "Not Installed"), BadgeTone::Neutral),
    };
    ui::badge(label, tone)
}

fn ai_agent_tab(app: AppStore) -> View {
    // Lazily inspect Skill directories when user actually opens the AI Agent tab.
    if app
        .agent_api_status
        .with_untracked(|s| s.skill_targets.is_empty())
    {
        app.refresh_agent_api_status();
    }

    view()
        .w_full()
        .gap(px(20.0))
        .child(dynamic(move || {
            let st = app.agent_api_status.get();
            let running = st.running;
            let base_url = st.base_url.clone();
            let inst_short: String = st.instance_id.chars().take(8).collect();
            let port_range = st.port_range.clone();
            let hist_count = st.history_count;
            let last_err = st.last_error.clone();
            let copy_url = base_url.clone();

            untracked(|| {
                let status_desc = if running {
                    app.raw(
                        &format!("运行中 · {base_url} · 实例 {inst_short}"),
                        &format!("Running · {base_url} · instance {inst_short}"),
                    )
                } else {
                    app.raw(
                        &format!("未启动 · 候选回环端口 127.0.0.1:{port_range}（AITOOLPLUS_AI_API_PORT 可固定端口）"),
                        &format!("Stopped · loopback ports 127.0.0.1:{port_range} (override with AITOOLPLUS_AI_API_PORT)"),
                    )
                };

                let mut rows = vec![
                    ui::settings_row(
                        app.raw("启用本地 AI HTTP API", "Enable Local AI HTTP API"),
                        status_desc,
                        ui::app_switch(
                            move || app.agent_api_status.with(|s| s.running),
                            app.raw("启用本地 AI HTTP API", "Enable Local AI HTTP API"),
                            move |on| app.set_agent_api_enabled(on),
                        )
                        .test_id("ai-api-toggle"),
                    ),
                    ui::settings_row(
                        app.raw("安全与脱敏边界", "Security & Redaction"),
                        app.raw(
                            "仅监听 127.0.0.1 并校验 Host/Origin，读取响应与调用历史自动脱敏凭证",
                            "Listens on 127.0.0.1 with Host/Origin checks; redacts credentials in reads and history",
                        ),
                        text(app.raw("仅回环 · 凭证脱敏", "Loopback · Redacted"))
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground),
                    ),
                ];

                if let Some(err) = last_err {
                    rows.push(
                        view()
                            .w_full()
                            .px(px(16.0))
                            .py(px(12.0))
                            .bg(ut::danger_subtle)
                            .child(
                                text(err)
                                    .text_size(px(12.0))
                                    .line_height(ui::safe_line_height(12.0))
                                    .text_color(move || theme().destructive),
                            ),
                    );
                }

                let hist_label = if hist_count > 0 {
                    app.raw(
                        &format!("调用历史（{hist_count}）"),
                        &format!("History ({hist_count})"),
                    )
                } else {
                    app.raw("调用历史", "History")
                };

                rows.push(
                    view()
                        .w_full()
                        .px(px(16.0))
                        .py(px(12.0))
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            ui::app_button_icon(
                                icons::CLOCK_SVG,
                                hist_label,
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || {
                                    app.sync_agent_api_history_counts();
                                    app.agent_api_history_open.set(true);
                                },
                            )
                            .test_id("ai-api-history-btn"),
                        )
                        .child(ui::app_button_icon(
                            icons::COPY_SVG,
                            move || app.raw("复制地址", "Copy URL"),
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            move || {
                                let url = copy_url.clone();
                                app.spawn_app(async move {
                                    let _ = nsh_core::prelude::set_clipboard_text(url).await;
                                });
                                app.show_toast(app.raw("已复制 API 地址", "Copied API URL"), false);
                            },
                        ))
                        .child(ui::app_button_icon(
                            icons::FILE_TEXT_SVG,
                            move || app.raw("复制 SKILL.md", "Copy SKILL.md"),
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            move || {
                                let md = crate::agent_api::render_skill_markdown();
                                app.spawn_app(async move {
                                    let _ = nsh_core::prelude::set_clipboard_text(md).await;
                                });
                                app.show_toast(app.raw("已复制 SKILL.md 内容", "Copied SKILL.md"), false);
                            },
                        ))
                        .child(
                            ui::app_button_icon(
                                icons::REFRESH_SVG,
                                move || app.raw("重新检测", "Re-check"),
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || app.refresh_agent_api_status(),
                            )
                            .test_id("ai-api-refresh-btn"),
                        ),
                );

                ui::settings_card(
                    app.raw("本地 AI HTTP API", "Local AI HTTP API"),
                    Some(app.raw(
                        "关闭时不占用端口与后台资源；开启后允许本机 AI 工具发现并调用 AI ToolPlus",
                        "Uses no ports or background resources when off; lets local AI agents inspect and manage AI ToolPlus",
                    )),
                    rows,
                )
            })
        }))
        .child(dynamic(move || {
            let targets = app.agent_api_status.with(|s| s.skill_targets.clone());
            untracked(|| {
                let mut rows: Vec<View> = Vec::new();
                for t in targets {
                    let id_install = t.id.clone();
                    let id_uninst = t.id.clone();
                    let dir_open = t.dir.clone();
                    let install_label = if t.state == "outdated" {
                        app.raw("更新", "Update")
                    } else {
                        app.raw("安装", "Install")
                    };
                    let can_install = t.state != "current" && t.state != "unmanaged";
                    let can_uninstall = t.installed && (t.managed || t.current);

                    let row_tid = format!("ai-skill-row-{}", t.id);
                    let install_tid = format!("ai-skill-install-{}", t.id);
                    let uninstall_tid = format!("ai-skill-uninstall-{}", t.id);
                    let mut actions = view().flex_row().flex_shrink_0().items_center().gap(px(8.0));
                    if can_install {
                        actions = actions.child(
                            ui::app_button(
                                install_label,
                                if t.recommended {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Secondary
                                },
                                ButtonSize::Sm,
                                move || app.install_agent_skill_target(id_install.clone()),
                            )
                            .test_id(&install_tid),
                        );
                    }
                    if t.installed {
                        actions = actions.child(ui::app_button_icon(
                            icons::FOLDER_SVG,
                            move || app.raw("打开目录", "Open"),
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            move || app.open_agent_skill_dir(dir_open.clone()),
                        ));
                    }
                    if can_uninstall {
                        actions = actions.child(
                            ui::app_button(
                                move || app.raw("卸载", "Uninstall"),
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || app.uninstall_agent_skill_target(id_uninst.clone()),
                            )
                            .test_id(&uninstall_tid),
                        );
                    }

                    let title_row = view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(t.label.clone())
                                .text_size(px(13.0))
                                .line_height(ui::safe_line_height(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground),
                        )
                        .child(t.recommended.then(|| ui::badge(app.raw("推荐", "Recommended"), BadgeTone::Accent)))
                        .child(skill_state_badge(app, &t.state));

                    let meta_line = if t.detected {
                        app.raw(
                            &format!("已检测到 · {} · {}", t.display_path, t.message),
                            &format!("Detected · {} · {}", t.display_path, t.message),
                        )
                    } else {
                        SharedString::from(format!("{} · {}", t.display_path, t.message))
                    };

                    let row = view()
                        .test_id(&row_tid)
                        .w_full()
                        .px(px(16.0))
                        .py(px(12.0))
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(220.0))
                                .gap(px(4.0))
                                .child(title_row)
                                .child(
                                    text(meta_line)
                                        .text_size(px(12.0))
                                        .line_height(ui::safe_line_height(12.0))
                                        .text_color(move || theme().muted_foreground)
                                        .number_of_lines(1),
                                ),
                        )
                        .child(actions);
                    rows.push(row);
                }

                // Custom Skill directory row
                rows.push(
                    view()
                        .w_full()
                        .px(px(16.0))
                        .py(px(12.0))
                        .gap(px(8.0))
                        .child(
                            text(move || app.raw("自定义目录安装", "Install to Custom Directory"))
                                .text_size(px(13.0))
                                .line_height(ui::safe_line_height(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            view()
                                .w_full()
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    ui::app_input(
                                        move || app.agent_api_custom_skill_dir.get(),
                                        app.raw("输入或选择 skills 目录", "Enter or browse skills directory").to_string(),
                                        move |v| app.agent_api_custom_skill_dir.set(v.to_owned()),
                                    )
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .test_id("ai-skill-custom-input"),
                                )
                                .child(
                                    ui::app_button_icon(
                                        icons::FOLDER_SVG,
                                        move || app.raw("浏览", "Browse"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Sm,
                                        move || app.pick_agent_skill_custom_dir(),
                                    )
                                    .flex_shrink_0(),
                                )
                                .child(
                                    ui::app_button(
                                        move || app.raw("安装到此目录", "Install Here"),
                                        ButtonVariant::Primary,
                                        ButtonSize::Sm,
                                        move || {
                                            let dir = app.agent_api_custom_skill_dir.get_untracked();
                                            app.install_agent_skill_custom(dir);
                                        },
                                    )
                                    .flex_shrink_0()
                                    .test_id("ai-skill-custom-install"),
                                ),
                        ),
                );

                ui::settings_card(
                    app.raw("AI Skill 托管安装", "Managed AI Skill"),
                    Some(app.raw(
                        "在本地 Agent 的技能目录写入 SKILL.md，并附带托管标记以防覆盖用户文件",
                        "Writes SKILL.md into local agent skill directories with a managed marker to avoid overwriting user files",
                    )),
                    rows,
                )
            })
        }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum HistoryDetailTab {
    #[default]
    Response,
    Request,
}

fn format_history_short_time(ts_ms: f64) -> String {
    chrono::DateTime::from_timestamp_millis(ts_ms as i64)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| "—".to_owned())
}

fn format_history_full_time(ts_ms: f64) -> String {
    chrono::DateTime::from_timestamp_millis(ts_ms as i64)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| "—".to_owned())
}

fn history_status_tone(status: u32) -> BadgeTone {
    if (200..300).contains(&status) {
        BadgeTone::Success
    } else if (400..500).contains(&status) {
        BadgeTone::Warning
    } else if status >= 500 {
        BadgeTone::Danger
    } else {
        BadgeTone::Neutral
    }
}

fn build_history_clipboard_summary(app: AppStore, item: &crate::agent_api::ApiHistoryEntry) -> String {
    let cap = item.capability.as_deref().unwrap_or("—");
    let target = item.target.as_deref().unwrap_or("—");
    let req_body = if item.request_detail.trim().is_empty() {
        app.raw("(空请求体)", "(empty request body)").to_string()
    } else {
        item.request_detail.clone()
    };
    let resp_body = if item.response_detail.trim().is_empty() {
        app.raw("(空响应体)", "(empty response body)").to_string()
    } else {
        item.response_detail.clone()
    };
    format!(
        "Time: {}\nStatus: HTTP {} ({} ms)\nEndpoint: {} {}\nCapability: {}\nTarget: {}\nRequestId: {}\n\n=== Request Details ===\n{}\n\n=== Response Details ===\n{}",
        format_history_full_time(item.timestamp_ms),
        item.status,
        item.duration_ms,
        item.method,
        item.route,
        cap,
        target,
        item.request_id,
        req_body,
        resp_body,
    )
}

fn history_meta_pair(
    label_text: SharedString,
    value_view: View,
    label_w: f32,
) -> View {
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            text(label_text)
                .w(px(label_w))
                .flex_shrink_0()
                .text_size(px(11.5))
                .line_height(ui::safe_line_height(11.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(view().flex_1().min_w(px(0.0)).child(value_view))
}

pub fn ai_agent_history_modal_overlay(app: AppStore) -> impl IntoElement {
    when(
        move || app.agent_api_history_open.get(),
        move || {
            let selected_req_id = signal(Option::<String>::None);
            let detail_tab = signal(HistoryDetailTab::Response);
            let close = move || app.agent_api_history_open.set(false);

            dialog()
                .animation(ModalAnimation::Fade)
                .on_cancel(close)
                .flex_1()
                .relative()
                .bg(ut::modal_backdrop)
                .items_center()
                .justify_center()
                .pt(px(48.0))
                .px(px(32.0))
                .pb(px(32.0))
                .child(
                    view()
                        .absolute()
                        .top(px(0.0))
                        .right(px(0.0))
                        .bottom(px(0.0))
                        .left(px(0.0))
                        .on_press(close),
                )
                .child(
                    view()
                        .test_id("ai-api-history-modal")
                        .w_full()
                        .max_w(px(880.0))
                        .max_h(px(620.0))
                        .min_h(px(0.0))
                        .rounded(px(12.0))
                        .bg(move || theme().popover)
                        .border_1()
                        .border_color(move || theme().border)
                        .shadow_lg()
                        .overflow_hidden()
                        // Header
                        .child(
                            view()
                                .w_full()
                                .h(px(48.0))
                                .px(px(20.0))
                                .flex_shrink_0()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    text(move || {
                                        let count = app.agent_api_status.with(|s| s.history_count);
                                        app.raw(
                                            &format!("API 请求历史（{count}/100）"),
                                            &format!("API Request History ({count}/100)"),
                                        )
                                    })
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().popover_foreground)
                                    .number_of_lines(1),
                                )
                                .child(ui::app_icon_button(icons::X_SVG, "Close", false, close)),
                        )
                        .child(view().w_full().h(px(1.0)).flex_shrink_0().bg(move || theme().border))
                        // Non-scrolling Master-Detail body (each pane scrolls independently)
                        .child(
                            view()
                                .w_full()
                                .min_w(px(0.0))
                                .min_h(px(0.0))
                                .px(px(20.0))
                                .py(px(16.0))
                                .gap(px(12.0))
                                .child(dynamic(move || {
                                    let _seq = app.agent_api_status.with(|s| s.history_seq);
                                    let entries = crate::agent_api::get_history();
                                    let chosen_id = selected_req_id.get();
                                    let selected = chosen_id
                                        .as_deref()
                                        .and_then(|id| entries.iter().find(|e| e.request_id == id))
                                        .or_else(|| entries.first())
                                        .cloned();
                                    let has_items = !entries.is_empty();
                                    let selected_for_copy = selected.clone();
                                    let selected_id_key = selected.as_ref().map(|e| e.request_id.clone());

                                    untracked(|| {
                                        let toolbar = view()
                                            .w_full()
                                            .flex_row()
                                            .items_center()
                                            .justify_end()
                                            .gap(px(8.0))
                                            .child(
                                                ui::app_button_icon(
                                                    icons::REFRESH_SVG,
                                                    move || app.raw("刷新", "Refresh"),
                                                    ButtonVariant::Secondary,
                                                    ButtonSize::Sm,
                                                    move || {
                                                        app.sync_agent_api_history_counts();
                                                        app.refresh_agent_api_status();
                                                    },
                                                )
                                                .test_id("ai-api-history-refresh"),
                                            )
                                            .child(
                                                ui::app_button_icon(
                                                    icons::COPY_SVG,
                                                    move || app.raw("复制详情", "Copy Detail"),
                                                    ButtonVariant::Secondary,
                                                    ButtonSize::Sm,
                                                    move || {
                                                        let Some(ref cur) = selected_for_copy else {
                                                            return;
                                                        };
                                                        let summary = build_history_clipboard_summary(app, cur);
                                                        app.spawn_app(async move {
                                                            let _ = nsh_core::prelude::set_clipboard_text(summary).await;
                                                        });
                                                        app.show_toast(
                                                            app.raw("已复制请求详情", "Copied request details"),
                                                            false,
                                                        );
                                                    },
                                                )
                                                .disabled(selected.is_none())
                                                .test_id("ai-api-history-copy"),
                                            )
                                            .child(
                                                ui::app_button_icon(
                                                    icons::TRASH_SVG,
                                                    move || app.raw("清空历史", "Clear History"),
                                                    ButtonVariant::Danger,
                                                    ButtonSize::Sm,
                                                    move || {
                                                        selected_req_id.set(None);
                                                        app.clear_agent_api_history();
                                                    },
                                                )
                                                .disabled(!has_items)
                                                .test_id("ai-api-history-clear"),
                                            );

                                        // Left list panel
                                        let left_pane = view()
                                            .test_id("ai-api-history-list")
                                            .w(px(288.0))
                                            .flex_shrink_0()
                                            .h_full()
                                            .rounded(px(10.0))
                                            .border_1()
                                            .border_color(move || theme().border)
                                            .bg(move || theme().sidebar)
                                            .overflow_hidden()
                                            .child(if entries.is_empty() {
                                                view()
                                                    .w_full()
                                                    .h_full()
                                                    .items_center()
                                                    .justify_center()
                                                    .px(px(20.0))
                                                    .gap(px(8.0))
                                                    .child(
                                                        text(move || app.raw("暂无调用记录", "No API requests yet"))
                                                            .text_size(px(13.0))
                                                            .line_height(ui::safe_line_height(13.0))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(move || theme().foreground),
                                                    )
                                                    .child(
                                                        text(move || {
                                                            app.raw(
                                                                "启用本地 AI HTTP API 后，发现、查询与修改调用会实时显示在这里",
                                                                "Enable the Local AI API and calls will appear here live",
                                                            )
                                                        })
                                                        .text_size(px(12.0))
                                                        .line_height(ui::safe_line_height(12.0))
                                                        .text_color(move || theme().muted_foreground),
                                                    )
                                            } else {
                                                let mut list_col = view().w_full().p(px(4.0)).gap(px(4.0));
                                                for (idx, entry) in entries.iter().enumerate() {
                                                    let item_tid = format!("ai-api-history-item-{idx}");
                                                    let rid = entry.request_id.clone();
                                                    let is_selected = selected_id_key.as_deref() == Some(rid.as_str());
                                                    let title = entry
                                                        .capability
                                                        .clone()
                                                        .unwrap_or_else(|| entry.route.clone());
                                                    let time_str = format_history_short_time(entry.timestamp_ms);
                                                    let subtitle = match entry.target.as_deref() {
                                                        Some(t) if !t.is_empty() => format!("{time_str} · {} ms · {t}", entry.duration_ms),
                                                        _ => format!("{time_str} · {} ms", entry.duration_ms),
                                                    };
                                                    let rid_sel = rid.clone();
                                                    list_col = list_col.child(
                                                        button()
                                                            .test_id(&item_tid)
                                                            .selected(move || is_selected)
                                                            .w_full()
                                                            .px(px(12.0))
                                                            .py(px(8.0))
                                                            .gap(px(4.0))
                                                            .flex_col()
                                                            .items_start()
                                                            .rounded(px(6.0))
                                                            .border_1()
                                                            .border_color(move || if is_selected {
                                                                ut::accent_border()
                                                            } else {
                                                                theme().border
                                                            })
                                                            .bg(move || if is_selected {
                                                                ut::accent_subtle()
                                                            } else {
                                                                theme().card
                                                            })
                                                            .transition()
                                                            .duration(150.0)
                                                            .ease_out()
                                                            .hover(move |s| {
                                                                s.bg(move || if is_selected {
                                                                    ut::accent_subtle()
                                                                } else {
                                                                    ut::row_hover()
                                                                })
                                                            })
                                                            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                                                            .cursor(Cursor::Pointer)
                                                            .on_press(move || selected_req_id.set(Some(rid_sel.clone())))
                                                            .child(
                                                                view()
                                                                    .w_full()
                                                                    .min_w(px(0.0))
                                                                    .flex_row()
                                                                    .items_center()
                                                                    .gap(px(6.0))
                                                                    .child(ui::badge(
                                                                        entry.status.to_string(),
                                                                        history_status_tone(entry.status),
                                                                    ))
                                                                    .child(
                                                                        text(entry.method.clone())
                                                                            .flex_shrink_0()
                                                                            .font_family(ui::mono_font_family())
                                                                            .text_size(px(11.0))
                                                                            .line_height(ui::safe_line_height(11.0))
                                                                            .font_weight(FontWeight::SEMIBOLD)
                                                                            .text_color(move || theme().muted_foreground),
                                                                    )
                                                                    .child(
                                                                        text(title)
                                                                            .flex_1()
                                                                            .min_w(px(0.0))
                                                                            .text_size(px(12.0))
                                                                            .line_height(ui::safe_line_height(12.0))
                                                                            .font_weight(FontWeight::SEMIBOLD)
                                                                            .text_color(move || theme().foreground)
                                                                            .number_of_lines(1),
                                                                    ),
                                                            )
                                                            .child(
                                                                text(subtitle)
                                                                    .font_family(ui::mono_font_family())
                                                                    .text_size(px(11.0))
                                                                    .line_height(ui::safe_line_height(11.0))
                                                                    .text_color(move || theme().muted_foreground)
                                                                    .number_of_lines(1),
                                                            ),
                                                    );
                                                }
                                                view()
                                                    .w_full()
                                                    .h_full()
                                                    .child(scroll().w_full().h_full().child(list_col))
                                            });

                                        // Right detail panel
                                        let right_pane = view()
                                            .test_id("ai-api-history-detail")
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .h_full()
                                            .gap(px(12.0))
                                            .child(match selected {
                                                None => view()
                                                    .w_full()
                                                    .h_full()
                                                    .rounded(px(10.0))
                                                    .border_1()
                                                    .border_color(move || theme().border)
                                                    .bg(move || theme().sidebar)
                                                    .items_center()
                                                    .justify_center()
                                                    .px(px(24.0))
                                                    .child(
                                                        text(move || {
                                                            app.raw(
                                                                "选择一条请求查看详情",
                                                                "Select a request to inspect details",
                                                            )
                                                        })
                                                        .text_size(px(12.0))
                                                        .line_height(ui::safe_line_height(12.0))
                                                        .text_color(move || theme().muted_foreground),
                                                    ),
                                                Some(item) => {
                                                    let endpoint = format!("{} {}", item.method, item.route);
                                                    let cap_str = item.capability.clone().unwrap_or_else(|| "—".to_owned());
                                                    let target_str = item.target.clone().unwrap_or_else(|| "—".to_owned());
                                                    let full_time = format_history_full_time(item.timestamp_ms);
                                                    let rid_str = item.request_id.clone();
                                                    let req_detail = item.request_detail.clone();
                                                    let resp_detail = item.response_detail.clone();
                                                    let status = item.status;
                                                    let duration_ms = item.duration_ms;

                                                    let meta_card = view()
                                                        .w_full()
                                                        .flex_shrink_0()
                                                        .rounded(px(10.0))
                                                        .border_1()
                                                        .border_color(move || theme().border)
                                                        .bg(move || theme().card)
                                                        .p(px(12.0))
                                                        .gap(px(6.0))
                                                        .child(
                                                            view()
                                                                .w_full()
                                                                .flex_row()
                                                                .items_center()
                                                                .gap(px(12.0))
                                                                .child(history_meta_pair(
                                                                    app.raw("端点", "Endpoint"),
                                                                    view().child(
                                                                        text(endpoint)
                                                                            .text_size(px(12.0))
                                                                            .line_height(ui::safe_line_height(12.0))
                                                                            .font_weight(FontWeight::SEMIBOLD)
                                                                            .text_color(move || theme().foreground)
                                                                            .number_of_lines(1),
                                                                    ),
                                                                    48.0,
                                                                ))
                                                                .child(history_meta_pair(
                                                                    app.raw("状态 / 耗时", "Status"),
                                                                    view()
                                                                        .flex_row()
                                                                        .items_center()
                                                                        .gap(px(6.0))
                                                                        .child(ui::badge(
                                                                            format!("HTTP {status}"),
                                                                            history_status_tone(status),
                                                                        ))
                                                                        .child(
                                                                            text(format!("{duration_ms} ms"))
                                                                                .text_size(px(11.5))
                                                                                .line_height(ui::safe_line_height(11.5))
                                                                                .text_color(move || theme().foreground),
                                                                        ),
                                                                    68.0,
                                                                )),
                                                        )
                                                        .child(
                                                            view()
                                                                .w_full()
                                                                .flex_row()
                                                                .items_center()
                                                                .gap(px(12.0))
                                                                .child(history_meta_pair(
                                                                    app.raw("能力", "Capability"),
                                                                    view().child(
                                                                        text(cap_str)
                                                                            .text_size(px(12.0))
                                                                            .line_height(ui::safe_line_height(12.0))
                                                                            .text_color(move || theme().foreground)
                                                                            .number_of_lines(1),
                                                                    ),
                                                                    48.0,
                                                                ))
                                                                .child(history_meta_pair(
                                                                    app.raw("时间", "Time"),
                                                                    view().child(
                                                                        text(full_time)
                                                                            .font_family(ui::mono_font_family())
                                                                            .text_size(px(12.0))
                                                                            .line_height(ui::safe_line_height(12.0))
                                                                            .text_color(move || theme().secondary)
                                                                            .number_of_lines(1),
                                                                    ),
                                                                    68.0,
                                                                )),
                                                        )
                                                        .child(
                                                            view()
                                                                .w_full()
                                                                .flex_row()
                                                                .items_center()
                                                                .gap(px(12.0))
                                                                .child(history_meta_pair(
                                                                    app.raw("目标", "Target"),
                                                                    view().child(
                                                                        text(target_str)
                                                                            .text_size(px(12.0))
                                                                            .line_height(ui::safe_line_height(12.0))
                                                                            .text_color(move || theme().foreground)
                                                                            .number_of_lines(1),
                                                                    ),
                                                                    48.0,
                                                                ))
                                                                .child(history_meta_pair(
                                                                    app.raw("请求 ID", "Request ID"),
                                                                    view().child(
                                                                        text(rid_str)
                                                                            .font_family(ui::mono_font_family())
                                                                            .text_size(px(11.0))
                                                                            .line_height(ui::safe_line_height(11.0))
                                                                            .text_color(move || theme().muted_foreground)
                                                                            .number_of_lines(1),
                                                                    ),
                                                                    68.0,
                                                                )),
                                                        );

                                                    let inspector = view()
                                                        .w_full()
                                                        .flex_1()
                                                        .min_h(px(0.0))
                                                        .rounded(px(10.0))
                                                        .border_1()
                                                        .border_color(move || theme().border)
                                                        .bg(move || theme().card)
                                                        .overflow_hidden()
                                                        .child(
                                                            view()
                                                                .w_full()
                                                                .px(px(12.0))
                                                                .py(px(8.0))
                                                                .flex_shrink_0()
                                                                .flex_row()
                                                                .items_center()
                                                                .justify_between()
                                                                .gap(px(8.0))
                                                                .border_b_1()
                                                                .border_color(move || theme().border)
                                                                .bg(move || theme().sidebar)
                                                                .child(ui::segmented_tabs(
                                                                    "ai-api-history-tab",
                                                                    vec![
                                                                        (HistoryDetailTab::Response, app.raw("响应", "Response")),
                                                                        (HistoryDetailTab::Request, app.raw("请求", "Request")),
                                                                    ],
                                                                    move || detail_tab.get(),
                                                                    move |t| detail_tab.set(t),
                                                                ))
                                                                .child(
                                                                    text(move || {
                                                                        app.raw(
                                                                            "16 KB 详情上限（已脱敏）",
                                                                            "16 KB detail limit (redacted)",
                                                                        )
                                                                    })
                                                                    .text_size(px(11.0))
                                                                    .line_height(ui::safe_line_height(11.0))
                                                                    .text_color(move || theme().muted_foreground),
                                                                ),
                                                        )
                                                        .child(
                                                            scroll().w_full().flex_1().min_h(px(0.0)).child(
                                                                view().w_full().p(px(12.0)).child(
                                                                    text(move || match detail_tab.get() {
                                                                        HistoryDetailTab::Response => {
                                                                            if resp_detail.trim().is_empty() {
                                                                                app.raw("（空响应体）", "(empty response body)").to_string()
                                                                            } else {
                                                                                resp_detail.clone()
                                                                            }
                                                                        }
                                                                        HistoryDetailTab::Request => {
                                                                            if req_detail.trim().is_empty() {
                                                                                app.raw("（空请求体）", "(empty request body)").to_string()
                                                                            } else {
                                                                                req_detail.clone()
                                                                            }
                                                                        }
                                                                    })
                                                                    .font_family(ui::mono_font_family())
                                                                    .text_size(px(12.0))
                                                                    .line_height(px(18.0))
                                                                    .text_color(move || theme().foreground),
                                                                ),
                                                            ),
                                                        );

                                                    view()
                                                        .w_full()
                                                        .flex_1()
                                                        .min_h(px(0.0))
                                                        .gap(px(12.0))
                                                        .child(meta_card)
                                                        .child(inspector)
                                                }
                                            });

                                        view()
                                            .w_full()
                                            .gap(px(12.0))
                                            .child(toolbar)
                                            .child(
                                                view()
                                                    .w_full()
                                                    .h(px(432.0))
                                                    .flex_row()
                                                    .gap(px(12.0))
                                                    .child(left_pane)
                                                    .child(right_pane),
                                            )
                                    })
                                })),
                        )
                        .child(view().w_full().h(px(1.0)).flex_shrink_0().bg(move || theme().border))
                        // Footer
                        .child(
                            view()
                                .w_full()
                                .h(px(52.0))
                                .px(px(20.0))
                                .flex_shrink_0()
                                .flex_row()
                                .items_center()
                                .justify_end()
                                .gap(px(8.0))
                                .bg(move || theme().sidebar)
                                .child(
                                    ui::app_button(
                                        move || app.raw("关闭", "Close"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Md,
                                        close,
                                    )
                                    .test_id("ai-api-history-close"),
                                ),
                        ),
                )
        },
    )
}
