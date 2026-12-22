//! Per-tool Sessions tab matching GPUI layout:
//! single-row toolbar, bordered recessed list viewport, clickable cards with Clock/Folder icons,
//! compact Resume/Rename/Delete pill buttons, and preset-based Batch Cleanup modal with live preview.

use aitoolplus_core::ToolId;
use aitoolplus_core::session::{self, SessionMeta};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store::{AppStore, ConfirmAction, ConfirmModal};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

pub fn sessions_section(app: AppStore, tool: ToolId) -> View {
    let loaded_for_tool = app
        .tool_sessions
        .with_untracked(|o| o.as_ref().is_some_and(|(t, _)| *t == tool));
    if !loaded_for_tool {
        app.session_search_query.set(String::new());
        app.session_content_hits.set(Default::default());
        app.load_tool_sessions(tool);
    }

    view()
        .w_full()
        .min_w(px(0.0))
        .gap(px(12.0))
        // Single-row toolbar matching GPUI
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    ui::app_search_input(
                        Some("session-search"),
                        32.0,
                        move || app.session_search_query.get(),
                        move || app.raw("搜索会话标题、目录或内容…", "Search sessions or content…").to_string(),
                        move |v| app.search_tool_sessions(tool, v.to_owned()),
                        move || app.search_tool_sessions(tool, String::new()),
                        None,
                    )
                    .flex_1()
                    .min_w(px(220.0)),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || {
                                let n = app
                                    .tool_sessions
                                    .with(|o| o.as_ref().filter(|(t, _)| *t == tool).map(|(_, v)| v.len()).unwrap_or(0));
                                app.raw(&format!("共 {n} 个会话"), &format!("Total {n} sessions"))
                            })
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground)
                            .number_of_lines(1),
                        )
                        .child(ui::app_button_icon_loading(
                            icons::REFRESH_SVG,
                            move || {
                                if app.tool_sessions_loading.get() {
                                    app.raw("扫描中…", "Scanning…")
                                } else {
                                    app.raw("刷新", "Refresh")
                                }
                            },
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || app.tool_sessions_loading.get(),
                            move || app.load_tool_sessions(tool),
                        ))
                        .child(
                            ui::app_button_icon(
                                icons::TRASH_SVG,
                                move || app.raw("批量清理", "Cleanup Old"),
                                ButtonVariant::Secondary,
                                ButtonSize::Md,
                                move || app.session_cleanup_modal.set(Some("30".into())),
                            )
                            .disabled(move || {
                                app.tool_sessions.with(|o| {
                                    o.as_ref()
                                        .filter(|(t, _)| *t == tool)
                                        .is_none_or(|(_, v)| v.is_empty())
                                })
                            }),
                        ),
                ),
        )
        // Recessed bordered viewport
        .child(dynamic(move || {
            let loading = app.tool_sessions_loading.get();
            let q = app.session_search_query.get().trim().to_lowercase();
            let hits = app.session_content_hits.get();
            let all_sessions: Vec<SessionMeta> = app
                .tool_sessions
                .get()
                .filter(|(t, _)| *t == tool)
                .map(|(_, list)| list)
                .unwrap_or_default();

            if loading && all_sessions.is_empty() {
                return untracked(|| {
                    ui::empty_state_loading(
                        move || app.raw("正在扫描会话…", "Scanning sessions…"),
                        move || app.raw("读取本地会话目录中", "Reading local session storage"),
                    )
                });
            }

            let filtered: Vec<SessionMeta> = all_sessions
                .into_iter()
                .filter(|s| {
                    if q.is_empty() {
                        return true;
                    }
                    let title = session::sidecar_title(s)
                        .or_else(|| s.title.clone())
                        .unwrap_or_default()
                        .to_lowercase();
                    let summary = s.summary.as_deref().unwrap_or("").to_lowercase();
                    let dir = s.project_dir.as_deref().unwrap_or("").to_lowercase();
                    title.contains(&q)
                        || summary.contains(&q)
                        || dir.contains(&q)
                        || s.session_id.to_lowercase().contains(&q)
                        || hits.contains_key(&s.source_path)
                })
                .collect();

            if filtered.is_empty() {
                return untracked(|| {
                    ui::empty_state(
                        icons::FILE_TEXT_SVG,
                        move || app.raw("暂无会话记录", "No sessions found"),
                        move || {
                            app.raw(
                                "本地尚无该工具的会话历史或筛选条件无匹配",
                                "No local session history matches the current filter",
                            )
                        },
                    )
                });
            }

            let count = filtered.len();
            let keys: Vec<String> = filtered.iter().map(|s| s.source_path.clone()).collect();
            let list_data = std::rc::Rc::new(filtered);
            let hits_rc = std::rc::Rc::new(hits);

            untracked(|| {
                view()
                    .w_full()
                    .p(px(10.0))
                    .rounded(px(10.0))
                    .bg(move || theme().sidebar)
                    .border_1()
                    .border_color(move || theme().border)
                    .child(
                        list(count, move |at| {
                            let idx = at.index();
                            let Some(meta) = list_data.get(idx).cloned() else {
                                return view();
                            };
                            let hit = hits_rc.get(&meta.source_path).cloned();
                            session_row(app, tool, meta, hit, !q.is_empty())
                        })
                        .keys(move || keys.clone())
                        .viewport(nsh_core::ListViewport::Parent)
                        .w_full(),
                    )
            })
        }))
}

fn session_row(
    app: AppStore,
    tool: ToolId,
    meta: SessionMeta,
    hit: Option<aitoolplus_core::session_search::ContentHit>,
    has_query: bool,
) -> View {
    let title = session::sidecar_title(&meta)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| meta.title.clone().filter(|s| !s.trim().is_empty()))
        .or_else(|| meta.summary.clone().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| meta.session_id.clone());
    let ts = meta
        .last_active_at
        .or(meta.created_at)
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    let short_id = if meta.session_id.len() > 14 {
        format!("{}…{}", &meta.session_id[..8], &meta.session_id[meta.session_id.len() - 4..])
    } else {
        meta.session_id.clone()
    };
    let dir = meta.project_dir.clone().unwrap_or_default();
    let resume_cmd = meta.resume_command.clone();

    let meta_open = meta.clone();
    let meta_rename = meta.clone();
    let rename_init = title.clone();
    let meta_del = meta.clone();
    let title_del = title.clone();

    view().w_full().pb(px(8.0)).child(
        ui::interactive_card()
            .on_press(move || app.open_session_detail(Some(tool), meta_open.clone()))
            .w_full()
            .px(px(16.0))
            .py(px(12.0))
            .rounded(px(12.0))
            .bg(move || theme().card)
            .border_1()
            .border_color(move || theme().border)
            .shadow_xs()
            .child(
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
                                text(title)
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground)
                                    .number_of_lines(1),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child((!ts.is_empty()).then(|| {
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(icons::icon(icons::CLOCK_SVG, 11.0, || theme().muted_foreground))
                                            .child(
                                                text(ts)
                                                    .text_size(px(11.5))
                                                    .text_color(move || theme().muted_foreground),
                                            )
                                    }))
                                    .child(
                                        text(short_id)
                                            .text_size(px(11.0))
                                            .text_color(move || theme().muted_foreground),
                                    )
                                    .child((!dir.is_empty()).then(|| {
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(icons::icon(icons::FOLDER_SVG, 11.0, || theme().muted_foreground))
                                            .child(
                                                text(dir)
                                                    .text_size(px(11.5))
                                                    .text_color(move || theme().muted_foreground)
                                                    .number_of_lines(1),
                                            )
                                    })),
                            )
                            .child(has_query.then(|| {
                                if let Some(h) = hit {
                                    let snip = h.snippets.first().map(|s| s.text.clone()).unwrap_or_default();
                                    view()
                                        .w_full()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(ui::badge(
                                            app.raw(
                                                &format!("{} 处正文匹配", h.match_count),
                                                &format!("{} in body", h.match_count),
                                            ),
                                            BadgeTone::Accent,
                                        ))
                                        .child(
                                            text(snip)
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .text_size(px(11.5))
                                                .text_color(move || theme().secondary)
                                                .number_of_lines(1),
                                        )
                                } else {
                                    view().child(
                                        text(move || app.raw("标题/元数据匹配", "Title / metadata match"))
                                            .text_size(px(11.0))
                                            .text_color(move || theme().muted_foreground),
                                    )
                                }
                            })),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(6.0))
                            .child(resume_cmd.map(|cmd| {
                                ui::app_compact_action_pill(
                                    icons::TERMINAL_SVG,
                                    app.raw("恢复", "Resume"),
                                    false,
                                    move || {
                                        let c = cmd.clone();
                                        app.spawn_app(async move {
                                            let _ = nsh_core::prelude::set_clipboard_text(c).await;
                                        });
                                        app.show_toast(app.raw("已复制恢复命令", "Resume command copied"), false);
                                    },
                                )
                            }))
                            .child(ui::app_compact_action_pill(
                                icons::PENCIL_SVG,
                                app.raw("重命名", "Rename"),
                                false,
                                move || {
                                    app.session_rename_modal
                                        .set(Some((meta_rename.clone(), rename_init.clone())));
                                },
                            ))
                            .child(ui::app_compact_action_pill(
                                icons::TRASH_SVG,
                                app.raw("删除", "Delete"),
                                true,
                                move || {
                                    app.confirm_modal.set(Some(ConfirmModal {
                                        title: app.raw("删除会话", "Delete Session"),
                                        message: app.raw(
                                            &format!("确定要删除会话「{title_del}」吗？"),
                                            &format!("Delete session \"{title_del}\"?"),
                                        ),
                                        action: ConfirmAction::DeleteSession(meta_del.clone()),
                                    }));
                                },
                            )),
                    ),
            ),
    )
}

pub fn sessions_modals_overlay(app: AppStore) -> View {
    view()
        .child(rename_modal(app))
        .child(cleanup_modal(app))
}

fn rename_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.session_rename_modal.with(Option::is_some),
        move || {
            ui::modal_dialog(
                "session-rename-dialog",
                move || app.raw("重命名会话", "Rename Session"),
                440.0,
                260.0,
                move || app.session_rename_modal.set(None),
                ui::field_group(
                    move || app.raw("会话标题", "Session Title"),
                    ui::app_input(
                        move || {
                            app.session_rename_modal
                                .with(|m| m.as_ref().map(|(_, t)| t.clone()).unwrap_or_default())
                        },
                        move || app.raw("输入新标题", "Enter new title").to_string(),
                        move |v| {
                            app.session_rename_modal.update(|m| {
                                if let Some((_, t)) = m.as_mut() {
                                    *t = v.to_owned();
                                }
                            });
                        },
                    )
                    .on_submit(move |_: &str| app.save_session_rename()),
                ),
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.session_rename_modal.set(None),
                    ))
                    .child(ui::app_button(
                        move || app.raw("保存", "Save"),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || app.save_session_rename(),
                    )),
            )
        },
    )
}

fn cleanup_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.session_cleanup_modal.with(Option::is_some),
        move || {
            let days_sig = computed(move || {
                app.session_cleanup_modal
                    .get()
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(30)
            });
            let presets = vec![
                (14u32, app.raw("14 天前", "14d")),
                (30u32, app.raw("1 个月前", "1m")),
                (90u32, app.raw("3 个月前", "3m")),
                (180u32, app.raw("6 个月前", "6m")),
            ];

            ui::modal_dialog(
                "session-cleanup-dialog",
                move || app.raw("批量清理旧会话", "Batch Cleanup Old Sessions"),
                500.0,
                420.0,
                move || app.session_cleanup_modal.set(None),
                view()
                    .w_full()
                    .gap(px(12.0))
                    .child(ui::segmented_tabs(
                        "cleanup-days",
                        presets,
                        move || days_sig.get(),
                        move |d| app.session_cleanup_modal.set(Some(d.to_string())),
                    ))
                    .child(dynamic(move || {
                        let days = days_sig.get();
                        let list = app
                            .tool_sessions
                            .with(|o| o.as_ref().map(|(_, v)| v.clone()).unwrap_or_default());
                        let total = list.len();
                        let now_ms = chrono::Utc::now().timestamp_millis();
                        let stale = session::filter_stale_sessions(&list, days, now_ms);
                        let matched = stale.len();
                        untracked(|| {
                            let mut preview = view()
                                .w_full()
                                .p(px(12.0))
                                .gap(px(6.0))
                                .rounded(px(8.0))
                                .bg(ut::tab_bar)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(
                                    text(app.raw(
                                        &format!("将清理 {matched} / {total} 个旧会话"),
                                        &format!("{matched} of {total} sessions will be removed"),
                                    ))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                                );
                            for s in stale.iter().take(5) {
                                let t = s.title.clone().unwrap_or_else(|| s.session_id.clone());
                                preview = preview.child(
                                    text(format!("• {t}"))
                                        .text_size(px(11.5))
                                        .text_color(move || theme().secondary)
                                        .number_of_lines(1),
                                );
                            }
                            if matched > 5 {
                                preview = preview.child(
                                    text(app.raw(
                                        &format!("… 还有 {} 条", matched - 5),
                                        &format!("… and {} more", matched - 5),
                                    ))
                                    .text_size(px(11.0))
                                    .text_color(move || theme().muted_foreground),
                                );
                            }
                            preview
                        })
                    })),
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.session_cleanup_modal.set(None),
                    ))
                    .child(
                        ui::app_button(
                            move || {
                                let days = days_sig.get();
                                let list = app
                                    .tool_sessions
                                    .with(|o| o.as_ref().map(|(_, v)| v.clone()).unwrap_or_default());
                                let n = session::filter_stale_sessions(
                                    &list,
                                    days,
                                    chrono::Utc::now().timestamp_millis(),
                                )
                                .len();
                                app.raw(&format!("立即清理 ({n})"), &format!("Clean Up ({n})"))
                            },
                            ButtonVariant::Danger,
                            ButtonSize::Md,
                            move || {
                                let days = days_sig.get() as u64;
                                if let Some((tool, _)) = app.tool_sessions.with_untracked(|o| o.clone()) {
                                    app.cleanup_stale_sessions(tool, days);
                                } else {
                                    app.session_cleanup_modal.set(None);
                                }
                            },
                        )
                        .disabled(move || {
                            let days = days_sig.get();
                            let list = app.tool_sessions.with(|o| {
                                o.as_ref().map(|(_, v)| v.clone()).unwrap_or_default()
                            });
                            session::filter_stale_sessions(
                                &list,
                                days,
                                chrono::Utc::now().timestamp_millis(),
                            )
                            .is_empty()
                        }),
                    ),
            )
        },
    )
}
