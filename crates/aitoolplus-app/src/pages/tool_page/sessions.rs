//! Per-tool Sessions tab matching GPUI layout:
//! single-row toolbar, bordered recessed list viewport, clickable cards with Clock/Folder icons,
//! compact Resume/Rename/Delete pill buttons, and preset-based Batch Cleanup modal with live preview.

use aitoolplus_core::ToolId;
use aitoolplus_core::session::{self, SessionMeta};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store::{AppStore, ConfirmAction, ConfirmModal, SessionScope};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

fn source_badge_for(provider_id: &str) -> Option<(&'static str, BadgeTone)> {
    match provider_id {
        "antigravity:cli" => Some(("CLI", BadgeTone::Accent)),
        "antigravity:app" => Some(("App", BadgeTone::Neutral)),
        _ => None,
    }
}

pub fn sessions_section(app: AppStore, tool: ToolId) -> View {
    sessions_section_for_scope(app, SessionScope::Tool(tool))
}

pub fn sessions_section_for_scope(app: AppStore, scope: SessionScope) -> View {
    let loaded_for_scope = app
        .tool_sessions
        .with_untracked(|o| o.as_ref().is_some_and(|(s, _)| *s == scope));
    if !loaded_for_scope {
        app.session_source_filter.set(None);
        app.session_search_query.set(String::new());
        app.session_content_hits.set(Default::default());
        app.load_sessions(scope);
    }

    let source_filters = scope.source_filters();

    view()
        .w_full()
        .min_w(px(0.0))
        .gap(px(12.0))
        // Single-row unified toolbar (optional source filter pills + adaptive search + actions)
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
                        .flex_1()
                        .min_w(px(220.0))
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child((!source_filters.is_empty()).then(|| {
                            let items: Vec<(Option<&'static str>, Option<&'static str>, SharedString, bool)> =
                                source_filters
                                    .iter()
                                    .map(|f| (f.value, f.icon, app.raw(f.label_zh, f.label_en), false))
                                    .collect();
                            ui::segmented_tabs_icons(
                                "session-source-filter",
                                items,
                                move || {
                                    app.session_source_filter
                                        .with(|cur| source_filters.iter().find_map(|f| (f.value == cur.as_deref()).then_some(f.value)).flatten())
                                },
                                move |val| {
                                    app.session_source_filter.set(val.map(str::to_owned));
                                },
                            )
                        }))
                        .child(
                            ui::app_search_input(
                                Some("session-search"),
                                32.0,
                                move || app.session_search_query.get(),
                                move || {
                                    app.raw(
                                        "搜索会话标题、目录或内容…",
                                        "Search sessions or content…",
                                    )
                                    .to_string()
                                },
                                move |v| app.search_sessions(scope, v.to_owned()),
                                move || app.search_sessions(scope, String::new()),
                                None,
                            )
                            .flex_1()
                            .min_w(px(200.0)),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || {
                                let sf = app.session_source_filter.get();
                                let (unfiltered_len, n) = app.tool_sessions.with(|o| {
                                    o.as_ref()
                                        .filter(|(s, _)| *s == scope)
                                        .map(|(_, v)| {
                                            let count = v
                                                .iter()
                                                .filter(|m| {
                                                    sf.as_deref().is_none_or(|f| m.provider_id == f)
                                                })
                                                .count();
                                            (v.len(), count)
                                        })
                                        .unwrap_or((0, 0))
                                });
                                if sf.is_none() && unfiltered_len >= 300 {
                                    app.raw(
                                        &format!("最近 {n} 个会话"),
                                        &format!("Latest {n} sessions"),
                                    )
                                } else {
                                    app.raw(
                                        &format!("共 {n} 个会话"),
                                        &format!("Total {n} sessions"),
                                    )
                                }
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
                            move || app.load_sessions(scope),
                        ))
                        .child(
                            ui::app_button_icon(
                                icons::TRASH_SVG,
                                move || app.raw("批量清理", "Cleanup Old"),
                                ButtonVariant::Danger,
                                ButtonSize::Md,
                                move || app.open_session_cleanup_modal(scope),
                            )
                            .test_id("sessions-cleanup-btn")
                            .disabled(move || {
                                app.tool_sessions.with(|o| {
                                    o.as_ref()
                                        .filter(|(s, _)| *s == scope)
                                        .is_none_or(|(_, v)| v.is_empty())
                                })
                            }),
                        ),
                ),
        )
        // Recessed bordered viewport
        .child(dynamic(move || {
            let loading = app.tool_sessions_loading.get();
            let sf = app.session_source_filter.get();
            let q = app.session_search_query.get().trim().to_lowercase();
            let hits = app.session_content_hits.get();
            let all_sessions: Vec<SessionMeta> = app
                .tool_sessions
                .get()
                .filter(|(s, _)| *s == scope)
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
                    if let Some(ref f) = sf
                        && s.provider_id != *f
                    {
                        return false;
                    }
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
            let list_data = std::rc::Rc::new(filtered);
            let list_data_k = std::rc::Rc::clone(&list_data);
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
                            session_row(app, scope, meta, hit, !q.is_empty())
                        })
                        .key_at(move |i| list_data_k.get(i).map(|m| m.source_path.clone()))
                        .viewport(nsh_core::ListViewport::Parent)
                        .w_full(),
                    )
            })
        }))
}

fn session_row(
    app: AppStore,
    scope: SessionScope,
    meta: SessionMeta,
    hit: Option<aitoolplus_core::session_search::ContentHit>,
    has_query: bool,
) -> View {
    let title = meta
        .title
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| meta.summary.clone().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| meta.session_id.clone());
    let src_badge = source_badge_for(&meta.provider_id);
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
            .on_press(move || app.open_session_detail(scope.tool_id(), meta_open.clone()))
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
                                view()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(src_badge.map(|(label, tone)| ui::badge(label, tone)))
                                    .child(
                                        text(title)
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || theme().foreground)
                                            .number_of_lines(1),
                                    ),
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

            let resolve_candidates = move || -> (Option<SessionScope>, Vec<SessionMeta>) {
                app.session_cleanup_candidates
                    .with(|o| o.as_ref().map(|(sc, v)| (Some(*sc), v.clone())))
                    .unwrap_or_else(|| {
                        app.tool_sessions.with(|o| match o {
                            Some((sc, v)) => (Some(*sc), v.clone()),
                            None => (None, Vec::new()),
                        })
                    })
            };

            ui::modal_dialog(
                "session-cleanup-dialog",
                move || app.raw("批量清理旧会话", "Batch Cleanup Old Sessions"),
                500.0,
                420.0,
                move || app.close_session_cleanup_modal(),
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
                        if app.session_cleanup_scanning.get() {
                            return untracked(|| {
                                view()
                                    .test_id("session-cleanup-scanning")
                                    .w_full()
                                    .min_h(px(140.0))
                                    .p(px(20.0))
                                    .gap(px(8.0))
                                    .rounded(px(8.0))
                                    .bg(ut::tab_bar)
                                    .border_1()
                                    .border_color(move || theme().border)
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        view()
                                            .size(px(36.0))
                                            .rounded(px(10.0))
                                            .bg(ut::row_hover)
                                            .items_center()
                                            .justify_center()
                                            .child(icons::spinner(18.0, move || theme().primary)),
                                    )
                                    .child(
                                        text(move || {
                                            app.raw(
                                                "正在全量扫描本地会话…",
                                                "Scanning all local sessions…",
                                            )
                                        })
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        text(move || {
                                            app.raw(
                                                "包含 300 条展示上限之外的历史会话",
                                                "Including older history beyond the 300-item list limit",
                                            )
                                        })
                                        .text_size(px(11.5))
                                        .text_color(move || theme().muted_foreground),
                                    )
                            });
                        }

                        let days = days_sig.get();
                        let sf = app.session_source_filter.get();
                        let (scope_opt, list) = resolve_candidates();
                        let filtered_list: Vec<SessionMeta> = list
                            .into_iter()
                            .filter(|m| sf.as_deref().is_none_or(|f| m.provider_id == f))
                            .collect();
                        let total = filtered_list.len();
                        let now_ms = chrono::Utc::now().timestamp_millis();
                        let stale = session::filter_stale_sessions(&filtered_list, days, now_ms);
                        let matched = stale.len();
                        let filter_label = scope_opt.and_then(|sc| {
                            sf.as_deref().and_then(|f| {
                                sc.source_filters()
                                    .iter()
                                    .find(|it| it.value == Some(f))
                                    .map(|it| app.raw(it.label_zh, it.label_en))
                            })
                        });
                        untracked(|| {
                            let summary_text = if let Some(fl) = filter_label {
                                app.raw(
                                    &format!("将清理 {matched} / {total} 个旧会话（{fl}）"),
                                    &format!("{matched} of {total} sessions will be removed ({fl})"),
                                )
                            } else {
                                app.raw(
                                    &format!("将清理 {matched} / {total} 个旧会话"),
                                    &format!("{matched} of {total} sessions will be removed"),
                                )
                            };
                            let mut preview = view()
                                .w_full()
                                .p(px(12.0))
                                .gap(px(6.0))
                                .rounded(px(8.0))
                                .bg(ut::tab_bar)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(
                                    text(summary_text)
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                                );
                            if matched == 0 {
                                preview = preview.child(
                                    text(app.raw(
                                        "当前时间范围内没有可清理的旧会话",
                                        "No sessions older than this threshold",
                                    ))
                                    .text_size(px(11.5))
                                    .text_color(move || theme().muted_foreground),
                                );
                            }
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
                        move || app.close_session_cleanup_modal(),
                    ))
                    .child(
                        ui::app_button_icon_loading(
                            icons::TRASH_SVG,
                            move || {
                                if app.session_cleanup_scanning.get() {
                                    return app.raw("扫描中…", "Scanning…");
                                }
                                let days = days_sig.get();
                                let sf = app.session_source_filter.get();
                                let (_, raw_list) = resolve_candidates();
                                let list: Vec<SessionMeta> = raw_list
                                    .into_iter()
                                    .filter(|m| sf.as_deref().is_none_or(|f| m.provider_id == f))
                                    .collect();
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
                            move || app.session_cleanup_scanning.get(),
                            move || {
                                let days = days_sig.get() as u64;
                                let scope_opt = app
                                    .session_cleanup_candidates
                                    .with_untracked(|o| o.as_ref().map(|(sc, _)| *sc))
                                    .or_else(|| {
                                        app.tool_sessions
                                            .with_untracked(|o| o.as_ref().map(|(sc, _)| *sc))
                                    });
                                if let Some(scope) = scope_opt {
                                    app.cleanup_stale_sessions(scope, days);
                                } else {
                                    app.close_session_cleanup_modal();
                                }
                            },
                        )
                        .test_id("session-cleanup-confirm-btn")
                        .disabled(move || {
                            if app.session_cleanup_scanning.get() {
                                return true;
                            }
                            let days = days_sig.get();
                            let sf = app.session_source_filter.get();
                            let (_, raw_list) = resolve_candidates();
                            let list: Vec<SessionMeta> = raw_list
                                .into_iter()
                                .filter(|m| sf.as_deref().is_none_or(|f| m.provider_id == f))
                                .collect();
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
