//! Runtime configuration files tab matching GPUI layout:
//! header + Refresh, Reveal/Open/Copy Path/Edit buttons, inline preview box with line/char count.

use aitoolplus_core::{ToolId, adapters};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store::AppStore;
use crate::ui::{self, ButtonSize, ButtonVariant, icons, theme as ut};

pub fn runtime_section(app: AppStore, tool: ToolId) -> View {
    let paths = app.paths();
    let files = adapters::adapter_for(tool).runtime_files(&paths);
    let rev = signal(0u32);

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
            let _ = rev.get();
            let _ = app.runtime_rev.get();
            if files.is_empty() {
                return untracked(|| {
                    ui::empty_state(
                        icons::FOLDER_SVG,
                        move || app.raw("无关联配置文件", "No runtime files"),
                        move || app.raw("该工具暂无直接预览的配置文件", "This tool has no runtime files to preview"),
                    )
                });
            }
            let files_c = files.clone();
            untracked(|| {
                let mut col = view().w_full().gap(px(12.0));
                for (label, path) in files_c {
                    col = col.child(runtime_file_card(app, label, path));
                }
                col
            })
        }))
}

fn runtime_file_card(app: AppStore, label: String, path: std::path::PathBuf) -> View {
    let exists = path.exists();
    let path_str = path.display().to_string();
    let raw_content = if exists {
        std::fs::read_to_string(&path).unwrap_or_default()
    } else {
        String::new()
    };
    let line_count = raw_content.lines().count();
    let char_count = raw_content.chars().count();
    let truncated = char_count > 4000;
    let preview: String = if truncated {
        raw_content.chars().take(4000).collect()
    } else {
        raw_content
    };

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
            let title = move || {
                app.runtime_edit
                    .with(|d| d.as_ref().map(|x| SharedString::from(x.label.clone())).unwrap_or_default())
            };
            let path_display = move || {
                app.runtime_edit
                    .with(|d| d.as_ref().map(|x| x.path.display().to_string()).unwrap_or_default())
            };
            ui::modal_dialog(
                "runtime-edit-dialog",
                title,
                720.0,
                620.0,
                move || app.runtime_edit.set(None),
                view()
                    .w_full()
                    .gap(px(10.0))
                    .child(
                        view()
                            .w_full()
                            .px(px(10.0))
                            .py(px(7.0))
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .rounded(px(7.0))
                            .bg(move || theme().sidebar)
                            .border_1()
                            .border_color(move || theme().border)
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
                    .child(ui::app_textarea(
                        move || {
                            app.runtime_edit
                                .with(|d| d.as_ref().map(|x| x.content.clone()).unwrap_or_default())
                        },
                        "",
                        380.0,
                        move |val| {
                            app.runtime_edit.update(|d| {
                                if let Some(x) = d.as_mut() {
                                    x.content = val.to_owned();
                                }
                            });
                        },
                    )),
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.runtime_edit.set(None),
                    ))
                    .child(ui::app_button(
                        move || app.raw("保存", "Save"),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || app.save_runtime_edit(),
                    )),
            )
        },
    )
}
