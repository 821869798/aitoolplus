//! Skills management page matching GPUI layout:
//! - Icon segmented top tabs (`PACKAGE_SVG` Installed / `SPARKLES_SVG` Discover)
//! - Installed: Central Repo path card, search + count, 2-column compact card grid with
//!   status dot, `32×18` Apple toggle (`management_enabled`), icon-only enabled tool pills + `+`
//!   opening a 540px right-side Detail Drawer with per-tool switches and Markdown `text_view` docs
//! - Store: Category quick-filter chips + 2-column grid of store cards with Install/Installed state

use aitoolplus_core::skills::{self, Skill};
use nsh_base::{PopoverEvent, SelectItem, button, popover, theme};
use nsh_core::prelude::*;

use crate::store::{
    AppStore, ConfirmAction, ConfirmModal, SkillAddTagDraft, SkillDetailDraft, SkillMetadataDraft,
    SkillMultiSelectMode, SkillStoreSource, SkillsPageTab,
};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

const STORE_CHIPS: &[(&str, &str, &str)] = &[
    ("热门精选", "Featured", ""),
    ("Git 规范", "Git", "git"),
    ("前端与 UI", "Frontend & UI", "frontend"),
    ("代码审查", "Code Review", "review"),
    ("深度研究", "Research", "research"),
    ("Rust 工程", "Rust", "rust"),
    ("Claude", "Claude", "claude"),
    ("文档助手", "Docs", "notion"),
];

fn skill_matches_query(sk: &Skill, q: &str) -> bool {
    q.is_empty()
        || sk.name.to_lowercase().contains(q)
        || sk
            .description
            .as_deref()
            .is_some_and(|d| d.to_lowercase().contains(q))
        || sk
            .user_note
            .as_deref()
            .is_some_and(|n| n.to_lowercase().contains(q))
        || sk
            .user_group
            .as_deref()
            .is_some_and(|g| g.to_lowercase().contains(q))
        || sk.central_path.to_lowercase().contains(q)
        || sk.tags.iter().any(|tag| tag.to_lowercase().contains(q))
}

fn open_skill_dir_safely(app: AppStore, path: &std::path::Path) {
    if !path.exists() {
        app.show_toast(
            app.raw("目录不存在或已被移除", "Directory does not exist"),
            true,
        );
        return;
    }
    if let Err(e) = opener::open(path) {
        app.show_toast(
            app.raw(
                &format!("打开目录失败：{e}"),
                &format!("Failed to open directory: {e}"),
            ),
            true,
        );
    }
}

fn invert_selected_keys(
    selected: &mut std::collections::HashSet<String>,
    visible_keys: &[String],
) {
    for k in visible_keys {
        if !selected.remove(k) {
            selected.insert(k.clone());
        }
    }
}

fn format_installs(installs: u64) -> String {
    if installs >= 1_000_000 {
        format!("{:.1}M", installs as f64 / 1_000_000.0)
    } else if installs >= 1_000 {
        format!("{:.1}k", installs as f64 / 1_000.0)
    } else {
        installs.to_string()
    }
}

fn format_relative_time(timestamp_ms: i64, app: AppStore) -> SharedString {
    let now = chrono::Utc::now().timestamp_millis();
    let diff_secs = ((now - timestamp_ms).max(0)) / 1000;
    if diff_secs < 60 {
        app.raw("刚刚", "just now")
    } else if diff_secs < 3600 {
        let m = diff_secs / 60;
        app.raw(&format!("{m} 分钟前"), &format!("{m}m ago"))
    } else if diff_secs < 86400 {
        let h = diff_secs / 3600;
        app.raw(&format!("{h} 小时前"), &format!("{h}h ago"))
    } else if diff_secs < 30 * 86400 {
        let d = diff_secs / 86400;
        app.raw(&format!("{d} 天前"), &format!("{d}d ago"))
    } else if diff_secs < 365 * 86400 {
        let mo = diff_secs / (30 * 86400);
        app.raw(&format!("{mo} 个月前"), &format!("{mo}mo ago"))
    } else {
        let y = diff_secs / (365 * 86400);
        app.raw(&format!("{y} 年前"), &format!("{y}y ago"))
    }
}

fn extract_source_label(app: AppStore, source_type: &str, source_ref: Option<&str>, central_path: &str) -> String {
    if let Some(url) = skills::skill_repo_url(source_type, source_ref) {
        if let Some(stripped) = url
            .strip_prefix("https://github.com/")
            .or_else(|| url.strip_prefix("http://github.com/"))
            .or_else(|| url.strip_prefix("https://gitlab.com/"))
            .or_else(|| url.strip_prefix("http://gitlab.com/"))
            && !stripped.is_empty()
        {
            return stripped.to_owned();
        }
        return url;
    }
    if source_type == "local" {
        if let Some(r) = source_ref
            && let Some(name) = std::path::Path::new(r).file_name().and_then(|n| n.to_str())
        {
            return name.to_owned();
        }
        return app.raw("本地", "Local").to_string();
    }
    central_path.to_owned()
}

pub fn render_skills_page(app: AppStore) -> View {
    view().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
        scroll().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
            view()
                .w_full()
                .min_w(px(0.0))
                .p(px(24.0))
                .gap(px(14.0))
                .child(header_tabs(app))
                .child(dynamic(move || {
                    let tab = app.skills_tab.get();
                    untracked(|| match tab {
                        SkillsPageTab::Installed => installed_tab(app),
                        SkillsPageTab::Store => store_tab(app),
                    })
                })),
        ),
    )
}

fn header_tabs(app: AppStore) -> impl IntoElement {
    let tab_items = vec![
        (SkillsPageTab::Installed, Some(icons::PACKAGE_SVG), app.raw("已安装", "Installed"), false),
        (SkillsPageTab::Store, Some(icons::SPARKLES_SVG), app.raw("发现技能", "Discover"), false),
    ];
    ui::segmented_tabs_icons(
        "skills",
        tab_items,
        move || app.skills_tab.get(),
        move |t| {
            app.skills_tab.set(t);
            if t == SkillsPageTab::Store
                && app.skill_store_results.with_untracked(Vec::is_empty)
                && app.skill_store_query.with_untracked(String::is_empty)
                && !app.skill_store_loading.get_untracked()
            {
                app.skill_store_results.set(skills::curated_skills());
            }
        },
    )
}

fn installed_tab(app: AppStore) -> View {
    let repo_dir = app.with_store(|st| skills::central_repo_path(&st.skills.settings, &app.paths()));
    let central_path = repo_dir.display().to_string();
    let repo_for_open = repo_dir.clone();
    let more_open = signal(false);

    view()
        .w_full()
        .gap(px(12.0))
        // Central Repo header card (GPUI parity: title + path left, 4 action buttons right)
        .child(
            ui::card().p(px(12.0)).child(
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
                            .gap(px(2.0))
                            .child(
                                text(move || app.raw("中央仓库", "Central Repo"))
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                text(central_path)
                                    .text_size(px(11.5))
                                    .text_color(move || theme().muted_foreground)
                                    .number_of_lines(1),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                ui::app_button_icon_loading(
                                    icons::SPARKLES_SVG,
                                    move || app.raw("导入现有技能", "Import Existing"),
                                    ButtonVariant::Primary,
                                    ButtonSize::Md,
                                    move || app.skills_busy_action.get() == Some("import"),
                                    move || app.import_existing_skills(),
                                )
                                .test_id("skills-import-btn")
                                .disabled(move || app.skills_busy.get()),
                            )
                            .child(
                                ui::app_button_icon_loading(
                                    icons::REFRESH_SVG,
                                    move || {
                                        if app.skills_busy_action.get() == Some("update_all") {
                                            if let Some((done, total)) =
                                                app.skills_update_progress.get()
                                            {
                                                app.raw(
                                                    &format!("更新中 {done}/{total}"),
                                                    &format!("Updating {done}/{total}"),
                                                )
                                            } else {
                                                app.raw("更新中…", "Updating…")
                                            }
                                        } else {
                                            app.raw("更新全部", "Update All")
                                        }
                                    },
                                    ButtonVariant::Secondary,
                                    ButtonSize::Md,
                                    move || app.skills_busy_action.get() == Some("update_all"),
                                    move || app.update_all_skills(),
                                )
                                .test_id("skills-update-all-btn")
                                .disabled(move || app.skills_busy.get())
                                .tooltip(ui::app_tooltip(move || {
                                    app.raw(
                                        "从远程 Git 仓库拉取并更新所有已安装技能",
                                        "Pull remote Git updates for all installed skills",
                                    )
                                })),
                            )
                            .child(
                                ui::app_button_icon(
                                    icons::GITHUB_SVG,
                                    move || app.raw("从 Git 安装", "Install from Git"),
                                    ButtonVariant::Secondary,
                                    ButtonSize::Md,
                                    move || app.skill_git_modal.set(Some(String::new())),
                                )
                                .test_id("skills-git-btn"),
                            )
                            .child({
                                let more_busy = move || {
                                    matches!(
                                        app.skills_busy_action.get(),
                                        Some("sync_all" | "restore" | "import_dir" | "import_zip")
                                    )
                                };
                                let trigger_view = view()
                                    .test_id("skills-more-actions-btn")
                                    .role(AccessibilityRole::Button)
                                    .focusable(true)
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded(px(7.0))
                                    .flex_row()
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .cursor(Cursor::Pointer)
                                    .transition()
                                    .duration(150.0)
                                    .ease_out()
                                    .bg(ut::btn_secondary)
                                    .border_1()
                                    .border_color(move || {
                                        if more_open.get() {
                                            ut::card_border_hover()
                                        } else {
                                            theme().border
                                        }
                                    })
                                    .shadow_xs()
                                    .hover(|s| {
                                        s.bg(ut::btn_secondary_hover)
                                            .border_color(ut::card_border_hover)
                                    })
                                    .active(|s| s.bg(ut::btn_secondary_active).scale(0.97))
                                    .focus_visible(|s| {
                                        s.outline(px(2.0)).outline_color(move || theme().ring)
                                    })
                                    .child(dynamic(move || {
                                        let busy = more_busy();
                                        let open = more_open.get();
                                        untracked(move || {
                                            if busy {
                                                view().child(icons::spinner(14.0, move || {
                                                    theme().secondary
                                                }))
                                            } else {
                                                view().child(icons::icon(
                                                    if open {
                                                        icons::CHEVRON_UP_SVG
                                                    } else {
                                                        icons::CHEVRON_DOWN_SVG
                                                    },
                                                    14.0,
                                                    move || theme().secondary,
                                                ))
                                            }
                                        })
                                    }))
                                    .child(
                                        text(move || app.tr("skills.more_actions"))
                                            .text_size(px(12.5))
                                            .line_height(ui::safe_line_height(12.5))
                                            .font_weight(FontWeight::NORMAL)
                                            .text_color(move || theme().foreground)
                                            .number_of_lines(1),
                                    );

                                let menu_item =
                                    |tid: &'static str,
                                     svg: &'static str,
                                     label: nsh_core::prelude::SharedString,
                                     disable_when_busy: bool,
                                     on_click: Box<dyn Fn()>| {
                                        let mut b = button()
                                            .test_id(tid)
                                            .w_full()
                                            .h(px(30.0))
                                            .px(px(10.0))
                                            .rounded(px(6.0))
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .hover(|s| s.bg(ut::row_hover))
                                            .active(|s| s.bg(ut::row_selected))
                                            .focus_visible(|s| {
                                                s.outline(px(2.0))
                                                    .outline_color(move || theme().ring)
                                            })
                                            .disabled_style(|s| s.opacity(0.45))
                                            .on_press(move || {
                                                more_open.set(false);
                                                on_click();
                                            })
                                            .child(icons::icon(svg, 13.0, move || {
                                                theme().secondary
                                            }))
                                            .child(
                                                text(label)
                                                    .text_size(px(12.5))
                                                    .line_height(ui::safe_line_height(12.5))
                                                    .font_weight(FontWeight::NORMAL)
                                                    .text_color(move || theme().popover_foreground)
                                                    .number_of_lines(1),
                                            );
                                        if disable_when_busy {
                                            b = b.disabled(move || app.skills_busy.get());
                                        }
                                        b
                                    };

                                view().flex_shrink_0().child(
                                    popover()
                                        .open(move || Some(more_open.get()))
                                        .on_open_change(move |ev: &PopoverEvent| {
                                            if let PopoverEvent::OpenChange(next, _) = ev {
                                                more_open.set(*next);
                                            }
                                        })
                                        .placement(Placement::Bottom)
                                        .align(Align::End)
                                        .offset(px(5.0))
                                        .margin(px(8.0))
                                        .close_on_escape(true)
                                        .close_on_press_outside(true)
                                        .popup_style(|s| {
                                            s.w(px(196.0))
                                                .p(px(5.0))
                                                .rounded(px(10.0))
                                                .bg(move || theme().popover)
                                                .border_1()
                                                .border_color(move || theme().border)
                                                .shadow_lg()
                                        })
                                        .trigger(trigger_view)
                                        .child(
                                            view()
                                                .test_id("skills-more-actions-menu")
                                                .w_full()
                                                .gap(px(2.0))
                                                .child(menu_item(
                                                    "skills-menu-sync-all",
                                                    icons::REPEAT_SVG,
                                                    app.tr("skills.sync_all"),
                                                    true,
                                                    Box::new(move || app.scan_and_sync_skills()),
                                                ))
                                                .child(menu_item(
                                                    "skills-menu-restore",
                                                    icons::HISTORY_SVG,
                                                    app.tr("skills.restore_to_plain"),
                                                    true,
                                                    Box::new(move || {
                                                        app.confirm_modal.set(Some(ConfirmModal {
                                                            title: app.tr(
                                                                "skills.restore_to_plain_folders",
                                                            ),
                                                            message: app
                                                                .tr("skills.are_you_sure_you"),
                                                            action:
                                                                ConfirmAction::RestoreSkillsToPlain,
                                                        }));
                                                    }),
                                                ))
                                                .child(menu_item(
                                                    "skills-menu-import-dir",
                                                    icons::FOLDER_SVG,
                                                    app.tr("skills.import_directory"),
                                                    true,
                                                    Box::new(move || {
                                                        app.pick_and_import_skill_dir()
                                                    }),
                                                ))
                                                .child(menu_item(
                                                    "skills-menu-import-zip",
                                                    icons::FILE_TEXT_SVG,
                                                    app.tr("skills.install_from_zip"),
                                                    true,
                                                    Box::new(move || {
                                                        app.pick_and_install_skill_zip()
                                                    }),
                                                ))
                                                .child(menu_item(
                                                    "skills-menu-open-dir",
                                                    icons::EXTERNAL_LINK_SVG,
                                                    app.tr("skills.open_skills_directory"),
                                                    false,
                                                    Box::new(move || {
                                                        let _ =
                                                            std::fs::create_dir_all(&repo_for_open);
                                                        let _ = opener::open(&repo_for_open);
                                                    }),
                                                )),
                                        ),
                                )
                            }),
                    ),
            ),
        )
        // Search + count row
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
                        Some("skill-search"),
                        32.0,
                        move || app.skill_search.get(),
                        move || app.raw("搜索已安装 Skill…", "Search installed skills…").to_string(),
                        move |v| app.skill_search.set(v.to_owned()),
                        move || app.skill_search.set(String::new()),
                        None,
                    )
                    .w(px(300.0)),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            text(move || {
                                let q = app.skill_search.get().trim().to_lowercase();
                                app.with_store(|st| {
                                    let all = skills::list(&st.skills);
                                    let total = all.len();
                                    if q.is_empty() {
                                        return app.raw(
                                            &format!("共 {total} 个已安装技能"),
                                            &format!("Total {total} installed"),
                                        );
                                    }
                                    let matched = all
                                        .into_iter()
                                        .filter(|sk| skill_matches_query(sk, &q))
                                        .count();
                                    app.raw(
                                        &format!("匹配 {matched}/{total} 个技能"),
                                        &format!("{matched}/{total} skills"),
                                    )
                                })
                            })
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground),
                        )
                        .child(when(
                            move || app.with_store(|st| !st.skills.skills.is_empty()),
                            move || {
                                ui::app_button_icon(
                                    icons::TRASH_SVG,
                                    move || app.raw("批量删除", "Batch Delete"),
                                    ButtonVariant::Danger,
                                    ButtonSize::Md,
                                    move || app.open_batch_delete_skills_modal(),
                                )
                                .test_id("skills-batch-delete-btn")
                                .disabled(move || app.skills_busy.get())
                            },
                        )),
                ),
        )
        .child({
            let repo_path_sig = computed(move || {
                app.with_store(|st| skills::central_repo_path(&st.skills.settings, &app.paths()))
            });
            ui::virtual_grid_2col(
                move || {
                    let q = app.skill_search.get().trim().to_lowercase();
                    app.with_store(|st| {
                        skills::list(&st.skills)
                            .into_iter()
                            .filter(|sk| skill_matches_query(sk, &q))
                            .collect::<Vec<Skill>>()
                    })
                },
                118.0,
                |sk| sk.id.clone(),
                move |sk| skill_card(app, sk, repo_path_sig.get_untracked()),
                ui::empty_state(
                    icons::SPARKLES_SVG,
                    move || app.raw("暂无已安装 Skill", "No installed skills"),
                    move || {
                        app.raw(
                            "点击「导入现有技能」发现本地技能，或从 Git / 发现技能安装",
                            "Click Import Existing to discover local skills, or install from Git / Discover",
                        )
                    },
                ),
            )
        })
}

fn open_skill_detail(app: AppStore, sk: Skill, repo_path: std::path::PathBuf) {
    let skill_id = sk.id.clone();
    let dir = repo_path.join(&sk.central_path);
    let desc_fallback = sk.description.clone();
    let loading_text = app
        .raw("正在加载文档…", "Loading documentation…")
        .to_string();
    let empty_text = app
        .raw("暂无 Markdown 文档", "No markdown documentation found.")
        .to_string();

    app.skill_detail_modal.set(Some(SkillDetailDraft {
        skill: sk.clone(),
        docs: vec![(
            "SKILL.md".into(),
            desc_fallback.clone().unwrap_or(loading_text),
        )],
        active_doc: 0,
    }));

    app.spawn_app(async move {
        let docs = blocking(move || load_skill_docs_from_dir(&dir, desc_fallback, empty_text)).await;
        if let Ok(loaded) = docs {
            app.skill_detail_modal.update(|d| {
                if let Some(x) = d.as_mut()
                    && x.skill.id == skill_id
                {
                    x.docs = loaded;
                    if x.active_doc >= x.docs.len() {
                        x.active_doc = 0;
                    }
                }
            });
        }
    });
}

fn is_skill_local_only(app: AppStore, sync_key: &str, name: &str) -> bool {
    app.with_settings(|s| {
        s.is_skill_excluded_from_backup(sync_key) || s.is_skill_excluded_from_backup(name)
    })
}

fn local_only_badge(app: AppStore) -> View {
    view()
        .test_id("skill-local-only-badge")
        .h(px(18.0))
        .px(px(6.0))
        .rounded(px(9.0))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .bg(ut::warning_subtle)
        .child(icons::icon(icons::LOCK_SVG, 9.5, ut::warning))
        .child(
            text(move || app.raw("仅本机", "Local Only"))
                .text_size(px(10.0))
                .line_height(ui::safe_line_height(10.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ut::warning)
                .number_of_lines(1),
        )
}

fn skill_card(app: AppStore, sk: Skill, repo_path: std::path::PathBuf) -> View {
    let skill_folder = repo_path.join(&sk.central_path);
    let id = sk.id.clone();
    let name = sk.name.clone();
    let sync_key = skills::skill_sync_key(&sk);
    let name_for_local = name.clone();
    let managed = sk.management_enabled;
    let desc = sk
        .description
        .as_deref()
        .filter(|d| !d.trim().is_empty())
        .map(|d| d.replace(['\n', '\r'], " "))
        .unwrap_or_else(|| {
            app.raw(
                &format!("中央仓库托管 Skill ({})", sk.central_path),
                &format!("Central repo skill ({})", sk.central_path),
            )
            .to_string()
        });
    let repo_url = skills::skill_repo_url(&sk.source_type, sk.source_ref.as_deref());
    let source_icon = if let Some(ref url) = repo_url {
        if url.contains("github.com") { icons::GITHUB_SVG } else { icons::GLOBE_SVG }
    } else if sk.source_type == "local" {
        icons::FOLDER_SVG
    } else {
        icons::FILE_TEXT_SVG
    };
    let source_label = extract_source_label(app, &sk.source_type, sk.source_ref.as_deref(), &sk.central_path);
    let updated_str = format_relative_time(sk.updated_at, app);
    let copy_val = sk
        .source_ref
        .clone()
        .unwrap_or_else(|| skill_folder.display().to_string());

    let sk_docs = sk.clone();
    let sk_docs_plus = sk.clone();
    let repo_path_open = repo_path.clone();
    let repo_path_plus = repo_path;
    let repo_url_footer = repo_url;
    let id_tog = id.clone();
    let id_upd = id.clone();
    let id_del = id.clone();
    let name_del = name.clone();

    let mut tool_icons = view().flex_row().flex_shrink_0().items_center().gap(px(4.0));
    for &tool in skills::skills_tools() {
        if sk.is_enabled_in(tool) {
            let id_tool = id.clone();
            tool_icons = tool_icons.child(
                button()
                    .tooltip(ui::app_tooltip(move || {
                        app.raw(
                            &format!("{}（点击切换）", tool.name_zh()),
                            &format!("{} (click to toggle)", tool.name_en()),
                        )
                    }))
                    .on_press(move || app.toggle_skill_tool(&id_tool, tool))
                    .size(px(20.0))
                    .rounded(px(4.0))
                    .bg(move || theme().sidebar)
                    .border_1()
                    .border_color(move || theme().border)
                    .items_center()
                    .justify_center()
                    .hover(|s| s.bg(ut::card_hover))
                    .child(icons::icon(icons::tool_icon(tool), 12.0, || theme().foreground)),
            );
        }
    }
    tool_icons = tool_icons.child(
        button()
            .tooltip(ui::app_tooltip(move || app.raw("管理分发工具与详情", "Manage synced tools & details")))
            .on_press(move || open_skill_detail(app, sk_docs_plus.clone(), repo_path_plus.clone()))
            .size(px(20.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(move || theme().border)
            .items_center()
            .justify_center()
            .hover(|s| s.bg(ut::row_hover))
            .child(icons::icon(icons::PLUS_SVG, 10.0, || theme().muted_foreground)),
    );

    let mut tags_row = view().flex_row().items_center().gap(px(4.0));
    for tag in sk.tags.iter().take(2) {
        tags_row = tags_row.child(ui::badge(tag.clone(), BadgeTone::Accent));
    }

    ui::interactive_card()
        .test_id(&format!("skill-card-{id}"))
        .on_press(move || open_skill_detail(app, sk_docs.clone(), repo_path_open.clone()))
        .style_when(!managed, |s| s.opacity(0.55))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(view().size(px(8.0)).flex_shrink_0().rounded_full().bg(move || {
                            if managed { ut::success() } else { theme().border }
                        }))
                        .child(
                            text(name)
                                .min_w(px(0.0))
                                .flex_shrink(1.0)
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || if managed { theme().foreground } else { theme().muted_foreground })
                                .number_of_lines(1),
                        )
                        .child(when(
                            move || is_skill_local_only(app, &sync_key, &name_for_local),
                            move || local_only_badge(app),
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(2.0))
                        .child(ui::app_switch_sm(
                            move || managed,
                            "Toggle skill management",
                            move |next| app.toggle_skill_management(&id_tog, next),
                        ))
                        .child(ui::app_icon_button_tip(
                            icons::REFRESH_SVG,
                            "Update skill",
                            app.raw("从远程更新此 Skill", "Update skill from remote"),
                            false,
                            move || app.update_single_skill(id_upd.clone()),
                        ))
                        .child(ui::app_icon_button(icons::FOLDER_SVG, "Reveal folder", false, move || {
                            let _ = opener::open(&skill_folder);
                        }))
                        .child(ui::app_icon_button(icons::COPY_SVG, "Copy source", false, move || {
                            let v = copy_val.clone();
                            app.spawn_app(async move {
                                let _ = nsh_core::prelude::set_clipboard_text(v).await;
                            });
                            app.show_toast(app.raw("已复制到剪贴板", "Copied to clipboard"), false);
                        }))
                        .child(ui::app_icon_button(icons::TRASH_SVG, "Delete skill", true, move || {
                            app.confirm_modal.set(Some(ConfirmModal {
                                title: app.raw("删除 Skill", "Delete Skill"),
                                message: app.raw(
                                    &format!("确定要删除 Skill「{name_del}」吗？"),
                                    &format!("Delete skill \"{name_del}\"?"),
                                ),
                                action: ConfirmAction::DeleteSkill(id_del.clone()),
                            }));
                        })),
                ),
        )
        .child(
            text(desc)
                .text_size(px(12.0))
                .text_color(move || theme().secondary)
                .number_of_lines(1),
        )
        .child((!sk.tags.is_empty()).then(|| tags_row))
        .child(
            view()
                .w_full()
                .pt(px(6.0))
                .border_t_1()
                .border_color(move || theme().border)
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(if let Some(url) = repo_url_footer {
                            let tip = url.clone();
                            button()
                                .test_id(&format!("skill-repo-link-{id}"))
                                .tooltip(ui::app_tooltip(tip))
                                .on_press(move || {
                                    let _ = nsh_core::prelude::open_url(&url);
                                })
                                .min_w(px(0.0))
                                .px(px(3.0))
                                .py(px(1.5))
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .rounded(px(4.0))
                                .cursor(Cursor::Pointer)
                                .transition()
                                .duration(150.0)
                                .ease_out()
                                .hover(|s| s.bg(ut::row_hover))
                                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                                .child(icons::icon(source_icon, 11.0, ut::accent_text))
                                .child(
                                    text(source_label)
                                        .min_w(px(0.0))
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(ut::accent_text)
                                        .number_of_lines(1),
                                )
                                .child(icons::icon(icons::EXTERNAL_LINK_SVG, 9.5, ut::accent_text))
                                .into_element()
                        } else {
                            view()
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(icons::icon(source_icon, 11.0, || theme().secondary))
                                .child(
                                    text(source_label)
                                        .min_w(px(0.0))
                                        .text_size(px(11.0))
                                        .text_color(move || theme().secondary)
                                        .number_of_lines(1),
                                )
                                .into_element()
                        })
                        .child(
                            text(format!("· {updated_str}"))
                                .flex_shrink_0()
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground)
                                .number_of_lines(1),
                        ),
                )
                .child(tool_icons),
        )
}

/// Strip leading YAML frontmatter (`--- ... ---`) so Markdown renderers never
/// misinterpret the closing `---` fence as a giant Setext `<h2>` heading.
fn strip_yaml_frontmatter(raw: &str) -> (Vec<(String, String)>, String) {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut lines: Vec<&str> = text.split('\n').collect();
    // Skip leading blank lines before checking for opening fence.
    let mut start = 0;
    while start < lines.len() && lines[start].trim().is_empty() {
        start += 1;
    }
    if start >= lines.len() || lines[start].trim() != "---" {
        return (Vec::new(), text.to_owned());
    }

    let mut end = None;
    for (i, line) in lines.iter().enumerate().skip(start + 1) {
        let t = line.trim();
        if t == "---" || t == "..." {
            end = Some(i);
            break;
        }
    }
    let Some(close_idx) = end else {
        return (Vec::new(), text.to_owned());
    };

    let mut meta: Vec<(String, String)> = Vec::new();
    let mut idx = start + 1;
    while idx < close_idx {
        let raw_line = lines[idx].trim_end_matches('\r');
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            idx += 1;
            continue;
        }
        // Only parse top-level `key: value` entries
        if !raw_line.starts_with(|c: char| c.is_whitespace())
            && let Some((k, v)) = trimmed.split_once(':')
        {
            let key = k.trim();
            let val_raw = v.trim();
            if !key.is_empty() {
                let value = if val_raw.starts_with('|') || val_raw.starts_with('>') {
                    let mut parts = Vec::new();
                    idx += 1;
                    while idx < close_idx {
                        let next_raw = lines[idx].trim_end_matches('\r');
                        if !next_raw.trim().is_empty()
                            && !next_raw.starts_with(|c: char| c.is_whitespace())
                        {
                            break;
                        }
                        if !next_raw.trim().is_empty() {
                            parts.push(next_raw.trim());
                        }
                        idx += 1;
                    }
                    parts.join(" ")
                } else {
                    idx += 1;
                    val_raw
                        .trim_matches('"')
                        .trim_matches('\'')
                        .trim()
                        .to_owned()
                };
                if !value.is_empty() {
                    meta.push((key.to_owned(), value));
                }
                continue;
            }
        }
        idx += 1;
    }

    let body = lines.split_off(close_idx + 1).join("\n");
    let body = body.trim_start_matches(['\r', '\n']).to_owned();
    (meta, body)
}

const MAX_SKILL_DOC_BYTES: usize = 512 * 1024;
const SKILL_DOC_PREVIEW_BYTES: usize = 20 * 1024;

fn cap_skill_doc_content(raw: String) -> String {
    if raw.len() <= MAX_SKILL_DOC_BYTES {
        return raw;
    }
    let (prefix, _) = ui::truncate_utf8_preview(&raw, MAX_SKILL_DOC_BYTES);
    format!(
        "{prefix}\n\n> 文档超过 512 KB，已截断显示；请点击「打开目录」使用外部编辑器查看完整文件。"
    )
}

fn read_file_capped(path: &std::path::Path, max_bytes: usize) -> std::io::Result<String> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    let mut buf = Vec::new();
    file.take((max_bytes + 1) as u64).read_to_end(&mut buf)?;
    let truncated = buf.len() > max_bytes;
    if truncated {
        buf.truncate(max_bytes);
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    if truncated {
        let (prefix, _) = ui::truncate_utf8_preview(&text, max_bytes);
        Ok(format!(
            "{prefix}\n\n> 文档超过 512 KB，已截断显示；请点击「打开目录」使用外部编辑器查看完整文件。"
        ))
    } else {
        Ok(text)
    }
}

fn load_skill_docs_from_dir(
    dir: &std::path::Path,
    desc_fallback: Option<String>,
    empty_fallback: String,
) -> Vec<(String, String)> {
    let mut docs: Vec<(String, String)> = skills::read_skill_documents(dir)
        .into_iter()
        .map(|d| (d.filename, cap_skill_doc_content(d.content)))
        .collect();
    let mut extras = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_file()
                && p.extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| x.eq_ignore_ascii_case("md"))
            {
                let fname = e.file_name().to_string_lossy().into_owned();
                if !docs.iter().any(|(existing, _)| existing.eq_ignore_ascii_case(&fname))
                    && let Ok(content) = read_file_capped(&p, MAX_SKILL_DOC_BYTES)
                {
                    extras.push((fname, content));
                }
            }
        }
    }
    extras.sort_by(|a, b| a.0.cmp(&b.0));
    docs.extend(extras);
    if docs.is_empty() {
        docs.push((
            "SKILL.md".into(),
            desc_fallback.unwrap_or(empty_fallback),
        ));
    }
    docs
}

fn parse_repo_owner_name(input: &str) -> Option<(String, String)> {
    let mut s = input.trim();
    if let Some(rest) = s.strip_prefix("https://github.com/") {
        s = rest;
    } else if let Some(rest) = s.strip_prefix("http://github.com/") {
        s = rest;
    } else if let Some(rest) = s.strip_prefix("git@github.com:") {
        s = rest;
    }
    if let Some(rest) = s.strip_suffix(".git") {
        s = rest;
    }
    let parts: Vec<&str> = s.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() >= 2 {
        Some((parts[0].to_string(), parts[1].to_string()))
    } else {
        None
    }
}

fn store_sort_select(app: AppStore, test_id: &'static str) -> View {
    let sort_items = vec![
        SelectItem::new("default", app.raw("默认排序", "Default")),
        SelectItem::new("installs", app.raw("按热度排序", "Popularity")),
        SelectItem::new("stars", app.raw("按 Star 数", "Most Stars")),
        SelectItem::new("updated", app.raw("按最近更新", "Recently Updated")),
        SelectItem::new("name", app.raw("按名称 A-Z", "Name A-Z")),
    ];
    view().w(px(136.0)).child(
        ui::app_select(
            sort_items,
            move || {
                let key = match app.skill_store_sort.get() {
                    skills::StoreSkillSort::Default => "default",
                    skills::StoreSkillSort::Installs => "installs",
                    skills::StoreSkillSort::Stars => "stars",
                    skills::StoreSkillSort::Updated => "updated",
                    skills::StoreSkillSort::Name => "name",
                };
                Some(SharedString::from(key))
            },
            "Sort",
            "Sort skills",
            move || match app.skill_store_sort.get() {
                skills::StoreSkillSort::Default => app.raw("默认排序", "Default"),
                skills::StoreSkillSort::Installs => app.raw("按热度排序", "Popularity"),
                skills::StoreSkillSort::Stars => app.raw("按 Star 数", "Most Stars"),
                skills::StoreSkillSort::Updated => app.raw("按最近更新", "Recently Updated"),
                skills::StoreSkillSort::Name => app.raw("按名称 A-Z", "Name A-Z"),
            },
            move |next| {
                let sort = match next.as_deref() {
                    Some("installs") => skills::StoreSkillSort::Installs,
                    Some("stars") => skills::StoreSkillSort::Stars,
                    Some("updated") => skills::StoreSkillSort::Updated,
                    Some("name") => skills::StoreSkillSort::Name,
                    _ => skills::StoreSkillSort::Default,
                };
                app.set_skill_store_sort(sort);
            },
        )
        .test_id(test_id),
    )
}

fn render_store_skill_card(app: AppStore, item: skills::StoreSkillItem) -> View {
    let github_url = format!("https://github.com/{}/{}", item.repo_owner, item.repo_name);
    let gh_link_url = github_url.clone();
    let gh_btn_url = github_url.clone();
    let show_subpath = !item.skill_id.is_empty() && !item.skill_id.eq_ignore_ascii_case(&item.name);
    let item_id_for_busy = item.id.clone();
    let item_name_key = item.name.to_lowercase();
    let item_skill_id_key = item.skill_id.to_lowercase();
    let item_install = item.clone();
    let desc_text = if item.description.trim().is_empty() {
        app.raw(
            &format!("来自 {}/{}", item.repo_owner, item.repo_name),
            &format!("From {}/{}", item.repo_owner, item.repo_name),
        )
        .to_string()
    } else {
        item.description.trim().replace("表格表格", "表格")
    };
    let installs = item.installs;
    let stars = item.stars;
    let updated_at = item.updated_at;

    view()
        .test_id(&format!("store-card-{}", item.id))
        .w_full()
        .min_h(px(116.0))
        .p(px(10.0))
        .justify_between()
        .gap(px(6.0))
        .rounded(px(10.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .shadow_xs()
        .transition_colors()
        .hover(|s| {
            s.bg(ut::card_hover)
                .border_color(ut::card_border_hover)
                .shadow_sm()
        })
        .child(
            view()
                .w_full()
                .gap(px(4.0))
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
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    text(item.name)
                                        .min_w(px(0.0))
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground)
                                        .number_of_lines(1),
                                )
                                .child(show_subpath.then(|| {
                                    text(item.skill_id)
                                        .min_w(px(0.0))
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground)
                                        .number_of_lines(1)
                                })),
                        )
                        .child((stars.is_some() || installs > 0).then(|| {
                            view()
                                .flex_row()
                                .flex_shrink_0()
                                .items_center()
                                .gap(px(4.0))
                                .child(stars.map(|s| {
                                    view()
                                        .flex_shrink_0()
                                        .h(px(20.0))
                                        .px(px(6.0))
                                        .flex_row()
                                        .items_center()
                                        .gap(px(3.0))
                                        .rounded(px(10.0))
                                        .bg(ut::row_hover)
                                        .border_1()
                                        .border_color(move || theme().border)
                                        .child(icons::icon(icons::STAR_SVG, 10.5, ut::warning))
                                        .child(
                                            text(format_installs(s))
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::NORMAL)
                                                .text_color(move || theme().secondary)
                                                .number_of_lines(1),
                                        )
                                }))
                                .child((installs > 0).then(|| {
                                    view()
                                        .flex_shrink_0()
                                        .h(px(20.0))
                                        .px(px(6.5))
                                        .flex_row()
                                        .items_center()
                                        .gap(px(3.5))
                                        .rounded(px(10.0))
                                        .bg(ut::row_hover)
                                        .border_1()
                                        .border_color(move || theme().border)
                                        .child(icons::icon(icons::FLAME_SVG, 11.0, ut::warning))
                                        .child(
                                            text(format_installs(installs))
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::NORMAL)
                                                .text_color(move || theme().secondary)
                                                .number_of_lines(1),
                                        )
                                }))
                        })),
                )
                .child(
                    text(desc_text)
                        .text_size(px(12.0))
                        .line_height(ui::safe_line_height(12.0))
                        .text_color(move || theme().secondary)
                        .number_of_lines(2),
                ),
        )
        .child(
            view()
                .w_full()
                .pt(px(6.0))
                .border_t_1()
                .border_color(move || theme().border)
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            button()
                                .tooltip(ui::app_tooltip(github_url))
                                .on_press(move || {
                                    let _ = nsh_core::prelude::open_url(&gh_link_url);
                                })
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .px(px(3.0))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .hover(|s| s.bg(ut::row_hover))
                                .child(icons::icon(icons::GITHUB_SVG, 12.0, move || theme().muted_foreground))
                                .child(
                                    text(format!("{}/{}", item.repo_owner, item.repo_name))
                                        .min_w(px(0.0))
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground)
                                        .number_of_lines(1),
                                ),
                        )
                        .child(updated_at.map(|ts| {
                            view()
                                .flex_shrink_0()
                                .flex_row()
                                .items_center()
                                .gap(px(3.0))
                                .child(icons::icon(icons::CLOCK_SVG, 10.5, move || {
                                    theme().muted_foreground
                                }))
                                .child(
                                    text(format_relative_time(ts, app))
                                        .text_size(px(10.5))
                                        .text_color(move || theme().muted_foreground)
                                        .number_of_lines(1),
                                )
                        })),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            button()
                                .on_press(move || {
                                    let _ = nsh_core::prelude::open_url(&gh_btn_url);
                                })
                                .h(px(24.0))
                                .px(px(7.0))
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .rounded(px(6.0))
                                .cursor(Cursor::Pointer)
                                .transition()
                                .duration(150.0)
                                .ease_out()
                                .hover(|s| s.bg(ut::row_hover))
                                .active(|s| s.scale(0.96))
                                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                                .child(icons::icon(icons::EXTERNAL_LINK_SVG, 11.0, || theme().muted_foreground))
                                .child(
                                    text(move || app.raw("查看", "View"))
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(move || theme().secondary)
                                        .number_of_lines(1),
                                ),
                        )
                        .child(dynamic(move || {
                            let is_busy = app
                                .skill_store_installing
                                .with(|s| s.as_deref() == Some(item_id_for_busy.as_str()));
                            let is_installed = app.with_store(|st| {
                                st.skills.skills.iter().any(|s| {
                                    s.name.eq_ignore_ascii_case(&item_skill_id_key)
                                        || s.name.eq_ignore_ascii_case(&item_name_key)
                                        || s.central_path.eq_ignore_ascii_case(&item_skill_id_key)
                                })
                            });
                            if is_installed {
                                view()
                                    .h(px(24.0))
                                    .px(px(8.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(ut::row_hover)
                                    .border_1()
                                    .border_color(move || theme().border)
                                    .child(icons::icon(icons::CHECK_SVG, 11.0, ut::success))
                                    .child(
                                        text(move || app.raw("已安装", "Installed"))
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::NORMAL)
                                            .text_color(move || theme().secondary)
                                            .number_of_lines(1),
                                    )
                                    .into_element()
                            } else if is_busy {
                                view()
                                    .h(px(24.0))
                                    .px(px(8.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(ut::card_hover)
                                    .child(icons::spinner(11.0, ut::accent_text))
                                    .child(
                                        text(move || app.raw("安装中…", "Installing…"))
                                            .text_size(px(11.5))
                                            .text_color(move || theme().muted_foreground)
                                            .number_of_lines(1),
                                    )
                                    .into_element()
                            } else {
                                let it = item_install.clone();
                                ui::app_button_icon(
                                    icons::PLUS_SVG,
                                    move || app.raw("安装", "Install"),
                                    ButtonVariant::Primary,
                                    ButtonSize::Sm,
                                    move || app.install_store_skill(it.clone()),
                                )
                                .into_element()
                            }
                        })),
                ),
        )
}

fn store_tab(app: AppStore) -> View {
    if app.skill_store_source.get_untracked() == SkillStoreSource::SkillsSh
        && app.skill_store_results.with_untracked(Vec::is_empty)
        && !app.skill_store_loading.get_untracked()
        && app.skill_store_query.with_untracked(String::is_empty)
    {
        app.skill_store_results.set(skills::curated_skills());
    }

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
                    view()
                        .gap(px(2.0))
                        .child(
                            text(move || app.raw("发现技能", "Discover Skills"))
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || {
                                app.raw(
                                    "浏览社区精选仓库或搜索 skills.sh 在线目录",
                                    "Browse community repositories or search skills.sh",
                                )
                            })
                            .text_size(px(11.5))
                            .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(ui::segmented_tabs(
                    "store-source",
                    vec![
                        (SkillStoreSource::Repos, app.raw("精选仓库", "Repositories")),
                        (SkillStoreSource::SkillsSh, SharedString::from("skills.sh")),
                    ],
                    move || app.skill_store_source.get(),
                    move |next| {
                        let prev = app.skill_store_source.get_untracked();
                        if prev == next {
                            return;
                        }
                        match next {
                            SkillStoreSource::Repos => {
                                let sh_q = app.skill_store_search.get_untracked().trim().to_owned();
                                if !sh_q.is_empty() {
                                    app.skill_store_repos_search.set(sh_q);
                                }
                                app.skill_store_source.set(SkillStoreSource::Repos);
                            }
                            SkillStoreSource::SkillsSh => {
                                let repo_q =
                                    app.skill_store_repos_search.get_untracked().trim().to_owned();
                                app.skill_store_source.set(SkillStoreSource::SkillsSh);
                                if !repo_q.is_empty() {
                                    app.skill_store_search.set(repo_q.clone());
                                    app.search_skill_store(repo_q);
                                } else if app.skill_store_results.with_untracked(Vec::is_empty)
                                    && app.skill_store_query.with_untracked(String::is_empty)
                                    && !app.skill_store_loading.get_untracked()
                                {
                                    app.skill_store_results.set(skills::curated_skills());
                                }
                            }
                        }
                    },
                )),
        )
        .child(dynamic(move || {
            let source = app.skill_store_source.get();
            untracked(|| match source {
                SkillStoreSource::Repos => store_repos_body(app),
                SkillStoreSource::SkillsSh => store_skillssh_body(app),
            })
        }))
}

fn store_repos_body(app: AppStore) -> View {
    let status_items = vec![
        SelectItem::new("all", app.raw("全部状态", "All Status")),
        SelectItem::new("installed", app.raw("已安装", "Installed")),
        SelectItem::new("uninstalled", app.raw("未安装", "Uninstalled")),
    ];

    let toolbar = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(
            ui::app_search_input(
                Some("skill-store-repos-search"),
                32.0,
                move || app.skill_store_repos_search.get(),
                move || {
                    app.raw("搜索已配置仓库中的技能…", "Search skills in repositories…")
                        .to_string()
                },
                move |v| app.skill_store_repos_search.set(v.to_owned()),
                move || app.skill_store_repos_search.set(String::new()),
                None,
            )
            .flex_1()
            .min_w(px(180.0)),
        )
        .child(view().w(px(188.0)).child(dynamic(move || {
            let repos = app.with_store(|st| st.skills.settings.repos.clone());
            let mut items = vec![SelectItem::new(
                "all",
                app.raw("全部仓库", "All Repositories"),
            )];
            for repo in &repos {
                let tag = format!("{}/{}", repo.owner, repo.name);
                items.push(SelectItem::new(tag.clone(), tag));
            }
            untracked(|| {
                ui::app_select(
                    items,
                    move || Some(SharedString::from(app.skill_store_repo_filter.get())),
                    "All Repositories",
                    "Filter by repository",
                    move || {
                        let cur = app.skill_store_repo_filter.get();
                        if cur == "all" {
                            app.raw("全部仓库", "All Repos")
                        } else {
                            SharedString::from(cur)
                        }
                    },
                    move |next| {
                        let val = next.map(|s| s.to_string()).unwrap_or_else(|| "all".into());
                        app.skill_store_repo_filter.set(val);
                    },
                )
                .test_id("store-repo-filter")
            })
        })))
        .child(view().w(px(120.0)).child(
            ui::app_select(
                status_items,
                move || Some(SharedString::from(app.skill_store_status_filter.get())),
                "All Status",
                "Filter by install status",
                move || match app.skill_store_status_filter.get().as_str() {
                    "installed" => app.raw("已安装", "Installed"),
                    "uninstalled" => app.raw("未安装", "Uninstalled"),
                    _ => app.raw("全部状态", "All Status"),
                },
                move |next| {
                    let val = next.map(|s| s.to_string()).unwrap_or_else(|| "all".into());
                    app.skill_store_status_filter.set(val);
                },
            )
            .test_id("store-status-filter"),
        ))
        .child(store_sort_select(app, "store-repos-sort"))
        .child(
            ui::app_button_icon(
                icons::SETTINGS_SVG,
                move || app.raw("管理仓库", "Manage Repos"),
                ButtonVariant::Secondary,
                ButtonSize::Md,
                move || app.skill_repo_manager_open.set(true),
            )
            .test_id("store-manage-repos-btn"),
        )
        .child(ui::app_button_icon(
            icons::REFRESH_SVG,
            move || app.raw("重置", "Reset"),
            ButtonVariant::Secondary,
            ButtonSize::Md,
            move || {
                app.skill_store_repos_search.set(String::new());
                app.skill_store_repo_filter.set("all".into());
                app.skill_store_status_filter.set("all".into());
                app.skill_store_sort.set(skills::StoreSkillSort::Default);
            },
        ));

    let empty_repos = dynamic(move || {
        let q = app.skill_store_repos_search.get().trim().to_owned();
        untracked(|| {
            if !q.is_empty() {
                let q_switch = q.clone();
                view()
                    .w_full()
                    .py(px(28.0))
                    .items_center()
                    .gap(px(12.0))
                    .child(ui::empty_state(
                        icons::SEARCH_SVG,
                        move || app.raw("未找到匹配的技能", "No matching skills found"),
                        app.raw(
                            &format!("当前仅在已添加的 GitHub 仓库中检索；若要查找全球公开发布的“{q}”，请切换至 skills.sh"),
                            &format!("Only configured repositories were searched. To find \"{q}\" worldwide, switch to skills.sh"),
                        ),
                    ))
                    .child(ui::app_button_icon(
                        icons::SEARCH_SVG,
                        app.raw(
                            &format!("前往 skills.sh 全球技能库搜索 “{q}”"),
                            &format!("Search \"{q}\" on skills.sh"),
                        ),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || {
                            app.skill_store_source.set(SkillStoreSource::SkillsSh);
                            app.skill_store_search.set(q_switch.clone());
                            app.search_skill_store(q_switch.clone());
                        },
                    ))
            } else {
                ui::empty_state(
                    icons::SEARCH_SVG,
                    move || app.raw("仓库中暂无技能", "No skills found in repositories"),
                    move || app.raw("点击「管理仓库」添加社区 GitHub 技能仓库", "Click Manage Repos to add a GitHub skill repository"),
                )
            }
        })
    });

    view()
        .w_full()
        .gap(px(12.0))
        .child(toolbar)
        .child(ui::virtual_grid_2col(
            move || {
                let _rev = app.skill_store_meta_rev.get();
                let sort = app.skill_store_sort.get();
                let repo_filter = app.skill_store_repo_filter.get();
                let status_filter = app.skill_store_status_filter.get();
                let query = app.skill_store_repos_search.get();
                let mut list = app.with_store(|st| {
                    skills::discover_repo_skills(
                        &st.skills,
                        Some(&repo_filter),
                        Some(&status_filter),
                        Some(&query),
                    )
                });
                skills::apply_cached_repo_meta(&mut list);
                skills::sort_store_skills(&mut list, sort);
                list
            },
            116.0,
            |item| item.id.clone(),
            move |item| render_store_skill_card(app, item),
            empty_repos,
        ))
}

fn store_skillssh_body(app: AppStore) -> View {
    let mut cat_row = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .child(
            text(move || app.raw("分类：", "Categories:"))
                .text_size(px(12.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || theme().secondary),
        );
    for &(zh, en, q) in STORE_CHIPS {
        let is_active = move || app.skill_store_query.with(|cur| cur == q);
        cat_row = cat_row.child(
            button()
                .selected(is_active)
                .on_press(move || {
                    app.skill_store_search.set(q.to_owned());
                    app.search_skill_store(q.to_owned());
                })
                .h(px(26.0))
                .px(px(10.0))
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(7.0))
                .cursor(Cursor::Pointer)
                .transition()
                .duration(150.0)
                .ease_out()
                .bg(move || {
                    if is_active() {
                        theme().primary
                    } else {
                        theme().card
                    }
                })
                .border_1()
                .border_color(move || {
                    if is_active() {
                        theme().primary
                    } else {
                        theme().border
                    }
                })
                .hover(move |s| {
                    s.bg(move || {
                        if is_active() {
                            ut::primary_hover()
                        } else {
                            ut::btn_secondary_hover()
                        }
                    })
                })
                .active(move |s| {
                    s.bg(move || {
                        if is_active() {
                            ut::primary_active()
                        } else {
                            ut::btn_secondary_active()
                        }
                    })
                    .scale(0.96)
                })
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(
                    text(move || app.raw(zh, en))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(move || {
                            if is_active() {
                                theme().primary_foreground
                            } else {
                                theme().secondary
                            }
                        })
                        .number_of_lines(1),
                ),
        );
    }

    let search_bar = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .child(
            ui::app_search_input_submit(
                Some("skill-store-search"),
                32.0,
                move || app.skill_store_search.get(),
                move || {
                    app.raw("搜索技能商店（如 rust, react, ui）…", "Search store skills…")
                        .to_string()
                },
                move |v| app.skill_store_search.set(v.to_owned()),
                move || {
                    app.skill_store_search.set(String::new());
                    app.skill_store_query.set(String::new());
                    app.skill_store_loading.set(false);
                    app.skill_store_error.set(None);
                    app.skill_store_results.set(skills::curated_skills());
                },
                move |v| app.search_skill_store(v.to_owned()),
                None,
            )
            .flex_1()
            .min_w(px(180.0)),
        )
        .child(store_sort_select(app, "store-skillssh-sort"))
        .child(ui::app_button_icon_loading(
            icons::SEARCH_SVG,
            move || {
                if app.skill_store_loading.get() {
                    app.raw("搜索中…", "Searching…")
                } else {
                    app.raw("搜索", "Search")
                }
            },
            ButtonVariant::Primary,
            ButtonSize::Md,
            move || app.skill_store_loading.get(),
            move || app.search_skill_store(app.skill_store_search.get_untracked()),
        ))
        .child(ui::app_button_icon(
            icons::REFRESH_SVG,
            move || app.raw("重置", "Reset"),
            ButtonVariant::Secondary,
            ButtonSize::Md,
            move || {
                app.skill_store_search.set(String::new());
                app.skill_store_query.set(String::new());
                app.skill_store_loading.set(false);
                app.skill_store_error.set(None);
                app.skill_store_sort.set(skills::StoreSkillSort::Default);
                app.skill_store_results.set(skills::curated_skills());
            },
        ));

    let empty_or_state = dynamic(move || {
        if app.skill_store_loading.get() {
            untracked(|| {
                ui::empty_state_loading(
                    move || app.raw("正在搜索 skills.sh…", "Searching skills.sh…"),
                    move || app.raw("正在获取在线技能目录", "Querying online skill catalog"),
                )
            })
        } else if let Some(err_msg) = app.skill_store_error.get() {
            untracked(|| {
                view()
                    .w_full()
                    .py(px(28.0))
                    .items_center()
                    .gap(px(12.0))
                    .child(ui::empty_state(
                        icons::INFO_SVG,
                        move || app.raw("搜索 skills.sh 失败", "Failed to search skills.sh"),
                        err_msg,
                    ))
                    .child(ui::app_button_icon(
                        icons::REFRESH_SVG,
                        move || app.raw("重试搜索", "Retry Search"),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || app.search_skill_store(app.skill_store_query.get_untracked()),
                    ))
            })
        } else {
            untracked(|| {
                ui::empty_state(
                    icons::SEARCH_SVG,
                    move || app.raw("未找到相关技能", "No skills found"),
                    move || app.raw("尝试输入其他关键词或点击分类芯片搜索", "Try a different keyword or category chip above"),
                )
            })
        }
    });

    let footer = dynamic(move || {
        let len = app.skill_store_results.with(Vec::len);
        if len == 0 {
            return view();
        }
        let q_empty = app.skill_store_query.with(|q| q.trim().is_empty());
        untracked(|| {
            let status_text = if q_empty {
                app.raw(
                    &format!("精选推荐 · 共 {len} 个"),
                    &format!("Curated · {len} skills"),
                )
            } else if len >= skills::SKILLS_SH_MAX_FETCH_LIMIT {
                app.raw(
                    &format!(
                        "已显示前 {len} 个结果（接口上限 {}，可输入 owner/repo 精确查找）",
                        skills::SKILLS_SH_MAX_FETCH_LIMIT
                    ),
                    &format!(
                        "Showing top {len} results (API cap {}; use owner/repo to narrow)",
                        skills::SKILLS_SH_MAX_FETCH_LIMIT
                    ),
                )
            } else {
                app.raw(
                    &format!("共找到 {len} 个结果"),
                    &format!("Found {len} results"),
                )
            };
            view()
                .w_full()
                .pt(px(2.0))
                .px(px(4.0))
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(status_text)
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                )
                .child(dynamic(move || {
                    if app.skill_store_meta_loading.get() {
                        untracked(|| {
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(icons::spinner(11.0, move || theme().primary))
                                .child(
                                    text(move || {
                                        app.raw(
                                            "正在获取 GitHub Star / 更新时间…",
                                            "Fetching GitHub stars & dates…",
                                        )
                                    })
                                    .text_size(px(11.5))
                                    .text_color(move || theme().muted_foreground),
                                )
                        })
                    } else {
                        untracked(|| {
                            view().child(
                                text(move || app.raw("由 skills.sh 提供支持", "Powered by skills.sh"))
                                    .text_size(px(11.5))
                                    .text_color(move || theme().muted_foreground),
                            )
                        })
                    }
                }))
        })
    });

    view()
        .w_full()
        .gap(px(12.0))
        .child(search_bar)
        .child(cat_row)
        .child(ui::virtual_grid_2col(
            move || {
                let _rev = app.skill_store_meta_rev.get();
                let sort = app.skill_store_sort.get();
                let mut list = app.skill_store_results.get();
                skills::sort_store_skills(&mut list, sort);
                list
            },
            116.0,
            |item| item.id.clone(),
            move |item| render_store_skill_card(app, item),
            empty_or_state,
        ))
        .child(footer)
}

pub fn skills_modals_overlay(app: AppStore) -> View {
    view()
        .child(git_install_modal(app))
        .child(skill_repo_manager_modal(app))
        .child(skill_detail_drawer(app))
        .child(skill_multi_select_modal(app))
        .child(skill_metadata_modal(app))
        .child(skill_add_tag_modal(app))
}

fn add_repo_action(app: AppStore) {
    let raw_url = app.skill_new_repo_url.get_untracked().trim().to_owned();
    let mut branch = app.skill_new_repo_branch.get_untracked().trim().to_owned();
    if branch.is_empty() {
        branch = "main".into();
    }
    if let Some((owner, name)) = parse_repo_owner_name(&raw_url) {
        app.mutate_store(|st| {
            skills::add_skill_repo(
                &mut st.skills.settings,
                skills::SkillRepo {
                    owner: owner.clone(),
                    name: name.clone(),
                    branch,
                    enabled: true,
                },
            );
        });
        app.skill_new_repo_url.set(String::new());
        app.show_toast(
            app.raw(
                &format!("成功添加仓库 {owner}/{name}"),
                &format!("Added repository {owner}/{name}"),
            ),
            false,
        );
    } else {
        app.show_toast(
            app.raw(
                "请输入有效的 GitHub 仓库地址（owner/repo 或完整 URL）",
                "Enter a valid GitHub repository (owner/repo or URL)",
            ),
            true,
        );
    }
}

fn skill_repo_manager_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.skill_repo_manager_open.get(),
        move || {
            let add_form = ui::section_card(
                move || app.raw("添加 GitHub 技能仓库", "Add GitHub Skill Repository"),
                view()
                    .w_full()
                    .gap(px(8.0))
                    .child(ui::field_group(
                        move || app.raw("仓库地址", "Repository URL"),
                        ui::app_input(
                            move || app.skill_new_repo_url.get(),
                            move || {
                                app.raw(
                                    "owner/repo 或 https://github.com/owner/repo",
                                    "owner/repo or https://github.com/owner/repo",
                                )
                                .to_string()
                            },
                            move |v| app.skill_new_repo_url.set(v.to_owned()),
                        )
                        .on_submit(move |_: &str| add_repo_action(app)),
                    ))
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_end()
                            .gap(px(8.0))
                            .child(view().flex_1().child(ui::field_group(
                                move || app.raw("分支", "Branch"),
                                ui::app_input(
                                    move || app.skill_new_repo_branch.get(),
                                    "main",
                                    move |v| app.skill_new_repo_branch.set(v.to_owned()),
                                )
                                .on_submit(move |_: &str| add_repo_action(app)),
                            )))
                            .child(ui::app_button_icon(
                                icons::PLUS_SVG,
                                move || app.raw("添加仓库", "Add Repo"),
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                                move || add_repo_action(app),
                            )),
                    ),
            );

            let repo_list = dynamic(move || {
                let (repos, skills_store) = app.with_store(|st| {
                    let r = if st.skills.settings.repos.is_empty() {
                        skills::default_skill_repos()
                    } else {
                        st.skills.settings.repos.clone()
                    };
                    (r, st.skills.clone())
                });
                untracked(|| {
                    let mut col = view().w_full().gap(px(6.0));
                    for repo in repos {
                        let owner = repo.owner.clone();
                        let name = repo.name.clone();
                        let branch = repo.branch.clone();
                        let tag = format!("{owner}/{name}");
                        let url = format!("https://github.com/{owner}/{name}");
                        let url_open = url.clone();
                        let count =
                            skills::discover_repo_skills(&skills_store, Some(&tag), Some("all"), None)
                                .len();
                        let del_owner = owner.clone();
                        let del_name = name.clone();
                        col = col.child(
                            view()
                                .w_full()
                                .p(px(10.0))
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .rounded(px(8.0))
                                .bg(move || theme().card)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(icons::icon(icons::GITHUB_SVG, 15.0, || {
                                            theme().foreground
                                        }))
                                        .child(
                                            view()
                                                .min_w(px(0.0))
                                                .gap(px(2.0))
                                                .child(
                                                    text(tag)
                                                        .text_size(px(13.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(move || theme().foreground)
                                                        .number_of_lines(1),
                                                )
                                                .child(
                                                    view()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px(6.0))
                                                        .child(
                                                            text(app.raw(
                                                                &format!("分支：{branch}"),
                                                                &format!("Branch: {branch}"),
                                                            ))
                                                            .text_size(px(11.0))
                                                            .text_color(move || {
                                                                theme().muted_foreground
                                                            }),
                                                        )
                                                        .child(ui::badge(
                                                            app.raw(
                                                                &format!("{count} 个技能"),
                                                                &format!("{count} skills"),
                                                            ),
                                                            BadgeTone::Neutral,
                                                        )),
                                                ),
                                        ),
                                )
                                .child(
                                    view()
                                        .flex_row()
                                        .flex_shrink_0()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(ui::app_icon_button(
                                            icons::EXTERNAL_LINK_SVG,
                                            "Open GitHub",
                                            false,
                                            move || {
                                                let _ = nsh_core::prelude::open_url(&url_open);
                                            },
                                        ))
                                        .child(ui::app_icon_button(
                                            icons::TRASH_SVG,
                                            "Remove repository",
                                            true,
                                            move || {
                                                app.mutate_store(|st| {
                                                    skills::remove_skill_repo(
                                                        &mut st.skills.settings,
                                                        &del_owner,
                                                        &del_name,
                                                    );
                                                });
                                                if app.skill_store_repo_filter.get_untracked()
                                                    == format!("{del_owner}/{del_name}")
                                                {
                                                    app.skill_store_repo_filter.set("all".into());
                                                }
                                            },
                                        )),
                                ),
                        );
                    }
                    col
                })
            });

            ui::modal_dialog(
                "skill-repo-manager-dialog",
                move || app.raw("管理技能仓库", "Manage Skill Repositories"),
                560.0,
                560.0,
                move || app.skill_repo_manager_open.set(false),
                view().w_full().gap(px(12.0)).child(add_form).child(repo_list),
                ui::app_button(
                    move || app.raw("完成", "Done"),
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || app.skill_repo_manager_open.set(false),
                ),
            )
        },
    )
}

fn git_install_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.skill_git_modal.with(Option::is_some),
        move || {
            ui::modal_dialog(
                "skill-git-dialog",
                move || app.raw("从 Git 仓库安装 Skill", "Install Skill from Git"),
                480.0,
                260.0,
                move || app.skill_git_modal.set(None),
                ui::field_group(
                    move || app.raw("Git 仓库 URL", "Git Repository URL"),
                    ui::app_input(
                        move || app.skill_git_modal.get().unwrap_or_default(),
                        "https://github.com/owner/repo 或 .../tree/branch/skills/xxx",
                        move |v| app.skill_git_modal.set(Some(v.to_owned())),
                    )
                    .on_submit(move |_: &str| app.install_skill_from_git()),
                ),
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.skill_git_modal.set(None),
                    ))
                    .child(ui::app_button(
                        move || app.raw("安装", "Install"),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || app.install_skill_from_git(),
                    )),
            )
        },
    )
}

fn skill_detail_drawer(app: AppStore) -> impl IntoElement {
    when(
        move || app.skill_detail_modal.with(Option::is_some),
        move || {
            let show_full_doc = signal(false);
            let title = move || {
                app.skill_detail_modal
                    .with(|d| d.as_ref().map(|x| x.skill.name.clone()).unwrap_or_default())
            };
            // Only re-render Markdown when the active skill/document actually changes.
            let doc_key = computed(move || {
                app.skill_detail_modal.with(|d| {
                    d.as_ref().map(|x| {
                        (
                            x.skill.id.clone(),
                            x.active_doc,
                            x.docs.len(),
                            x.docs.get(x.active_doc).map(|(n, c)| (n.clone(), c.len())),
                        )
                    })
                })
            });
            let meta_key = computed(move || {
                app.skill_detail_modal
                    .with(|d| d.as_ref().map(|x| x.skill.id.clone()))
            });

            let body = view()
                .w_full()
                .gap(px(12.0))
                .child(dynamic(move || {
                    let Some(skill_id) = meta_key.get() else {
                        return view();
                    };
                    let Some(draft_skill) = app
                        .skill_detail_modal
                        .with_untracked(|d| d.as_ref().map(|x| x.skill.clone()))
                    else {
                        return view();
                    };
                    let live_skill = app
                        .with_store(|st| st.skills.skills.iter().find(|s| s.id == skill_id).cloned())
                        .unwrap_or(draft_skill);
                    let repo_path = app.with_store(|st| skills::central_repo_path(&st.skills.settings, &app.paths()));
                    let skill_folder = repo_path.join(&live_skill.central_path);
                    let central_path_str = skill_folder.display().to_string();
                    let repo_url = skills::skill_repo_url(&live_skill.source_type, live_skill.source_ref.as_deref());
                    let source_icon = if let Some(ref url) = repo_url {
                        if url.contains("github.com") { icons::GITHUB_SVG } else { icons::GLOBE_SVG }
                    } else if live_skill.source_type == "local" {
                        icons::FOLDER_SVG
                    } else {
                        icons::FILE_TEXT_SVG
                    };
                    let source_label = extract_source_label(
                        app,
                        &live_skill.source_type,
                        live_skill.source_ref.as_deref(),
                        &live_skill.central_path,
                    );
                    let updated_str = format_relative_time(live_skill.updated_at, app);
                    let desc = live_skill
                        .get_description(&repo_path)
                        .filter(|d| !d.trim().is_empty())
                        .map(|d| d.trim().to_owned());
                    let managed = live_skill.management_enabled;
                    let sync_key = skills::skill_sync_key(&live_skill);
                    let skill_name_for_local = live_skill.name.clone();
                    let is_local_only = is_skill_local_only(app, &sync_key, &skill_name_for_local);
                    let tools = skills::skills_tools();
                    let synced_count = tools.iter().filter(|t| live_skill.is_enabled_in(**t)).count();
                    let total_tools = tools.len();

                    untracked(|| {
                        let copy_path = central_path_str.clone();
                        let open_folder = skill_folder.clone();

                        let meta_row = view()
                            .w_full()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .child(view().size(px(8.0)).flex_shrink_0().rounded_full().bg(move || {
                                if managed { ut::success() } else { theme().border }
                            }))
                            .child(if let Some(url) = repo_url.clone() {
                                ui::app_link_button(source_label, move || {
                                    let _ = nsh_core::prelude::open_url(&url);
                                })
                                .into_element()
                            } else {
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(icons::icon(source_icon, 12.0, || theme().secondary))
                                    .child(text(source_label).text_size(px(11.5)).text_color(move || theme().secondary))
                                    .into_element()
                            })
                            .child(
                                text(format!("· {updated_str}"))
                                    .text_size(px(11.5))
                                    .text_color(move || theme().muted_foreground),
                            )
                            .child(is_local_only.then(|| local_only_badge(app)));

                        let path_card = view()
                            .w_full()
                            .p(px(8.0))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .rounded(px(8.0))
                            .bg(move || theme().sidebar)
                            .border_1()
                            .border_color(move || theme().border)
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(icons::icon(icons::FOLDER_SVG, 13.0, || theme().muted_foreground))
                                    .child(
                                        text(central_path_str)
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .text_size(px(11.5))
                                            .text_color(move || theme().secondary)
                                            .number_of_lines(1),
                                    ),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .flex_shrink_0()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(ui::app_compact_action_pill(
                                        icons::COPY_SVG,
                                        app.raw("复制", "Copy"),
                                        false,
                                        move || {
                                            let c = copy_path.clone();
                                            app.spawn_app(async move {
                                                let _ = nsh_core::prelude::set_clipboard_text(c).await;
                                            });
                                            app.show_toast(app.raw("已复制路径", "Path copied"), false);
                                        },
                                    ))
                                    .child(ui::app_compact_action_pill(
                                        icons::EXTERNAL_LINK_SVG,
                                        app.raw("打开", "Open"),
                                        false,
                                        move || open_skill_dir_safely(app, &open_folder),
                                    )),
                            );

                        let repo_card = repo_url.map(|url| {
                            let url_text = url.clone();
                            let url_copy = url.clone();
                            let url_btn = url.clone();
                            view()
                                .w_full()
                                .p(px(8.0))
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .rounded(px(8.0))
                                .bg(move || theme().sidebar)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(
                                    button()
                                        .test_id("skill-drawer-repo-link")
                                        .tooltip(ui::app_tooltip(url.clone()))
                                        .on_press(move || {
                                            let _ = nsh_core::prelude::open_url(&url);
                                        })
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(icons::icon(source_icon, 13.0, ut::accent_text))
                                        .child(
                                            text(url_text)
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .text_size(px(11.5))
                                                .font_weight(FontWeight::NORMAL)
                                                .text_color(ut::accent_text)
                                                .number_of_lines(1),
                                        ),
                                )
                                .child(
                                    view()
                                        .flex_row()
                                        .flex_shrink_0()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(ui::app_compact_action_pill(
                                            icons::COPY_SVG,
                                            app.raw("复制", "Copy"),
                                            false,
                                            move || {
                                                let c = url_copy.clone();
                                                app.spawn_app(async move {
                                                    let _ = nsh_core::prelude::set_clipboard_text(c).await;
                                                });
                                                app.show_toast(app.raw("已复制仓库链接", "Repo URL copied"), false);
                                            },
                                        ))
                                        .child(ui::app_compact_action_pill(
                                            icons::EXTERNAL_LINK_SVG,
                                            app.raw("打开仓库", "Open Repo"),
                                            false,
                                            move || {
                                                let _ = nsh_core::prelude::open_url(&url_btn);
                                            },
                                        )),
                                )
                        });

                        let sync_key_tog = sync_key.clone();
                        let skill_name_tog = skill_name_for_local.clone();
                        let local_only_card = view()
                            .w_full()
                            .p(px(10.0))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .rounded(px(8.0))
                            .bg(move || theme().sidebar)
                            .border_1()
                            .border_color(move || theme().border)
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
                                            .child(icons::icon(icons::LOCK_SVG, 12.5, move || {
                                                if is_local_only {
                                                    ut::warning()
                                                } else {
                                                    theme().muted_foreground
                                                }
                                            }))
                                            .child(
                                                text(move || {
                                                    app.raw(
                                                        "仅本机保留（不同步）",
                                                        "Local Only (Do Not Sync)",
                                                    )
                                                })
                                                .text_size(px(12.5))
                                                .line_height(ui::safe_line_height(12.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(move || theme().foreground),
                                            ),
                                    )
                                    .child(
                                        text(move || {
                                            app.raw(
                                                "不纳入本地/WebDAV/S3 备份，云端恢复时也不会被覆盖或删除（仅存本机 sync.json）",
                                                "Excluded from backups and preserved on cloud restore (stored in local sync.json)",
                                            )
                                        })
                                        .text_size(px(11.0))
                                        .line_height(px(15.5))
                                        .text_color(move || theme().muted_foreground),
                                    ),
                            )
                            .child(
                                ui::app_switch(
                                    move || is_local_only,
                                    "Local Only (Do Not Sync)",
                                    move |next| {
                                        app.update_settings(|s| {
                                            s.set_skill_excluded_from_backup(&sync_key_tog, next);
                                            if !next {
                                                s.set_skill_excluded_from_backup(
                                                    &skill_name_tog,
                                                    false,
                                                );
                                            }
                                        });
                                        app.show_toast(
                                            app.raw(
                                                if next {
                                                    "已设为仅本机（不同步）"
                                                } else {
                                                    "已恢复参与备份与同步"
                                                },
                                                if next {
                                                    "Marked as Local Only (excluded from sync)"
                                                } else {
                                                    "Re-enabled for backup and sync"
                                                },
                                            ),
                                            false,
                                        );
                                    },
                                )
                                .test_id("skill-drawer-local-only-switch"),
                            );

                        let mut tool_grid = view()
                            .test_id("skill-drawer-tool-grid")
                            .w_full()
                            .min_w(px(0.0))
                            .gap(px(6.0));
                        for chunk in tools.chunks(3) {
                            let mut row = view()
                                .w_full()
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .gap(px(6.0));
                            for &tool in chunk {
                                let id_sw = skill_id.clone();
                                let is_on = live_skill.is_enabled_in(tool);
                                row = row.child(
                                    view().flex_1().min_w(px(0.0)).child(
                                        button()
                                            .test_id(&format!("skill-drawer-tool-{}", tool.key()))
                                            .selected(move || is_on)
                                            .on_press(move || app.toggle_skill_tool(&id_sw, tool))
                                            .w_full()
                                            .min_w(px(0.0))
                                            .h(px(34.0))
                                            .px(px(9.0))
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.0))
                                            .rounded(px(7.0))
                                            .cursor(Cursor::Pointer)
                                            .transition()
                                            .duration(150.0)
                                            .ease_out()
                                            .bg(move || if is_on { ut::accent_subtle() } else { theme().sidebar })
                                            .border_1()
                                            .border_color(move || if is_on { ut::accent_border() } else { theme().border })
                                            .hover(|s| s.opacity(0.9))
                                            .active(|s| s.scale(0.97))
                                            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                                            .child(view().size(px(6.0)).flex_shrink_0().rounded_full().bg(move || {
                                                if is_on { ut::success() } else { theme().border }
                                            }))
                                            .child(icons::icon(icons::tool_icon(tool), 13.0, move || {
                                                if is_on { ut::accent_text() } else { theme().secondary }
                                            }))
                                            .child(
                                                text(move || app.tool_name(tool))
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .text_size(px(11.5))
                                                    .font_weight(if is_on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                                                    .text_color(move || if is_on { theme().foreground } else { theme().secondary })
                                                    .number_of_lines(1),
                                            ),
                                    ),
                                );
                            }
                            for _ in chunk.len()..3 {
                                row = row.child(view().flex_1().min_w(px(0.0)));
                            }
                            tool_grid = tool_grid.child(row);
                        }

                        let sid_for_meta = skill_id.clone();
                        let group_str = live_skill.user_group.clone().unwrap_or_default();
                        let note_str = live_skill.user_note.clone().unwrap_or_default();
                        let group_for_edit = group_str.clone();
                        let note_for_edit = note_str.clone();
                        let meta_card = view()
                            .w_full()
                            .p(px(10.0))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .rounded(px(8.0))
                            .bg(move || theme().sidebar)
                            .border_1()
                            .border_color(move || theme().border)
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .gap(px(3.0))
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                text(move || app.raw("分组", "Group"))
                                                    .text_size(px(11.5))
                                                    .text_color(move || theme().muted_foreground),
                                            )
                                            .child(
                                                text(if group_str.is_empty() {
                                                    app.raw("未分组", "Ungrouped").to_string()
                                                } else {
                                                    group_str
                                                })
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(move || theme().foreground)
                                                .number_of_lines(1),
                                            ),
                                    )
                                    .child((!note_str.is_empty()).then(|| {
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                text(move || app.raw("备注", "Note"))
                                                    .text_size(px(11.5))
                                                    .text_color(move || theme().muted_foreground),
                                            )
                                            .child(
                                                text(note_str)
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .text_size(px(12.0))
                                                    .text_color(move || theme().secondary)
                                                    .number_of_lines(2),
                                            )
                                    })),
                            )
                            .child(
                                ui::app_compact_action_pill(
                                    icons::PENCIL_SVG,
                                    app.raw("编辑", "Edit"),
                                    false,
                                    move || {
                                        app.skill_metadata_modal.set(Some(SkillMetadataDraft {
                                            skill_id: sid_for_meta.clone(),
                                            group: group_for_edit.clone(),
                                            note: note_for_edit.clone(),
                                        }));
                                    },
                                )
                                .test_id("skill-drawer-edit-meta"),
                            );

                        let sid_for_add_tag = skill_id.clone();
                        let mut tags_row = view().w_full().flex_row().flex_wrap().items_center().gap(px(5.0));
                        for tag in &live_skill.tags {
                            let sid_rm = skill_id.clone();
                            let tag_rm = tag.clone();
                            let tag_label = tag.clone();
                            tags_row = tags_row.child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(3.0))
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(999.0))
                                    .bg(ut::accent_subtle)
                                    .border_1()
                                    .border_color(ut::accent_border)
                                    .child(
                                        text(tag_label)
                                            .text_size(px(11.0))
                                            .text_color(ut::accent_text),
                                    )
                                    .child(
                                        button()
                                            .test_id(&format!("skill-drawer-rm-tag-{tag_rm}"))
                                            .on_press(move || app.remove_skill_tag(&sid_rm, &tag_rm))
                                            .p(px(1.0))
                                            .cursor(Cursor::Pointer)
                                            .child(icons::icon(icons::X_SVG, 10.0, ut::accent_text)),
                                    ),
                            );
                        }
                        tags_row = tags_row.child(
                            ui::app_compact_action_pill(
                                icons::PLUS_SVG,
                                app.raw("添加标签", "Add Tag"),
                                false,
                                move || {
                                    app.skill_add_tag_modal.set(Some(SkillAddTagDraft {
                                        skill_id: sid_for_add_tag.clone(),
                                        tag: String::new(),
                                    }));
                                },
                            )
                            .test_id("skill-drawer-add-tag"),
                        );

                        let tags_section = view()
                            .w_full()
                            .gap(px(6.0))
                            .child(
                                text(move || app.raw("标签", "Tags"))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                            )
                            .child(tags_row);

                        view()
                            .w_full()
                            .gap(px(12.0))
                            .child(meta_row)
                            .child(desc.map(|d| {
                                text(d)
                                    .text_size(px(12.5))
                                    .line_height(px(18.0))
                                    .text_color(move || theme().secondary)
                            }))
                            .child(path_card)
                            .child(repo_card)
                            .child(meta_card)
                            .child(local_only_card)
                            .child(tags_section)
                            .child(
                                view()
                                    .w_full()
                                    .pt(px(4.0))
                                    .gap(px(7.0))
                                    .child(
                                        view()
                                            .w_full()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                text(move || app.raw("分发工具", "Synced Tools"))
                                                    .text_size(px(12.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(move || theme().foreground),
                                            )
                                            .child(
                                                text(move || {
                                                    app.raw(
                                                        &format!("已同步 {synced_count} / {total_tools} 个工具"),
                                                        &format!("{synced_count} / {total_tools} synced"),
                                                    )
                                                })
                                                .text_size(px(11.5))
                                                .text_color(move || theme().muted_foreground),
                                            ),
                                    )
                                    .child(tool_grid),
                            )
                    })
                }))
                .child(dynamic(move || {
                    let _ = doc_key.get();
                    let expand_full = show_full_doc.get();
                    let Some((doc_names, active, doc_content)) = app.skill_detail_modal.with_untracked(|d| {
                        let x = d.as_ref()?;
                        let names: Vec<(usize, String)> = x
                            .docs
                            .iter()
                            .enumerate()
                            .map(|(i, (n, _))| (i, n.clone()))
                            .collect();
                        let content = x
                            .docs
                            .get(x.active_doc)
                            .map(|(_, c)| c.clone())
                            .unwrap_or_default();
                        Some((names, x.active_doc, content))
                    }) else {
                        return view();
                    };

                    untracked(|| {
                        let has_multi_docs = doc_names.len() > 1;
                        let mut pills = view().flex_row().flex_wrap().gap(px(5.0));
                        if has_multi_docs {
                            for (i, n) in doc_names {
                                pills = pills.child(ui::app_pill_button(
                                    n,
                                    move || i == active,
                                    move || {
                                        show_full_doc.set(false);
                                        app.skill_detail_modal.update(|d| {
                                            if let Some(x) = d.as_mut() {
                                                x.active_doc = i;
                                            }
                                        });
                                    },
                                ));
                            }
                        } else if let Some((_, single_name)) = doc_names.into_iter().next() {
                            pills = pills.child(
                                text(single_name)
                                    .text_size(px(11.5))
                                    .text_color(move || theme().muted_foreground),
                            );
                        }

                        let (fm_meta, md_body) = strip_yaml_frontmatter(&doc_content);
                        let extra_meta: Vec<(String, String)> = fm_meta
                            .into_iter()
                            .filter(|(k, _)| {
                                !k.eq_ignore_ascii_case("name")
                                    && !k.eq_ignore_ascii_case("description")
                            })
                            .collect();
                        let is_large = md_body.len() > SKILL_DOC_PREVIEW_BYTES;
                        let total_kb = (md_body.len() / 1024).max(1);
                        let displayed_md = if is_large && !expand_full {
                            ui::truncate_utf8_preview(&md_body, SKILL_DOC_PREVIEW_BYTES)
                                .0
                                .to_owned()
                        } else {
                            md_body
                        };

                        let mut doc_card = view()
                            .w_full()
                            .min_w(px(0.0))
                            .p(px(12.0))
                            .gap(px(10.0))
                            .rounded(px(8.0))
                            .bg(move || theme().sidebar)
                            .border_1()
                            .border_color(move || theme().border)
                            .overflow_hidden();
                        if !extra_meta.is_empty() {
                            let mut meta_bar = view()
                                .w_full()
                                .pb(px(8.0))
                                .border_b_1()
                                .border_color(move || theme().border)
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(5.0));
                            for (k, v) in extra_meta.into_iter().take(6) {
                                meta_bar = meta_bar.child(ui::badge(
                                    format!("{k}: {v}"),
                                    BadgeTone::Neutral,
                                ));
                            }
                            doc_card = doc_card.child(meta_bar);
                        }
                        doc_card = doc_card.child(ui::app_markdown_view(Some(
                            SharedString::from(displayed_md),
                        )));
                        if is_large {
                            doc_card = doc_card.child(
                                view()
                                    .w_full()
                                    .pt(px(8.0))
                                    .border_t_1()
                                    .border_color(move || theme().border)
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        text(move || {
                                            if expand_full {
                                                app.raw(
                                                    &format!("已展开全文（{total_kb} KB）"),
                                                    &format!("Showing full document ({total_kb} KB)"),
                                                )
                                            } else {
                                                app.raw(
                                                    &format!("已预览前 20 KB（共 {total_kb} KB）"),
                                                    &format!("Previewing first 20 KB ({total_kb} KB total)"),
                                                )
                                            }
                                        })
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground),
                                    )
                                    .child(
                                        ui::app_button(
                                            move || {
                                                if expand_full {
                                                    app.raw("收起为预览", "Collapse Preview")
                                                } else {
                                                    app.raw("展开全文", "Show Full Document")
                                                }
                                            },
                                            ButtonVariant::Secondary,
                                            ButtonSize::Sm,
                                            move || show_full_doc.set(!expand_full),
                                        )
                                        .test_id("skill-drawer-show-full-doc"),
                                    ),
                            );
                        }

                        view()
                            .w_full()
                            .gap(px(8.0))
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .child(
                                        text(move || app.raw("文档", "Documents"))
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(pills),
                            )
                            .child(doc_card)
                    })
                }));

            let footer = dynamic(move || {
                let Some(draft) = app.skill_detail_modal.get() else {
                    return view();
                };
                let sid = draft.skill.id.clone();
                let sname = draft.skill.name.clone();
                let live_skill = app
                    .with_store(|st| st.skills.skills.iter().find(|s| s.id == sid).cloned())
                    .unwrap_or_else(|| draft.skill.clone());
                let managed = live_skill.management_enabled;
                let repo_path = app.with_store(|st| skills::central_repo_path(&st.skills.settings, &app.paths()));
                let folder = repo_path.join(&live_skill.central_path);
                let sid_upd = sid.clone();
                let sid_tog = sid.clone();
                let sid_del = sid.clone();
                untracked(|| {
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    ui::app_button_icon_loading(
                                        icons::REFRESH_SVG,
                                        move || app.raw("更新", "Update"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Md,
                                        move || app.skills_busy_action.get() == Some("update_single"),
                                        move || app.update_single_skill(sid_upd.clone()),
                                    )
                                    .test_id("skill-drawer-update-btn")
                                    .disabled(move || app.skills_busy.get()),
                                )
                                .child(ui::app_button_icon(
                                    icons::FOLDER_SVG,
                                    move || app.raw("打开目录", "Open Folder"),
                                    ButtonVariant::Secondary,
                                    ButtonSize::Md,
                                    move || open_skill_dir_safely(app, &folder),
                                ))
                                .child(ui::app_button_icon(
                                    icons::POWER_SVG,
                                    move || {
                                        if managed {
                                            app.raw("禁用", "Disable")
                                        } else {
                                            app.raw("启用", "Enable")
                                        }
                                    },
                                    ButtonVariant::Secondary,
                                    ButtonSize::Md,
                                    move || app.toggle_skill_management(&sid_tog, !managed),
                                ))
                                .child(ui::app_button_icon(
                                    icons::TRASH_SVG,
                                    move || app.raw("删除", "Delete"),
                                    ButtonVariant::Danger,
                                    ButtonSize::Md,
                                    move || {
                                        app.confirm_modal.set(Some(ConfirmModal {
                                            title: app.raw("删除 Skill", "Delete Skill"),
                                            message: app.raw(
                                                &format!("确定要删除 Skill「{sname}」吗？"),
                                                &format!("Delete skill \"{sname}\"?"),
                                            ),
                                            action: ConfirmAction::DeleteSkill(sid_del.clone()),
                                        }));
                                    },
                                )),
                        )
                        .child(ui::app_button(
                            move || app.raw("关闭", "Close"),
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || app.skill_detail_modal.set(None),
                        ))
                })
            });

            ui::detail_drawer(
                "skill-detail-dialog",
                title,
                move || app.skill_detail_modal.set(None),
                body,
                footer,
            )
        },
    )
}

fn skill_multi_select_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.skill_multi_select_modal.with(Option::is_some),
        move || {
            let title = move || {
                app.skill_multi_select_modal
                    .with(|m| m.as_ref().map(|x| x.title.clone()).unwrap_or_default())
            };
            let subtitle = move || {
                app.skill_multi_select_modal
                    .with(|m| m.as_ref().map(|x| x.subtitle.clone()).unwrap_or_default())
            };

            let subbar = view()
                .w_full()
                .gap(px(10.0))
                .child(
                    text(subtitle)
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(move || theme().secondary),
                )
                .child(ui::app_search_input(
                    Some("skill-multi-select-search"),
                    32.0,
                    move || app.skill_multi_select_search.get(),
                    move || app.raw("搜索技能…", "Search skills…").to_string(),
                    move |v| app.skill_multi_select_search.set(v.to_owned()),
                    move || app.skill_multi_select_search.set(String::new()),
                    None,
                ))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    ui::app_button(
                                        move || app.raw("全选", "Select All"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Sm,
                                        move || {
                                            let Some((items, busy)) =
                                                app.skill_multi_select_modal.with_untracked(|m| {
                                                    m.as_ref().map(|x| (x.items.clone(), x.busy))
                                                })
                                            else {
                                                return;
                                            };
                                            if busy {
                                                return;
                                            }
                                            let q = app
                                                .skill_multi_select_search
                                                .get_untracked()
                                                .trim()
                                                .to_lowercase();
                                            app.skill_multi_select_selected.update(|sel| {
                                                for it in &items {
                                                    if q.is_empty()
                                                        || it.name.to_lowercase().contains(&q)
                                                        || it.subtitle.to_lowercase().contains(&q)
                                                        || it
                                                            .description
                                                            .as_deref()
                                                            .is_some_and(|d| {
                                                                d.to_lowercase().contains(&q)
                                                            })
                                                    {
                                                        sel.insert(it.key.clone());
                                                    }
                                                }
                                            });
                                        },
                                    )
                                    .test_id("skill-multi-select-all"),
                                )
                                .child(
                                    ui::app_button(
                                        move || app.raw("反选", "Invert"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Sm,
                                        move || {
                                            let Some((items, busy)) =
                                                app.skill_multi_select_modal.with_untracked(|m| {
                                                    m.as_ref().map(|x| (x.items.clone(), x.busy))
                                                })
                                            else {
                                                return;
                                            };
                                            if busy {
                                                return;
                                            }
                                            let q = app
                                                .skill_multi_select_search
                                                .get_untracked()
                                                .trim()
                                                .to_lowercase();
                                            let visible: Vec<String> = items
                                                .iter()
                                                .filter(|it| {
                                                    q.is_empty()
                                                        || it.name.to_lowercase().contains(&q)
                                                        || it.subtitle.to_lowercase().contains(&q)
                                                        || it
                                                            .description
                                                            .as_deref()
                                                            .is_some_and(|d| {
                                                                d.to_lowercase().contains(&q)
                                                            })
                                                })
                                                .map(|it| it.key.clone())
                                                .collect();
                                            app.skill_multi_select_selected.update(|sel| {
                                                invert_selected_keys(sel, &visible);
                                            });
                                        },
                                    )
                                    .test_id("skill-multi-invert"),
                                )
                                .child(
                                    ui::app_button(
                                        move || app.raw("清空", "Clear"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Sm,
                                        move || {
                                            let busy = app.skill_multi_select_modal.with_untracked(|m| {
                                                m.as_ref().is_some_and(|x| x.busy)
                                            });
                                            if !busy {
                                                app.skill_multi_select_selected
                                                    .set(std::collections::HashSet::new());
                                            }
                                        },
                                    )
                                    .test_id("skill-multi-clear"),
                                ),
                        )
                        .child(
                            text(move || {
                                let sel = app.skill_multi_select_selected.with(|s| s.len());
                                let tot = app
                                    .skill_multi_select_modal
                                    .with(|m| m.as_ref().map(|x| x.items.len()).unwrap_or(0));
                                app.raw(
                                    &format!("已选 {sel} / {tot}"),
                                    &format!("Selected {sel} / {tot}"),
                                )
                            })
                            .text_size(px(12.0))
                            .text_color(move || theme().secondary),
                        ),
                );

            // Track only modal items/mode/busy and search query — NEVER `selected_keys` —
            // so toggling checkboxes never rebuilds the list DOM or resets scroll position.
            let body = view()
                .test_id("skill-multi-select-list")
                .w_full()
                .min_w(px(0.0))
                .child(dynamic(move || {
                    let Some((items, busy, del)) = app.skill_multi_select_modal.with(|m| {
                        m.as_ref().map(|x| {
                            (
                                x.items.clone(),
                                x.busy,
                                matches!(x.mode, SkillMultiSelectMode::BatchDelete),
                            )
                        })
                    }) else {
                        return view();
                    };
                    let q = app.skill_multi_select_search.get().trim().to_lowercase();
                    let filtered: Vec<_> = items
                        .into_iter()
                        .filter(|it| {
                            q.is_empty()
                                || it.name.to_lowercase().contains(&q)
                                || it.subtitle.to_lowercase().contains(&q)
                                || it
                                    .description
                                    .as_deref()
                                    .is_some_and(|d| d.to_lowercase().contains(&q))
                        })
                        .collect();
                    untracked(|| {
                        let mut list = view().w_full().min_w(px(0.0)).gap(px(6.0));
                        if filtered.is_empty() {
                            return list.child(
                                view()
                                    .w_full()
                                    .py(px(32.0))
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        text(move || {
                                            app.raw("没有匹配的技能", "No matching skills")
                                        })
                                        .text_size(px(12.5))
                                        .text_color(move || theme().muted_foreground),
                                    ),
                            );
                        }
                        for (idx, item) in filtered.into_iter().enumerate() {
                            let key_checked = item.key.clone();
                            let key_box_border = item.key.clone();
                            let key_box_bg = item.key.clone();
                            let key_check_icon = item.key.clone();
                            let key_row_bg = item.key.clone();
                            let key_row_border = item.key.clone();
                            let key_toggle = item.key.clone();

                            let mut title_row = view()
                                .w_full()
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    text(item.name)
                                        .min_w(px(0.0))
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(move || theme().foreground)
                                        .number_of_lines(1),
                                );
                            if let Some(b) = item.badge {
                                title_row = title_row.child(ui::badge(b, BadgeTone::Accent));
                            }
                            let mut info = view()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(2.0))
                                .child(title_row)
                                .child(
                                    text(item.subtitle)
                                        .w_full()
                                        .min_w(px(0.0))
                                        .text_size(px(11.5))
                                        .text_color(move || theme().muted_foreground)
                                        .number_of_lines(1),
                                );
                            if let Some(desc) =
                                item.description.filter(|d| !d.trim().is_empty())
                            {
                                info = info.child(
                                    text(desc.trim().to_owned())
                                        .w_full()
                                        .min_w(px(0.0))
                                        .text_size(px(11.5))
                                        .text_color(move || theme().secondary)
                                        .number_of_lines(1),
                                );
                            }
                            list = list.child(
                                view()
                                    .test_id(&format!("skill-multi-row-{idx}"))
                                    .role(AccessibilityRole::Checkbox)
                                    .focusable(true)
                                    .on_press(move || {
                                        if busy {
                                            return;
                                        }
                                        app.skill_multi_select_selected.update(|sel| {
                                            if !sel.remove(&key_toggle) {
                                                sel.insert(key_toggle.clone());
                                            }
                                        });
                                    })
                                    .w_full()
                                    .min_w(px(0.0))
                                    .px(px(12.0))
                                    .py(px(10.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.0))
                                    .rounded(px(8.0))
                                    .cursor(Cursor::Pointer)
                                    .bg(move || {
                                        let on = app
                                            .skill_multi_select_selected
                                            .with(|s| s.contains(&key_row_bg));
                                        if on {
                                            if del {
                                                ut::danger_subtle()
                                            } else {
                                                ut::accent_subtle()
                                            }
                                        } else {
                                            theme().card
                                        }
                                    })
                                    .border_1()
                                    .border_color(move || {
                                        let on = app
                                            .skill_multi_select_selected
                                            .with(|s| s.contains(&key_row_border));
                                        if on {
                                            if del {
                                                theme().destructive
                                            } else {
                                                ut::accent_border()
                                            }
                                        } else {
                                            theme().border
                                        }
                                    })
                                    .hover(|s| s.bg(ut::row_hover))
                                    .focus_visible(|s| {
                                        s.outline(px(2.0)).outline_color(move || theme().ring)
                                    })
                                    .child(
                                        view()
                                            .size(px(16.0))
                                            .flex_shrink_0()
                                            .rounded(px(4.0))
                                            .items_center()
                                            .justify_center()
                                            .border_1()
                                            .border_color(move || {
                                                let on = app
                                                    .skill_multi_select_selected
                                                    .with(|s| s.contains(&key_box_border));
                                                if on {
                                                    if del {
                                                        theme().destructive
                                                    } else {
                                                        theme().primary
                                                    }
                                                } else {
                                                    theme().border
                                                }
                                            })
                                            .bg(move || {
                                                let on = app
                                                    .skill_multi_select_selected
                                                    .with(|s| s.contains(&key_box_bg));
                                                if on {
                                                    if del {
                                                        theme().destructive
                                                    } else {
                                                        theme().primary
                                                    }
                                                } else {
                                                    theme().background
                                                }
                                            })
                                            .child(when(
                                                move || {
                                                    app.skill_multi_select_selected
                                                        .with(|s| s.contains(&key_check_icon))
                                                },
                                                move || {
                                                    icons::icon(icons::CHECK_SVG, 11.0, move || {
                                                        theme().primary_foreground
                                                    })
                                                },
                                            )),
                                    )
                                    .child(info),
                            );
                            let _ = key_checked;
                        }
                        list
                    })
                }));

            let footer = view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(ui::app_button(
                    move || app.raw("取消", "Cancel"),
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || app.close_skill_multi_select_modal(),
                ))
                .child(dynamic(move || {
                    let (del, busy) = app.skill_multi_select_modal.with(|m| {
                        m.as_ref()
                            .map(|x| (matches!(x.mode, SkillMultiSelectMode::BatchDelete), x.busy))
                            .unwrap_or((true, false))
                    });
                    untracked(move || {
                        if del {
                            ui::app_button_icon(
                                icons::TRASH_SVG,
                                move || {
                                    let sel = app.skill_multi_select_selected.with(|s| s.len());
                                    app.raw(
                                        &format!("删除选中 ({sel})"),
                                        &format!("Delete selected ({sel})"),
                                    )
                                },
                                ButtonVariant::Danger,
                                ButtonSize::Md,
                                move || app.confirm_skill_multi_select_action(),
                            )
                            .test_id("skill-multi-confirm-delete")
                            .disabled(move || {
                                busy || app.skill_multi_select_selected.with(|s| s.is_empty())
                            })
                        } else {
                            ui::app_button_icon_loading(
                                icons::DOWNLOAD_SVG,
                                move || {
                                    let sel = app.skill_multi_select_selected.with(|s| s.len());
                                    app.raw(
                                        &format!("安装选中 ({sel})"),
                                        &format!("Install selected ({sel})"),
                                    )
                                },
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                                move || busy,
                                move || app.confirm_skill_multi_select_action(),
                            )
                            .test_id("skill-multi-confirm-install")
                            .disabled(move || {
                                busy || app.skill_multi_select_selected.with(|s| s.is_empty())
                            })
                        }
                    })
                }));

            ui::modal_dialog_with_subbar(
                "skill-multi-select-dialog",
                title,
                580.0,
                580.0,
                move || app.close_skill_multi_select_modal(),
                subbar,
                body,
                footer,
            )
        },
    )
}

fn skill_metadata_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.skill_metadata_modal.with(Option::is_some),
        move || {
            let body = view()
                .w_full()
                .gap(px(12.0))
                .child(ui::field_group(
                    move || app.raw("分组", "Group"),
                    ui::app_input(
                        move || {
                            app.skill_metadata_modal
                                .with(|d| d.as_ref().map(|x| x.group.clone()).unwrap_or_default())
                        },
                        "例如：开发工具、设计规范",
                        move |v| {
                            app.skill_metadata_modal.update(|d| {
                                if let Some(x) = d.as_mut() {
                                    x.group = v.to_owned();
                                }
                            });
                        },
                    ),
                ))
                .child(ui::field_group(
                    move || app.raw("备注", "Note"),
                    ui::app_input(
                        move || {
                            app.skill_metadata_modal
                                .with(|d| d.as_ref().map(|x| x.note.clone()).unwrap_or_default())
                        },
                        "添加个人使用备注…",
                        move |v| {
                            app.skill_metadata_modal.update(|d| {
                                if let Some(x) = d.as_mut() {
                                    x.note = v.to_owned();
                                }
                            });
                        },
                    )
                    .on_submit(move |_: &str| app.save_skill_metadata()),
                ));

            ui::modal_dialog(
                "skill-metadata-dialog",
                move || app.raw("编辑分组与备注", "Edit Group & Note"),
                440.0,
                300.0,
                move || app.skill_metadata_modal.set(None),
                body,
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.skill_metadata_modal.set(None),
                    ))
                    .child(
                        ui::app_button(
                            move || app.raw("保存", "Save"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || app.save_skill_metadata(),
                        )
                        .test_id("skill-metadata-save"),
                    ),
            )
        },
    )
}

fn skill_add_tag_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.skill_add_tag_modal.with(Option::is_some),
        move || {
            ui::modal_dialog(
                "skill-add-tag-dialog",
                move || app.raw("添加标签", "Add Tag"),
                380.0,
                230.0,
                move || app.skill_add_tag_modal.set(None),
                ui::field_group(
                    move || app.raw("标签名称", "Tag Name"),
                    ui::app_input(
                        move || {
                            app.skill_add_tag_modal
                                .with(|d| d.as_ref().map(|x| x.tag.clone()).unwrap_or_default())
                        },
                        "例如：frontend、review",
                        move |v| {
                            app.skill_add_tag_modal.update(|d| {
                                if let Some(x) = d.as_mut() {
                                    x.tag = v.to_owned();
                                }
                            });
                        },
                    )
                    .on_submit(move |_: &str| app.save_skill_add_tag()),
                ),
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.skill_add_tag_modal.set(None),
                    ))
                    .child(
                        ui::app_button(
                            move || app.raw("添加", "Add"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || app.save_skill_add_tag(),
                        )
                        .test_id("skill-add-tag-save"),
                    ),
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::strip_yaml_frontmatter;

    #[test]
    fn strip_frontmatter_standard_skill_md() {
        let raw = "---\nname: apple-design\ndescription: Apple HIG design review\nversion: 1.2.0\n---\n\n# Apple Design\n\nBody text.";
        let (meta, body) = strip_yaml_frontmatter(raw);
        assert_eq!(meta.len(), 3);
        assert_eq!(meta[0], ("name".into(), "apple-design".into()));
        assert_eq!(meta[2], ("version".into(), "1.2.0".into()));
        assert_eq!(body, "# Apple Design\n\nBody text.");
    }

    #[test]
    fn strip_frontmatter_bom_crlf_and_block_scalar() {
        let raw = "\u{feff}---\r\nname: demo\r\ndescription: |\r\n  line one\r\n  line two\r\nauthor: Alice\r\n---\r\n# Heading\r\nParagraph";
        let (meta, body) = strip_yaml_frontmatter(raw);
        assert_eq!(meta.len(), 3);
        assert_eq!(meta[1], ("description".into(), "line one line two".into()));
        assert_eq!(meta[2], ("author".into(), "Alice".into()));
        assert!(body.starts_with("# Heading"));
    }

    #[test]
    fn strip_frontmatter_preserves_body_thematic_break() {
        let raw = "---\nname: demo\n---\n# Title\n\n---\n\nAfter rule.";
        let (meta, body) = strip_yaml_frontmatter(raw);
        assert_eq!(meta.len(), 1);
        assert!(body.contains("\n\n---\n\nAfter rule."));
    }

    #[test]
    fn strip_frontmatter_passthrough_plain_markdown() {
        let raw = "# Plain Title\n\nNo frontmatter here.\n\n---\nStill body.";
        let (meta, body) = strip_yaml_frontmatter(raw);
        assert!(meta.is_empty());
        assert_eq!(body, raw);
    }

    #[test]
    fn skill_query_and_invert_selection_helpers() {
        let mut sk = super::Skill::new("demo-skill", "demo-skill");
        sk.user_group = Some("frontend".into());
        sk.user_note = Some("great for tailwind".into());
        sk.tags = vec!["ui".into(), "react".into()];
        assert!(super::skill_matches_query(&sk, "demo"));
        assert!(super::skill_matches_query(&sk, "frontend"));
        assert!(super::skill_matches_query(&sk, "tailwind"));
        assert!(super::skill_matches_query(&sk, "react"));
        assert!(!super::skill_matches_query(&sk, "rust-backend"));

        let mut selected: std::collections::HashSet<String> =
            ["a".to_string(), "b".to_string()].into_iter().collect();
        let visible = vec!["b".to_string(), "c".to_string()];
        super::invert_selected_keys(&mut selected, &visible);
        assert!(selected.contains("a"));
        assert!(!selected.contains("b"));
        assert!(selected.contains("c"));
    }
}
