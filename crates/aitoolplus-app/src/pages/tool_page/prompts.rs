//! Prompts tab matching GPUI layout: hint banner, target filename subtitle,
//! 5 Quick Presets chips, expandable inline preview box, and copy/duplicate/toggle actions.

use std::collections::HashSet;

use aitoolplus_core::{ToolId, adapters, prompt};
use nsh_base::{button, theme};
use nsh_core::prelude::*;

use crate::store::{AppStore, PromptDialogDraft};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

const PRESETS: &[(&str, &str, &str)] = &[
    ("架构师", "Architect", "You are a senior software architect. Think carefully about modularity, invariants, and trade-offs before editing code."),
    ("严格审查", "Strict Reviewer", "Review code strictly for correctness bugs, race conditions, security flaws, and missing edge cases. Be concise and direct."),
    ("中文全栈", "Chinese Full-Stack", "请始终使用简洁清晰的中文回复，代码注释保持准确，先给出关键结论再展开细节。"),
    ("极简主义", "Ponytail", "Prefer the simplest, shortest, stdlib-first solution that works cleanly. Avoid speculative abstractions."),
    ("TDD", "TDD", "Follow test-driven development: write a failing test first, implement the minimal fix, then verify and refactor."),
];

pub fn prompts_section(app: AppStore, tool: ToolId) -> View {
    let expanded = signal_with(HashSet::<String>::new(), SignalEquals::Never);
    let target_file = adapters::adapter_for(tool)
        .prompt_file(&app.paths())
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "PROMPT.md".into());

    view()
        .w_full()
        .gap(px(14.0))
        // Hint banner
        .child(
            view()
                .w_full()
                .px(px(14.0))
                .py(px(10.0))
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .rounded(px(10.0))
                .bg(move || theme().card)
                .border_1()
                .border_color(move || theme().border)
                .child(icons::icon(icons::INFO_SVG, 14.0, || theme().primary))
                .child(
                    text(move || {
                        app.raw(
                            "启用提示词后会写入当前工具的全局指令文件，可随时切换或停用。",
                            "Activating a prompt writes it to this tool's global instruction file.",
                        )
                    })
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(12.0))
                    .text_color(move || theme().foreground),
                ),
        )
        // Section header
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
                            text(move || app.raw("全局提示词", "Global Prompts"))
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(app.raw(
                                &format!("目标文件：{target_file}"),
                                &format!("Target file: {target_file}"),
                            ))
                                .text_size(px(11.5))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(
                    ui::app_button_icon(
                        icons::PLUS_SVG,
                        move || app.raw("新建提示词", "Add Prompt"),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || app.open_new_prompt(tool),
                    )
                    .test_id("prompt-add"),
                ),
        )
        // Quick presets bar
        .child({
            let mut row = view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(
                    text(move || app.raw("快捷预设:", "Presets:"))
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                );
            for &(zh, en, body) in PRESETS {
                row = row.child(ui::app_button_icon(
                    icons::PLUS_SVG,
                    move || app.raw(zh, en),
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    move || {
                        app.prompt_dialog.set(Some(PromptDialogDraft {
                            editing_id: None,
                            tool,
                            name: app.raw(zh, en).to_string(),
                            content: body.to_owned(),
                        }));
                    },
                ));
            }
            row
        })
        // Search row
        .child(
            ui::app_search_input(
                Some("prompt-search"),
                32.0,
                move || app.prompt_search.get(),
                move || app.raw("搜索提示词…", "Search prompts…").to_string(),
                move |v| app.prompt_search.set(v.to_owned()),
                move || app.prompt_search.set(String::new()),
                None,
            )
            .w(px(320.0)),
        )
        // List
        .child(dynamic({
            let tf = target_file.clone();
            move || {
                let q = app.prompt_search.get().to_lowercase();
                let list: Vec<prompt::PromptRecord> = app
                    .tool_prompts(tool)
                    .into_iter()
                    .filter(|p| {
                        q.is_empty()
                            || p.name.to_lowercase().contains(&q)
                            || p.content.to_lowercase().contains(&q)
                    })
                    .collect();
                if list.is_empty() {
                    return untracked(|| {
                        ui::empty_state(
                            icons::FILE_TEXT_SVG,
                            move || app.raw("暂无提示词", "No prompts yet"),
                            move || {
                                app.raw(
                                    "点击「新建提示词」或上方快捷预设快速创建",
                                    "Click Add Prompt or a preset chip above to create one",
                                )
                            },
                        )
                    });
                }
                let can_drag = q.is_empty() && list.len() > 1;
                let cards: Vec<View> = list
                    .into_iter()
                    .map(|rec| {
                        let tf_c = tf.clone();
                        untracked(|| prompt_card(app, tool, rec, tf_c, expanded))
                    })
                    .collect();
                ui::drag_reorder_list(cards, 10.0, 88.0, can_drag, move |from, to| {
                    app.reorder_prompt(tool, from, to);
                })
            }
        }))
}

fn prompt_card(
    app: AppStore,
    tool: ToolId,
    rec: prompt::PromptRecord,
    target_file: String,
    expanded: Signal<HashSet<String>>,
) -> View {
    let id = rec.id.clone();
    let name = rec.name.clone();
    let content = rec.content.clone();
    let preview: String = content.lines().take(1).collect::<Vec<_>>().join(" ");
    let is_applied = rec.is_applied;
    let id_act = id.clone();
    let id_exp_chk = id.clone();
    let id_exp_tog = id.clone();
    let id_del = id.clone();
    let name_del = name.clone();
    let content_copy = content.clone();
    let name_dup = name.clone();
    let content_dup = content.clone();
    let rec_edit = rec.clone();

    ui::card()
        .test_id(&format!("prompt-card-{id}"))
        .p(px(13.0))
        .gap(px(8.0))
        .style_when(is_applied, |s| s.border_color(ut::accent_border))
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
                        .min_w(px(200.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(name)
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground)
                                .number_of_lines(1),
                        )
                        .child(is_applied.then(|| {
                            ui::status_dot_badge(
                                move || app.raw("已启用", "Applied"),
                                ut::success,
                            )
                        }))
                        .child(ui::badge(target_file, BadgeTone::Neutral)),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            ui::app_button_icon(
                                if is_applied {
                                    icons::EYE_OFF_SVG
                                } else {
                                    icons::CHECK_SVG
                                },
                                if is_applied {
                                    app.raw("停用", "Disable")
                                } else {
                                    app.raw("应用", "Apply")
                                },
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || {
                                    if is_applied {
                                        app.unapply_prompt(tool, &id_act);
                                    } else {
                                        app.activate_prompt(tool, &id_act);
                                    }
                                },
                            )
                            .test_id(&format!("prompt-activate-{id}")),
                        )
                        .child(ui::app_icon_button(
                            icons::COPY_SVG,
                            "Copy prompt",
                            false,
                            move || {
                                let text = content_copy.clone();
                                app.spawn_app(async move {
                                    let _ = nsh_core::prelude::set_clipboard_text(text).await;
                                });
                                app.show_toast(app.raw("已复制内容", "Copied content"), false);
                            },
                        ))
                        .child(ui::app_icon_button(
                            icons::SPARKLES_SVG,
                            "Duplicate prompt",
                            false,
                            move || {
                                let n = app
                                    .raw(
                                        &format!("{name_dup}（副本）"),
                                        &format!("{name_dup} (Copy)"),
                                    )
                                    .to_string();
                                let c = content_dup.clone();
                                app.mutate_store(|st| {
                                    prompt::create(&mut st.tool_mut(tool).prompts, &n, &c);
                                });
                                app.show_toast(app.raw("已复制提示词", "Prompt duplicated"), false);
                            },
                        ))
                        .child(ui::app_icon_button(
                            icons::PENCIL_SVG,
                            "Edit prompt",
                            false,
                            move || app.open_edit_prompt(tool, &rec_edit),
                        ))
                        .child(ui::app_icon_button(
                            icons::TRASH_SVG,
                            "Delete prompt",
                            true,
                            move || app.request_delete_prompt(tool, id_del.clone(), name_del.clone()),
                        )),
                ),
        )
        .child(
            view()
                .w_full()
                .gap(px(6.0))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            text(preview)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground)
                                .number_of_lines(1),
                        )
                        .child({
                            let id_exp_ico = id_exp_tog.clone();
                            button()
                                .on_press(move || {
                                    expanded.update(|s| {
                                        if !s.remove(&id_exp_tog) {
                                            s.insert(id_exp_tog.clone());
                                        }
                                    });
                                })
                                .h(px(26.0))
                                .px(px(8.0))
                                .flex_row()
                                .flex_shrink_0()
                                .items_center()
                                .justify_center()
                                .gap(px(3.0))
                                .rounded(px(6.0))
                                .cursor(Cursor::Pointer)
                                .transition()
                                .duration(150.0)
                                .ease_out()
                                .hover(|s| s.bg(ut::row_hover))
                                .active(|s| s.scale(0.96))
                                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                                .child(
                                    text(move || {
                                        if expanded.with(|s| s.contains(&id_exp_chk)) {
                                            app.raw("收起", "Collapse")
                                        } else {
                                            app.raw("展开", "Expand")
                                        }
                                    })
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(move || theme().secondary)
                                    .number_of_lines(1),
                                )
                                .child(dynamic(move || {
                                    let is_open = expanded.with(|s| s.contains(&id_exp_ico));
                                    icons::icon(
                                        if is_open {
                                            icons::CHEVRON_UP_SVG
                                        } else {
                                            icons::CHEVRON_DOWN_SVG
                                        },
                                        11.5,
                                        || theme().muted_foreground,
                                    )
                                }))
                        }),
                )
                .child(when(
                    {
                        let k = id.clone();
                        move || expanded.with(|s| s.contains(&k))
                    },
                    move || {
                        const MAX_PROMPT_PREVIEW_BYTES: usize = 16 * 1024;
                        let (preview_slice, truncated) =
                            ui::truncate_utf8_preview(&content, MAX_PROMPT_PREVIEW_BYTES);
                        view()
                            .w_full()
                            .gap(px(6.0))
                            .child(
                                scroll()
                                    .w_full()
                                    .max_h(px(280.0))
                                    .p(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(move || theme().sidebar)
                                    .border_1()
                                    .border_color(move || theme().border)
                                    .child(
                                        text(preview_slice.to_owned())
                                            .text_size(px(12.0))
                                            .text_color(move || theme().secondary),
                                    ),
                            )
                            .child(truncated.then(|| {
                                text(move || {
                                    app.raw(
                                        "仅预览前 16 KB，点击编辑查看完整内容",
                                        "Preview limited to 16 KB; edit to view full text",
                                    )
                                })
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground)
                            }))
                    },
                )),
        )
}

pub fn prompt_dialog_overlay(app: AppStore) -> impl IntoElement {
    when(
        move || app.prompt_dialog.with(Option::is_some),
        move || {
            let initial_content = app
                .prompt_dialog
                .with_untracked(|d| d.as_ref().map(|x| x.content.clone()).unwrap_or_default());
            let content_buf = std::rc::Rc::new(std::cell::RefCell::new(initial_content.clone()));
            let content_buf_change = content_buf.clone();
            let content_buf_submit = content_buf.clone();
            let content_buf_save = content_buf;
            let flush_and_save = move |buf: &std::rc::Rc<std::cell::RefCell<String>>| {
                let next_content = buf.borrow().clone();
                app.prompt_dialog.update(|d| {
                    if let Some(x) = d.as_mut() {
                        x.content = next_content;
                    }
                });
                app.save_prompt_draft();
            };
            let title = move || {
                app.prompt_dialog.with(|d| match d.as_ref() {
                    Some(x) if x.editing_id.is_some() => app.raw("编辑提示词", "Edit Prompt"),
                    _ => app.raw("新建提示词", "New Prompt"),
                })
            };
            ui::modal_dialog(
                "prompt-dialog",
                title,
                720.0,
                600.0,
                move || app.prompt_dialog.set(None),
                view()
                    .w_full()
                    .gap(px(12.0))
                    .child(ui::field_group(
                        move || app.raw("名称", "Name"),
                        ui::app_input(
                            move || {
                                app.prompt_dialog
                                    .with(|d| d.as_ref().map(|x| x.name.clone()).unwrap_or_default())
                            },
                            move || app.raw("提示词标题", "Prompt title").to_string(),
                            move |val| {
                                app.prompt_dialog.update(|d| {
                                    if let Some(x) = d.as_mut() {
                                        x.name = val.to_owned();
                                    }
                                });
                            },
                        )
                        .test_id("prompt-input-name")
                        .on_submit(move |_: &str| flush_and_save(&content_buf_submit)),
                    ))
                    .child(ui::field_group(
                        move || app.raw("内容", "Content"),
                        ui::app_uncontrolled_textarea(
                            initial_content,
                            move || app.raw("输入系统提示词内容…", "Enter system prompt content…").to_string(),
                            300.0,
                            move |val| {
                                *content_buf_change.borrow_mut() = val.to_owned();
                            },
                        )
                        .test_id("prompt-input-content"),
                    )),
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.prompt_dialog.set(None),
                    ))
                    .child(
                        ui::app_button(
                            move || app.raw("保存", "Save"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || flush_and_save(&content_buf_save),
                        )
                        .test_id("prompt-dlg-save"),
                    ),
            )
        },
    )
}
