use std::path::Path;

use aitoolplus_core::skills::{self, Skill, StoreSkillItem};
use aitoolplus_core::tools::ToolId;
use gpui::{Context, IntoElement, div, prelude::*, px, uniform_list};

use crate::components::{
    BadgeKind, ButtonVariant, badge, button_l, button_with_icon_l, button_with_icon_loading_l, input_container,
    section_title, segmented_pill_selector,
};
use crate::text_input::TextInput;
use crate::workspace::Workspace;

use super::{
    SkillDetailState, SkillMultiSelectItem, SkillMultiSelectModalState, SkillMultiSelectMode,
    SkillStoreSource, SkillsPageTab, modal_scaffold_custom, modal_scaffold_sized,
};

pub const RECOMMENDED_SKILLS: &[(&str, &str, &str)] = &[
    ("ponytail", "极简开发原则", "https://github.com/ponytail-ai/ponytail.git"),
    ("gpui-kit", "GPUI Kit 设计规范", "https://github.com/gpui-kit/skills.git"),
    ("git-commit-helper", "Git 规范提交助手", "https://github.com/skills/git-commit-helper.git"),
    ("code-reviewer", "代码审查专家", "https://github.com/skills/code-reviewer.git"),
];

fn format_installs(installs: u64) -> String {
    if installs >= 1_000_000 {
        format!("{:.1}M", installs as f64 / 1_000_000.0)
    } else if installs >= 1_000 {
        format!("{:.1}k", installs as f64 / 1_000.0)
    } else {
        installs.to_string()
    }
}

fn format_relative_time(timestamp_ms: i64, i: &crate::i18n::I18n) -> String {
    let now = chrono::Utc::now().timestamp_millis();
    let diff_ms = now - timestamp_ms;
    let diff_secs = if diff_ms < 0 { 0 } else { diff_ms / 1000 };

    if diff_secs < 60 {
        i.t("skills.just_now").to_string()
    } else if diff_secs < 3600 {
        let mins = diff_secs / 60;
        i.raw(&format!("{mins} 分钟前"), &format!("{mins}m ago")).to_string()
    } else if diff_secs < 86400 {
        let hours = diff_secs / 3600;
        i.raw(&format!("{hours} 小时前"), &format!("{hours}h ago")).to_string()
    } else if diff_secs < 30 * 86400 {
        let days = diff_secs / 86400;
        i.raw(&format!("{days} 天前"), &format!("{days}d ago")).to_string()
    } else {
        let months = diff_secs / (30 * 86400);
        i.raw(&format!("{months} 个月前"), &format!("{months}mo ago")).to_string()
    }
}

fn tag_color(tag: &str, theme: &crate::theme::Theme) -> (gpui::Rgba, gpui::Rgba) {
    let mut hash: u32 = 0x811c9dc5;
    for b in tag.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(0x01000193);
    }
    let idx = (hash % 8) as usize;
    if theme.is_dark {
        match idx {
            0 => (crate::rgba_const(0x3b82f625), crate::rgba_const(0x93c5fdff)),
            1 => (crate::rgba_const(0x8b5cf625), crate::rgba_const(0xc4b5fdff)),
            2 => (crate::rgba_const(0x10b98125), crate::rgba_const(0x6ee7b7ff)),
            3 => (crate::rgba_const(0xf59e0b25), crate::rgba_const(0xfcd34dff)),
            4 => (crate::rgba_const(0xf43f5e25), crate::rgba_const(0xfda4afff)),
            5 => (crate::rgba_const(0x06b6d425), crate::rgba_const(0x67e8f9ff)),
            6 => (crate::rgba_const(0x6366f125), crate::rgba_const(0xa5b4fcff)),
            _ => (crate::rgba_const(0xf9731625), crate::rgba_const(0xfdba74ff)),
        }
    } else {
        match idx {
            0 => (crate::rgba_const(0xeff6ffef), crate::rgba_const(0x1d4ed8ff)),
            1 => (crate::rgba_const(0xf5f3ffef), crate::rgba_const(0x6d28d9ff)),
            2 => (crate::rgba_const(0xecfdf5ef), crate::rgba_const(0x047857ff)),
            3 => (crate::rgba_const(0xfffbebef), crate::rgba_const(0xb45309ff)),
            4 => (crate::rgba_const(0xfff1f2ef), crate::rgba_const(0xbe123cff)),
            5 => (crate::rgba_const(0xecfeffef), crate::rgba_const(0x0e7490ff)),
            6 => (crate::rgba_const(0xeef2ffef), crate::rgba_const(0x4338caff)),
            _ => (crate::rgba_const(0xfff7edef), crate::rgba_const(0xc2410cff)),
        }
    }
}

fn extract_source_label(source_type: &str, source_ref: Option<&str>, central_path: &str) -> String {
    if let Some(url) = skills::skill_repo_url(source_type, source_ref) {
        let stripped = url
            .strip_prefix("https://github.com/")
            .or_else(|| url.strip_prefix("http://github.com/"))
            .or_else(|| url.strip_prefix("https://gitlab.com/"))
            .or_else(|| url.strip_prefix("http://gitlab.com/"));
        if let Some(repo_path) = stripped {
            if !repo_path.is_empty() {
                return repo_path.to_string();
            }
        }
        let parts: Vec<&str> = url.split('/').filter(|p| !p.is_empty()).collect();
        if parts.len() >= 2 {
            return format!("{}/{}", parts[parts.len() - 2], parts[parts.len() - 1]);
        }
        return url;
    }
    if source_type == "local" {
        if let Some(ref_str) = source_ref {
            let p = Path::new(ref_str);
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                return name.to_string();
            }
        }
        return "Local".to_string();
    }
    central_path.to_string()
}

fn source_icon_for_skill(source_type: &str, repo_url: Option<&str>) -> &'static [u8] {
    if let Some(url) = repo_url {
        if url.contains("github.com") {
            crate::icons::GITHUB_SVG
        } else {
            crate::icons::GLOBE_SVG
        }
    } else if source_type == "local" {
        crate::icons::FOLDER_SVG
    } else {
        crate::icons::FILE_TEXT_SVG
    }
}

pub fn render_skills_page(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    // First visit: scan the central repo and discover existing tool skills.
    if !ws.ui.skills_discovered {
        let (_added, _imported) = {
            let mut store = ws.store.store().skills.clone();
            let added = skills::scan_central(&mut store, &ws.paths);
            let imported = skills::scan_and_import_existing(&ws.paths, &mut store)
                .unwrap_or_default();
            let _ = ws.store.update(|db| db.skills = store);
            (added, imported)
        };
        ws.persist_store();
        ws.ui.skills_discovered = true;
    }

    let tab_selector = segmented_pill_selector(
        "skills-page-tab",
        vec![
            (
                SkillsPageTab::Installed,
                Some(crate::icons::PACKAGE_SVG),
                i.t("skills.installed_skills"),
            ),
            (
                SkillsPageTab::Store,
                Some(crate::icons::SPARKLES_SVG),
                i.t("skills.discover_skills"),
            ),
        ],
        ws.ui.skills_page_tab,
        &t,
        cx,
        |ws, tab, _, cx| {
            ws.ui.skills_page_tab = tab;
            cx.notify();
        },
    );

    let content = match ws.ui.skills_page_tab {
        SkillsPageTab::Installed => render_installed_tab(ws, cx),
        SkillsPageTab::Store => render_store_tab(ws, cx),
    };

    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .items_center()
                .child(tab_selector),
        )
        .child(content)
        .into_any_element()
}

fn tool_icon(tool: ToolId) -> &'static [u8] {
    crate::icons::tool_icon(tool)
}

fn render_local_only_badge(
    t: &crate::theme::Theme,
    i: &crate::i18n::I18n,
) -> gpui::AnyElement {
    div()
        .px(px(5.0))
        .h(px(17.0))
        .rounded(px(8.5))
        .bg(t.warning_subtle)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(3.0))
        .child(crate::icons::svg_icon(crate::icons::LOCK_SVG, px(9.5), t.warning))
        .child(
            div()
                .text_size(px(10.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.warning)
                .whitespace_nowrap()
                .child(i.raw("仅本机", "Local Only")),
        )
        .into_any_element()
}

fn render_virtual_skill_card(
    skill: &Skill,
    tools: &[ToolId],
    repo_path: &Path,
    is_local_only: bool,
    ws_entity: &gpui::Entity<Workspace>,
    t: &crate::theme::Theme,
    i: &crate::i18n::I18n,
) -> gpui::AnyElement {
    let sid = skill.id.clone();
    let s_name = skill.name.clone();
    let skill_folder = repo_path.join(&skill.central_path);
    let skill_folder_for_reveal = skill_folder.clone();

    let is_enabled = skill.management_enabled;
    let description = skill.get_description(repo_path).unwrap_or_default();
    let repo_url = skills::skill_repo_url(&skill.source_type, skill.source_ref.as_deref());
    let source_label = extract_source_label(&skill.source_type, skill.source_ref.as_deref(), &skill.central_path);
    let updated_str = format_relative_time(skill.updated_at, i);

    // Source icon
    let source_icon = source_icon_for_skill(&skill.source_type, repo_url.as_deref());

    // Card click opens detail drawer
    let sid_for_drawer = sid.clone();
    let ws_entity_drawer = ws_entity.clone();

    // 0. Toggle management enabled (iOS-style switch)
    let sid_toggle = sid.clone();
    let ws_entity_toggle = ws_entity.clone();
    let toggle_btn = div()
        .id(gpui::SharedString::from(format!("vcard-toggle-{}", sid)))
        .w(px(32.0))
        .h(px(18.0))
        .p(px(2.0))
        .rounded_full()
        .cursor_pointer()
        .bg(if is_enabled {
            t.track_on
        } else {
            t.track_off
        })
        .flex()
        .flex_none()
        .items_center()
        .bg(if is_enabled {
            t.track_on
        } else {
            t.track_off
        })
        .hover(move |h| h.opacity(0.92))
        .active(move |a| a.opacity(0.85))
        .when(is_enabled, |s| s.justify_end())
        .when(!is_enabled, |s| s.justify_start())
        .child(
            div()
                .size(px(14.0))
                .rounded_full()
                .bg(t.thumb)
                .shadow_sm(),
        )
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            let sid = sid_toggle.clone();
            let _ = ws_entity_toggle.update(cx, |ws, cx| {
                let mut store = ws.store.store().skills.clone();
                let new_state = !is_enabled;
                skills::set_management_enabled(&mut store, &sid, new_state);
                let settings = store.settings.clone();
                if let Some(skill) = store.skills.iter_mut().find(|s| s.id == sid) {
                    let tools_to_sync: Vec<ToolId> = skills::skills_tools()
                        .iter()
                        .copied()
                        .filter(|t| skill.is_enabled_in(*t))
                        .collect();
                    for tool in tools_to_sync {
                        if new_state {
                            let _ = skills::sync_skill_to_tool(&settings, &ws.paths, skill, tool);
                        } else {
                            let _ = skills::unlink_skill_from_tool(&ws.paths, skill, tool);
                        }
                    }
                }
                let _ = ws.store.update(|db| db.skills = store);
                ws.persist_store();
                cx.notify();
            });
        });

    // 0b. Open repository URL (if linked to a remote repo)
    let open_repo_btn = repo_url.clone().map(|url| {
        div()
            .id(gpui::SharedString::from(format!("vcard-open-repo-{}", sid)))
            .w(px(22.0))
            .h(px(22.0))
            .rounded(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover({
                let bg = t.card_hover;
                move |h| h.bg(bg)
            })
            .child(crate::icons::svg_icon(crate::icons::EXTERNAL_LINK_SVG, px(12.0), t.text_secondary))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.open_url(&url);
            })
    });

    // 1. Reveal folder
    let folder_reveal = skill_folder_for_reveal.clone();
    let reveal_btn = div()
        .id(gpui::SharedString::from(format!("vcard-folder-{}", sid)))
        .w(px(22.0))
        .h(px(22.0))
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover({
            let bg = t.card_hover;
            move |h| h.bg(bg)
        })
        .child(crate::icons::svg_icon(crate::icons::FOLDER_SVG, px(12.0), t.text_secondary))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            super::open_path_in_default_manager(&folder_reveal);
        });

    // 2. Copy source/path
    let copy_val = skill
        .source_ref
        .clone()
        .unwrap_or_else(|| skill_folder.display().to_string());
    let ws_entity_copy = ws_entity.clone();
    let copy_btn = div()
        .id(gpui::SharedString::from(format!("vcard-copy-{}", sid)))
        .w(px(22.0))
        .h(px(22.0))
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover({
            let bg = t.card_hover;
            move |h| h.bg(bg)
        })
        .child(crate::icons::svg_icon(crate::icons::COPY_SVG, px(12.0), t.text_secondary))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_val.clone()));
            let _ = ws_entity_copy.update(cx, |ws, cx| {
                ws.ui.toast(ws.i18n.t("skills.copied_to_clipboard").to_string(), false);
                cx.notify();
            });
        });

    // 3. Update
    let sid_for_update = sid.clone();
    let ws_entity_update = ws_entity.clone();
    let update_btn = div()
        .id(gpui::SharedString::from(format!("vcard-update-{}", sid)))
        .w(px(22.0))
        .h(px(22.0))
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover({
            let bg = t.card_hover;
            move |h| h.bg(bg)
        })
        .child(crate::icons::svg_icon(crate::icons::REFRESH_SVG, px(12.0), t.text_secondary))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            let sid = sid_for_update.clone();
            let _ = ws_entity_update.update(cx, |ws, cx| {
                update_single_skill_action(ws, sid, cx);
            });
        });

    // 4. Delete
    let sid_for_del = sid.clone();
    let s_name_for_del = s_name.clone();
    let ws_entity_del = ws_entity.clone();
    let del_btn = div()
        .id(gpui::SharedString::from(format!("vcard-del-{}", sid)))
        .w(px(22.0))
        .h(px(22.0))
        .rounded(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover({
            let bg = t.danger.opacity(0.12);
            move |h| h.bg(bg)
        })
        .child(crate::icons::svg_icon(crate::icons::TRASH_SVG, px(12.0), t.danger))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            let sid = sid_for_del.clone();
            let sname = s_name_for_del.clone();
            let _ = ws_entity_del.update(cx, |ws, cx| {
                ws.ui.confirm = Some(super::ConfirmState {
                    title: ws.i18n.t("skills.uninstall_skill").to_string(),
                    message: ws
                        .i18n
                        .raw(
                            &format!("确定要彻底卸载删除 Skill “{}” 吗？", sname),
                            &format!("Are you sure you want to uninstall and delete “{}”?", sname),
                        )
                        .to_string(),
                    action: super::ConfirmAction::DeleteSkill { id: sid },
                });
                cx.notify();
            });
        });

    // Header row
    let header_row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .min_w(px(0.0))
                .flex_1()
                .child(
                    div()
                        .w(px(8.0))
                        .h(px(8.0))
                        .rounded(px(4.0))
                        .bg(if is_enabled {
                            t.success
                        } else {
                            t.card_border
                        }),
                )
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(if is_enabled { t.text_primary } else { t.text_muted })
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(s_name),
                )
                .children(is_local_only.then(|| render_local_only_badge(t, i))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(toggle_btn)
                .children(open_repo_btn)
                .child(reveal_btn)
                .child(copy_btn)
                .child(update_btn)
                .child(del_btn),
        );

    // Body: strictly single-line description with ellipsis, matching ai-toolbox!
    let desc_text = if description.is_empty() {
        format!("中央仓库托管 Skill ({})", skill.central_path)
    } else {
        description.replace('\n', " ").replace('\r', "")
    };

    let mut body_col = div()
        .flex_1()
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(2.0))
        .min_w(px(0.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(t.text_secondary)
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(desc_text),
        );

    // Optional tags / note row (if present)
    if !skill.tags.is_empty() || skill.user_group.is_some() || skill.user_note.is_some() {
        let mut tags_bar = div().flex().items_center().gap(px(4.0)).min_w(px(0.0));
        for tag in skill.tags.iter().take(2) {
            let (bg, fg) = tag_color(tag, t);
            tags_bar = tags_bar.child(
                div()
                    .px(px(6.0))
                    .h(px(18.0))
                    .rounded(px(9.0))
                    .bg(bg)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(fg)
                            .whitespace_nowrap()
                            .child(tag.clone()),
                    ),
            );
        }
        if let Some(ref grp) = skill.user_group {
            tags_bar = tags_bar.child(
                div()
                    .px(px(6.0))
                    .h(px(18.0))
                    .rounded(px(9.0))
                    .bg(t.sidebar_bg)
                    .border_1()
                    .border_color(t.card_border)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(t.text_muted)
                            .whitespace_nowrap()
                            .child(grp.clone()),
                    ),
            );
        }
        body_col = body_col.child(tags_bar);
    }

    // Footer row: Source + time on left, synced tools on right!
    let mut footer_tools = div().flex().items_center().gap(px(4.0));
    for tool in tools {
        if skill.is_enabled_in(*tool) {
            let tool_id_val = *tool;
            let sid_tool = sid.clone();
            let ws_entity_tool = ws_entity.clone();
            let tool_icon_svg = tool_icon(*tool);
            let tooltip_msg = match *tool {
                ToolId::Agents => i.t("skills.universal_agent_agents_skills"),
                ToolId::ClaudeCode => i.t("skills.claude_code_claude_skills"),
                ToolId::Codex => i.t("skills.codex_codex_skills"),
                ToolId::Pi => i.t("skills.pi_pi_agent_skills"),
                ToolId::OpenCode => i.t("skills.opencode_config_opencode_skill"),
                ToolId::Mcode => i.t("skills.mcode_config"),
                ToolId::Kimi => i.t("skills.kimi_kimi_code_skills"),
                _ => i.raw(tool.name_zh(), tool.name_en()),
            };
            let pill = div()
                .id(gpui::SharedString::from(format!("vcard-tool-{}-{}", sid, tool.key())))
                .w(px(20.0))
                .h(px(20.0))
                .rounded(px(4.0))
                .bg(t.input_bg)
                .border_1()
                .border_color(t.card_border)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover({
                    let bg = t.card_hover;
                    let border = t.card_border_hover;
                    move |h| h.bg(bg).border_color(border)
                })
                .tooltip(move |_window, cx| {
                    cx.new(|_| crate::components::Tooltip::new(tooltip_msg.clone())).into()
                })
                .child(crate::icons::svg_icon(tool_icon_svg, px(12.0), t.text_primary))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let sid = sid_tool.clone();
                    let _ = ws_entity_tool.update(cx, |ws, cx| {
                        let _ = ws.store.update(|db| {
                            skills::toggle_tool(&mut db.skills, &sid, tool_id_val);
                        });
                        let mut store = ws.store.store().skills.clone();
                        let idx = store.skills.iter().position(|s| s.id == sid);
                        if let Some(idx) = idx {
                            let settings = store.settings.clone();
                            let entry = &mut store.skills[idx];
                            let target = entry.is_enabled_in(tool_id_val);
                            let _ = if target {
                                skills::sync_skill_to_tool(&settings, &ws.paths, entry, tool_id_val)
                            } else {
                                skills::remove_skill_from_tool(&settings, &ws.paths, entry, tool_id_val)
                            };
                        }
                        let _ = ws.store.update(|db| db.skills = store);
                        ws.persist_store();
                        cx.notify();
                    });
                });
            footer_tools = footer_tools.child(pill);
        }
    }

    // Plus button to open detail drawer (mirroring ai-toolbox .addToolBtn)
    let sid_plus = sid.clone();
    let ws_entity_plus = ws_entity.clone();
    let plus_btn = div()
        .id(gpui::SharedString::from(format!("vcard-plus-{}", sid)))
        .w(px(20.0))
        .h(px(20.0))
        .rounded(px(4.0))
        .border_1()
        .border_dashed()
        .border_color(t.input_border)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover({
            let bg = t.card_hover;
            move |h| h.bg(bg)
        })
        .child(crate::icons::svg_icon(crate::icons::PLUS_SVG, px(10.0), t.text_muted))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            let sid = sid_plus.clone();
            crate::pages::focus_drawer(window, cx);
            let _ = ws_entity_plus.update(cx, |ws, cx| {
                ws.ui.selected_skill_id = Some(sid);
                cx.notify();
            });
        });
    footer_tools = footer_tools.child(plus_btn);

    let footer_source = if let Some(url) = repo_url {
        let accent = t.accent;
        div()
            .id(gpui::SharedString::from(format!("vcard-source-link-{}", sid)))
            .flex()
            .items_center()
            .gap(px(4.0))
            .min_w(px(0.0))
            .cursor_pointer()
            .rounded(px(4.0))
            .text_color(t.text_secondary)
            .hover(move |h| h.text_color(accent))
            .child(crate::icons::svg_icon(source_icon, px(11.0), t.text_secondary))
            .child(
                div()
                    .text_size(px(11.0))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(source_label),
            )
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.open_url(&url);
            })
            .into_any_element()
    } else {
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .min_w(px(0.0))
            .child(crate::icons::svg_icon(source_icon, px(11.0), t.text_secondary))
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(t.text_secondary)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(source_label),
            )
            .into_any_element()
    };

    let footer_row = div()
        .pt(px(4.0))
        .border_t_1()
        .border_color(t.card_border.opacity(0.5))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .min_w(px(0.0))
                .child(footer_source)
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted)
                        .whitespace_nowrap()
                        .child(format!("· {updated_str}")),
                ),
        )
        .child(footer_tools);

    let card = div()
        .id(gpui::SharedString::from(format!("v-skill-card-{}", sid)))
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .p(px(8.0))
        .px(px(10.0))
        .rounded(px(10.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .shadow_xs()
        .cursor_pointer()
        .hover({
            let bg = t.card_hover;
            let border = t.card_border_hover;
            move |h| h.bg(bg).border_color(border)
        })
        .flex()
        .flex_col()
        .justify_between()
        .child(header_row)
        .child(body_col)
        .child(footer_row)
        .on_click(move |_, window, cx| {
            let sid = sid_for_drawer.clone();
            crate::pages::focus_drawer(window, cx);
            let _ = ws_entity_drawer.update(cx, |ws, cx| {
                ws.ui.selected_skill_id = Some(sid);
                cx.notify();
            });
        });

    if !is_enabled {
        card.opacity(0.55).into_any_element()
    } else {
        card.into_any_element()
    }
}

fn render_installed_tab(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let store = ws.store.store().skills.clone();
    let repo = skills::central_repo_path(&store.settings, &ws.paths);
    let all_skills = skills::list(&store);
    let tools: Vec<ToolId> = skills::skills_tools().to_vec();

    let mut section = div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .h_full()
        .min_h(px(0.0))
        .gap(px(10.0));

    // Top control section (compact)
    let header_card = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(section_title(
                    &t,
                    i.t("skills.central_repo"),
                    Some(gpui::SharedString::from(repo.display().to_string())),
                ))
                .child({
                    let is_more_open = ws.ui.skills_more_actions_open;
                    let mut actions_bar = div()
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(6.0));

                    // 1. 导入现有skill (Primary)
                    actions_bar = actions_bar.child(button_with_icon_l(
                        "skills-scan-import",
                        crate::icons::SPARKLES_SVG,
                        i.t("skills.import_existing_skills"),
                        ButtonVariant::Primary,
                        &t,
                        cx,
                        |ws, _, _, cx| scan_and_import_action(ws, cx),
                    ));

                    // 2. 更新全部
                    actions_bar = actions_bar.child(button_with_icon_loading_l(
                        "skills-check-update",
                        crate::icons::REFRESH_SVG,
                        i.t("skills.update_all"),
                        ButtonVariant::Secondary,
                        ws.ui.skills_busy,
                        &t,
                        cx,
                        |ws, _, _, cx| check_and_update_all_action(ws, cx),
                    ));

                    // 3. 从Git安装
                    actions_bar = actions_bar.child(button_with_icon_l(
                        "skills-git-modal-btn",
                        crate::icons::GITHUB_SVG,
                        i.t("skills.install_from_git"),
                        ButtonVariant::Secondary,
                        &t,
                        cx,
                        |ws, _, _, cx| {
                            let git_input = cx.new(|cx| TextInput::new("https://github.com/owner/repo 或 .../tree/branch/skills/xxx", cx));
                            let git_inp_for_enter = git_input.clone();
                            cx.subscribe(&git_input, move |ws, _emitter, event: &crate::text_input::TextInputEvent, cx| {
                                if let crate::text_input::TextInputEvent::Enter = event {
                                    let url = git_inp_for_enter.read(cx).text().trim().to_string();
                                    if !url.is_empty() {
                                        install_git_skill_action(ws, url, cx);
                                    }
                                }
                            }).detach();
                            ws.ui.skill_git_modal = Some(git_input);
                            cx.notify();
                        },
                    ));

                    // 4. 其他操作 (MenuDrop + Popup 浮动菜单)
                    let repo_for_open = repo.clone();
                    let more_trigger = div()
                        .cursor_pointer()
                        .h(px(30.0))
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .bg(t.card_bg)
                        .border_1()
                        .border_color(if is_more_open { t.card_border_hover } else { t.card_border })
                        .shadow_xs()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(12.5))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_primary)
                        .hover(|h| h.bg(t.card_hover).border_color(t.card_border_hover))
                        .child(crate::icons::svg_icon(
                            if is_more_open {
                                crate::icons::CHEVRON_UP_SVG
                            } else {
                                crate::icons::CHEVRON_DOWN_SVG
                            },
                            px(13.0),
                            t.text_secondary,
                        ))
                        .child(i.t("skills.more_actions"));

                    let more_menu = if is_more_open {
                        Some(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .id("skills-menu-sync-all")
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .text_size(px(12.5))
                                        .text_color(t.text_primary)
                                        .hover(|h| h.bg(t.row_hover))
                                        .child(crate::icons::svg_icon(crate::icons::REFRESH_SVG, px(13.0), t.text_secondary))
                                        .child(i.t("skills.sync_all"))
                                        .on_click(cx.listener(|ws, _, _, cx| {
                                            ws.ui.skills_more_actions_open = false;
                                            sync_all_action(ws, cx);
                                        })),
                                )
                                .child(
                                    div()
                                        .id("skills-menu-restore")
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .text_size(px(12.5))
                                        .text_color(t.text_primary)
                                        .hover(|h| h.bg(t.row_hover))
                                        .child(crate::icons::svg_icon(crate::icons::REPEAT_SVG, px(13.0), t.text_secondary))
                                        .child(i.t("skills.restore_to_plain"))
                                        .on_click(cx.listener(|ws, _, _, cx| {
                                            ws.ui.skills_more_actions_open = false;
                                            ws.ui.confirm = Some(super::ConfirmState {
                                                title: ws.i18n.t("skills.restore_to_plain_folders").to_string(),
                                                message: ws.i18n.t("skills.are_you_sure_you").to_string(),
                                                action: super::ConfirmAction::RestoreSkillsToPlain,
                                            });
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id("skills-menu-import-dir")
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .text_size(px(12.5))
                                        .text_color(t.text_primary)
                                        .hover(|h| h.bg(t.row_hover))
                                        .child(crate::icons::svg_icon(crate::icons::FOLDER_SVG, px(13.0), t.text_secondary))
                                        .child(i.t("skills.import_directory"))
                                        .on_click(cx.listener(|ws, _, _, cx| {
                                            ws.ui.skills_more_actions_open = false;
                                            import_skill_dir(ws, cx);
                                        })),
                                )
                                .child(
                                    div()
                                        .id("skills-menu-import-zip")
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .text_size(px(12.5))
                                        .text_color(t.text_primary)
                                        .hover(|h| h.bg(t.row_hover))
                                        .child(crate::icons::svg_icon(crate::icons::FILE_TEXT_SVG, px(13.0), t.text_secondary))
                                        .child(i.t("skills.install_from_zip"))
                                        .on_click(cx.listener(|ws, _, _, cx| {
                                            ws.ui.skills_more_actions_open = false;
                                            install_from_zip_action(ws, cx);
                                        })),
                                )
                                .child(
                                    div()
                                        .id("skills-menu-open-dir")
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .text_size(px(12.5))
                                        .text_color(t.text_primary)
                                        .hover(|h| h.bg(t.row_hover))
                                        .child(crate::icons::svg_icon(crate::icons::EXTERNAL_LINK_SVG, px(13.0), t.text_secondary))
                                        .child(i.t("skills.open_skills_directory"))
                                        .on_click(cx.listener(move |ws, _, _, cx| {
                                            ws.ui.skills_more_actions_open = false;
                                            super::open_dir_ensuring_exists(&repo_for_open);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id("skills-menu-batch-delete")
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .text_size(px(12.5))
                                        .text_color(t.danger)
                                        .hover(|h| h.bg(t.row_hover))
                                        .child(crate::icons::svg_icon(crate::icons::TRASH_SVG, px(13.0), t.danger))
                                        .child(i.raw("批量删除技能", "Batch delete skills"))
                                        .on_click(cx.listener(|ws, _, _, cx| {
                                            ws.ui.skills_more_actions_open = false;
                                            open_batch_delete_skills_modal(ws, cx);
                                        })),
                                ),
                        )
                    } else {
                        None
                    };

                    let mut more_drop = crate::components::MenuDrop::new(
                        "skills-more-actions",
                        is_more_open,
                        &t,
                        cx,
                    )
                    .align_end(true)
                    .menu_width(184.0)
                    .trigger(more_trigger);

                    if let Some(menu_items) = more_menu {
                        more_drop = more_drop.menu(menu_items);
                    }

                    actions_bar = actions_bar.child(more_drop.render(
                        |ws, was_open, _cx| {
                            ws.ui.skills_more_actions_open = !was_open;
                        },
                        |ws, _cx| {
                            ws.ui.skills_more_actions_open = false;
                        },
                    ));

                    actions_bar
                }),
        );

    let installed_count = all_skills.len();
    let mut search_right = div().flex().items_center().gap(px(10.0)).child(
        div()
            .text_size(px(12.0))
            .text_color(t.text_muted)
            .child(format!("共 {installed_count} 个已安装技能")),
    );
    if installed_count > 0 {
        search_right = search_right.child(button_with_icon_l(
            "skills-batch-delete-btn",
            crate::icons::TRASH_SVG,
            i.raw("批量删除", "Batch Delete"),
            ButtonVariant::Danger,
            &t,
            cx,
            |ws, _, _, cx| open_batch_delete_skills_modal(ws, cx),
        ));
    }

    let search_bar = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .w(px(320.0))
                .child(input_container(&t, ws.ui.skill_search.clone())),
        )
        .child(search_right);

    section = section
        .child(header_card)
        .child(search_bar);

    let query = ws.ui.skill_search.read(cx).text().to_lowercase();
    let filtered_skills: Vec<_> = all_skills
        .into_iter()
        .filter(|s| {
            query.is_empty()
                || s.name.to_lowercase().contains(&query)
                || s.user_note.as_deref().is_some_and(|n| n.to_lowercase().contains(&query))
                || s.central_path.to_lowercase().contains(&query)
                || s.description.as_deref().is_some_and(|d| d.to_lowercase().contains(&query))
                || s.tags.iter().any(|tag| tag.to_lowercase().contains(&query))
        })
        .collect();

    if filtered_skills.is_empty() {
        section = section.child(crate::components::empty_state_svg(
            &t,
            crate::icons::SPARKLES_SVG,
            if query.is_empty() {
                i.t("skills.no_installed_skills")
            } else {
                i.t("skills.no_matching_skills")
            },
            if query.is_empty() {
                i.t("skills.click_scan_import_to")
            } else {
                i.t("skills.try_a_different_search_2")
            },
        ));
    } else {
        // Virtualized 2-column grid using uniform_list (matching ai-toolbox defaultRowHeight={108})
        let rows_count = (filtered_skills.len() + 1) / 2;
        let skills_arc = std::sync::Arc::new(filtered_skills);
        let tools_arc = std::sync::Arc::new(tools);
        let repo_arc = std::sync::Arc::new(repo.clone());
        let excluded_skills_arc = std::sync::Arc::new(
            ws.settings
                .backup_excluded_skills
                .iter()
                .map(|k| aitoolplus_core::settings::AppSettings::normalize_skill_sync_key(k))
                .filter(|k| !k.is_empty())
                .collect::<std::collections::HashSet<String>>(),
        );
        let ws_entity = cx.entity();
        let t_clone = t.clone();
        let i_clone = i.clone();

        let v_list = uniform_list(
            "installed-skills-vlist",
            rows_count,
            move |range: std::ops::Range<usize>, _window: &mut gpui::Window, _cx: &mut gpui::App| -> Vec<gpui::AnyElement> {
                let mut row_elements = Vec::with_capacity(range.len());
                for row_idx in range {
                    let first_idx = row_idx * 2;
                    let second_idx = first_idx + 1;

                    let mut row = div()
                        .h(px(108.0))
                        .pb(px(8.0))
                        .flex()
                        .gap(px(10.0))
                        .w_full();

                    if let Some(skill1) = skills_arc.get(first_idx) {
                        let local_only1 = skills::skill_matches_excluded(skill1, &excluded_skills_arc);
                        row = row.child(
                            div()
                                .flex_1()
                                .h_full()
                                .min_w(px(0.0))
                                .child(render_virtual_skill_card(
                                    skill1,
                                    &tools_arc,
                                    &repo_arc,
                                    local_only1,
                                    &ws_entity,
                                    &t_clone,
                                    &i_clone,
                                )),
                        );
                    }

                    if let Some(skill2) = skills_arc.get(second_idx) {
                        let local_only2 = skills::skill_matches_excluded(skill2, &excluded_skills_arc);
                        row = row.child(
                            div()
                                .flex_1()
                                .h_full()
                                .min_w(px(0.0))
                                .child(render_virtual_skill_card(
                                    skill2,
                                    &tools_arc,
                                    &repo_arc,
                                    local_only2,
                                    &ws_entity,
                                    &t_clone,
                                    &i_clone,
                                )),
                        );
                    } else {
                        row = row.child(div().flex_1().h_full().min_w(px(0.0)));
                    }

                    row_elements.push(row.into_any_element());
                }
                row_elements
            },
        )
        .size_full();

        section = section.child(
            div()
                .w_full()
                .flex_1()
                .h_full()
                .min_h(px(0.0))
                .overflow_hidden()
                .child(v_list),
        );
    }

    section.into_any_element()
}

/// Right-Side Detail Drawer (mirrors ai-toolbox `SkillDetailPanel`)
pub(crate) fn render_skill_detail_drawer(
    selected_id: &str,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let store = ws.store.store().skills.clone();
    let Some(skill) = store.skills.iter().find(|s| s.id == selected_id).cloned() else {
        return div().into_any_element();
    };

    let repo_path = skills::central_repo_path(&store.settings, &ws.paths);
    let skill_folder = repo_path.join(&skill.central_path);
    let skill_folder_for_reveal = skill_folder.clone();
    let skill_folder_for_central = repo_path.clone();
    let documents = skills::read_skill_documents(&skill_folder);

    let is_enabled = skill.management_enabled;
    let sync_key = skills::skill_sync_key(&skill);
    let is_local_only = ws.settings.is_skill_excluded_from_backup(&sync_key)
        || ws.settings.is_skill_excluded_from_backup(&skill.name);
    let description = skill.get_description(&repo_path).unwrap_or_default();
    let repo_url = skills::skill_repo_url(&skill.source_type, skill.source_ref.as_deref());
    let source_label = extract_source_label(&skill.source_type, skill.source_ref.as_deref(), &skill.central_path);
    let updated_str = format_relative_time(skill.updated_at, &i);

    // Source icon
    let source_icon = source_icon_for_skill(&skill.source_type, repo_url.as_deref());

    // Active doc for tabs
    let active_doc_name = ws.ui.skill_detail_active_doc.clone().unwrap_or_else(|| {
        documents.first().map(|d| d.filename.clone()).unwrap_or_else(|| "SKILL.md".to_string())
    });

    let current_doc_content = documents
        .iter()
        .find(|d| d.filename == active_doc_name)
        .map(|d| d.content.clone())
        .unwrap_or_else(|| {
            if skill_folder.join("SKILL.md").exists() {
                std::fs::read_to_string(skill_folder.join("SKILL.md")).unwrap_or_default()
            } else {
                i.t("skills.no_skill_md_found").to_string()
            }
        });

    // Tool sync summary
    let tools: Vec<ToolId> = skills::skills_tools().to_vec();
    let synced_count = tools.iter().filter(|tool| skill.is_enabled_in(**tool)).count();
    let total_count = tools.len();

    // Close button
    let close_btn = button_with_icon_l(
        "drawer-close-btn",
        crate::icons::X_SVG,
        "",
        ButtonVariant::Ghost,
        &t,
        cx,
        |ws, _, _, cx| {
            ws.ui.selected_skill_id = None;
            cx.notify();
        },
    );

    // Header title row
    let header = div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(16.0))
        .border_b_1()
        .border_color(t.card_border)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(9.0))
                                .h(px(9.0))
                                .rounded(px(4.5))
                                .bg(if is_enabled {
                                    crate::rgba_const(0x10b981ff)
                                } else {
                                    t.card_border
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(18.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.text_primary)
                                .child(skill.name.clone()),
                        )
                        .children(is_local_only.then(|| render_local_only_badge(&t, &i))),
                )
                .child(close_btn),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(if let Some(url) = repo_url.clone() {
                    let accent = t.accent;
                    div()
                        .id("drawer-open-repo-header")
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .cursor_pointer()
                        .text_color(t.text_secondary)
                        .hover(move |h| h.text_color(accent))
                        .child(crate::icons::svg_icon(source_icon, px(13.0), t.text_secondary))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(source_label),
                        )
                        .child(crate::icons::svg_icon(crate::icons::EXTERNAL_LINK_SVG, px(11.0), t.text_muted))
                        .on_click(move |_, _, cx| {
                            cx.open_url(&url);
                        })
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(crate::icons::svg_icon(source_icon, px(13.0), t.text_secondary))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(t.text_secondary)
                                .child(source_label),
                        )
                        .into_any_element()
                })
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(format!("· {updated_str}")),
                ),
        );

    // Central Path mono box
    let central_path_str = skill_folder.display().to_string();
    let copy_path_val = central_path_str.clone();
    let central_path_row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .p(px(8.0))
        .rounded(px(6.0))
        .bg(t.input_bg)
        .border_1()
        .border_color(t.input_border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .min_w(px(0.0))
                .child(crate::icons::svg_icon(crate::icons::FOLDER_SVG, px(13.0), t.text_muted))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(gpui::FontWeight::NORMAL)
                        .text_color(t.text_secondary)
                        .child(central_path_str),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(4.0))
                .child(button_with_icon_l(
                    "drawer-copy-path",
                    crate::icons::COPY_SVG,
                    i.t("skills.copy"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_path_val.clone()));
                        ws.ui.toast(ws.i18n.t("skills.path_copied").to_string(), false);
                        cx.notify();
                    },
                ))
                .child(button_with_icon_l(
                    "drawer-reveal-path",
                    crate::icons::EXTERNAL_LINK_SVG,
                    i.t("skills.reveal"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    move |_, _, _, _| {
                        super::open_path_in_default_manager(&skill_folder_for_reveal);
                    },
                )),
        );

    let repo_url_row = repo_url.map(|url| {
        let url_for_text = url.clone();
        let url_for_copy = url.clone();
        let url_for_btn = url.clone();
        let accent = t.accent;
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .p(px(8.0))
            .rounded(px(6.0))
            .bg(t.input_bg)
            .border_1()
            .border_color(t.input_border)
            .child(
                div()
                    .id("drawer-repo-url-link")
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .min_w(px(0.0))
                    .flex_1()
                    .cursor_pointer()
                    .text_color(t.text_secondary)
                    .hover(move |h| h.text_color(accent))
                    .child(crate::icons::svg_icon(source_icon, px(13.0), t.text_muted))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(gpui::FontWeight::NORMAL)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(url),
                    )
                    .on_click(move |_, _, cx| {
                        cx.open_url(&url_for_text);
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap(px(4.0))
                    .child(button_with_icon_l(
                        "drawer-copy-repo-url",
                        crate::icons::COPY_SVG,
                        i.t("skills.copy"),
                        ButtonVariant::Secondary,
                        &t,
                        cx,
                        move |ws, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(url_for_copy.clone()));
                            ws.ui.toast(ws.i18n.t("skills.copied_to_clipboard").to_string(), false);
                            cx.notify();
                        },
                    ))
                    .child(button_with_icon_l(
                        "drawer-open-repo-url",
                        crate::icons::EXTERNAL_LINK_SVG,
                        i.raw("打开仓库", "Open Repo"),
                        ButtonVariant::Secondary,
                        &t,
                        cx,
                        move |_, _, _, cx| {
                            cx.open_url(&url_for_btn);
                        },
                    )),
            )
    });

    // Metadata card (分组 & 备注)
    let sid_for_meta = skill.id.clone();
    let group_str = skill.user_group.clone().unwrap_or_default();
    let note_str = skill.user_note.clone().unwrap_or_default();
    let meta_card = div()
        .flex()
        .items_center()
        .justify_between()
        .p(px(10.0))
        .rounded(px(6.0))
        .bg(t.input_bg)
        .border_1()
        .border_color(t.input_border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(t.text_muted)
                                .child(i.t("skills.group")),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(t.text_primary)
                                .child(if group_str.is_empty() {
                                    i.t("skills.ungrouped").to_string()
                                } else {
                                    group_str.clone()
                                }),
                        ),
                )
                .children((!note_str.is_empty()).then(|| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(t.text_muted)
                                .child(i.t("skills.note")),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(t.text_secondary)
                                .child(note_str.clone()),
                        )
                })),
        )
        .child(button_with_icon_l(
            "drawer-edit-meta",
            crate::icons::PENCIL_SVG,
            i.t("skills.edit"),
            ButtonVariant::Secondary,
            &t,
            cx,
            move |ws, _, _, cx| {
                let g_inp = cx.new(|cx| TextInput::new(&group_str, cx));
                let n_inp = cx.new(|cx| TextInput::new(&note_str, cx));
                ws.ui.skill_editing_metadata = Some((sid_for_meta.clone(), g_inp, n_inp));
                cx.notify();
            },
        ));

    // Local-only sync exclusion card (stored strictly in machine-local sync.json)
    let sync_key_for_toggle = sync_key.clone();
    let skill_name_for_toggle = skill.name.clone();
    let local_only_card = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .p(px(10.0))
        .rounded(px(6.0))
        .bg(t.input_bg)
        .border_1()
        .border_color(t.input_border)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .min_w(px(0.0))
                .flex_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(crate::icons::svg_icon(
                            crate::icons::LOCK_SVG,
                            px(12.5),
                            if is_local_only { t.warning } else { t.text_muted },
                        ))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(t.text_primary)
                                .child(i.raw("仅本机保留（不同步）", "Local Only (Do Not Sync)")),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted)
                        .line_height(gpui::relative(1.35))
                        .child(i.raw(
                            "不纳入本地/WebDAV/S3 备份，云端恢复时也不会被覆盖或删除（仅存本机 sync.json）",
                            "Excluded from backups and preserved on cloud restore (stored in local sync.json)",
                        )),
                ),
        )
        .child(
            div()
                .id("drawer-toggle-local-only")
                .w(px(32.0))
                .h(px(18.0))
                .p(px(2.0))
                .rounded_full()
                .cursor_pointer()
                .bg(if is_local_only { t.track_on } else { t.track_off })
                .flex()
                .flex_none()
                .items_center()
                .hover(move |h| h.opacity(0.92))
                .active(move |a| a.opacity(0.85))
                .when(is_local_only, |s| s.justify_end())
                .when(!is_local_only, |s| s.justify_start())
                .child(
                    div()
                        .size(px(14.0))
                        .rounded_full()
                        .bg(t.thumb)
                        .shadow_sm(),
                )
                .on_click(cx.listener(move |ws, _, _, cx| {
                    let next = !is_local_only;
                    ws.settings
                        .set_skill_excluded_from_backup(&sync_key_for_toggle, next);
                    if !next {
                        ws.settings
                            .set_skill_excluded_from_backup(&skill_name_for_toggle, false);
                    }
                    (ws.callbacks.save_settings)(&ws.settings);
                    ws.ui.toast(
                        ws.i18n
                            .raw(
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
                            )
                            .to_string(),
                        false,
                    );
                    cx.notify();
                })),
        );

    // Tags Row
    let sid_for_add_tag = skill.id.clone();
    let mut tags_section = div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .flex_wrap();

    for tag in &skill.tags {
        let tag_clone = tag.clone();
        let sid_del_tag = skill.id.clone();
        let (bg, fg) = tag_color(tag, &t);
        let tag_pill_id = format!("del-tag-{}-{}", sid_del_tag, tag_clone);
        tags_section = tags_section.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .px(px(7.0))
                .py(px(2.5))
                .rounded(px(4.0))
                .bg(bg)
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(tag.clone()),
                )
                .child(
                    div()
                        .id(gpui::SharedString::from(tag_pill_id))
                        .cursor_pointer()
                        .child(crate::icons::svg_icon(crate::icons::X_SVG, px(10.0), fg))
                        .on_click(cx.listener(move |ws, _, _, cx| {
                            let mut store = ws.store.store().skills.clone();
                            if let Some(s) = store.skills.iter_mut().find(|s| s.id == sid_del_tag) {
                                s.tags.retain(|t| t != &tag_clone);
                                s.touch();
                            }
                            let _ = ws.store.update(|db| db.skills = store);
                            ws.persist_store();
                            cx.notify();
                        })),
                ),
        );
    }

    tags_section = tags_section.child(button_with_icon_l(
        "drawer-add-tag-btn",
        crate::icons::PLUS_SVG,
        i.t("skills.add_tag"),
        ButtonVariant::Secondary,
        &t,
        cx,
        move |ws, _, _, cx| {
            let t_inp = cx.new(|cx| TextInput::new("", cx));
            ws.ui.skill_adding_tag = Some((sid_for_add_tag.clone(), t_inp));
            cx.notify();
        },
    ));

    // Tool Sync Grid (4 columns, matching ai-toolbox .toolGrid)
    let mut tool_grid = div().flex().flex_wrap().gap(px(8.0));
    for tool in tools {
        let is_on = skill.is_enabled_in(tool);
        let tool_name = i.raw(tool.name_zh(), tool.name_en());
        let sid_tool = skill.id.clone();
        let grid_pill_id = format!("drawer-tool-cell-{}-{}", skill.id, tool.key());
        let tooltip_msg = match tool {
            ToolId::Agents => i.t("skills.universal_agent_skills_directo"),
            ToolId::ClaudeCode => i.t("skills.claude_code_skills_directory"),
            ToolId::Codex => i.t("skills.codex_skills_directory_codex"),
            ToolId::Pi => i.t("skills.pi_skills_directory_pi"),
            ToolId::OpenCode => i.t("skills.opencode_skills_directory_conf"),
            ToolId::Mcode => i.t("skills.mcode_skills"),
            ToolId::Kimi => i.t("skills.kimi_skills_directory_kimi"),
            _ => i.raw(tool.name_zh(), tool.name_en()),
        };

        let dot_color = if is_on {
            t.success
        } else {
            t.card_border
        };

        tool_grid = tool_grid.child(
            div()
                .id(gpui::SharedString::from(grid_pill_id))
                .w(px(116.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(if is_on { t.row_selected } else { t.input_bg })
                .border_1()
                .border_color(if is_on { t.card_border_hover } else { t.input_border })
                .cursor_pointer()
                .hover(|h| h.bg(t.card_hover))
                .tooltip(move |_window, cx| {
                    cx.new(|_| crate::components::Tooltip::new(tooltip_msg.clone())).into()
                })
                .child(
                    div()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded(px(3.0))
                        .bg(dot_color),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(if is_on { gpui::FontWeight::MEDIUM } else { gpui::FontWeight::NORMAL })
                        .text_color(if is_on { t.text_primary } else { t.text_secondary })
                        .child(tool_name),
                )
                .on_click(cx.listener(move |ws, _, _, cx| {
                    let _ = ws.store.update(|db| {
                        skills::toggle_tool(&mut db.skills, &sid_tool, tool);
                    });
                    let mut store = ws.store.store().skills.clone();
                    let idx = store.skills.iter().position(|s| s.id == sid_tool);
                    if let Some(idx) = idx {
                        let settings = store.settings.clone();
                        let entry = &mut store.skills[idx];
                        let target = entry.is_enabled_in(tool);
                        let _ = if target {
                            skills::sync_skill_to_tool(&settings, &ws.paths, entry, tool)
                        } else {
                            skills::remove_skill_from_tool(&settings, &ws.paths, entry, tool)
                        };
                    }
                    let _ = ws.store.update(|db| db.skills = store);
                    ws.persist_store();
                    cx.notify();
                })),
        );
    }

    // Document tabs
    let mut doc_tabs = div().flex().items_center().gap(px(6.0));
    if documents.is_empty() {
        doc_tabs = doc_tabs.child(
            div()
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .bg(t.row_selected)
                .border_1()
                .border_color(t.card_border_hover)
                .text_size(px(12.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_primary)
                .child("SKILL.md"),
        );
    } else {
        for doc in &documents {
            let fname = doc.filename.clone();
            let is_active = fname == active_doc_name;
            let tab_id = format!("doc-tab-{}", fname);
            let fname_clone = fname.clone();
            doc_tabs = doc_tabs.child(
                div()
                    .id(gpui::SharedString::from(tab_id))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(if is_active { t.row_selected } else { t.input_bg })
                    .border_1()
                    .border_color(if is_active { t.card_border_hover } else { t.input_border })
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .font_weight(if is_active { gpui::FontWeight::MEDIUM } else { gpui::FontWeight::NORMAL })
                    .text_color(if is_active { t.text_primary } else { t.text_secondary })
                    .child(fname)
                    .on_click(cx.listener(move |ws, _, _, cx| {
                        ws.ui.skill_detail_active_doc = Some(fname_clone.clone());
                        cx.notify();
                    })),
            );
        }
    }

    // Footer actions
    let sid_for_toggle = skill.id.clone();
    let toggle_btn = button_with_icon_l(
        "drawer-toggle-mgmt",
        if is_enabled { crate::icons::POWER_OFF_SVG } else { crate::icons::POWER_SVG },
        if is_enabled { i.t("skills.disable_skill") } else { i.t("skills.enable_skill") },
        ButtonVariant::Secondary,
        &t,
        cx,
        move |ws, _, _, cx| {
            let mut store = ws.store.store().skills.clone();
            let new_state = !is_enabled;
            skills::set_management_enabled(&mut store, &sid_for_toggle, new_state);
            let settings = store.settings.clone();
            if let Some(skill) = store.skills.iter_mut().find(|s| s.id == sid_for_toggle) {
                let tools_to_sync: Vec<ToolId> = skills::skills_tools()
                    .iter()
                    .copied()
                    .filter(|t| skill.is_enabled_in(*t))
                    .collect();
                for tool in tools_to_sync {
                    if new_state {
                        let _ = skills::sync_skill_to_tool(&settings, &ws.paths, skill, tool);
                    } else {
                        let _ = skills::unlink_skill_from_tool(&ws.paths, skill, tool);
                    }
                }
            }
            let _ = ws.store.update(|db| db.skills = store);
            ws.persist_store();
            ws.ui.toast(
                if new_state {
                    ws.i18n.t("skills.skill_enabled").to_string()
                } else {
                    ws.i18n.t("skills.skill_disabled").to_string()
                },
                false,
            );
            cx.notify();
        },
    );

    let sid_for_del = skill.id.clone();
    let s_name_for_del = skill.name.clone();
    let del_btn = button_with_icon_l(
        "drawer-del-skill",
        crate::icons::TRASH_SVG,
        i.t("skills.delete"),
        ButtonVariant::Danger,
        &t,
        cx,
        move |ws, _, _, cx| {
            ws.ui.confirm = Some(super::ConfirmState {
                title: ws.i18n.t("skills.uninstall_skill").to_string(),
                message: ws
                    .i18n
                    .raw(
                        &format!("确定要彻底卸载删除 Skill “{}” 吗？", s_name_for_del),
                        &format!(
                            "Are you sure you want to uninstall and delete “{}”?",
                            s_name_for_del
                        ),
                    )
                    .to_string(),
                action: super::ConfirmAction::DeleteSkill {
                    id: sid_for_del.clone(),
                },
            });
            ws.ui.selected_skill_id = None;
            cx.notify();
        },
    );

    let sid_for_update = skill.id.clone();
    let update_btn = button_with_icon_l(
        "drawer-update-skill",
        crate::icons::REFRESH_SVG,
        i.t("skills.update"),
        ButtonVariant::Secondary,
        &t,
        cx,
        move |ws, _, _, cx| {
            update_single_skill_action(ws, sid_for_update.clone(), cx);
        },
    );

    let open_data_dir = button_with_icon_l(
        "drawer-open-data-dir",
        crate::icons::FOLDER_SVG,
        i.t("skills.open_data_dir"),
        ButtonVariant::Secondary,
        &t,
        cx,
        move |_, _, _, _| {
            super::open_path_in_default_manager(&skill_folder_for_central);
        },
    );

    let drawer_body = div()
        .flex()
        .flex_col()
        .size_full()
        .min_h(px(0.0))
        .child(header)
        // Scrollable content
        .child(
            div()
                .id("drawer-scroll-container")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .children((!description.is_empty()).then(|| {
                    div()
                        .text_size(px(13.0))
                        .text_color(t.text_secondary)
                        .line_height(gpui::relative(1.4))
                        .child(description)
                }))
                .child(central_path_row)
                .children(repo_url_row)
                .child(meta_card)
                .child(local_only_card)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(t.text_primary)
                                .child(i.t("skills.tags")),
                        )
                        .child(tags_section),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(t.text_primary)
                                        .child(i.t("skills.tool_sync_status")),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(t.text_muted)
                                        .child(format!("已同步 {} / {} 个工具", synced_count, total_count)),
                                ),
                        )
                        .child(tool_grid),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(t.text_primary)
                                        .child(i.t("skills.documents")),
                                )
                                .child(doc_tabs),
                        )
                        .child(
                            div()
                                .id("drawer-doc-content-scroll")
                                .p(px(12.0))
                                .rounded(px(8.0))
                                .bg(t.input_bg)
                                .border_1()
                                .border_color(t.input_border)
                                .max_h(px(320.0))
                                .overflow_y_scroll()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .line_height(gpui::relative(1.4))
                                        .text_color(t.text_primary)
                                        .child(current_doc_content),
                                ),
                        ),
                ),
        )
        // Footer actions
        .child(
            div()
                .p(px(12.0))
                .border_t_1()
                .border_color(t.card_border)
                .bg(t.card_bg)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(open_data_dir)
                        .child(update_btn)
                        .child(toggle_btn),
                )
                .child(del_btn),
        );

    super::drawer_scaffold(
        "skill-detail-drawer",
        &t,
        px(540.0),
        ws.ui.has_non_drawer_modal(),
        drawer_body.into_any_element(),
        cx,
        |ws, _, cx| {
            ws.ui.selected_skill_id = None;
            cx.notify();
        },
    )
}

/// Metadata edit modal (Group & Note)
pub(crate) fn render_skill_metadata_modal(
    skill_id: String,
    group_input: gpui::Entity<TextInput>,
    note_input: gpui::Entity<TextInput>,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let sid = skill_id.clone();
    let g_in = group_input.clone();
    let n_in = note_input.clone();

    let body = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w(px(400.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_primary)
                        .child(i.t("skills.skill_group")),
                )
                .child(input_container(&t, group_input)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_primary)
                        .child(i.t("skills.skill_note")),
                )
                .child(input_container(&t, note_input)),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(button_l(
                    "skill-meta-cancel",
                    i.t("skills.cancel"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        ws.ui.skill_editing_metadata = None;
                        cx.notify();
                    },
                ))
                .child(button_l(
                    "skill-meta-save",
                    i.t("skills.save"),
                    ButtonVariant::Primary,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        let grp = g_in.read(cx).text().trim().to_string();
                        let nte = n_in.read(cx).text().trim().to_string();
                        let mut store = ws.store.store().skills.clone();
                        skills::update_metadata(
                            &mut store,
                            &sid,
                            Some(grp),
                            Some(nte),
                            None,
                        );
                        let _ = ws.store.update(|db| db.skills = store);
                        ws.persist_store();
                        ws.ui.skill_editing_metadata = None;
                        ws.ui.toast(ws.i18n.t("skills.metadata_saved").to_string(), false);
                        cx.notify();
                    },
                )),
        );

    modal_scaffold_sized(
        &t,
        &i.t("skills.edit_skill_group_note"),
        px(440.0),
        None,
        body.into_any_element(),
        cx,
        |ws, _, _, cx| {
            ws.ui.skill_editing_metadata = None;
            cx.notify();
        },
    )
}

/// Tag add modal
pub(crate) fn render_skill_add_tag_modal(
    skill_id: String,
    tag_input: gpui::Entity<TextInput>,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let sid = skill_id.clone();
    let t_in = tag_input.clone();

    let body = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w(px(320.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_primary)
                        .child(i.t("skills.enter_new_tag_name")),
                )
                .child(input_container(&t, tag_input)),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(button_l(
                    "skill-tag-cancel",
                    i.t("skills.cancel"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        ws.ui.skill_adding_tag = None;
                        cx.notify();
                    },
                ))
                .child(button_l(
                    "skill-tag-save",
                    i.t("skills.add"),
                    ButtonVariant::Primary,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        let new_tag = t_in.read(cx).text().trim().to_string();
                        if !new_tag.is_empty() {
                            let mut store = ws.store.store().skills.clone();
                            if let Some(s) = store.skills.iter_mut().find(|s| s.id == sid) {
                                if !s.tags.contains(&new_tag) {
                                    s.tags.push(new_tag);
                                    s.touch();
                                }
                            }
                            let _ = ws.store.update(|db| db.skills = store);
                            ws.persist_store();
                        }
                        ws.ui.skill_adding_tag = None;
                        cx.notify();
                    },
                )),
        );

    modal_scaffold_sized(
        &t,
        &i.t("skills.add_skill_tag"),
        px(360.0),
        None,
        body.into_any_element(),
        cx,
        |ws, _, _, cx| {
            ws.ui.skill_adding_tag = None;
            cx.notify();
        },
    )
}

/// Backward compatibility stub for workspace.rs
pub fn render_skill_detail_dialog(
    detail: SkillDetailState,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let title = i.raw(
        &format!("Skill 详情 - {}", detail.name),
        &format!("Skill Details - {}", detail.name),
    );

    let path_clone = detail.path.clone();

    let body = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w(px(680.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(t.text_muted)
                        .child(detail.path.display().to_string()),
                )
                .child(button_l(
                    "skill-dlg-reveal",
                    i.t("skills.reveal_in_file_manager"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    move |_, _, _, _| {
                        super::open_path_in_default_manager(&path_clone);
                    },
                )),
        )
        .child(
            div()
                .id("skill-detail-scroll")
                .flex()
                .flex_col()
                .gap(px(4.0))
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(t.input_bg)
                .border_1()
                .border_color(t.input_border)
                .max_h(px(400.0))
                .overflow_y_scroll()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_primary)
                        .child(if detail.skill_md.is_empty() {
                            i.t("skills.no_skill_md_found").to_string()
                        } else {
                            detail.skill_md
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .child(button_l(
                    "skill-dlg-close",
                    i.t("skills.close"),
                    ButtonVariant::Primary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        ws.ui.skill_detail_dialog = None;
                        cx.notify();
                    },
                )),
        );

    modal_scaffold_custom(&t, &title, px(720.0), body.into_any_element(), cx, |ws, _, _, cx| {
        ws.ui.skill_detail_dialog = None;
        cx.notify();
    })
}

fn open_batch_delete_skills_modal(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let all_skills = skills::list(&ws.store.store().skills);
    if all_skills.is_empty() {
        ws.ui.toast(
            ws.i18n
                .raw("当前没有已安装技能", "No installed skills to delete")
                .to_string(),
            false,
        );
        cx.notify();
        return;
    }

    let items: Vec<SkillMultiSelectItem> = all_skills
        .into_iter()
        .map(|s| {
            let tool_count = s.enabled_tools.len();
            let subtitle = ws
                .i18n
                .raw(
                    &format!("{} · 已启用 {tool_count} 个工具", s.source_type),
                    &format!("{} · {tool_count} tools enabled", s.source_type),
                )
                .to_string();
            SkillMultiSelectItem {
                key: s.id,
                name: s.name,
                subtitle,
                description: s.description.or(s.user_note),
                badge: None,
            }
        })
        .collect();

    let search_input = cx.new(|cx| TextInput::new("搜索待删除技能…", cx));
    ws.ui.close_skill_multi_select_modal();
    ws.ui.skill_multi_select_modal = Some(SkillMultiSelectModalState {
        title: ws
            .i18n
            .raw("批量删除技能", "Batch Delete Skills")
            .to_string(),
        subtitle: ws
            .i18n
            .raw(
                "勾选要删除的技能（将从中央仓库及所有已启用工具目录中移除）",
                "Select skills to delete (removed from central repository and all enabled tools)",
            )
            .to_string(),
        mode: SkillMultiSelectMode::BatchDelete,
        items,
        selected_keys: std::collections::HashSet::new(),
        search_input,
        busy: false,
    });
    cx.notify();
}

fn should_auto_install_git_clone(cloned: &aitoolplus_core::skill_git::ClonedGitSkillRepo) -> bool {
    cloned.candidates.len() == 1
        && (cloned.requested_subpath.is_some() || cloned.candidates[0].subpath.is_empty())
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

fn format_duplicate_skill_message(i: crate::i18n::I18n, duplicates: &[String]) -> String {
    let count = duplicates.len();
    let sample_zh = duplicates.iter().take(5).cloned().collect::<Vec<_>>().join("、");
    let sample_en = duplicates.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    let suffix_zh = if count > 5 {
        format!(" 等 {count} 个")
    } else {
        String::new()
    };
    let suffix_en = if count > 5 {
        format!(" and {} more", count - 5)
    } else {
        String::new()
    };
    i.raw(
        &format!("本地已存在同名技能：{sample_zh}{suffix_zh}，继续安装将覆盖现有目录与配置。是否确认覆盖？"),
        &format!("Skill(s) already exist locally: {sample_en}{suffix_en}. Installing again will overwrite existing files. Continue?"),
    )
    .to_string()
}

pub(crate) fn execute_install_git_candidates(
    ws: &mut Workspace,
    cloned: aitoolplus_core::skill_git::ClonedGitSkillRepo,
    selected_subpaths: Vec<String>,
    overwrite: bool,
    cx: &mut Context<Workspace>,
) {
    let paths = ws.paths.clone();
    let settings = ws.store.store().skills.settings.clone();
    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        let res = cx
            .background_spawn(async move {
                let mut temporary = aitoolplus_core::skills::SkillsStore {
                    settings,
                    ..Default::default()
                };
                let install_res = aitoolplus_core::skill_git::install_candidates_from_clone(
                    &mut temporary,
                    &paths,
                    &cloned,
                    &selected_subpaths,
                    None,
                );
                aitoolplus_core::skill_git::cleanup_cloned_repo(&cloned.temp_dir);
                install_res.map(|names| (names, temporary.skills))
            })
            .await;

        let _ = weak.update(cx, |ws, cx| {
            ws.ui.skill_multi_select_modal = None;
            match res {
                Ok((names, mut skills)) => {
                    for skill in skills.drain(..) {
                        aitoolplus_core::skills::upsert(&mut ws.store.store_mut().skills, skill);
                    }
                    ws.persist_store();
                    let count = names.len();
                    let sample = names.into_iter().take(3).collect::<Vec<_>>().join("、");
                    let msg = if overwrite {
                        ws.i18n.raw(
                            &format!("已覆盖安装 {count} 个技能：{sample}"),
                            &format!("Overwrote {count} skill(s): {sample}"),
                        )
                    } else if count == 1 {
                        ws.i18n.raw(
                            &format!("已安装技能 {sample}"),
                            &format!("Installed skill {sample}"),
                        )
                    } else {
                        ws.i18n.raw(
                            &format!("已成功安装 {count} 个技能：{sample}"),
                            &format!("Installed {count} skills: {sample}"),
                        )
                    }
                    .to_string();
                    ws.ui.toast(msg, false);
                }
                Err(err) => ws.ui.toast(err, true),
            }
            cx.notify();
        });
    })
    .detach();
}

enum GitInstallOutcome {
    AutoInstall {
        cloned: aitoolplus_core::skill_git::ClonedGitSkillRepo,
    },
    ChooseMultiple {
        cloned: aitoolplus_core::skill_git::ClonedGitSkillRepo,
    },
}

fn install_git_skill_action(ws: &mut Workspace, url: String, cx: &mut Context<Workspace>) {
    ws.ui.skill_git_modal = None;
    ws.ui.toast(
        ws.i18n
            .t("skills.cloning_and_installing_git")
            .to_string(),
        false,
    );
    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        let result: Result<GitInstallOutcome, String> = cx
            .background_spawn(async move {
                let cloned = aitoolplus_core::skill_git::clone_and_inspect(&url)?;
                if should_auto_install_git_clone(&cloned) {
                    Ok(GitInstallOutcome::AutoInstall { cloned })
                } else {
                    Ok(GitInstallOutcome::ChooseMultiple { cloned })
                }
            })
            .await;
        let _ = weak.update(cx, |ws, cx| {
            match result {
                Ok(GitInstallOutcome::AutoInstall { cloned }) => {
                    let cand = cloned.candidates[0].clone();
                    let conflicts = skills::find_existing_skill_conflicts(
                        &ws.store.store().skills,
                        &ws.paths,
                        &[cand.name],
                    );
                    if !conflicts.is_empty() {
                        ws.ui.dismiss_confirm();
                        ws.ui.confirm = Some(super::ConfirmState {
                            title: ws.i18n.raw("技能已存在", "Skill Already Exists").to_string(),
                            message: format_duplicate_skill_message(ws.i18n, &conflicts),
                            action: super::ConfirmAction::OverwriteGitSkills {
                                cloned,
                                selected_subpaths: vec![cand.subpath],
                            },
                        });
                    } else {
                        execute_install_git_candidates(ws, cloned, vec![cand.subpath], false, cx);
                    }
                }
                Ok(GitInstallOutcome::ChooseMultiple { cloned }) => {
                    let existing_names: std::collections::HashSet<String> = ws
                        .store
                        .store()
                        .skills
                        .skills
                        .iter()
                        .flat_map(|s| [s.name.to_lowercase(), s.central_path.to_lowercase()])
                        .collect();
                    let installed_badge = ws.i18n.raw("已安装", "Installed").to_string();

                    let mut items = Vec::with_capacity(cloned.candidates.len());
                    let mut selected_keys = std::collections::HashSet::new();
                    for cand in &cloned.candidates {
                        let already_installed =
                            existing_names.contains(&cand.name.to_lowercase());
                        if !already_installed {
                            selected_keys.insert(cand.subpath.clone());
                        }
                        let subtitle = if cand.subpath.is_empty() {
                            ws.i18n
                                .raw("仓库根目录", "Repository root")
                                .to_string()
                        } else {
                            cand.subpath.clone()
                        };
                        items.push(SkillMultiSelectItem {
                            key: cand.subpath.clone(),
                            name: cand.name.clone(),
                            subtitle,
                            description: cand.description.clone(),
                            badge: already_installed.then(|| installed_badge.clone()),
                        });
                    }

                    let repo_display = cloned.source_url.clone();
                    let count = items.len();
                    let search_input = cx.new(|cx| TextInput::new("搜索仓库中的技能…", cx));
                    ws.ui.close_skill_multi_select_modal();
                    ws.ui.skill_multi_select_modal = Some(SkillMultiSelectModalState {
                        title: ws
                            .i18n
                            .raw("选择要安装的技能", "Select Skills to Install")
                            .to_string(),
                        subtitle: ws
                            .i18n
                            .raw(
                                &format!("仓库 {repo_display} 共发现 {count} 个技能，请勾选要安装的项"),
                                &format!("Found {count} skills in {repo_display}; select items to install"),
                            )
                            .to_string(),
                        mode: SkillMultiSelectMode::InstallFromGit { cloned },
                        items,
                        selected_keys,
                        search_input,
                        busy: false,
                    });
                }
                Err(error) => ws.ui.toast(error, true),
            }
            cx.notify();
        });
    })
    .detach();
    cx.notify();
}

pub(crate) fn render_skill_multi_select_modal(
    state: SkillMultiSelectModalState,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let is_delete = matches!(state.mode, SkillMultiSelectMode::BatchDelete);
    let accent_color = if is_delete { t.danger } else { t.accent };

    let q = state.search_input.read(cx).text().trim().to_lowercase();
    let filtered_items: Vec<SkillMultiSelectItem> = state
        .items
        .iter()
        .filter(|item| {
            q.is_empty()
                || item.name.to_lowercase().contains(&q)
                || item.subtitle.to_lowercase().contains(&q)
                || item
                    .description
                    .as_deref()
                    .is_some_and(|d| d.to_lowercase().contains(&q))
        })
        .cloned()
        .collect();

    let total_count = state.items.len();
    let selected_count = state.selected_keys.len();
    let visible_keys: Vec<String> = filtered_items.iter().map(|it| it.key.clone()).collect();
    let visible_keys_for_all = visible_keys.clone();
    let visible_keys_for_invert = visible_keys;
    let busy = state.busy;

    let toolbar = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(button_l(
                    "skill-multi-select-all",
                    i.raw("全选", "Select all"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        if let Some(modal) = ws.ui.skill_multi_select_modal.as_mut() {
                            if modal.busy {
                                return;
                            }
                            for k in &visible_keys_for_all {
                                modal.selected_keys.insert(k.clone());
                            }
                            cx.notify();
                        }
                    },
                ))
                .child(button_l(
                    "skill-multi-invert",
                    i.raw("反选", "Invert"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        if let Some(modal) = ws.ui.skill_multi_select_modal.as_mut() {
                            if modal.busy {
                                return;
                            }
                            invert_selected_keys(&mut modal.selected_keys, &visible_keys_for_invert);
                            cx.notify();
                        }
                    },
                )),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(t.text_secondary)
                .child(
                    i.raw(
                        &format!("已选 {selected_count} / {total_count}"),
                        &format!("Selected {selected_count} / {total_count}"),
                    )
                    .to_string(),
                ),
        );

    let mut list = div()
        .id("skill-multi-select-list")
        .flex()
        .flex_col()
        .gap(px(6.0))
        .max_h(px(340.0))
        .overflow_y_scroll()
        .pr(px(4.0));

    if filtered_items.is_empty() {
        list = list.child(
            div()
                .py(px(28.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .text_color(t.text_muted)
                .child(i.raw("没有匹配的技能", "No matching skills")),
        );
    } else {
        for (idx, item) in filtered_items.iter().enumerate() {
            let is_checked = state.selected_keys.contains(&item.key);
            let key_for_click = item.key.clone();
            let row_id = gpui::SharedString::from(format!("skill-multi-row-{idx}"));

            let checkbox_box = div()
                .size(px(16.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(if is_checked {
                    accent_color
                } else {
                    t.input_border
                })
                .bg(if is_checked { accent_color } else { t.input_bg })
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .children(is_checked.then(|| {
                    crate::icons::svg_icon(crate::icons::CHECK_SVG, px(11.0), gpui::white().into())
                }));

            let mut title_row = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_primary)
                        .truncate()
                        .child(item.name.clone()),
                );
            if let Some(ref b) = item.badge {
                title_row = title_row.child(badge(&t, b.clone(), BadgeKind::Accent));
            }

            let mut info_col = div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .flex_1()
                .min_w(px(0.0))
                .child(title_row)
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(t.text_muted)
                        .truncate()
                        .child(item.subtitle.clone()),
                );
            if let Some(ref desc) = item.description {
                let desc_trimmed = desc.trim();
                if !desc_trimmed.is_empty() {
                    info_col = info_col.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.text_secondary)
                            .truncate()
                            .child(desc_trimmed.to_string()),
                    );
                }
            }

            list = list.child(
                div()
                    .id(row_id)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(if is_checked {
                        t.row_selected
                    } else {
                        t.card_bg
                    })
                    .border_1()
                    .border_color(if is_checked {
                        accent_color
                    } else {
                        t.card_border
                    })
                    .hover(|h| h.bg(t.row_hover))
                    .child(checkbox_box)
                    .child(info_col)
                    .on_click(cx.listener(move |ws, _, _, cx| {
                        if let Some(modal) = ws.ui.skill_multi_select_modal.as_mut() {
                            if modal.busy {
                                return;
                            }
                            if !modal.selected_keys.remove(&key_for_click) {
                                modal.selected_keys.insert(key_for_click.clone());
                            }
                            cx.notify();
                        }
                    })),
            );
        }
    }

    let action_btn = match &state.mode {
        SkillMultiSelectMode::InstallFromGit { .. } => {
            let label = i
                .raw(
                    &format!("安装选中 ({selected_count})"),
                    &format!("Install selected ({selected_count})"),
                )
                .to_string();
            button_with_icon_loading_l(
                "skill-multi-confirm-install",
                crate::icons::DOWNLOAD_SVG,
                label,
                ButtonVariant::Primary,
                busy,
                &t,
                cx,
                |ws, _, _, cx| {
                    let Some(modal) = ws.ui.skill_multi_select_modal.as_mut() else {
                        return;
                    };
                    if modal.busy {
                        return;
                    }
                    let selected_items: Vec<(String, String)> = modal
                        .items
                        .iter()
                        .filter(|it| modal.selected_keys.contains(&it.key))
                        .map(|it| (it.key.clone(), it.name.clone()))
                        .collect();
                    if selected_items.is_empty() {
                        ws.ui.toast(
                            ws.i18n
                                .raw("请至少选择一个技能", "Select at least one skill")
                                .to_string(),
                            true,
                        );
                        cx.notify();
                        return;
                    }
                    let selected_keys: Vec<String> =
                        selected_items.iter().map(|(k, _)| k.clone()).collect();
                    let selected_names: Vec<String> =
                        selected_items.iter().map(|(_, n)| n.clone()).collect();
                    let conflicts = skills::find_existing_skill_conflicts(
                        &ws.store.store().skills,
                        &ws.paths,
                        &selected_names,
                    );
                    let cloned = match &modal.mode {
                        SkillMultiSelectMode::InstallFromGit { cloned } => cloned.clone(),
                        SkillMultiSelectMode::BatchDelete => return,
                    };
                    if !conflicts.is_empty() {
                        // Move cloned repo ownership into ConfirmAction without deleting `temp_dir`.
                        ws.ui.skill_multi_select_modal = None;
                        ws.ui.dismiss_confirm();
                        ws.ui.confirm = Some(super::ConfirmState {
                            title: ws.i18n.raw("存在重复技能", "Duplicate Skills Detected").to_string(),
                            message: format_duplicate_skill_message(ws.i18n, &conflicts),
                            action: super::ConfirmAction::OverwriteGitSkills {
                                cloned,
                                selected_subpaths: selected_keys,
                            },
                        });
                        cx.notify();
                        return;
                    }
                    modal.busy = true;
                    cx.notify();
                    execute_install_git_candidates(ws, cloned, selected_keys, false, cx);
                },
            )
        }
        SkillMultiSelectMode::BatchDelete => {
            let label = i
                .raw(
                    &format!("删除选中 ({selected_count})"),
                    &format!("Delete selected ({selected_count})"),
                )
                .to_string();
            button_with_icon_l(
                "skill-multi-confirm-delete",
                crate::icons::TRASH_SVG,
                label,
                ButtonVariant::Danger,
                &t,
                cx,
                |ws, _, _, cx| {
                    let Some(modal) = ws.ui.skill_multi_select_modal.as_ref() else {
                        return;
                    };
                    let selected_items: Vec<(String, String)> = modal
                        .items
                        .iter()
                        .filter(|it| modal.selected_keys.contains(&it.key))
                        .map(|it| (it.key.clone(), it.name.clone()))
                        .collect();
                    if selected_items.is_empty() {
                        ws.ui.toast(
                            ws.i18n
                                .raw("请至少选择一个技能", "Select at least one skill")
                                .to_string(),
                            true,
                        );
                        cx.notify();
                        return;
                    }
                    let count = selected_items.len();
                    let sample_names: Vec<String> = selected_items
                        .iter()
                        .take(5)
                        .map(|(_, name)| name.clone())
                        .collect();
                    let suffix = if count > 5 {
                        format!(" 等共 {count} 个")
                    } else {
                        format!("（共 {count} 个）")
                    };
                    let ids: Vec<String> = selected_items.into_iter().map(|(id, _)| id).collect();
                    ws.ui.close_skill_multi_select_modal();
                    ws.ui.confirm = Some(super::ConfirmState {
                        title: ws
                            .i18n
                            .raw("确认批量删除技能", "Confirm Batch Delete")
                            .to_string(),
                        message: ws
                            .i18n
                            .raw(
                                &format!(
                                    "确定要删除以下技能吗？此操作将移除中央仓库及各工具目录中的对应技能：{}{}。",
                                    sample_names.join("、"),
                                    suffix
                                ),
                                &format!(
                                    "Delete {} selected skill(s) ({}) from the central repository and all enabled tool directories?",
                                    count,
                                    sample_names.join(", ")
                                ),
                            )
                            .to_string(),
                        action: super::ConfirmAction::BatchDeleteSkills { ids },
                    });
                    cx.notify();
                },
            )
        }
    };

    let body = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w(px(520.0))
        .child(
            div()
                .text_size(px(12.5))
                .text_color(t.text_secondary)
                .line_height(gpui::relative(1.4))
                .child(state.subtitle.clone()),
        )
        .child(input_container(&t, state.search_input))
        .child(toolbar)
        .child(list)
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .pt(px(4.0))
                .child(button_l(
                    "skill-multi-cancel",
                    i.t("skills.cancel"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        ws.ui.close_skill_multi_select_modal();
                        cx.notify();
                    },
                ))
                .child(action_btn),
        );

    modal_scaffold_sized(
        &t,
        &state.title,
        px(560.0),
        None,
        body.into_any_element(),
        cx,
        |ws, _, _, cx| {
            ws.ui.close_skill_multi_select_modal();
            cx.notify();
        },
    )
}

pub(crate) fn render_skill_git_modal(
    git_input: gpui::Entity<TextInput>,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let git_action_input = git_input.clone();

    let body = div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .w(px(460.0))
        .child(
            div()
                .text_size(px(12.5))
                .text_color(t.text_secondary)
                .line_height(gpui::relative(1.4))
                .child(
                    i.raw(
                        "支持仓库根目录（如 https://github.com/owner/repo）或具体技能子目录链接（如 .../tree/master/skills/lark-suite）；若仓库根目录不是 SKILL.md，会扫描子目录并弹出多选确认。",
                        "Supports repository root URLs (e.g. https://github.com/owner/repo) or skill subdirectory links (e.g. .../tree/master/skills/lark-suite). If the root has no SKILL.md, subdirectories are scanned for multi-select.",
                    ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_primary)
                        .child(i.t("skills.git_repository_url")),
                )
                .child(input_container(&t, git_input)),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .pt(px(4.0))
                .child(button_l(
                    "skill-git-cancel",
                    i.t("skills.cancel"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        ws.ui.skill_git_modal = None;
                        cx.notify();
                    },
                ))
                .child(button_with_icon_l(
                    "skill-git-submit",
                    crate::icons::DOWNLOAD_SVG,
                    i.t("skills.clone_install"),
                    ButtonVariant::Primary,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        let url = git_action_input.read(cx).text().trim().to_string();
                        if url.is_empty() {
                            ws.ui.toast(
                                ws.i18n
                                    .t("skills.git_url_is_required")
                                    .to_string(),
                                true,
                            );
                            cx.notify();
                            return;
                        }
                        install_git_skill_action(ws, url, cx);
                    },
                )),
        );

    modal_scaffold_sized(
        &t,
        &i.t("skills.clone_install_git_skill"),
        px(500.0),
        None,
        body.into_any_element(),
        cx,
        |ws, _, _, cx| {
            ws.ui.skill_git_modal = None;
            cx.notify();
        },
    )
}

fn render_store_tab(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let mut store = ws.store.store().skills.clone();

    // Ensure default repos exist in store and merge any new defaults
    let mut repos_changed = false;
    for def_repo in skills::default_skill_repos() {
        if !store.settings.repos.iter().any(|r| r.owner.eq_ignore_ascii_case(&def_repo.owner) && r.name.eq_ignore_ascii_case(&def_repo.name)) {
            store.settings.repos.push(def_repo);
            repos_changed = true;
        }
    }
    if repos_changed {
        let _ = ws.store.update(|db| db.skills = store.clone());
        ws.persist_store();
    }

    let current_source = ws.ui.skill_store_source;

    // Initial load: if skills.sh results are empty and not loading and no query, load curated
    if current_source == SkillStoreSource::SkillsSh
        && ws.ui.skill_store_results.is_empty()
        && !ws.ui.skill_store_loading
        && ws.ui.skill_store_query.is_empty()
    {
        ws.ui.skill_store_results = skills::curated_skills();
    }

    let mut section = div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .h_full()
        .min_h(px(0.0))
        .gap(px(12.0));

    // Top source switcher
    let source_switcher = div()
        .flex()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(6.0))
        .bg(t.input_bg)
        .border_1()
        .border_color(t.card_border)
        .child(button_l(
            "store-source-repos",
            i.t("skills.repositories"),
            if current_source == SkillStoreSource::Repos {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Ghost
            },
            &t,
            cx,
            |ws, _, _, cx| {
                let sh_query = ws.ui.skill_store_search.read(cx).text().trim().to_string();
                if !sh_query.is_empty() {
                    ws.ui.skill_store_repos_search.update(cx, |inp, cx| inp.set_text_silent(sh_query, cx));
                }
                ws.ui.skill_store_source = SkillStoreSource::Repos;
                cx.notify();
            },
        ))
        .child(button_l(
            "store-source-skillssh",
            "skills.sh",
            if current_source == SkillStoreSource::SkillsSh {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Ghost
            },
            &t,
            cx,
            |ws, _, _, cx| {
                let repo_query = ws.ui.skill_store_repos_search.read(cx).text().trim().to_string();
                if !repo_query.is_empty() {
                    ws.ui.skill_store_search.update(cx, |inp, cx| inp.set_text_silent(repo_query.clone(), cx));
                    trigger_store_search(ws, repo_query, cx);
                }
                ws.ui.skill_store_source = SkillStoreSource::SkillsSh;
                cx.notify();
            },
        ));

    let header_row = div()
        .flex()
        .items_center()
        .justify_between()
        .child(section_title(
            &t,
            i.t("skills.discover_skills"),
            Some(i.t("skills.browse_community_repos_or")),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(source_switcher),
        );

    section = section.child(header_row);

    match current_source {
        SkillStoreSource::Repos => {
            let repos_search_input = ws.ui.skill_store_repos_search.clone();
            let repo_filter_val = ws.ui.skill_store_repo_filter.clone();
            let status_filter_val = ws.ui.skill_store_status_filter.clone();

            let repo_btn_label = if repo_filter_val == "all" {
                i.t("skills.all_repos").to_string()
            } else {
                repo_filter_val.clone()
            };

            let status_btn_label = match status_filter_val.as_str() {
                "installed" => i.t("skills.installed").to_string(),
                "uninstalled" => i.t("skills.uninstalled").to_string(),
                _ => i.t("skills.all_status").to_string(),
            };

            let is_repo_open = ws.ui.skill_store_repo_dropdown_open;
            let is_status_open = ws.ui.skill_store_status_dropdown_open;
            let current_repo_filter = ws.ui.skill_store_repo_filter.clone();
            let current_status_filter = ws.ui.skill_store_status_filter.clone();

            let repo_trigger = div()
                .id("store-repo-filter-btn")
                .cursor_pointer()
                .h(px(30.0))
                .px(px(12.0))
                .rounded(px(8.0))
                .bg(t.tab_active_bg)
                .border_1()
                .border_color(if is_repo_open { t.card_border_hover } else { t.card_border })
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_primary)
                .hover(|h| h.bg(t.card_hover).border_color(t.card_border_hover))
                .child(crate::icons::svg_icon(
                    if is_repo_open {
                        crate::icons::CHEVRON_UP_SVG
                    } else {
                        crate::icons::CHEVRON_DOWN_SVG
                    },
                    px(13.0),
                    t.text_secondary,
                ))
                .child(repo_btn_label);

            let repo_menu_list = if is_repo_open {
                let mut rows = Vec::new();
                let is_all = current_repo_filter == "all";
                rows.push(
                    div()
                        .id("store-repo-opt-all")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .text_size(px(12.5))
                        .text_color(t.text_primary)
                        .bg(if is_all { t.row_selected } else { gpui::rgba(0x00000000) })
                        .hover(|h| h.bg(t.row_hover))
                        .child(i.t("skills.all_repositories"))
                        .children(is_all.then(|| crate::icons::svg_icon(crate::icons::CHECK_SVG, px(12.0), t.accent)))
                        .on_mouse_down(gpui::MouseButton::Left, cx.listener(|ws, _, _, cx| {
                            cx.stop_propagation();
                            ws.ui.skill_store_repo_filter = "all".to_string();
                            ws.ui.skill_store_repo_dropdown_open = false;
                            cx.notify();
                        })),
                );
                for repo in &store.settings.repos {
                    let repo_tag = format!("{}/{}", repo.owner, repo.name);
                    let repo_tag_click = repo_tag.clone();
                    let is_sel = current_repo_filter == repo_tag;
                    let opt_id = format!("store-repo-opt-{}", repo_tag);
                    rows.push(
                        div()
                            .id(gpui::SharedString::from(opt_id))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .text_size(px(12.5))
                            .text_color(t.text_primary)
                            .bg(if is_sel { t.row_selected } else { gpui::rgba(0x00000000) })
                            .hover(|h| h.bg(t.row_hover))
                            .child(repo_tag)
                            .children(is_sel.then(|| crate::icons::svg_icon(crate::icons::CHECK_SVG, px(12.0), t.accent)))
                            .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |ws, _, _, cx| {
                                cx.stop_propagation();
                                ws.ui.skill_store_repo_filter = repo_tag_click.clone();
                                ws.ui.skill_store_repo_dropdown_open = false;
                                cx.notify();
                            })),
                    );
                }
                Some(div().flex().flex_col().gap(px(2.0)).children(rows))
            } else {
                None
            };

            let repo_dropdown_btn = {
                let mut drop = crate::components::MenuDrop::new(
                    "store-repo-dropdown",
                    is_repo_open,
                    &t,
                    cx,
                )
                .align_end(true)
                .menu_width(250.0)
                .max_height(280.0)
                .trigger(repo_trigger);
                if let Some(menu) = repo_menu_list {
                    drop = drop.menu(menu);
                }
                drop.render(
                    |ws, was_open, _cx| {
                        ws.ui.skill_store_repo_dropdown_open = !was_open;
                        ws.ui.skill_store_status_dropdown_open = false;
                    },
                    |ws, _cx| {
                        ws.ui.skill_store_repo_dropdown_open = false;
                    },
                )
            };

            let status_trigger = div()
                .id("store-status-filter-btn")
                .cursor_pointer()
                .h(px(30.0))
                .px(px(12.0))
                .rounded(px(8.0))
                .bg(t.tab_active_bg)
                .border_1()
                .border_color(if is_status_open { t.card_border_hover } else { t.card_border })
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(12.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_primary)
                .hover(|h| h.bg(t.card_hover).border_color(t.card_border_hover))
                .child(crate::icons::svg_icon(
                    if is_status_open {
                        crate::icons::CHEVRON_UP_SVG
                    } else {
                        crate::icons::CHEVRON_DOWN_SVG
                    },
                    px(13.0),
                    t.text_secondary,
                ))
                .child(status_btn_label);

            let status_menu_list = if is_status_open {
                let status_options = [
                    ("all", i.t("skills.all_status")),
                    ("installed", i.t("skills.installed")),
                    ("uninstalled", i.t("skills.uninstalled")),
                ];
                let mut rows = Vec::new();
                for (opt_val, opt_label) in status_options {
                    let is_sel = current_status_filter == opt_val;
                    let opt_val_str = opt_val.to_string();
                    let opt_id = format!("store-status-opt-{}", opt_val);
                    rows.push(
                        div()
                            .id(gpui::SharedString::from(opt_id))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .text_size(px(12.5))
                            .text_color(t.text_primary)
                            .bg(if is_sel { t.row_selected } else { gpui::rgba(0x00000000) })
                            .hover(|h| h.bg(t.row_hover))
                            .child(opt_label)
                            .children(is_sel.then(|| crate::icons::svg_icon(crate::icons::CHECK_SVG, px(12.0), t.accent)))
                            .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |ws, _, _, cx| {
                                cx.stop_propagation();
                                ws.ui.skill_store_status_filter = opt_val_str.clone();
                                ws.ui.skill_store_status_dropdown_open = false;
                                cx.notify();
                            })),
                    );
                }
                Some(div().flex().flex_col().gap(px(2.0)).children(rows))
            } else {
                None
            };

            let status_dropdown_btn = {
                let mut drop = crate::components::MenuDrop::new(
                    "store-status-dropdown",
                    is_status_open,
                    &t,
                    cx,
                )
                .align_end(true)
                .menu_width(148.0)
                .trigger(status_trigger);
                if let Some(menu) = status_menu_list {
                    drop = drop.menu(menu);
                }
                drop.render(
                    |ws, was_open, _cx| {
                        ws.ui.skill_store_status_dropdown_open = !was_open;
                        ws.ui.skill_store_repo_dropdown_open = false;
                    },
                    |ws, _cx| {
                        ws.ui.skill_store_status_dropdown_open = false;
                    },
                )
            };

            let manage_repos_btn = button_with_icon_l(
                "store-manage-repos-btn",
                crate::icons::SETTINGS_SVG,
                i.t("skills.manage_repos"),
                ButtonVariant::Secondary,
                &t,
                cx,
                |ws, _, _, cx| {
                    ws.ui.skill_store_repo_manager_open = true;
                    cx.notify();
                },
            );

            let refresh_btn = button_with_icon_l(
                "store-repos-refresh-btn",
                crate::icons::REFRESH_SVG,
                i.t("skills.reset_2"),
                ButtonVariant::Secondary,
                &t,
                cx,
                |ws, _, _, cx| {
                    ws.ui.skill_store_repos_search.update(cx, |inp, cx| inp.set_text_silent("", cx));
                    ws.ui.skill_store_repo_filter = "all".to_string();
                    ws.ui.skill_store_status_filter = "all".to_string();
                    cx.notify();
                },
            );

            let repos_toolbar = div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().child(input_container(&t, repos_search_input)))
                .child(repo_dropdown_btn)
                .child(status_dropdown_btn)
                .child(manage_repos_btn)
                .child(refresh_btn);

            section = section.child(repos_toolbar);

            // Filter items
            let query = ws.ui.skill_store_repos_search.read(cx).text().trim().to_string();
            let discovered_skills = skills::discover_repo_skills(
                &store,
                Some(&ws.ui.skill_store_repo_filter),
                Some(&ws.ui.skill_store_status_filter),
                Some(&query),
            );

            if discovered_skills.is_empty() {
                let query_str = query.clone();
                let mut empty_container = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(14.0))
                    .py(px(32.0));

                if !query_str.is_empty() {
                    let q_switch = query_str.clone();
                    empty_container = empty_container
                        .child(crate::components::empty_state_svg(
                            &t,
                            crate::icons::SEARCH_SVG,
                            i.t("skills.no_matching_skills_found"),
                            i.raw(
                                &format!("当前仅在已添加的 GitHub 仓库中检索；若要查找全球公开发布的“{}”，请切换至 skills.sh", query_str),
                                &format!("Only configured repositories were searched. To find \"{}\" worldwide, switch to skills.sh", query_str),
                            ),
                        ))
                        .child(button_with_icon_l(
                            "switch-to-skillssh-btn",
                            crate::icons::SEARCH_SVG,
                            i.raw(
                                &format!("前往 skills.sh 全球技能库搜索 “{}”", query_str),
                                &format!("Search \"{}\" on skills.sh", query_str),
                            ),
                            ButtonVariant::Primary,
                            &t,
                            cx,
                            move |ws, _, _, cx| {
                                ws.ui.skill_store_source = SkillStoreSource::SkillsSh;
                                ws.ui.skill_store_search.update(cx, |inp, cx| inp.set_text_silent(q_switch.clone(), cx));
                                trigger_store_search(ws, q_switch.clone(), cx);
                            },
                        ));
                } else {
                    empty_container = empty_container.child(crate::components::empty_state_svg(
                        &t,
                        crate::icons::SEARCH_SVG,
                        i.t("skills.no_skills_found_in"),
                        i.t("skills.click_manage_repos_to"),
                    ));
                }

                section = section.child(empty_container);
            } else {
                // 2-column virtual list
                let rows_count = (discovered_skills.len() + 1) / 2;
                let skills_arc = std::sync::Arc::new(discovered_skills);
                let store_arc = std::sync::Arc::new(store.clone());
                let ws_entity = cx.entity();
                let t_clone = t.clone();
                let i_clone = i.clone();
                let installing_id = ws.ui.skill_store_installing.clone();

                let v_list = uniform_list(
                    "store-repos-vlist",
                    rows_count,
                    move |range: std::ops::Range<usize>, _window: &mut gpui::Window, _cx: &mut gpui::App| -> Vec<gpui::AnyElement> {
                        let mut row_elements = Vec::with_capacity(range.len());
                        for row_idx in range {
                            let idx1 = row_idx * 2;
                            let idx2 = idx1 + 1;

                            let mut row = div()
                                .h(px(116.0))
                                .pb(px(8.0))
                                .flex()
                                .gap(px(10.0))
                                .w_full();

                            if let Some(item1) = skills_arc.get(idx1) {
                                let is_inst1 = store_arc.skills.iter().any(|s| {
                                    s.name.eq_ignore_ascii_case(&item1.skill_id)
                                        || s.name.eq_ignore_ascii_case(&item1.name)
                                        || s.central_path.eq_ignore_ascii_case(&item1.skill_id)
                                });
                                let is_ing1 = installing_id.as_deref() == Some(&item1.id);
                                row = row.child(
                                    div()
                                        .flex_1()
                                        .h_full()
                                        .min_w(px(0.0))
                                        .child(render_virtual_store_skill_card(
                                            item1,
                                            is_inst1,
                                            is_ing1,
                                            &ws_entity,
                                            &t_clone,
                                            &i_clone,
                                        )),
                                );
                            }

                            if let Some(item2) = skills_arc.get(idx2) {
                                let is_inst2 = store_arc.skills.iter().any(|s| {
                                    s.name.eq_ignore_ascii_case(&item2.skill_id)
                                        || s.name.eq_ignore_ascii_case(&item2.name)
                                        || s.central_path.eq_ignore_ascii_case(&item2.skill_id)
                                });
                                let is_ing2 = installing_id.as_deref() == Some(&item2.id);
                                row = row.child(
                                    div()
                                        .flex_1()
                                        .h_full()
                                        .min_w(px(0.0))
                                        .child(render_virtual_store_skill_card(
                                            item2,
                                            is_inst2,
                                            is_ing2,
                                            &ws_entity,
                                            &t_clone,
                                            &i_clone,
                                        )),
                                );
                            } else {
                                row = row.child(div().flex_1().h_full().min_w(px(0.0)));
                            }

                            row_elements.push(row.into_any_element());
                        }
                        row_elements
                    },
                )
                .size_full();

                section = section.child(
                    div()
                        .w_full()
                        .flex_1()
                        .h_full()
                        .min_h(px(0.0))
                        .overflow_hidden()
                        .child(v_list),
                );
            }
        }
        SkillStoreSource::SkillsSh => {
            let store_search_input = ws.ui.skill_store_search.clone();
            let store_search_action_input = store_search_input.clone();

            let search_bar = div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .child(input_container(&t, store_search_input)),
                )
                .child(button_with_icon_l(
                    "store-search-btn",
                    crate::icons::SEARCH_SVG,
                    i.t("skills.search"),
                    ButtonVariant::Primary,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        let query = store_search_action_input.read(cx).text().trim().to_string();
                        trigger_store_search(ws, query, cx);
                    },
                ))
                .child(button_with_icon_l(
                    "store-refresh-btn",
                    crate::icons::REFRESH_SVG,
                    i.t("skills.reset"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        ws.ui.skill_store_search.update(cx, |inp, cx| inp.set_text_silent("", cx));
                        ws.ui.skill_store_query = String::new();
                        ws.ui.skill_store_loading = false;
                        ws.ui.skill_store_error = None;
                        ws.ui.skill_store_results = skills::curated_skills();
                        ws.ui.skill_store_scroll_handle.scroll_to_item(0, gpui::ScrollStrategy::Top);
                        cx.notify();
                    },
                ));

            // Category tag chips
            const STORE_CHIPS: &[(&str, &str)] = &[
                ("热门精选", ""),
                ("Git 规范", "git"),
                ("前端与 UI", "frontend"),
                ("代码审查", "review"),
                ("深度研究", "research"),
                ("Rust 工程", "rust"),
                ("Claude", "claude"),
                ("文档助手", "notion"),
            ];

            let mut chips_bar = div().flex().items_center().gap(px(6.0)).flex_wrap().child(
                div()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(t.text_secondary)
                    .child(i.t("skills.categories")),
            );

            for (chip_label, chip_query) in STORE_CHIPS {
                let q_str = chip_query.to_string();
                let chip_id = format!("chip-{}", chip_label);
                let is_active = ws.ui.skill_store_query == q_str;
                chips_bar = chips_bar.child(button_l(
                    gpui::SharedString::from(chip_id),
                    i.raw(chip_label, chip_label),
                    if is_active {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    },
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        ws.ui.skill_store_search.update(cx, |inp, cx| inp.set_text_silent(q_str.clone(), cx));
                        trigger_store_search(ws, q_str.clone(), cx);
                    },
                ));
            }

            section = section.child(search_bar).child(chips_bar);

            if ws.ui.skill_store_loading && ws.ui.skill_store_results.is_empty() {
                section = section.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .py(px(40.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .text_size(px(13.5))
                                .text_color(t.text_secondary)
                                .child(i.t("skills.searching_skills_sh").to_string()),
                        ),
                );
            } else if let Some(ref err_msg) = ws.ui.skill_store_error {
                let err_display = err_msg.clone();
                let retry_query = ws.ui.skill_store_query.clone();
                section = section.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(14.0))
                        .py(px(40.0))
                        .child(crate::components::empty_state_svg(
                            &t,
                            crate::icons::INFO_SVG,
                            i.t("skills.failed_to_search_skills"),
                            err_display,
                        ))
                        .child(button_with_icon_l(
                            "store-retry-search-btn",
                            crate::icons::REFRESH_SVG,
                            i.t("skills.retry_search"),
                            ButtonVariant::Primary,
                            &t,
                            cx,
                            move |ws, _, _, cx| {
                                trigger_store_search(ws, retry_query.clone(), cx);
                            },
                        )),
                );
            } else if ws.ui.skill_store_results.is_empty() {
                section = section.child(crate::components::empty_state_svg(
                    &t,
                    crate::icons::SEARCH_SVG,
                    i.t("skills.no_skills_found"),
                    i.t("skills.try_a_different_search"),
                ));
            } else {
                let results = ws.ui.skill_store_results.clone();
                let results_len = results.len();
                let rows_count = (results_len + 1) / 2;
                let skills_arc = std::sync::Arc::new(results);
                let store_arc = std::sync::Arc::new(store.clone());
                let ws_entity = cx.entity();
                let t_clone = t.clone();
                let i_clone = i.clone();
                let installing_id = ws.ui.skill_store_installing.clone();

                let v_list = uniform_list(
                    "store-skillssh-vlist",
                    rows_count,
                    move |range: std::ops::Range<usize>, _window: &mut gpui::Window, _cx: &mut gpui::App| -> Vec<gpui::AnyElement> {
                        let mut row_elements = Vec::with_capacity(range.len());
                        for row_idx in range {
                            let idx1 = row_idx * 2;
                            let idx2 = idx1 + 1;

                            let mut row = div()
                                .h(px(116.0))
                                .pb(px(8.0))
                                .flex()
                                .gap(px(10.0))
                                .w_full();

                            if let Some(item1) = skills_arc.get(idx1) {
                                let is_inst1 = store_arc.skills.iter().any(|s| {
                                    s.name.eq_ignore_ascii_case(&item1.skill_id)
                                        || s.name.eq_ignore_ascii_case(&item1.name)
                                        || s.central_path.eq_ignore_ascii_case(&item1.skill_id)
                                });
                                let is_ing1 = installing_id.as_deref() == Some(&item1.id);
                                row = row.child(
                                    div()
                                        .flex_1()
                                        .h_full()
                                        .min_w(px(0.0))
                                        .child(render_virtual_store_skill_card(
                                            item1,
                                            is_inst1,
                                            is_ing1,
                                            &ws_entity,
                                            &t_clone,
                                            &i_clone,
                                        )),
                                );
                            }

                            if let Some(item2) = skills_arc.get(idx2) {
                                let is_inst2 = store_arc.skills.iter().any(|s| {
                                    s.name.eq_ignore_ascii_case(&item2.skill_id)
                                        || s.name.eq_ignore_ascii_case(&item2.name)
                                        || s.central_path.eq_ignore_ascii_case(&item2.skill_id)
                                });
                                let is_ing2 = installing_id.as_deref() == Some(&item2.id);
                                row = row.child(
                                    div()
                                        .flex_1()
                                        .h_full()
                                        .min_w(px(0.0))
                                        .child(render_virtual_store_skill_card(
                                            item2,
                                            is_inst2,
                                            is_ing2,
                                            &ws_entity,
                                            &t_clone,
                                            &i_clone,
                                        )),
                                );
                            } else {
                                row = row.child(div().flex_1().h_full().min_w(px(0.0)));
                            }

                            row_elements.push(row.into_any_element());
                        }
                        row_elements
                    },
                )
                .track_scroll(&ws.ui.skill_store_scroll_handle)
                .size_full();

                section = section.child(
                    div()
                        .w_full()
                        .flex_1()
                        .h_full()
                        .min_h(px(0.0))
                        .overflow_hidden()
                        .child(v_list),
                );

                // Footer with result count status + Powered by skills.sh
                let status_text = if ws.ui.skill_store_query.trim().is_empty() {
                    i.raw(
                        &format!("精选推荐 · 共 {results_len} 个"),
                        &format!("Curated · {results_len} skills"),
                    )
                } else if results_len >= skills::SKILLS_SH_MAX_FETCH_LIMIT {
                    i.raw(
                        &format!("已显示前 {results_len} 个结果（接口上限 {}，可输入 owner/repo 精确查找）", skills::SKILLS_SH_MAX_FETCH_LIMIT),
                        &format!("Showing top {results_len} results (API cap {}; use owner/repo to narrow)", skills::SKILLS_SH_MAX_FETCH_LIMIT),
                    )
                } else {
                    i.raw(
                        &format!("共找到 {results_len} 个结果"),
                        &format!("Found {results_len} results"),
                    )
                };

                let footer = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(px(2.0))
                    .px(px(4.0))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.text_muted)
                            .child(status_text),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.text_muted)
                            .child(i.t("skills.powered_by_skills_sh")),
                    );

                section = section.child(footer);
            }
        }
    }

    section.into_any_element()
}

fn render_virtual_store_skill_card(
    item: &StoreSkillItem,
    is_installed: bool,
    is_installing: bool,
    ws_entity: &gpui::Entity<Workspace>,
    t: &crate::theme::Theme,
    i: &crate::i18n::I18n,
) -> gpui::AnyElement {
    let item_clone = item.clone();
    let id_str = item.id.clone();
    let show_subpath = !item.skill_id.is_empty() && !item.skill_id.eq_ignore_ascii_case(&item.name);
    let github_url = format!("https://github.com/{}/{}", item.repo_owner, item.repo_name);
    let gh_url_for_open = github_url.clone();

    let mut action_btns = div().flex().items_center().gap(px(6.0));

    // GitHub 查看 button
    action_btns = action_btns.child(
        div()
            .id(gpui::SharedString::from(format!("vcard-gh-{}", id_str)))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(5.0))
            .text_size(px(11.5))
            .text_color(t.text_secondary)
            .bg(t.card_hover)
            .border_1()
            .border_color(t.card_border)
            .hover(|h| h.bg(t.input_bg))
            .child(crate::icons::svg_icon(crate::icons::EXTERNAL_LINK_SVG, px(12.0), t.text_secondary))
            .child(i.t("skills.view"))
            .on_click(move |_, _, _| {
                #[cfg(target_os = "windows")]
                {
                    let _ = std::process::Command::new("rundll32")
                        .arg("url.dll,FileProtocolHandler")
                        .arg(&gh_url_for_open)
                        .spawn();
                }
                #[cfg(target_os = "macos")]
                {
                    let _ = std::process::Command::new("open").arg(&gh_url_for_open).spawn();
                }
                #[cfg(target_os = "linux")]
                {
                    let _ = std::process::Command::new("xdg-open").arg(&gh_url_for_open).spawn();
                }
            }),
    );

    // Install / Installed status
    if is_installed {
        action_btns = action_btns.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_secondary)
                .bg(t.row_hover)
                .border_1()
                .border_color(t.card_border)
                .child(crate::icons::svg_icon(crate::icons::CHECK_SVG, px(11.0), t.success))
                .child(i.t("skills.installed")),
        );
    } else if is_installing {
        action_btns = action_btns.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(5.0))
                .text_size(px(11.5))
                .text_color(t.text_muted)
                .bg(t.card_hover)
                .child(i.t("skills.installing")),
        );
    } else {
        let ws_entity_install = ws_entity.clone();
        let item_for_install = item_clone.clone();
        action_btns = action_btns.child(
            div()
                .id(gpui::SharedString::from(format!("vcard-install-{}", id_str)))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(4.0))
                .px(px(9.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_primary)
                .bg(t.row_hover)
                .border_1()
                .border_color(t.card_border)
                .hover(|h| h.bg(t.row_selected))
                .child(crate::icons::svg_icon(crate::icons::PLUS_SVG, px(12.0), t.text_secondary))
                .child(i.t("skills.install"))
                .on_click(move |_, _, cx| {
                    let item_to_install = item_for_install.clone();
                    ws_entity_install.update(cx, |ws, cx| {
                        install_store_skill_action(ws, item_to_install, cx);
                    });
                }),
        );
    }

    div()
        .id(gpui::SharedString::from(format!("store-card-{}", id_str)))
        .flex()
        .flex_col()
        .justify_between()
        .h_full()
        .p(px(10.0))
        .rounded(px(10.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .hover(|h| h.bg(t.card_hover).border_color(t.card_border_hover))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .min_w(px(0.0))
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.text_primary)
                                        .truncate()
                                        .child(item.name.clone()),
                                )
                                .children(show_subpath.then(|| {
                                    div()
                                        .text_size(px(11.0))
                                        .font_family(".AppleSystemUIFontMonospaced, Consolas, monospace")
                                        .text_color(t.text_muted)
                                        .truncate()
                                        .child(item.skill_id.clone())
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .flex_shrink_0()
                                .children((item.installs > 0).then(|| {
                                    badge(
                                        t,
                                        format!("🔥 {}", format_installs(item.installs)),
                                        BadgeKind::Neutral,
                                    )
                                })),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_secondary)
                        .line_height(gpui::relative(1.3))
                        .max_h(px(32.0))
                        .overflow_hidden()
                        .child(if item.description.trim().is_empty() {
                            format!("来自 {}/{}", item.repo_owner, item.repo_name)
                        } else {
                            item.description.trim().to_string()
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pt(px(6.0))
                .border_t_1()
                .border_color(t.card_border.opacity(0.5))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(crate::icons::svg_icon(crate::icons::GITHUB_SVG, px(12.0), t.text_muted))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(t.text_muted)
                                .child(format!("{}/{}", item.repo_owner, item.repo_name)),
                        ),
                )
                .child(action_btns),
        )
        .into_any_element()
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

pub(crate) fn render_skill_repo_manager_modal(
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let store = ws.store.store().skills.clone();
    let configured_repos = if store.settings.repos.is_empty() {
        skills::default_skill_repos()
    } else {
        store.settings.repos.clone()
    };

    let url_input = ws.ui.skill_store_new_repo_url.clone();
    let branch_input = ws.ui.skill_store_new_repo_branch.clone();
    let url_input_action = url_input.clone();
    let branch_input_action = branch_input.clone();

    // 1. Add repo form card
    let add_form = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(14.0))
        .rounded(px(8.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(t.text_primary)
                .child(i.t("skills.add_github_skill_repository")),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_secondary)
                        .child(i.t("skills.repository_url")),
                )
                .child(input_container(&t, url_input)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(t.text_secondary)
                                .child(i.t("skills.branch")),
                        )
                        .child(input_container(&t, branch_input)),
                )
                .child(
                    div()
                        .pt(px(18.0))
                        .child(button_with_icon_l(
                            "add-repo-btn",
                            crate::icons::PLUS_SVG,
                            i.t("skills.add_repo"),
                            ButtonVariant::Primary,
                            &t,
                            cx,
                            move |ws, _, _, cx| {
                                let raw_url = url_input_action.read(cx).text().trim().to_string();
                                let mut branch = branch_input_action.read(cx).text().trim().to_string();
                                if branch.is_empty() {
                                    branch = "main".to_string();
                                }
                                if let Some((owner, name)) = parse_repo_owner_name(&raw_url) {
                                    let mut store = ws.store.store().skills.clone();
                                    skills::add_skill_repo(
                                        &mut store.settings,
                                        skills::SkillRepo {
                                            owner: owner.clone(),
                                            name: name.clone(),
                                            branch,
                                            enabled: true,
                                        },
                                    );
                                    let _ = ws.store.update(|db| db.skills = store);
                                    ws.persist_store();
                                    url_input_action.update(cx, |inp, cx| inp.set_text_silent("", cx));
                                    ws.ui.toast(format!("成功添加仓库 {}/{}", owner, name), false);
                                    cx.notify();
                                } else {
                                    ws.ui.toast(
                                        ws.i18n.t("skills.please_enter_a_valid").to_string(),
                                        true,
                                    );
                                    cx.notify();
                                }
                            },
                        )),
                ),
        );

    // 2. Repos list card
    let mut repo_items = div().flex().flex_col().gap(px(6.0));
    for repo in configured_repos.clone() {
        let owner = repo.owner.clone();
        let name = repo.name.clone();
        let branch = repo.branch.clone();
        let repo_tag = format!("{}/{}", owner, name);
        let repo_url = format!("https://github.com/{}/{}", owner, name);
        let repo_url_open = repo_url.clone();

        // Skill count for this repo
        let skill_count = skills::discover_repo_skills(&store, Some(&repo_tag), Some("all"), None).len();

        let owner_for_del = owner.clone();
        let name_for_del = name.clone();

        let row = div()
            .flex()
            .items_center()
            .justify_between()
            .p(px(10.0))
            .rounded(px(6.0))
            .bg(t.card_bg)
            .border_1()
            .border_color(t.card_border)
            .hover(|h| h.bg(t.card_hover))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(crate::icons::svg_icon(crate::icons::GITHUB_SVG, px(15.0), t.text_primary))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .child(repo_tag),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(t.text_muted)
                                            .child(format!("分支: {branch}")),
                                    )
                                    .child(badge(
                                        &t,
                                        format!("{skill_count} 个技能"),
                                        BadgeKind::Neutral,
                                    )),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!("repo-open-{}", repo_url)))
                            .cursor_pointer()
                            .p(px(6.0))
                            .rounded(px(4.0))
                            .hover(|h| h.bg(t.input_bg))
                            .child(crate::icons::svg_icon(crate::icons::EXTERNAL_LINK_SVG, px(13.0), t.text_secondary))
                            .on_click(move |_, _, _| {
                                #[cfg(target_os = "windows")]
                                {
                                    let _ = std::process::Command::new("rundll32")
                                        .arg("url.dll,FileProtocolHandler")
                                        .arg(&repo_url_open)
                                        .spawn();
                                }
                                #[cfg(target_os = "macos")]
                                {
                                    let _ = std::process::Command::new("open").arg(&repo_url_open).spawn();
                                }
                                #[cfg(target_os = "linux")]
                                {
                                    let _ = std::process::Command::new("xdg-open").arg(&repo_url_open).spawn();
                                }
                            }),
                    )
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!("repo-del-{}-{}", owner, name)))
                            .cursor_pointer()
                            .p(px(6.0))
                            .rounded(px(4.0))
                            .hover(|h| h.bg(crate::rgba_const(0xef444420)))
                            .child(crate::icons::svg_icon(crate::icons::TRASH_SVG, px(13.0), crate::rgba_const(0xef4444ff)))
                            .on_click(cx.listener(move |ws, _, _, cx| {
                                let mut store = ws.store.store().skills.clone();
                                skills::remove_skill_repo(&mut store.settings, &owner_for_del, &name_for_del);
                                let _ = ws.store.update(|db| db.skills = store);
                                ws.persist_store();
                                ws.ui.toast(format!("已移除仓库 {}/{}", owner_for_del, name_for_del), false);
                                cx.notify();
                            })),
                    ),
            );

        repo_items = repo_items.child(row);
    }

    let repos_list_card = div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.text_primary)
                        .child(format!("已配置仓库（{}）", configured_repos.len())),
                ),
        )
        .child(
            div()
                .id("repo-manager-items-scroll")
                .max_h(px(260.0))
                .overflow_y_scroll()
                .child(repo_items),
        );

    let body = div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .w(px(520.0))
        .child(
            div()
                .text_size(px(12.5))
                .text_color(t.text_secondary)
                .line_height(gpui::relative(1.4))
                .child(i.t("skills.configure_upstream_repositorie")),
        )
        .child(add_form)
        .child(repos_list_card)
        .child(
            div()
                .flex()
                .justify_end()
                .pt(px(4.0))
                .child(button_l(
                    "repo-manager-close-btn",
                    i.t("skills.done"),
                    ButtonVariant::Primary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        ws.ui.skill_store_repo_manager_open = false;
                        cx.notify();
                    },
                )),
        );

    modal_scaffold_sized(
        &t,
        &i.t("skills.manage_skill_repositories"),
        px(560.0),
        None,
        body.into_any_element(),
        cx,
        |ws, _, _, cx| {
            ws.ui.skill_store_repo_manager_open = false;
            cx.notify();
        },
    )
}

fn scan_and_import_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let i = ws.i18n;
    let mut store = ws.store.store().skills.clone();
    match skills::scan_and_import_existing(&ws.paths, &mut store) {
        Ok(imported) => {
            let _ = ws.store.update(|db| db.skills = store);
            ws.persist_store();
            if imported.is_empty() {
                ws.ui.toast(
                    i.t("skills.scan_complete_all_tool")
                    .to_string(),
                    false,
                );
            } else {
                let count = imported.len();
                let sample = if imported.len() > 3 {
                    format!("{} 等", imported[..3].join(", "))
                } else {
                    imported.join(", ")
                };
                ws.ui.toast(
                    i.raw(
                        &format!("成功自动扫描并导入 {count} 个技能：{sample}"),
                        &format!("Discovered and imported {count} skills: {sample}"),
                    )
                    .to_string(),
                    false,
                );
            }
        }
        Err(e) => {
            ws.ui.toast(format!("扫描导入失败: {e}"), true);
        }
    }
    cx.notify();
}

pub(crate) fn trigger_store_search(ws: &mut Workspace, query: String, cx: &mut Context<Workspace>) {
    let expected_query = query.clone();
    ws.ui.skill_store_query = query.clone();
    ws.ui.skill_store_loading = true;
    ws.ui.skill_store_error = None;
    ws.ui.skill_store_results.clear();
    ws.ui.skill_store_scroll_handle.scroll_to_item(0, gpui::ScrollStrategy::Top);
    cx.notify();

    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        let q = query.clone();
        let res = cx
            .background_spawn(async move {
                skills::search_skills_store(&q, skills::SKILLS_SH_MAX_FETCH_LIMIT, 0)
            })
            .await;

        let _ = weak.update(cx, |ws, cx| {
            if ws.ui.skill_store_query != expected_query {
                return;
            }
            ws.ui.skill_store_loading = false;
            match res {
                Ok(result) => {
                    ws.ui.skill_store_error = None;
                    ws.ui.skill_store_results = result.skills;
                    ws.ui.skill_store_scroll_handle.scroll_to_item(0, gpui::ScrollStrategy::Top);
                }
                Err(e) => {
                    ws.ui.skill_store_error = Some(e.clone());
                    ws.ui.toast(format!("搜索失败: {e}"), true);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

fn install_store_skill_action(
    ws: &mut Workspace,
    item: StoreSkillItem,
    cx: &mut Context<Workspace>,
) {
    let install_name = if item.skill_id.is_empty() {
        item.name.clone()
    } else {
        item.skill_id.clone()
    };
    let conflicts = skills::find_existing_skill_conflicts(
        &ws.store.store().skills,
        &ws.paths,
        &[install_name],
    );
    if !conflicts.is_empty() {
        ws.ui.dismiss_confirm();
        ws.ui.confirm = Some(super::ConfirmState {
            title: ws.i18n.raw("技能已存在", "Skill Already Exists").to_string(),
            message: format_duplicate_skill_message(ws.i18n, &conflicts),
            action: super::ConfirmAction::OverwriteStoreSkill { item },
        });
        cx.notify();
        return;
    }
    run_install_store_skill(ws, item, false, cx);
}

pub(crate) fn run_install_store_skill(
    ws: &mut Workspace,
    item: StoreSkillItem,
    overwrite: bool,
    cx: &mut Context<Workspace>,
) {
    let id = item.id.clone();
    let name = item.name.clone();
    ws.ui.skill_store_installing = Some(id);
    ws.ui.toast(format!("正在下载并安装技能 {}...", name), false);
    cx.notify();

    let weak = cx.entity().downgrade();
    let paths = ws.paths.clone();
    let settings = ws.store.store().skills.settings.clone();

    cx.spawn(async move |_this, cx| {
        let item_clone = item.clone();
        let result = cx
            .background_spawn(async move {
                let mut temporary = skills::SkillsStore {
                    settings,
                    ..Default::default()
                };
                skills::install_from_store(&paths, &mut temporary, &item_clone)
                    .map(|installed_name| (installed_name, temporary.skills))
            })
            .await;

        let _ = weak.update(cx, |ws, cx| {
            ws.ui.skill_store_installing = None;
            match result {
                Ok((installed_name, mut new_skills)) => {
                    for s in new_skills.drain(..) {
                        skills::upsert(&mut ws.store.store_mut().skills, s);
                    }
                    skills::scan_central(&mut ws.store.store_mut().skills, &ws.paths);
                    ws.persist_store();
                    let msg = if overwrite {
                        format!("技能 “{}” 已覆盖更新！", installed_name)
                    } else {
                        format!("技能 “{}” 安装成功！已添加至中央仓库", installed_name)
                    };
                    ws.ui.toast(msg, false);
                }
                Err(e) => {
                    ws.ui.toast(format!("安装失败: {e}"), true);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

fn import_skill_dir(_ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let weak = cx.entity().downgrade();

    cx.spawn(async move |_this, cx| {
        let dialog = rfd::AsyncFileDialog::new().set_title("选择包含 SKILL.md 的目录");
        if let Some(folder) = dialog.pick_folder().await {
            let path = folder.path().to_path_buf();
            let _ = weak.update(cx, |ws, cx| {
                let folder_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.trim_end_matches(skills::DISABLED_SUFFIX).to_string())
                    .unwrap_or_default();
                let conflicts = if folder_name.is_empty() {
                    Vec::new()
                } else {
                    skills::find_existing_skill_conflicts(
                        &ws.store.store().skills,
                        &ws.paths,
                        &[folder_name],
                    )
                };
                if !conflicts.is_empty() {
                    ws.ui.dismiss_confirm();
                    ws.ui.confirm = Some(super::ConfirmState {
                        title: ws.i18n.raw("技能已存在", "Skill Already Exists").to_string(),
                        message: format_duplicate_skill_message(ws.i18n, &conflicts),
                        action: super::ConfirmAction::OverwriteImportSkillDir { path },
                    });
                    cx.notify();
                } else {
                    run_import_skill_dir(ws, path, false, cx);
                }
            });
        }
    })
    .detach();
}

pub(crate) fn run_import_skill_dir(
    ws: &mut Workspace,
    path: std::path::PathBuf,
    overwrite: bool,
    cx: &mut Context<Workspace>,
) {
    let weak = cx.entity().downgrade();
    let paths = ws.paths.clone();
    let settings = ws.store.store().skills.settings.clone();

    cx.spawn(async move |_this, cx| {
        let result = cx
            .background_spawn(async move { skills::install_into_central(&settings, &paths, &path) })
            .await;

        let _ = weak.update(cx, |ws, cx| {
            match result {
                Ok(name) => {
                    skills::scan_central(&mut ws.store.store_mut().skills, &ws.paths);
                    ws.persist_store();
                    let msg = if overwrite {
                        format!("已覆盖导入技能 “{name}”")
                    } else {
                        format!("已导入技能 “{name}”")
                    };
                    ws.ui.toast(msg, false);
                }
                Err(e) => {
                    ws.ui.toast(format!("导入失败: {e}"), true);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

fn install_from_zip_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    if ws.ui.skills_busy {
        return;
    }
    let weak = cx.entity().downgrade();

    cx.spawn(async move |_this, cx| {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("选择包含 Skill 的 ZIP 压缩包")
            .add_filter("ZIP 压缩包 (*.zip)", &["zip"]);
        if let Some(file_handle) = dialog.pick_file().await {
            let zip_path = file_handle.path().to_path_buf();
            let _ = weak.update(cx, |ws, cx| {
                ws.ui.skills_busy = true;
                cx.notify();
            });
            let zip_for_inspect = zip_path.clone();
            let inspect_res = cx
                .background_spawn(async move { skills::inspect_zip_skill_names(&zip_for_inspect) })
                .await;
            let _ = weak.update(cx, |ws, cx| {
                ws.ui.skills_busy = false;
                match inspect_res {
                    Ok(candidate_names) => {
                        let conflicts = skills::find_existing_skill_conflicts(
                            &ws.store.store().skills,
                            &ws.paths,
                            &candidate_names,
                        );
                        if !conflicts.is_empty() {
                            ws.ui.dismiss_confirm();
                            ws.ui.confirm = Some(super::ConfirmState {
                                title: ws
                                    .i18n
                                    .raw("存在重复技能", "Duplicate Skills Detected")
                                    .to_string(),
                                message: format_duplicate_skill_message(ws.i18n, &conflicts),
                                action: super::ConfirmAction::OverwriteInstallSkillZip { zip_path },
                            });
                            cx.notify();
                        } else {
                            run_install_from_zip(ws, zip_path, false, cx);
                        }
                    }
                    Err(e) => {
                        ws.ui.toast(format!("ZIP 安装失败: {e}"), true);
                        cx.notify();
                    }
                }
            });
        }
    })
    .detach();
}

pub(crate) fn run_install_from_zip(
    ws: &mut Workspace,
    zip_path: std::path::PathBuf,
    overwrite: bool,
    cx: &mut Context<Workspace>,
) {
    if ws.ui.skills_busy {
        return;
    }
    ws.ui.skills_busy = true;
    cx.notify();

    let original = ws.store.store().skills.clone();
    let mut store = original.clone();
    let paths = ws.paths.clone();
    let weak = cx.entity().downgrade();

    cx.spawn(async move |_this, cx| {
        let result = cx
            .background_spawn(async move {
                skills::install_from_zip(&paths, &mut store, &zip_path)
                    .map(|installed| (installed, store))
            })
            .await;
        let _ = weak.update(cx, |ws, cx| {
            ws.ui.skills_busy = false;
            match result {
                Ok((installed, store)) => {
                    let _ = ws.store.update(|db| {
                        merge_skill_snapshot(&mut db.skills, store, &original);
                        skills::scan_central(&mut db.skills, &ws.paths);
                    });
                    ws.persist_store();
                    let count = installed.len();
                    let names = installed.join(", ");
                    let msg = if overwrite {
                        format!("成功从 ZIP 覆盖安装 {count} 个技能: {names}")
                    } else {
                        format!("成功从 ZIP 安装 {count} 个技能: {names}")
                    };
                    ws.ui.toast(msg, false);
                }
                Err(e) => ws.ui.toast(format!("ZIP 安装失败: {e}"), true),
            }
            cx.notify();
        });
    })
    .detach();
}

fn take_if_untouched<T: PartialEq + Clone>(current: &mut T, before: &T, after: &T) {
    if current == before {
        *current = after.clone();
    }
}

/// Copy fields the background job changed, but keep a field the user edited
/// after the snapshot was taken.
fn merge_skill_record(current: &mut skills::Skill, before: &skills::Skill, after: &skills::Skill) {
    take_if_untouched(&mut current.name, &before.name, &after.name);
    take_if_untouched(&mut current.source_type, &before.source_type, &after.source_type);
    take_if_untouched(&mut current.source_ref, &before.source_ref, &after.source_ref);
    take_if_untouched(&mut current.source_subpath, &before.source_subpath, &after.source_subpath);
    take_if_untouched(&mut current.central_path, &before.central_path, &after.central_path);
    take_if_untouched(&mut current.content_hash, &before.content_hash, &after.content_hash);
    take_if_untouched(&mut current.updated_at, &before.updated_at, &after.updated_at);
    take_if_untouched(&mut current.last_sync_at, &before.last_sync_at, &after.last_sync_at);
    take_if_untouched(&mut current.status, &before.status, &after.status);
    take_if_untouched(&mut current.sort_index, &before.sort_index, &after.sort_index);
    take_if_untouched(&mut current.user_group, &before.user_group, &after.user_group);
    take_if_untouched(&mut current.user_note, &before.user_note, &after.user_note);
    take_if_untouched(
        &mut current.management_enabled,
        &before.management_enabled,
        &after.management_enabled,
    );
    take_if_untouched(&mut current.tags, &before.tags, &after.tags);
    take_if_untouched(&mut current.enabled_tools, &before.enabled_tools, &after.enabled_tools);
    take_if_untouched(&mut current.sync_details, &before.sync_details, &after.sync_details);
    take_if_untouched(&mut current.description, &before.description, &after.description);
    take_if_untouched(&mut current.origin_tool, &before.origin_tool, &after.origin_tool);
}

fn merge_skill_snapshot(
    current: &mut skills::SkillsStore,
    result: skills::SkillsStore,
    before: &skills::SkillsStore,
) {
    let before_ids: std::collections::HashSet<&str> =
        before.skills.iter().map(|skill| skill.id.as_str()).collect();
    for after in result.skills {
        if let Some(slot) = current.skills.iter_mut().find(|item| item.id == after.id) {
            if let Some(original) = before.skills.iter().find(|item| item.id == after.id) {
                merge_skill_record(slot, original, &after);
            }
        } else if !before_ids.contains(after.id.as_str()) {
            skills::upsert(current, after);
        }
    }
}

fn sync_all_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    if ws.ui.skills_busy {
        return;
    }
    ws.ui.skills_busy = true;
    cx.notify();
    let paths = ws.paths.clone();
    let mut store = ws.store.store().skills.clone();
    let original = store.clone();
    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        let report = cx
            .background_spawn(async move {
                let report = skills::sync_all(&mut store, &paths);
                (report, store)
            })
            .await;
        let _ = weak.update(cx, |ws, cx| {
            ws.ui.skills_busy = false;
            let (report, store) = report;
            let _ = ws.store.update(|db| {
                merge_skill_snapshot(&mut db.skills, store, &original);
            });
            ws.persist_store();
            let total_ok: usize = report.iter().map(|(_, ok, _)| ok).sum();
            let total_failed: usize = report.iter().map(|(_, _, f)| f).sum();
            let msg = if total_failed > 0 {
                ws.i18n.raw(
                    &format!("同步完成：成功 {total_ok}，失败 {total_failed}"),
                    &format!("sync done: {total_ok} ok, {total_failed} failed"),
                )
            } else {
                ws.i18n.raw(
                    &format!("同步完成：所有已启用工具同步成功 ({total_ok})"),
                    &format!("sync done: {total_ok} ok"),
                )
            };
            ws.ui.toast(msg.to_string(), total_failed > 0);
            cx.notify();
        });
    })
    .detach();
}

fn update_single_skill_action(ws: &mut Workspace, skill_id: String, cx: &mut Context<Workspace>) {
    if ws.ui.skills_busy {
        return;
    }
    ws.ui.skills_busy = true;
    cx.notify();
    let paths = ws.paths.clone();
    let mut store = ws.store.store().skills.clone();
    let original = store.clone();
    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        let result = cx
            .background_spawn(async move {
                let outcome = skills::update_single_skill(&mut store, &paths, &skill_id);
                (outcome, store)
            })
            .await;
        let _ = weak.update(cx, |ws, cx| {
            ws.ui.skills_busy = false;
            let (outcome, store) = result;
            let _ = ws.store.update(|db| {
                merge_skill_snapshot(&mut db.skills, store, &original);
            });
            ws.persist_store();
            match outcome {
                Ok(skills::SkillUpdateOutcome::Updated) => {
                    let msg = ws
                        .i18n
                        .raw("技能已更新到最新版本", "Skill updated to latest")
                        .to_string();
                    ws.ui.toast(msg, false);
                }
                Ok(skills::SkillUpdateOutcome::SkippedLocal) => {
                    let msg = ws
                        .i18n
                        .raw("本地技能已刷新（无远程仓库关联）", "Local skill refreshed (no remote source)")
                        .to_string();
                    ws.ui.toast(msg, false);
                }
                Err(error) => {
                    let msg = ws
                        .i18n
                        .raw(
                            &format!("技能更新失败: {error}"),
                            &format!("Skill update failed: {error}"),
                        )
                        .to_string();
                    ws.ui.toast(msg, true);
                }
            }
            cx.notify();
        });
    })
    .detach();
}

fn check_and_update_all_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    if ws.ui.skills_busy {
        return;
    }
    ws.ui.skills_busy = true;
    cx.notify();
    let paths = ws.paths.clone();
    let mut store = ws.store.store().skills.clone();
    let original = store.clone();
    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        let result = cx
            .background_spawn(async move {
                let report = skills::update_all_skills_detailed(&mut store, &paths);
                (report, store)
            })
            .await;
        let _ = weak.update(cx, |ws, cx| {
            ws.ui.skills_busy = false;
            let (report, store) = result;
            let _ = ws.store.update(|db| {
                merge_skill_snapshot(&mut db.skills, store, &original);
            });
            ws.persist_store();
            let failed_count = report.failed.len();
            let is_err = failed_count > 0;
            let msg = if is_err {
                let (first_name, first_err) = &report.failed[0];
                let preview: String = first_err.chars().take(120).collect();
                ws.i18n
                    .raw(
                        &format!(
                            "更新完成：成功 {} 个，失败 {} 个（{}: {}）",
                            report.updated, failed_count, first_name, preview
                        ),
                        &format!(
                            "Update finished: {} updated, {} failed ({}: {})",
                            report.updated, failed_count, first_name, preview
                        ),
                    )
                    .to_string()
            } else if report.updated > 0 {
                if report.skipped_local > 0 {
                    ws.i18n
                        .raw(
                            &format!(
                                "更新完成：已更新 {} 个远程技能（跳过 {} 个本地技能）",
                                report.updated, report.skipped_local
                            ),
                            &format!(
                                "Update complete: updated {} remote skills (skipped {} local)",
                                report.updated, report.skipped_local
                            ),
                        )
                        .to_string()
                } else {
                    ws.i18n
                        .raw(
                            &format!("更新完成：已更新 {} 个技能", report.updated),
                            &format!("Update complete: updated {} skills", report.updated),
                        )
                        .to_string()
                }
            } else if report.skipped_local > 0 {
                ws.i18n
                    .raw(
                        &format!(
                            "检查完成：暂无可更新的远程技能（已跳过 {} 个本地技能）",
                            report.skipped_local
                        ),
                        &format!(
                            "Check complete: no remote skills to update (skipped {} local)",
                            report.skipped_local
                        ),
                    )
                    .to_string()
            } else {
                ws.i18n
                    .t("skills.check_complete_all_skills")
                    .to_string()
            };
            ws.ui.toast(msg, is_err);
            cx.notify();
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use aitoolplus_core::skill_git::{ClonedGitSkillRepo, GitRepoSkillCandidate};

    #[test]
    fn test_should_auto_install_git_clone_rules() {
        let make_clone = |requested_subpath: Option<&str>, subpaths: &[&str]| ClonedGitSkillRepo {
            temp_dir: std::path::PathBuf::from("aitoolplus-git-skill-test"),
            source_url: "https://github.com/OiAnthony/lark-suite".into(),
            branch: Some("master".into()),
            requested_subpath: requested_subpath.map(String::from),
            candidates: subpaths
                .iter()
                .map(|sub| GitRepoSkillCandidate {
                    name: "lark-suite".into(),
                    subpath: (*sub).into(),
                    description: None,
                })
                .collect(),
        };

        // Root URL whose SKILL.md lives in a subdirectory -> must open selection modal
        assert!(!should_auto_install_git_clone(&make_clone(
            None,
            &["skills/lark-suite"],
        )));
        // Explicit tree subpath URL pointing directly to the skill -> auto-install
        assert!(should_auto_install_git_clone(&make_clone(
            Some("skills/lark-suite"),
            &["skills/lark-suite"],
        )));
        // Root URL whose SKILL.md is directly at repository root -> auto-install
        assert!(should_auto_install_git_clone(&make_clone(None, &[""])));
        // Multi-skill repo -> must open selection modal
        assert!(!should_auto_install_git_clone(&make_clone(
            None,
            &["skills/a", "skills/b"],
        )));
    }

    #[test]
    fn test_invert_selected_keys_behavior() {
        let visible = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let mut selected: std::collections::HashSet<String> =
            ["a".to_string(), "hidden".to_string()].into_iter().collect();

        invert_selected_keys(&mut selected, &visible);
        assert!(!selected.contains("a"));
        assert!(selected.contains("b"));
        assert!(selected.contains("c"));
        assert!(selected.contains("hidden"));

        invert_selected_keys(&mut selected, &visible);
        assert!(selected.contains("a"));
        assert!(!selected.contains("b"));
        assert!(!selected.contains("c"));
    }
}

