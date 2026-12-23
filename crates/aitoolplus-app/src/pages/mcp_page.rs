//! Unified MCP Servers page matching GPUI layout:
//! - Page header with title & subtitle
//! - Toolbar with search, `filtered/total` count badge, Import JSON, Sync All, Add Server
//! - 2-column compact card grid (`grid_2col`) with status dot, `32×18` Apple toggle (`management_enabled`),
//!   icon-only enabled tool pills + dashed `+` button opening a 540px right-side Detail Drawer!

use aitoolplus_core::ToolId;
use aitoolplus_core::mcp::{self, McpServer, McpServerType};
use nsh_base::{button, theme};
use nsh_core::prelude::*;
use serde_json::Value;

use crate::store::{AppStore, ConfirmAction, ConfirmModal, McpDialogDraft};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

const MCP_TOOLS: &[ToolId] = &[
    ToolId::ClaudeCode,
    ToolId::Codex,
    ToolId::OpenCode,
    ToolId::OpenClaw,
    ToolId::Pi,
    ToolId::Grok,
    ToolId::Kimi,
    ToolId::Mcode,
];

pub fn render_mcp_page(app: AppStore) -> View {
    let drawer_id = signal(None::<String>);

    view()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .child(
            scroll().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
                view()
                    .w_full()
                    .min_w(px(0.0))
                    .p(px(24.0))
                    .gap(px(14.0))
                    .child(page_header(app))
                    .child(toolbar(app))
                    .child({
                        ui::virtual_grid_2col(
                            move || {
                                let q = app.mcp_search.get().trim().to_lowercase();
                                app.with_store(|st| {
                                    mcp::list(&st.mcp)
                                        .into_iter()
                                        .filter(|s| {
                                            q.is_empty()
                                                || s.name.to_lowercase().contains(&q)
                                                || s.user_group
                                                    .as_deref()
                                                    .unwrap_or("")
                                                    .to_lowercase()
                                                    .contains(&q)
                                        })
                                        .collect::<Vec<McpServer>>()
                                })
                            },
                            120.0,
                            |s| s.id.clone(),
                            move |s| mcp_card(app, s, drawer_id),
                            ui::empty_state(
                                icons::MCP_SVG,
                                move || app.raw("暂无 MCP 服务", "No MCP servers yet"),
                                move || {
                                    app.raw(
                                        "点击「新增服务」或「导入 JSON」配置统一 MCP 服务器",
                                        "Click Add Server or Import JSON to configure MCP servers",
                                    )
                                },
                            ),
                        )
                    }),
            ),
        )
        .child(when(
            move || drawer_id.with(Option::is_some),
            move || mcp_drawer(app, drawer_id),
        ))
}

fn page_header(app: AppStore) -> View {
    view().w_full().child(
        text(move || {
            app.raw(
                "统一管理 stdio / HTTP / SSE MCP 服务器并一键同步至各个 AI CLI 工具",
                "Manage stdio / HTTP / SSE MCP servers and sync across AI CLI tools",
            )
        })
        .text_size(px(12.5))
        .text_color(move || theme().muted_foreground),
    )
}

fn toolbar(app: AppStore) -> View {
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
                    ui::app_search_input(
                        Some("mcp-search"),
                        32.0,
                        move || app.mcp_search.get(),
                        move || app.raw("搜索 MCP 服务…", "Search MCP servers…").to_string(),
                        move |v| app.mcp_search.set(v.to_owned()),
                        move || app.mcp_search.set(String::new()),
                        None,
                    )
                    .w(px(240.0)),
                )
                .child(ui::badge(
                    move || {
                        let q = app.mcp_search.get().trim().to_lowercase();
                        app.with_store(|st| {
                            let all = mcp::list(&st.mcp);
                            let total = all.len();
                            let matched = all
                                .into_iter()
                                .filter(|s| {
                                    q.is_empty()
                                        || s.name.to_lowercase().contains(&q)
                                        || s.user_group
                                            .as_deref()
                                            .unwrap_or("")
                                            .to_lowercase()
                                            .contains(&q)
                                })
                                .count();
                            format!("{matched}/{total}")
                        })
                    },
                    BadgeTone::Neutral,
                )),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    ui::app_button_icon(
                        icons::SPARKLES_SVG,
                        move || app.raw("导入现有", "Import Existing"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.import_discovered_mcp(),
                    )
                    .test_id("mcp-import-existing"),
                )
                .child(
                    ui::app_button_icon(
                        icons::FILE_TEXT_SVG,
                        move || app.raw("导入 JSON", "Import JSON"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.mcp_import_json_modal.set(Some(String::new())),
                    )
                    .test_id("mcp-import-json"),
                )
                .child(
                    ui::app_button_icon(
                        icons::REFRESH_SVG,
                        move || app.raw("同步全部", "Sync All"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.sync_all_mcp(),
                    )
                    .test_id("mcp-sync-all"),
                )
                .child(
                    ui::app_button_icon(
                        icons::PLUS_SVG,
                        move || app.raw("新增服务", "Add Server"),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || {
                            app.mcp_dialog.set(Some(McpDialogDraft {
                                editing_id: None,
                                name: String::new(),
                                server_type: McpServerType::Stdio,
                                command: String::new(),
                                args: String::new(),
                                url: String::new(),
                                env_json: String::new(),
                                headers_json: String::new(),
                                group: String::new(),
                                enabled_tools: vec![ToolId::ClaudeCode],
                            }));
                        },
                    )
                    .test_id("mcp-add"),
                ),
        )
}

fn mcp_card(app: AppStore, s: McpServer, drawer_id: Signal<Option<String>>) -> View {
    let id = s.id.clone();
    let name = s.name.clone();
    let managed = s.management_enabled;
    let summary = server_summary(&s);
    let id_open = id.clone();
    let id_open_plus = id.clone();
    let id_tog = id.clone();
    let id_del = id.clone();
    let name_del = name.clone();
    let copy_cfg = if !summary.is_empty() {
        summary.clone()
    } else {
        serde_json::to_string_pretty(&s.server_config).unwrap_or_default()
    };
    let edit_server = s.clone();

    let mut tool_icons = view().flex_row().items_center().gap(px(4.0));
    for &tool in MCP_TOOLS {
        if s.enabled_tools.iter().any(|k| k == tool.key()) {
            let id_tool = id.clone();
            tool_icons = tool_icons.child(
                button()
                    .tooltip(ui::app_tooltip(move || {
                        app.raw(
                            &format!("{}（点击切换）", tool.name_zh()),
                            &format!("{} (click to toggle)", tool.name_en()),
                        )
                    }))
                    .on_press(move || app.toggle_mcp_tool(&id_tool, tool))
                    .size(px(20.0))
                    .rounded(px(4.0))
                    .cursor(Cursor::Pointer)
                    .transition()
                    .duration(150.0)
                    .ease_out()
                    .bg(move || theme().sidebar)
                    .border_1()
                    .border_color(move || theme().border)
                    .items_center()
                    .justify_center()
                    .hover(|st| st.bg(ut::card_hover))
                    .active(|st| st.scale(0.9))
                    .focus_visible(|st| st.outline(px(2.0)).outline_color(move || theme().ring))
                    .child(icons::icon(icons::tool_icon(tool), 12.0, || theme().foreground)),
            );
        }
    }
    tool_icons = tool_icons.child(
        button()
            .tooltip(ui::app_tooltip(move || app.raw("管理同步工具与详情", "Manage synced tools & details")))
            .on_press(move || drawer_id.set(Some(id_open_plus.clone())))
            .size(px(20.0))
            .rounded(px(4.0))
            .cursor(Cursor::Pointer)
            .transition()
            .duration(150.0)
            .ease_out()
            .border_1()
            .border_color(move || theme().border)
            .items_center()
            .justify_center()
            .hover(|st| st.bg(ut::row_hover))
            .active(|st| st.scale(0.9))
            .focus_visible(|st| st.outline(px(2.0)).outline_color(move || theme().ring))
            .child(icons::icon(icons::PLUS_SVG, 11.0, || theme().muted_foreground)),
    );

    ui::interactive_card()
        .test_id(&format!("mcp-card-{id}"))
        .p(px(12.0))
        .gap(px(8.0))
        .on_press(move || drawer_id.set(Some(id_open.clone())))
        .style_when(!managed, |st| st.opacity(0.74))
        // Header: dot + name | 32×18 Apple toggle + Copy/Edit/Delete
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
                        .gap(px(7.0))
                        .child(view().size(px(8.0)).flex_shrink_0().rounded_full().bg(move || {
                            if managed { ut::success() } else { theme().muted_foreground }
                        }))
                        .child(
                            text(name)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(13.5))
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
                        .gap(px(3.0))
                        .child(
                            ui::app_switch_sm(
                                move || managed,
                                "Toggle MCP management",
                                move |next| app.toggle_mcp_management(&id_tog, next),
                            )
                            .test_id(&format!("mcp-mgmt-switch-{id}")),
                        )
                        .child(ui::app_icon_button(icons::COPY_SVG, "Copy config", false, move || {
                            let c = copy_cfg.clone();
                            app.spawn_app(async move {
                                let _ = nsh_core::prelude::set_clipboard_text(c).await;
                            });
                            app.show_toast(app.raw("已复制配置", "Config copied"), false);
                        }))
                        .child(ui::app_icon_button(icons::PENCIL_SVG, "Edit MCP server", false, move || {
                            app.mcp_dialog.set(Some(draft_from_server(&edit_server)));
                        }))
                        .child(ui::app_icon_button(icons::TRASH_SVG, "Delete MCP server", true, move || {
                            app.confirm_modal.set(Some(ConfirmModal {
                                title: app.raw("删除 MCP 服务", "Delete MCP Server"),
                                message: app.raw(
                                    &format!("确定要删除 MCP 服务「{name_del}」吗？"),
                                    &format!("Delete MCP server \"{name_del}\"?"),
                                ),
                                action: ConfirmAction::DeleteMcpServer(id_del.clone()),
                            }));
                        })),
                ),
        )
        // Body: endpoint line + group pill
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    text(if summary.is_empty() {
                        app.raw("未配置地址", "No endpoint configured")
                    } else {
                        SharedString::from(summary)
                    })
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground)
                        .number_of_lines(1),
                )
                .child(s.user_group.clone().map(|g| ui::badge(g, BadgeTone::Neutral))),
        )
        // Footer: type icon + label | enabled tool icon pills + `+`
        .child(
            view()
                .w_full()
                .pt(px(8.0))
                .border_t_1()
                .border_color(move || theme().border)
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .child(icons::icon(
                            if s.server_type == McpServerType::Stdio { icons::CODE_SVG } else { icons::GLOBE_SVG },
                            12.0,
                            || theme().muted_foreground,
                        ))
                        .child(
                            text(s.server_type.as_str())
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(tool_icons),
        )
}

fn mcp_drawer(app: AppStore, drawer_id: Signal<Option<String>>) -> impl IntoElement {
    let title = move || {
        drawer_id
            .get()
            .and_then(|id| {
                app.with_store(|st| st.mcp.servers.iter().find(|s| s.id == id).map(|s| s.name.clone()))
            })
            .map(SharedString::from)
            .unwrap_or_else(|| app.raw("MCP 服务器", "MCP Server"))
    };
    let body = dynamic(move || {
        let Some(s_id) = drawer_id.get() else {
            return view();
        };
        let Some(s) = app.with_store(|st| st.mcp.servers.iter().find(|s| s.id == s_id).cloned()) else {
            return view();
        };
        let pretty = serde_json::to_string_pretty(&s.server_config).unwrap_or_default();
        untracked(|| {
            let mut tool_rows = Vec::new();
            for &tool in MCP_TOOLS {
                let id_t = s_id.clone();
                let is_on = move || {
                    app.with_store(|st| {
                        st.mcp
                            .servers
                            .iter()
                            .find(|x| x.id == id_t)
                            .is_some_and(|x| x.enabled_tools.iter().any(|k| k == tool.key()))
                    })
                };
                let id_sw = s_id.clone();
                tool_rows.push(
                    view()
                        .w_full()
                        .h(px(42.0))
                        .px(px(12.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(icons::icon(icons::tool_icon(tool), 14.0, || theme().secondary))
                                .child(text(move || app.tool_name(tool)).text_size(px(12.5)).text_color(move || theme().foreground)),
                        )
                        .child(
                            ui::app_switch_sm(
                                is_on,
                                format!("Sync MCP to {}", tool.name_en()),
                                move |_| app.toggle_mcp_tool(&id_sw, tool),
                            )
                            .test_id(&format!("mcp-drawer-tool-{}", tool.key())),
                        ),
                );
            }

            let pretty_copy = pretty.clone();
            view()
                .w_full()
                .gap(px(14.0))
                .child(
                    view()
                        .w_full()
                        .gap(px(6.0))
                        .child(
                            view()
                                .w_full()
                                .gap(px(2.0))
                                .child(
                                    text(move || app.raw("同步工具", "Synced Tools"))
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground),
                                )
                                .child(
                                    text(move || app.raw("勾选后将随同步操作写入对应工具配置", "Enabled tools receive this server on sync"))
                                        .text_size(px(11.5))
                                        .text_color(move || theme().muted_foreground),
                                ),
                        )
                        .child({
                            let mut card_box = view()
                                .w_full()
                                .rounded(px(10.0))
                                .bg(move || theme().sidebar)
                                .border_1()
                                .border_color(move || theme().border)
                                .overflow_hidden();
                            let last = tool_rows.len().saturating_sub(1);
                            for (i, row) in tool_rows.into_iter().enumerate() {
                                card_box = card_box.child(
                                    view()
                                        .w_full()
                                        .style_when(i < last, |s| {
                                            s.border_b_1().border_color(move || theme().border)
                                        })
                                        .child(row),
                                );
                            }
                            card_box
                        }),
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
                                .child(
                                    text(move || app.raw("配置 JSON", "Configuration JSON"))
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(move || theme().secondary),
                                )
                                .child(ui::app_compact_action_pill(
                                    icons::COPY_SVG,
                                    move || app.raw("复制", "Copy"),
                                    false,
                                    move || {
                                        let c = pretty_copy.clone();
                                        app.spawn_app(async move {
                                            let _ = nsh_core::prelude::set_clipboard_text(c).await;
                                        });
                                        app.show_toast(app.raw("已复制配置 JSON", "Configuration JSON copied"), false);
                                    },
                                )),
                        )
                        .child(
                            view()
                                .w_full()
                                .p(px(12.0))
                                .rounded(px(8.0))
                                .bg(move || theme().sidebar)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(text(pretty).text_size(px(11.5)).text_color(move || theme().secondary)),
                        ),
                )
        })
    });
    let footer = view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(ui::app_button(
            move || app.raw("编辑", "Edit"),
            ButtonVariant::Secondary,
            ButtonSize::Md,
            move || {
                if let Some(id) = drawer_id.get_untracked()
                    && let Some(s) = app.with_store(|st| st.mcp.servers.iter().find(|s| s.id == id).cloned())
                {
                    drawer_id.set(None);
                    app.mcp_dialog.set(Some(draft_from_server(&s)));
                }
            },
        ))
        .child(ui::app_button(
            move || app.raw("关闭", "Close"),
            ButtonVariant::Primary,
            ButtonSize::Md,
            move || drawer_id.set(None),
        ));

    ui::detail_drawer(
        "mcp-drawer",
        title,
        move || drawer_id.set(None),
        body,
        footer,
    )
}

fn server_summary(s: &McpServer) -> String {
    match s.server_type {
        McpServerType::Stdio => {
            let cmd = s.server_config.get("command").and_then(Value::as_str).unwrap_or("");
            let args = s
                .server_config
                .get("args")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            format!("{cmd} {args}").trim().to_owned()
        }
        McpServerType::Http | McpServerType::Sse => s
            .server_config
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    }
}

fn draft_from_server(s: &McpServer) -> McpDialogDraft {
    let command = s.server_config.get("command").and_then(Value::as_str).unwrap_or("").to_owned();
    let args = s
        .server_config
        .get("args")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    let url = s.server_config.get("url").and_then(Value::as_str).unwrap_or("").to_owned();
    let env_json = s.server_config.get("env").map(|v| serde_json::to_string_pretty(v).unwrap_or_default()).unwrap_or_default();
    let headers_json = s.server_config.get("headers").map(|v| serde_json::to_string_pretty(v).unwrap_or_default()).unwrap_or_default();
    let enabled_tools = s.enabled_tools.iter().filter_map(|k| ToolId::from_key(k)).collect();
    McpDialogDraft {
        editing_id: Some(s.id.clone()),
        name: s.name.clone(),
        server_type: s.server_type,
        command,
        args,
        url,
        env_json,
        headers_json,
        group: s.user_group.clone().unwrap_or_default(),
        enabled_tools,
    }
}

pub fn mcp_modals_overlay(app: AppStore) -> View {
    view()
        .child(mcp_edit_modal(app))
        .child(mcp_import_modal(app))
}

fn mcp_edit_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.mcp_dialog.with(Option::is_some),
        move || {
            let stype_sig = computed(move || {
                app.mcp_dialog
                    .with(|d| d.as_ref().map(|x| x.server_type).unwrap_or(McpServerType::Stdio))
            });
            let body = view()
                .w_full()
                .gap(px(12.0))
                .child(ui::field_group(
                    move || app.raw("服务名称", "Server Name"),
                    ui::app_input(
                        move || app.mcp_dialog.with(|d| d.as_ref().map(|x| x.name.clone()).unwrap_or_default()),
                        "filesystem",
                        move |v| app.mcp_dialog.update(|d| { if let Some(x) = d.as_mut() { x.name = v.to_owned(); } }),
                    )
                    .on_submit(move |_: &str| app.save_mcp_draft())
                    .test_id("mcp-input-name"),
                ))
                .child(ui::field_group(
                    move || app.raw("传输类型", "Transport Type"),
                    ui::segmented_tabs(
                        "mcp-type",
                        vec![
                            (McpServerType::Stdio, SharedString::from("stdio")),
                            (McpServerType::Http, SharedString::from("http")),
                            (McpServerType::Sse, SharedString::from("sse")),
                        ],
                        move || stype_sig.get(),
                        move |t| app.mcp_dialog.update(|d| { if let Some(x) = d.as_mut() { x.server_type = t; } }),
                    ),
                ))
                .child(dynamic(move || {
                    let st = stype_sig.get();
                    untracked(|| match st {
                        McpServerType::Stdio => view()
                            .w_full()
                            .gap(px(12.0))
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .gap(px(12.0))
                                    .child(view().w(px(160.0)).flex_shrink_0().child(ui::field_group(
                                        move || app.raw("命令", "Command"),
                                        ui::app_input(
                                            move || app.mcp_dialog.with(|d| d.as_ref().map(|x| x.command.clone()).unwrap_or_default()),
                                            "npx",
                                            move |v| app.mcp_dialog.update(|d| { if let Some(x) = d.as_mut() { x.command = v.to_owned(); } }),
                                        )
                                        .on_submit(move |_: &str| app.save_mcp_draft())
                                        .test_id("mcp-input-command"),
                                    )))
                                    .child(view().flex_1().min_w(px(0.0)).child(ui::field_group(
                                        move || app.raw("参数（空格分隔）", "Args"),
                                        ui::app_input(
                                            move || app.mcp_dialog.with(|d| d.as_ref().map(|x| x.args.clone()).unwrap_or_default()),
                                            "-y @modelcontextprotocol/server-filesystem .",
                                            move |v| app.mcp_dialog.update(|d| { if let Some(x) = d.as_mut() { x.args = v.to_owned(); } }),
                                        )
                                        .on_submit(move |_: &str| app.save_mcp_draft())
                                        .test_id("mcp-input-args"),
                                    ))),
                            )
                            .child(ui::field_group(
                                move || app.raw("环境变量（JSON）", "Env (JSON)"),
                                ui::app_textarea(
                                    move || app.mcp_dialog.with(|d| d.as_ref().map(|x| x.env_json.clone()).unwrap_or_default()),
                                    "{\"API_KEY\": \"...\"}",
                                    70.0,
                                    move |v| app.mcp_dialog.update(|d| { if let Some(x) = d.as_mut() { x.env_json = v.to_owned(); } }),
                                )
                                .test_id("mcp-input-env"),
                            )),
                        McpServerType::Http | McpServerType::Sse => view()
                            .w_full()
                            .gap(px(12.0))
                            .child(ui::field_group(
                                move || app.raw("接口地址（URL）", "URL"),
                                ui::app_input(
                                    move || app.mcp_dialog.with(|d| d.as_ref().map(|x| x.url.clone()).unwrap_or_default()),
                                    "https://mcp.example.com/sse",
                                    move |v| app.mcp_dialog.update(|d| { if let Some(x) = d.as_mut() { x.url = v.to_owned(); } }),
                                )
                                .on_submit(move |_: &str| app.save_mcp_draft())
                                .test_id("mcp-input-url"),
                            ))
                            .child(ui::field_group(
                                move || app.raw("请求头（JSON）", "Headers (JSON)"),
                                ui::app_textarea(
                                    move || app.mcp_dialog.with(|d| d.as_ref().map(|x| x.headers_json.clone()).unwrap_or_default()),
                                    "{\"Authorization\": \"Bearer ...\"}",
                                    70.0,
                                    move |v| app.mcp_dialog.update(|d| { if let Some(x) = d.as_mut() { x.headers_json = v.to_owned(); } }),
                                ),
                            )),
                    })
                }))
                .child(ui::field_group(
                    move || app.raw("分组（可选）", "Group (Optional)"),
                    ui::app_input(
                        move || app.mcp_dialog.with(|d| d.as_ref().map(|x| x.group.clone()).unwrap_or_default()),
                        "default",
                        move |v| app.mcp_dialog.update(|d| { if let Some(x) = d.as_mut() { x.group = v.to_owned(); } }),
                    )
                    .on_submit(move |_: &str| app.save_mcp_draft()),
                ))
                .child(ui::field_group(
                    move || app.raw("同步目标工具", "Sync Target Tools"),
                    {
                        let mut chips = view().w_full().flex_row().flex_wrap().gap(px(6.0));
                        for &tool in MCP_TOOLS {
                            chips = chips.child(ui::app_pill_button(
                                move || app.tool_name(tool),
                                move || {
                                    app.mcp_dialog.with(|d| {
                                        d.as_ref().is_some_and(|x| x.enabled_tools.contains(&tool))
                                    })
                                },
                                move || {
                                    app.mcp_dialog.update(|d| {
                                        if let Some(x) = d.as_mut() {
                                            if let Some(pos) = x.enabled_tools.iter().position(|t| *t == tool) {
                                                x.enabled_tools.remove(pos);
                                            } else {
                                                x.enabled_tools.push(tool);
                                            }
                                        }
                                    });
                                },
                            ));
                        }
                        chips
                    },
                ));

            ui::modal_dialog(
                "mcp-edit-dialog",
                move || {
                    app.mcp_dialog.with(|d| {
                        if d.as_ref().is_some_and(|x| x.editing_id.is_some()) {
                            app.raw("编辑 MCP 服务", "Edit MCP Server")
                        } else {
                            app.raw("新增 MCP 服务", "Add MCP Server")
                        }
                    })
                },
                580.0,
                580.0,
                move || app.mcp_dialog.set(None),
                body,
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.mcp_dialog.set(None),
                    ))
                    .child(
                        ui::app_button(
                            move || app.raw("保存", "Save"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || app.save_mcp_draft(),
                        )
                        .test_id("mcp-dlg-save"),
                    ),
            )
        },
    )
}

fn mcp_import_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.mcp_import_json_modal.with(Option::is_some),
        move || {
            ui::modal_dialog(
                "mcp-import-dialog",
                move || app.raw("从 JSON 导入 MCP 服务", "Import MCP Servers from JSON"),
                620.0,
                500.0,
                move || app.mcp_import_json_modal.set(None),
                view()
                    .w_full()
                    .gap(px(10.0))
                    .child(ui::field_group(
                        move || app.raw("粘贴 mcpServers JSON", "Paste mcpServers JSON"),
                        ui::app_textarea(
                            move || app.mcp_import_json_modal.get().unwrap_or_default(),
                            "{\n  \"mcpServers\": { ... }\n}",
                            220.0,
                            move |v| app.mcp_import_json_modal.set(Some(v.to_owned())),
                        )
                        .test_id("mcp-import-textarea"),
                    ))
                    .child(dynamic(move || {
                        let raw = app.mcp_import_json_modal.get().unwrap_or_default();
                        if raw.trim().is_empty() {
                            return view();
                        }
                        match mcp::parse_mcp_servers_from_json(&raw) {
                            Ok(found) => untracked(|| {
                                ui::status_dot_badge(
                                    app.raw(&format!("识别到 {} 个服务", found.len()), &format!("Recognized {} server(s)", found.len())),
                                    ut::success,
                                )
                            }),
                            Err(e) => untracked(|| {
                                view().child(
                                    text(e).text_size(px(11.5)).text_color(move || theme().destructive),
                                )
                            }),
                        }
                    })),
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.mcp_import_json_modal.set(None),
                    ))
                    .child(
                        ui::app_button(
                            move || app.raw("导入", "Import"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || app.import_mcp_from_json(),
                        )
                        .test_id("mcp-import-submit"),
                    ),
            )
        },
    )
}
