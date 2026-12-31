//! Full-height Session Detail view matching GPUI layout:
//! 2-row rounded command bar (`ARROW_LEFT_SVG` Back, title, badges, Resume, Export, 6 filter chips),
//! recessed `sidebar` viewport with left/right Chat Bubbles, and 4 semantic block styles
//! (thinking purple, command/Bash blue + Done/Failed + Copy, tool_call cyan + Copy, text).

use aitoolplus_core::session::{SessionMessage, SessionMessageBlock, SessionMeta};
use nsh_base::{button, theme};
use nsh_core::prelude::*;

use crate::store::AppStore;
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

pub fn render_session_detail(app: AppStore, meta: SessionMeta) -> View {
    let title = aitoolplus_core::session::sidecar_title(&meta)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| meta.title.clone().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| meta.session_id.clone());
    let ts = meta
        .last_active_at
        .or(meta.created_at)
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    let project_dir = meta.project_dir.clone().unwrap_or_default();
    let resume_cmd = meta.resume_command.clone();
    let meta_export = meta.clone();

    view()
        .test_id("session-detail-view")
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .p(px(16.0))
        .gap(px(12.0))
        // 2-row rounded command bar matching GPUI
        .child(
            view()
                .w_full()
                .px(px(12.0))
                .py(px(12.0))
                .flex_shrink_0()
                .gap(px(8.0))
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
                        .gap(px(10.0))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    ui::app_button_icon(
                                        icons::ARROW_LEFT_SVG,
                                        move || app.raw("返回", "Back"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Md,
                                        move || app.close_session_detail(),
                                    )
                                    .flex_shrink_0()
                                    .test_id("session-back"),
                                )
                                .child(
                                    text(title)
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_size(px(14.0))
                                        .line_height(ui::safe_line_height(14.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground)
                                        .number_of_lines(1),
                                ),
                        )
                        .child(
                            view()
                                .flex_row()
                                .flex_shrink_0()
                                .items_center()
                                .gap(px(6.0))
                                .child(resume_cmd.map(|cmd| {
                                    ui::app_button_icon(
                                        icons::TERMINAL_SVG,
                                        move || app.raw("恢复命令", "Resume"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Md,
                                        move || {
                                            let c = cmd.clone();
                                            app.spawn_app(async move {
                                                let _ = nsh_core::prelude::set_clipboard_text(c).await;
                                            });
                                            app.show_toast(app.raw("已复制恢复命令", "Copied resume command"), false);
                                        },
                                    )
                                }))
                                .child(ui::app_button_icon(
                                    icons::COPY_SVG,
                                    move || app.raw("导出 Markdown", "Export MD"),
                                    ButtonVariant::Secondary,
                                    ButtonSize::Md,
                                    move || app.export_session_markdown(meta_export.clone()),
                                )),
                        ),
                )
                .child(role_filter_bar(app, meta.provider_id.clone(), ts, project_dir)),
        )
        // Recessed bordered viewport with left/right chat bubbles
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .p(px(16.0))
                .rounded(px(12.0))
                .bg(move || theme().sidebar)
                .border_1()
                .border_color(move || theme().border)
                .child(dynamic(move || {
                    let loading = app.session_messages_loading.get();
                    let f = app.with_settings(|s| s.session_filters.clone());
                    let all_msgs = app.session_messages.get();
                    let msgs: Vec<SessionMessage> = all_msgs
                        .into_iter()
                        .filter(|m| {
                            let is_u = m.role.eq_ignore_ascii_case("user");
                            if is_u && !f.user {
                                return false;
                            }
                            if !is_u && !f.assistant {
                                return false;
                            }
                            if m.blocks.is_empty() {
                                f.text
                            } else {
                                m.blocks.iter().any(|b| match b.kind.as_str() {
                                    "thinking" => f.thinking,
                                    "tool_call" | "tool_result" | "tool" => f.tool_call,
                                    "command" | "bash" => f.command,
                                    _ => f.text,
                                })
                            }
                        })
                        .collect();

                    if loading && msgs.is_empty() {
                        return untracked(|| {
                            ui::empty_state_loading(
                                move || app.raw("正在加载消息…", "Loading messages…"),
                                move || app.raw("解析会话记录文件中", "Parsing session transcript"),
                            )
                        });
                    }
                    if msgs.is_empty() {
                        return untracked(|| {
                            ui::empty_state(
                                icons::FILE_TEXT_SVG,
                                move || app.raw("暂无消息", "No messages"),
                                move || app.raw("当前筛选条件下没有消息内容", "No messages match this filter"),
                            )
                        });
                    }

                    let count = msgs.len();
                    let msgs_rc = std::rc::Rc::new(msgs);
                    let msgs_rc_k = std::rc::Rc::clone(&msgs_rc);

                    untracked(|| {
                        view()
                            .flex_1()
                            .min_h(px(0.0))
                            .w_full()
                            .child(
                                list(count, move |at| {
                                    let idx = at.index();
                                    let Some(msg) = msgs_rc.get(idx).cloned() else {
                                        return view();
                                    };
                                    message_bubble(app, idx, msg)
                                })
                                .key_at(move |i| {
                                    msgs_rc_k
                                        .get(i)
                                        .map(|m| m.id.clone().unwrap_or_else(|| format!("msg-{i}")))
                                })
                                .flex_1()
                                .min_h(px(0.0))
                                .w_full(),
                            )
                    })
                })),
        )
}

fn role_filter_bar(app: AppStore, provider_id: String, ts: String, project_dir: String) -> View {
    #[derive(Clone, Copy)]
    enum FilterChip {
        User,
        Assistant,
        Text,
        Thinking,
        Tool,
        Bash,
    }
    let chips: Vec<(FilterChip, &'static str, &'static str, &'static str)> = vec![
        (FilterChip::User, icons::USER_SVG, "用户", "User"),
        (FilterChip::Assistant, icons::CPU_SVG, "助手", "Assistant"),
        (FilterChip::Text, icons::FILE_TEXT_SVG, "正文", "Text"),
        (FilterChip::Thinking, icons::LAYERS_SVG, "思考", "Thinking"),
        (FilterChip::Tool, icons::SLIDERS_SVG, "工具", "Tool"),
        (FilterChip::Bash, icons::TERMINAL_SVG, "命令", "Bash"),
    ];

    let mut row = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .min_w(px(0.0))
                .child(
                    text(move || {
                        let f = app.with_settings(|s| s.session_filters.clone());
                        let (shown, total) = app.session_messages.with(|all| {
                            let s = all
                                .iter()
                                .filter(|m| {
                                    let is_u = m.role.eq_ignore_ascii_case("user");
                                    if is_u && !f.user {
                                        return false;
                                    }
                                    if !is_u && !f.assistant {
                                        return false;
                                    }
                                    if m.blocks.is_empty() {
                                        f.text
                                    } else {
                                        m.blocks.iter().any(|b| match b.kind.as_str() {
                                            "thinking" => f.thinking,
                                            "tool_call" | "tool_result" | "tool" => f.tool_call,
                                            "command" | "bash" => f.command,
                                            _ => f.text,
                                        })
                                    }
                                })
                                .count();
                            (s, all.len())
                        });
                        if shown == total {
                            app.raw(&format!("共 {total} 条消息"), &format!("{total} msgs"))
                        } else {
                            app.raw(
                                &format!("显示 {shown} / {total} 条消息"),
                                &format!("{shown} / {total} msgs"),
                            )
                        }
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground),
                )
                .child(ui::badge(
                    move || {
                        if let Some(t) = aitoolplus_core::ToolId::from_key(&provider_id) {
                            app.tool_name(t)
                        } else if provider_id == "antigravity:cli" {
                            app.raw("Antigravity CLI", "Antigravity CLI")
                        } else if provider_id == "antigravity:app" {
                            app.raw("Antigravity 应用", "Antigravity App")
                        } else {
                            SharedString::from(provider_id.clone())
                        }
                    },
                    BadgeTone::Accent,
                ))
                .child((!ts.is_empty()).then(|| {
                    text(ts)
                        .font_family(ui::mono_font_family())
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground)
                        .number_of_lines(1)
                }))
                .child((!project_dir.is_empty()).then(|| {
                    text(format!("· {project_dir}"))
                        .max_w(px(260.0))
                        .min_w(px(0.0))
                        .font_family(ui::mono_font_family())
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground)
                        .number_of_lines(1)
                })),
        );

    let mut bar = view().flex_row().flex_wrap().items_center().gap(px(4.0));
    for (chip_kind, icon_svg, zh, en) in chips {
        let is_active = move || {
            app.with_settings(|s| match chip_kind {
                FilterChip::User => s.session_filters.user,
                FilterChip::Assistant => s.session_filters.assistant,
                FilterChip::Text => s.session_filters.text,
                FilterChip::Thinking => s.session_filters.thinking,
                FilterChip::Tool => s.session_filters.tool_call,
                FilterChip::Bash => s.session_filters.command,
            })
        };
        let chip = button()
            .selected(is_active)
            .on_press(move || {
                app.update_settings(|s| match chip_kind {
                    FilterChip::User => s.session_filters.user = !s.session_filters.user,
                    FilterChip::Assistant => s.session_filters.assistant = !s.session_filters.assistant,
                    FilterChip::Text => s.session_filters.text = !s.session_filters.text,
                    FilterChip::Thinking => s.session_filters.thinking = !s.session_filters.thinking,
                    FilterChip::Tool => s.session_filters.tool_call = !s.session_filters.tool_call,
                    FilterChip::Bash => s.session_filters.command = !s.session_filters.command,
                });
            })
            .h(px(28.0))
            .px(px(8.0))
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .rounded(px(6.0))
            .cursor(Cursor::Pointer)
            .transition()
            .duration(150.0)
            .ease_out()
            .border_1()
            .border_color(move || {
                if is_active() {
                    ut::card_border_hover()
                } else {
                    theme().border
                }
            })
            .bg(move || {
                if is_active() {
                    theme().card
                } else {
                    nsh_core::element::AdaptiveColor::TRANSPARENT
                }
            })
            .style_when(move || !is_active(), |s| s.opacity(0.62))
            .hover(|s| s.bg(ut::row_hover))
            .active(|s| s.scale(0.96))
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
            .child(icons::icon(icon_svg, 12.0, move || {
                if is_active() {
                    theme().foreground
                } else {
                    theme().muted_foreground
                }
            }))
            .child(
                text(move || app.raw(zh, en))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(move || {
                        if is_active() {
                            theme().foreground
                        } else {
                            theme().muted_foreground
                        }
                    }),
            );
        bar = bar.child(chip);
    }
    row = row.child(bar);
    row
}

fn message_bubble(app: AppStore, msg_idx: usize, msg: SessionMessage) -> View {
    let is_user = msg.role.eq_ignore_ascii_case("user");
    let ts = msg
        .ts
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
        .unwrap_or_default();
    let copy_body = msg.content.clone();

    if is_user {
        return view()
            .w_full()
            .pb(px(12.0))
            .items_end()
            .gap(px(4.0))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child((!ts.is_empty()).then(|| {
                        text(ts)
                            .font_family(ui::mono_font_family())
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground)
                    }))
                    .child(
                        text(move || app.raw("用户", "User"))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || theme().secondary),
                    )
                    .child(
                        ui::app_icon_button(
                            icons::COPY_SVG,
                            "Copy message",
                            false,
                            move || {
                                let c = copy_body.clone();
                                app.spawn_app(async move {
                                    let _ = nsh_core::prelude::set_clipboard_text(c).await;
                                });
                                app.show_toast(app.raw("已复制消息", "Message copied"), false);
                            },
                        )
                        .size(px(22.0)),
                    ),
            )
            .child({
                const MAX_MSG_PREVIEW_BYTES: usize = 16 * 1024;
                let user_text = msg.content;
                let is_large = user_text.len() > MAX_MSG_PREVIEW_BYTES;
                let total_kb = (user_text.len() / 1024).max(1);
                let expanded_full = signal(false);
                view()
                    .max_w(px(760.0))
                    .min_w(px(0.0))
                    .px(px(14.0))
                    .py(px(10.0))
                    .gap(px(6.0))
                    .rounded(px(16.0))
                    .bg(move || theme().primary)
                    .overflow_hidden()
                    .child(dynamic(move || {
                        let full = expanded_full.get();
                        let shown = if is_large && !full {
                            ui::truncate_utf8_preview(&user_text, MAX_MSG_PREVIEW_BYTES)
                                .0
                                .to_owned()
                        } else {
                            user_text.clone()
                        };
                        text(shown)
                            .text_size(px(13.0))
                            .text_color(move || theme().primary_foreground)
                    }))
                    .child(is_large.then(|| {
                        button()
                            .on_press(move || expanded_full.update(|v| *v = !*v))
                            .cursor(Cursor::Pointer)
                            .child(
                                text(move || {
                                    if expanded_full.get() {
                                        app.raw("收起为预览", "Collapse")
                                    } else {
                                        app.raw(
                                            &format!("展开全文（共 {total_kb} KB）"),
                                            &format!("Show full ({total_kb} KB)"),
                                        )
                                    }
                                })
                                .text_size(px(11.0))
                                .text_color(move || theme().primary_foreground),
                            )
                    }))
            });
    }

    // Assistant / tool left-aligned bubble: filter blocks by session_filters and render text directly!
    let filters = app.with_settings(|s| s.session_filters.clone());
    let mut stack = view().w_full().max_w(px(940.0)).items_start().gap(px(8.0));
    if msg.blocks.is_empty() && !msg.content.trim().is_empty() {
        const MAX_MSG_PREVIEW_BYTES: usize = 16 * 1024;
        let body_text = msg.content;
        let is_large = body_text.len() > MAX_MSG_PREVIEW_BYTES;
        let total_kb = (body_text.len() / 1024).max(1);
        let expanded_full = signal(false);
        stack = stack.child(
            view()
                .max_w(px(760.0))
                .min_w(px(0.0))
                .px(px(14.0))
                .py(px(10.0))
                .gap(px(6.0))
                .rounded(px(16.0))
                .bg(move || theme().card)
                .border_1()
                .border_color(move || theme().border)
                .overflow_hidden()
                .child(dynamic(move || {
                    let shown = if is_large && !expanded_full.get() {
                        ui::truncate_utf8_preview(&body_text, MAX_MSG_PREVIEW_BYTES)
                            .0
                            .to_owned()
                    } else {
                        body_text.clone()
                    };
                    untracked(|| ui::app_markdown_view(Some(SharedString::from(shown))))
                }))
                .child(is_large.then(|| {
                    view().flex_row().justify_end().child(ui::app_button(
                        move || {
                            if expanded_full.get() {
                                app.raw("收起为预览", "Collapse")
                            } else {
                                app.raw(
                                    &format!("展开全文（共 {total_kb} KB）"),
                                    &format!("Show full ({total_kb} KB)"),
                                )
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        move || expanded_full.update(|v| *v = !*v),
                    ))
                })),
        );
    }
    for (b_idx, block) in msg.blocks.into_iter().enumerate() {
        let kind_lower = block.kind.to_lowercase();
        let visible = match kind_lower.as_str() {
            "thinking" => filters.thinking,
            "tool_call" | "tool_result" | "tool" => filters.tool_call,
            "command" | "bash" => filters.command,
            _ => filters.text,
        };
        if !visible {
            continue;
        }
        if kind_lower == "text" {
            let txt = block.text.unwrap_or_default();
            if !txt.trim().is_empty() {
                const MAX_MSG_PREVIEW_BYTES: usize = 16 * 1024;
                let is_large = txt.len() > MAX_MSG_PREVIEW_BYTES;
                let total_kb = (txt.len() / 1024).max(1);
                let expanded_full = signal(false);
                stack = stack.child(
                    view()
                        .max_w(px(760.0))
                        .min_w(px(0.0))
                        .px(px(14.0))
                        .py(px(10.0))
                        .gap(px(6.0))
                        .rounded(px(14.0))
                        .bg(move || theme().card)
                        .border_1()
                        .border_color(move || theme().border)
                        .overflow_hidden()
                        .child(dynamic(move || {
                            let shown = if is_large && !expanded_full.get() {
                                ui::truncate_utf8_preview(&txt, MAX_MSG_PREVIEW_BYTES)
                                    .0
                                    .to_owned()
                            } else {
                                txt.clone()
                            };
                            untracked(|| ui::app_markdown_view(Some(SharedString::from(shown))))
                        }))
                        .child(is_large.then(|| {
                            view().flex_row().justify_end().child(ui::app_button(
                                move || {
                                    if expanded_full.get() {
                                        app.raw("收起为预览", "Collapse")
                                    } else {
                                        app.raw(
                                            &format!("展开全文（共 {total_kb} KB）"),
                                            &format!("Show full ({total_kb} KB)"),
                                        )
                                    }
                                },
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || expanded_full.update(|v| *v = !*v),
                            ))
                        })),
                );
            }
            continue;
        }
        let block_key = format!("{msg_idx}-{b_idx}");
        stack = stack.child(semantic_block(app, block_key, block));
    }

    view()
        .w_full()
        .pb(px(14.0))
        .items_start()
        .gap(px(5.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(icons::icon(icons::CPU_SVG, 12.0, || theme().muted_foreground))
                .child(
                    text(move || app.raw("助手", "Assistant"))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(move || theme().foreground),
                )
                .child(msg.model.map(|m| ui::badge(m, BadgeTone::Neutral)))
                .child((!ts.is_empty()).then(|| {
                    text(ts)
                        .font_family(ui::mono_font_family())
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground)
                }))
                .child(
                    ui::app_icon_button(
                        icons::COPY_SVG,
                        "Copy message",
                        false,
                        move || {
                            let c = copy_body.clone();
                            app.spawn_app(async move {
                                let _ = nsh_core::prelude::set_clipboard_text(c).await;
                            });
                            app.show_toast(app.raw("已复制消息", "Message copied"), false);
                        },
                    )
                    .size(px(22.0)),
                ),
        )
        .child(stack)
}

fn semantic_block(app: AppStore, key: String, block: SessionMessageBlock) -> View {
    let kind_lower = block.kind.to_lowercase();
    let is_thinking = kind_lower == "thinking";
    let is_cmd = kind_lower == "command" || kind_lower == "bash";
    let is_err = block.is_error.unwrap_or(false);

    let (icon_markup, label, accent_tone) = if is_thinking {
        let chars = block.text.as_deref().map(|s| s.chars().count()).unwrap_or(0);
        (
            icons::LAYERS_SVG,
            app.raw(
                &format!("思考过程（{chars} 字）"),
                &format!("Thinking Process ({chars} chars)"),
            )
            .to_string(),
            BadgeTone::Accent,
        )
    } else if is_cmd {
        (
            icons::TERMINAL_SVG,
            block
                .command
                .clone()
                .unwrap_or_else(|| "Bash".into()),
            if is_err { BadgeTone::Danger } else { BadgeTone::Success },
        )
    } else {
        (
            icons::SLIDERS_SVG,
            block
                .tool_name
                .clone()
                .or_else(|| block.title.clone())
                .unwrap_or_else(|| block.kind.clone()),
            BadgeTone::Warning,
        )
    };

    let detail_parts = {
        let mut parts = Vec::new();
        if let Some(c) = &block.command {
            parts.push(format!("$ {c}"));
        }
        if let Some(t) = &block.text {
            parts.push(t.clone());
        }
        if let Some(o) = &block.output {
            parts.push(o.clone());
        }
        parts.join("\n\n")
    };
    let copy_detail = detail_parts.clone();
    let key_chk = key.clone();
    let key_chev = key.clone();
    let key_tog = key;

    view()
        .w_full()
        .rounded(px(8.0))
        .border_1()
        .border_color(move || {
            if is_err {
                theme().destructive
            } else {
                theme().border
            }
        })
        .bg(move || theme().card)
        .overflow_hidden()
        .child(
            view()
                .w_full()
                .h(px(32.0))
                .px(px(12.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    button()
                        .on_press(move || {
                            app.session_expanded_blocks.update(|set| {
                                if !set.remove(&key_tog) {
                                    set.insert(key_tog.clone());
                                }
                            });
                        })
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .rounded(px(6.0))
                        .cursor(Cursor::Pointer)
                        .transition()
                        .duration(150.0)
                        .ease_out()
                        .hover(|s| s.bg(ut::row_hover))
                        .child(dynamic(move || {
                            let is_open = app.session_expanded_blocks.with(|s| s.contains(&key_chev));
                            icons::icon(
                                if is_open {
                                    icons::CHEVRON_DOWN_SVG
                                } else {
                                    icons::CHEVRON_RIGHT_SVG
                                },
                                12.0,
                                || theme().muted_foreground,
                            )
                        }))
                        .child(icons::icon(icon_markup, 12.0, move || {
                            if is_err {
                                theme().destructive
                            } else {
                                theme().muted_foreground
                            }
                        }))
                        .child(ui::badge(
                            if is_cmd {
                                if is_err {
                                    app.raw("失败", "Failed").to_string()
                                } else {
                                    app.raw("已完成", "Done").to_string()
                                }
                            } else if is_thinking {
                                app.raw("思考", "Thinking").to_string()
                            } else if kind_lower == "tool_call" {
                                app.raw("工具调用", "Tool Call").to_string()
                            } else if kind_lower == "tool_result" {
                                app.raw("工具结果", "Tool Result").to_string()
                            } else {
                                block.kind.clone()
                            },
                            accent_tone,
                        ))
                        .child(
                            text(label)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(12.0))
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
                        .child(
                            ui::app_icon_button(
                                icons::COPY_SVG,
                                "Copy block",
                                false,
                                move || {
                                    let c = copy_detail.clone();
                                    app.spawn_app(async move {
                                        let _ = nsh_core::prelude::set_clipboard_text(c).await;
                                    });
                                    app.show_toast(app.raw("已复制内容", "Block copied"), false);
                                },
                            )
                            .size(px(22.0)),
                        ),
                ),
        )
        .child(when(
            move || app.session_expanded_blocks.with(|s| s.contains(&key_chk)),
            move || {
                const MAX_BLOCK_PREVIEW_BYTES: usize = 16 * 1024;
                let is_large = detail_parts.len() > MAX_BLOCK_PREVIEW_BYTES;
                let total_kb = (detail_parts.len() / 1024).max(1);
                let expanded_full = signal(false);
                let full_parts = detail_parts.clone();
                view()
                    .w_full()
                    .min_w(px(0.0))
                    .p(px(10.0))
                    .gap(px(8.0))
                    .border_t_1()
                    .border_color(move || theme().border)
                    .bg(move || theme().background)
                    .overflow_hidden()
                    .child(dynamic(move || {
                        let show_all = expanded_full.get();
                        let md = if is_thinking {
                            if is_large && !show_all {
                                ui::truncate_utf8_preview(&full_parts, MAX_BLOCK_PREVIEW_BYTES)
                                    .0
                                    .to_owned()
                            } else {
                                full_parts.clone()
                            }
                        } else {
                            let limit = if show_all {
                                full_parts.len().max(1)
                            } else {
                                MAX_BLOCK_PREVIEW_BYTES
                            };
                            ui::safe_code_fence("", &full_parts, limit).0
                        };
                        untracked(|| ui::app_markdown_view(Some(SharedString::from(md))))
                    }))
                    .child(is_large.then(|| {
                        view().w_full().flex_row().justify_end().child(ui::app_button(
                            move || {
                                if expanded_full.get() {
                                    app.raw("收起为预览", "Collapse")
                                } else {
                                    app.raw(
                                        &format!("展开全文（共 {total_kb} KB）"),
                                        &format!("Show full ({total_kb} KB)"),
                                    )
                                }
                            },
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            move || expanded_full.update(|v| *v = !*v),
                        ))
                    }))
            },
        ))
}
