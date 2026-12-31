//! Runtime configuration files tab matching GPUI layout:
//! header + Refresh, Reveal/Open/Copy Path/Edit buttons, inline preview box with line/char count.

use aitoolplus_core::{ToolId, adapters};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store::AppStore;
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

const RUNTIME_PREVIEW_MAX_BYTES: u64 = 65_536;
const RUNTIME_PREVIEW_MAX_CHARS: usize = 4000;

#[derive(Clone)]
struct RuntimeFilePreview {
    label: String,
    path: std::path::PathBuf,
    exists: bool,
    line_count: usize,
    char_count: usize,
    truncated: bool,
    preview: String,
}

fn read_runtime_preview(label: String, path: std::path::PathBuf) -> RuntimeFilePreview {
    use std::io::Read;
    let Ok(meta) = std::fs::metadata(&path) else {
        return RuntimeFilePreview {
            label,
            path,
            exists: false,
            line_count: 0,
            char_count: 0,
            truncated: false,
            preview: String::new(),
        };
    };
    if !meta.is_file() {
        return RuntimeFilePreview {
            label,
            path,
            exists: false,
            line_count: 0,
            char_count: 0,
            truncated: false,
            preview: String::new(),
        };
    }
    let file_len = meta.len();
    let mut buf = Vec::new();
    if let Ok(file) = std::fs::File::open(&path) {
        let _ = file.take(RUNTIME_PREVIEW_MAX_BYTES).read_to_end(&mut buf);
    }
    let raw_content = String::from_utf8_lossy(&buf);
    let line_count = raw_content.lines().count();
    let char_count = raw_content.chars().count();
    let truncated = file_len > RUNTIME_PREVIEW_MAX_BYTES || char_count > RUNTIME_PREVIEW_MAX_CHARS;
    let preview: String = if char_count > RUNTIME_PREVIEW_MAX_CHARS {
        raw_content.chars().take(RUNTIME_PREVIEW_MAX_CHARS).collect()
    } else {
        raw_content.into_owned()
    };
    RuntimeFilePreview {
        label,
        path,
        exists: true,
        line_count,
        char_count,
        truncated,
        preview,
    }
}

pub fn runtime_section(app: AppStore, tool: ToolId) -> View {
    let paths = app.paths();
    let files = adapters::adapter_for(tool).runtime_files(&paths);
    let rev = signal(0u32);
    let previews: Signal<Option<Vec<RuntimeFilePreview>>> =
        signal_with(None, SignalEquals::Never);
    let load_seq = stored(0u64);

    if !files.is_empty() {
        let files_eff = files.clone();
        effect(move || {
            let _ = rev.get();
            let _ = app.runtime_rev.get();
            let seq = load_seq.with(|v| {
                *v = v.wrapping_add(1);
                *v
            });
            let files_bg = files_eff.clone();
            app.spawn_app(async move {
                let res = blocking(move || {
                    files_bg
                        .into_iter()
                        .map(|(l, p)| read_runtime_preview(l, p))
                        .collect::<Vec<_>>()
                })
                .await;
                if load_seq.with(|v| *v) == seq
                    && let Ok(list) = res
                {
                    previews.set(Some(list));
                }
            });
        });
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
                            text(move || app.raw("运行时配置文件", "Runtime Files"))
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || {
                                app.raw(
                                    "直接预览或编辑当前工具实际读取的本地配置文件",
                                    "Preview or edit the live configuration files read by this tool",
                                )
                            })
                            .text_size(px(11.5))
                            .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(ui::app_button_icon(
                    icons::REFRESH_SVG,
                    move || app.raw("刷新", "Refresh"),
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || rev.update(|n| *n += 1),
                )),
        )
        .child(dynamic(move || {
            if files.is_empty() {
                return untracked(|| {
                    ui::empty_state(
                        icons::FOLDER_SVG,
                        move || app.raw("无关联配置文件", "No runtime files"),
                        move || app.raw("该工具暂无直接预览的配置文件", "This tool has no runtime files to preview"),
                    )
                });
            }
            let Some(list) = previews.get() else {
                return untracked(|| {
                    ui::empty_state_loading(
                        move || app.raw("正在读取配置文件…", "Loading runtime files…"),
                        move || app.raw("异步预览本地配置文件中", "Reading config previews in background"),
                    )
                });
            };
            untracked(|| {
                let mut col = view().w_full().gap(px(12.0));
                for item in list {
                    col = col.child(runtime_file_card(app, item));
                }
                col
            })
        }))
}

fn runtime_file_card(app: AppStore, item: RuntimeFilePreview) -> View {
    let RuntimeFilePreview {
        label,
        path,
        exists,
        line_count,
        char_count,
        truncated,
        preview,
    } = item;
    let path_str = path.display().to_string();

    let path_rev = path.clone();
    let path_open = path.clone();
    let path_copy = path_str.clone();
    let label_edit = label.clone();
    let path_edit = path;

    ui::card()
        .p(px(14.0))
        .gap(px(10.0))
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
                        .gap(px(3.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(ui::status_dot_badge(
                                    if exists {
                                        app.raw("已存在", "Exists")
                                    } else {
                                        app.raw("未创建", "Missing")
                                    },
                                    if exists {
                                        ut::success
                                    } else {
                                        || theme().destructive
                                    },
                                ))
                                .child(
                                    text(label)
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground)
                                        .number_of_lines(1),
                                ),
                        )
                        .child(
                            text(path_str)
                                .text_size(px(11.0))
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
                        .child(ui::app_button(
                            move || app.raw("定位", "Reveal"),
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            move || {
                                let target = path_rev.parent().unwrap_or(&path_rev);
                                let _ = opener::open(target);
                            },
                        ))
                        .child(
                            ui::app_button(
                                move || app.raw("打开", "Open"),
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || {
                                    let _ = opener::open(&path_open);
                                },
                            )
                            .disabled(!exists),
                        )
                        .child(ui::app_button(
                            move || app.raw("复制路径", "Copy Path"),
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            move || {
                                let s = path_copy.clone();
                                app.spawn_app(async move {
                                    let _ = nsh_core::prelude::set_clipboard_text(s).await;
                                });
                                app.show_toast(app.raw("路径已复制", "Path copied"), false);
                            },
                        ))
                        .child(ui::app_button_icon(
                            icons::PENCIL_SVG,
                            if exists {
                                app.raw("编辑", "Edit")
                            } else {
                                app.raw("创建", "Create")
                            },
                            ButtonVariant::Primary,
                            ButtonSize::Sm,
                            move || app.open_runtime_file(label_edit.clone(), path_edit.clone()),
                        )),
                ),
        )
        .child(
            view()
                .w_full()
                .rounded(px(8.0))
                .bg(move || theme().sidebar)
                .border_1()
                .border_color(move || theme().border)
                .overflow_hidden()
                .child(
                    view()
                        .w_full()
                        .px(px(10.0))
                        .py(px(6.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(move || theme().border)
                        .child(
                            text(app.raw(
                                &format!("{line_count} 行 · {char_count} 字符"),
                                &format!("{line_count} lines · {char_count} chars"),
                            ))
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            text(if !exists {
                                app.raw("未创建", "Not created")
                            } else if truncated {
                                app.raw("预览已截断至前 4000 字", "Truncated to first 4000 chars")
                            } else {
                                app.raw("完整预览", "Full preview")
                            })
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(
                    view()
                        .w_full()
                        .p(px(10.0))
                        .max_h(px(160.0))
                        .overflow_hidden()
                        .child(
                            text(if !exists {
                                app.raw("文件尚未创建", "File does not exist").to_string()
                            } else if preview.is_empty() {
                                app.raw("（空文件）", "(Empty file)").to_string()
                            } else {
                                preview
                            })
                            .text_size(px(11.5))
                            .text_color(move || theme().secondary)
                            .number_of_lines(8),
                        ),
                ),
        )
}

pub fn runtime_edit_overlay(app: AppStore) -> impl IntoElement {
    when(
        move || app.runtime_edit.with(Option::is_some),
        move || {
            let on_close = move || app.runtime_edit.set(None);
            let Some(init) = app.runtime_edit.get_untracked() else {
                return ui::modal_dialog(
                    "runtime-edit-dialog",
                    SharedString::from(""),
                    720.0,
                    620.0,
                    on_close,
                    view(),
                    view(),
                )
                .into_element();
            };
            let title = SharedString::from(init.label.clone());
            let path_display = init.path.display().to_string();
            let path_ext_bar = init.path.clone();
            let path_ext_btn = init.path.clone();
            let too_large = init.too_large;
            let file_kb = (init.file_size_bytes / 1024).max(1);
            let content_buf = std::rc::Rc::new(std::cell::RefCell::new(init.content.clone()));
            let content_buf_change = content_buf.clone();
            let content_buf_save = content_buf;

            let body = view()
                .w_full()
                .gap(px(10.0))
                .child(
                    view()
                        .w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .rounded(px(7.0))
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
                                .child(icons::icon(icons::FILE_TEXT_SVG, 13.0, || theme().muted_foreground))
                                .child(
                                    text(path_display)
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_size(px(11.5))
                                        .text_color(move || theme().secondary)
                                        .number_of_lines(1),
                                ),
                        )
                        .child(ui::app_compact_action_pill(
                            icons::EXTERNAL_LINK_SVG,
                            move || app.raw("外部打开", "Open Externally"),
                            false,
                            move || {
                                let _ = opener::open(&path_ext_bar);
                            },
                        )),
                )
                .child(if too_large {
                    view()
                        .w_full()
                        .gap(px(12.0))
                        .child(
                            ui::callout_banner(
                                BadgeTone::Warning,
                                icons::ALERT_SVG,
                                move || {
                                    app.raw(
                                        &format!("文件较大（{file_kb} KB），为避免界面卡顿已跳过内置编辑器，请使用系统外部编辑器打开"),
                                        &format!("File is large ({file_kb} KB). Inline editor skipped to keep the UI responsive; open it externally."),
                                    )
                                },
                            )
                            .test_id("runtime-edit-too-large-banner"),
                        )
                        .child(
                            view().flex_row().justify_start().child(ui::app_button_icon(
                                icons::EXTERNAL_LINK_SVG,
                                move || app.raw("用外部编辑器打开", "Open in External Editor"),
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                                move || {
                                    let _ = opener::open(&path_ext_btn);
                                },
                            )),
                        )
                } else {
                    view().w_full().child(
                        ui::app_uncontrolled_textarea(
                            init.content,
                            "",
                            380.0,
                            move |val| {
                                *content_buf_change.borrow_mut() = val.to_owned();
                            },
                        )
                        .font_family(ui::mono_font_family())
                        .w_full(),
                    )
                });

            ui::modal_dialog(
                "runtime-edit-dialog",
                title,
                720.0,
                620.0,
                on_close,
                body,
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        on_close,
                    ))
                    .child(
                        ui::app_button(
                            move || app.raw("保存", "Save"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || {
                                if too_large {
                                    return;
                                }
                                let next_content = content_buf_save.borrow().clone();
                                app.runtime_edit.update(|d| {
                                    if let Some(x) = d.as_mut() {
                                        x.content = next_content;
                                    }
                                });
                                app.save_runtime_edit();
                            },
                        )
                        .disabled(too_large),
                    ),
            )
            .into_element()
        },
    )
}
