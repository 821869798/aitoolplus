use aitoolplus_core::providers::ProviderRecord;
use aitoolplus_core::tools::ToolId;
use gpui::{Context, IntoElement, MouseButton, div, prelude::*, px};
use serde_json::Value;

use crate::components::{
    self, ButtonVariant, Tooltip, button_with_icon_l,
};
use crate::workspace::Workspace;


use super::common::open_in_browser;

pub(super) fn providers_section(
    tool: ToolId,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let providers = ws.tool_providers(tool);

    let add_label = i.t("tool_providers.add_provider");

    let mut actions = div().flex().items_center().gap(px(8.0));
    if let ToolId::Hermes = tool {
        let enabled = {
            let h = aitoolplus_core::HermesRuntimePaths::from_paths(&ws.paths);
            aitoolplus_core::hermes::memory_enabled(&h).unwrap_or(false)
        };
        actions = actions.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_secondary)
                        .child(i.t("tool_providers.memory")),
                )
                .child(components::toggle(
                    "hermes-memory-toggle",
                    enabled,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        let i = ws.i18n;
                        let h = aitoolplus_core::HermesRuntimePaths::from_paths(&ws.paths);
                        let target = !aitoolplus_core::hermes::memory_enabled(&h).unwrap_or(false);
                        match aitoolplus_core::hermes::set_memory_enabled(&h, target) {
                            Ok(()) => {
                                let msg = if target {
                                    i.t("tool_providers.memory_enabled").to_string()
                                } else {
                                    i.t("tool_providers.memory_disabled").to_string()
                                };
                                ws.ui.toast(msg, false);
                            }
                            Err(e) => {
                                let msg = format!("failed: {e}");
                                ws.ui.toast(msg, true);
                            }
                        }
                        cx.notify();
                    },
                )),
        );
    }
    let cli_key = match tool {
        ToolId::ClaudeCode => Some(aitoolplus_core::gateway::GatewayCliKey::Claude),
        ToolId::Codex => Some(aitoolplus_core::gateway::GatewayCliKey::Codex),
        _ => None,
    };

    if let Some(cli) = cli_key {
        let manifest = aitoolplus_core::gateway::CliProxyManifest::read(&ws.paths, cli);
        let is_taken_over = manifest.as_ref().map(|m| m.enabled).unwrap_or(false);
        let is_aggregate = manifest.as_ref().map(|m| m.mode == aitoolplus_core::gateway::GatewayProxyMode::Aggregate).unwrap_or(false);
        let gw_running = ws.ui.gateway_status.as_ref().map(|s| s.running).unwrap_or(false);
        let cli_str = cli.as_str();

        let capsule_label = if is_aggregate {
            "网关已接管 (聚合模式)"
        } else {
            "网关已接管 (故障转移)"
        };

        let capsule = if is_taken_over && gw_running {
            div()
                .id(gpui::SharedString::from(format!("gw-capsule-{cli_str}")))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(16.0))
                .bg(t.card_bg)
                .border_1()
                .border_color(t.card_border)
                .hover(|s| s.bg(t.card_hover).border_color(t.card_border_hover))
                .child(
                    div()
                        .w(px(7.0))
                        .h(px(7.0))
                        .rounded(px(4.0))
                        .bg(t.success),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.text_primary)
                        .child(capsule_label),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.text_muted)
                        .hover(|s| s.text_color(t.danger))
                        .child("· 恢复直连"),
                )
                .on_mouse_down(MouseButton::Left, cx.listener(move |ws, _, _, cx| {
                    ws.restore_cli_takeover(cli, cx);
                }))
        } else if is_taken_over && !gw_running {
            div()
                .id(gpui::SharedString::from(format!("gw-capsule-{cli_str}")))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(16.0))
                .bg(t.warning.opacity(0.12))
                .border_1()
                .border_color(t.warning.opacity(0.35))
                .hover(|s| s.bg(t.warning.opacity(0.2)))
                .child(
                    div()
                        .w(px(7.0))
                        .h(px(7.0))
                        .rounded(px(4.0))
                        .bg(t.warning),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.warning)
                        .child("网关已停止 (点击启动)"),
                )
                .on_mouse_down(MouseButton::Left, cx.listener(move |ws, _, _, cx| {
                    ws.start_gateway_server(cx);
                }))
        } else {
            div()
                .id(gpui::SharedString::from(format!("gw-capsule-{cli_str}")))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(16.0))
                .bg(t.card_bg)
                .border_1()
                .border_color(t.card_border)
                .hover(|s| s.bg(t.card_hover).border_color(t.card_border_hover))
                .child(
                    div()
                        .w(px(7.0))
                        .h(px(7.0))
                        .rounded(px(4.0))
                        .bg(t.text_muted),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.text_secondary)
                        .child("官方直连 (点击网关接管)"),
                )
                .on_mouse_down(MouseButton::Left, cx.listener(move |ws, _, _, cx| {
                    ws.engage_cli_takeover(cli, cx);
                }))
        };

        actions = actions.child(capsule);

        if cli == aitoolplus_core::gateway::GatewayCliKey::Codex && is_taken_over && gw_running {
            let next_mode = if is_aggregate {
                aitoolplus_core::gateway::GatewayProxyMode::Failover
            } else {
                aitoolplus_core::gateway::GatewayProxyMode::Aggregate
            };
            let next_label = if is_aggregate { "切为故障转移" } else { "切为聚合模式" };

            actions = actions.child(
                div()
                    .id(gpui::SharedString::from(format!("gw-mode-toggle-{cli_str}")))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(16.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.card_border)
                    .hover(|s| s.bg(t.card_hover).border_color(t.card_border_hover))
                    .child(
                        crate::icons::svg_icon(crate::icons::LAYOUT_GRID_SVG, px(12.0), t.text_muted)
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(t.text_secondary)
                            .child(next_label)
                    )
                    .on_mouse_down(MouseButton::Left, cx.listener(move |ws, _, _, cx| {
                        ws.switch_gateway_cli_mode(cli, next_mode, cx);
                    }))
            );
        }
    }

    actions = actions
        .child(button_with_icon_l(
            "prov-test-all",
            crate::icons::REFRESH_SVG,
            i.t("tool_providers.test_all"),
            ButtonVariant::Secondary,
            &t,
            cx,
            move |ws, _, _, cx| batch_test_providers(tool, ws, cx),
        ))
        .child(button_with_icon_l(
            "prov-add",
            crate::icons::PLUS_SVG,
            add_label,
            ButtonVariant::Primary,
            &t,
            cx,
            move |ws, _, window, cx| {
                super::provider_dialog::open_provider_dialog(None, tool, ws, cx);
                if let Some(dlg) = &ws.ui.provider_dialog {
                    dlg.name.update(cx, |name, cx| {
                        name.focus_handle.focus(window, cx);
                        name.start_blink(cx);
                    });
                }
            },
        ));

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(t.text_secondary)
                .child(format!(
                    "{} {}",
                    providers.len(),
                    i.t("tool_providers.providers_configured")
                )),
        )
        .child(actions);

    let mut section = div().flex().flex_col().gap(px(12.0)).child(header);

    if providers.is_empty() {
        section = section.child(crate::components::empty_state_svg(
            &t,
            crate::icons::PACKAGE_SVG,
            i.t("tool_providers.no_providers_yet"),
            i.t("tool_providers.click_add_provider_to"),
        ));
    } else {
        let mut list = div().flex().flex_col().gap(px(10.0));
        let total = providers.len();
        for (index, provider) in providers.iter().enumerate() {
            // Drop indicator line BEFORE this card (when dragging UP towards index)
            if let Some(crate::pages::DragReorderState::Provider { tool: dt, from_index, hover_index: Some(h_idx) }) = ws.ui.drag_reorder {
                if dt == tool && h_idx == index && from_index > index {
                    list = list.child(crate::pages::render_drop_indicator_line(&t));
                }
            }
            list = list.child(provider_row(tool, provider, index, total, ws, cx));
            // Drop indicator line AFTER this card (when dragging DOWN towards index)
            if let Some(crate::pages::DragReorderState::Provider { tool: dt, from_index, hover_index: Some(h_idx) }) = ws.ui.drag_reorder {
                if dt == tool && h_idx == index && from_index < index {
                    list = list.child(crate::pages::render_drop_indicator_line(&t));
                }
            }
        }
        if let Some(crate::pages::DragReorderState::Provider { tool: dt, hover_index: Some(h_idx), .. }) = ws.ui.drag_reorder {
            if dt == tool && h_idx >= total {
                list = list.child(crate::pages::render_drop_indicator_line(&t));
            }
        }

        if let Some(crate::pages::DragReorderState::Provider { tool: dt, .. }) = ws.ui.drag_reorder {
            if dt == tool {
                list = list.child(
                    div()
                        .h(px(28.0))
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .border_1()
                        .border_dashed()
                        .border_color(t.accent.opacity(0.3))
                        .bg(t.accent.opacity(0.04))
                        .text_xs()
                        .text_color(t.accent)
                        .child("移至末尾")
                        .on_mouse_move(cx.listener(move |ws, _, _, cx| {
                            if let Some(crate::pages::DragReorderState::Provider { tool: t, from_index, hover_index }) = ws.ui.drag_reorder {
                                if t == tool && hover_index != Some(total) {
                                    ws.ui.drag_reorder = Some(crate::pages::DragReorderState::Provider {
                                        tool,
                                        from_index,
                                        hover_index: Some(total),
                                    });
                                    cx.notify();
                                }
                            }
                        }))
                        .on_mouse_up(MouseButton::Left, cx.listener(move |ws, _, _, cx| {
                            if let Some(crate::pages::DragReorderState::Provider { tool: t, from_index, .. }) = ws.ui.drag_reorder.take() {
                                if t == tool {
                                    ws.reorder_provider(tool, from_index, total, cx);
                                }
                                cx.notify();
                            }
                        }))
                );
            }
        }
        section = section.child(list);
    }

    section.into_any_element()
}

pub(super) fn card_icon_btn(
    id: impl Into<gpui::ElementId>,
    icon_svg: &'static [u8],
    tooltip: impl Into<gpui::SharedString>,
    is_danger: bool,
    t: &crate::theme::Theme,
    cx: &mut Context<Workspace>,

    on_click: impl Fn(&mut Workspace, &gpui::ClickEvent, &mut gpui::Window, &mut Context<Workspace>) + 'static,
) -> gpui::AnyElement {
    crate::components::icon_button_svg(id, icon_svg, tooltip, is_danger, t, cx, on_click)
}

pub(super) fn extract_provider_subtitle(tool: ToolId, p: &ProviderRecord, _i: &crate::i18n::I18n) -> String {
    // 1. 优先显示 备注
    if let Some(ref n) = p.notes {
        let trimmed = n.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    // 2. 其次显示 官网链接
    if let Some(ref w) = p.website_url {
        let trimmed = w.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if p.category == "official" || aitoolplus_core::providers::is_official_provider(tool, &p.id) {
        let official_url = match tool {
            ToolId::ClaudeCode => "https://www.anthropic.com/claude-code",
            ToolId::Codex => "https://chatgpt.com",
            ToolId::Grok => "https://x.ai",
            ToolId::Kimi => "https://kimi.moonshot.cn",
            ToolId::OpenCode => "https://opencode.ai",
            ToolId::OpenClaw => "https://openclaw.ai",
            ToolId::Pi => "https://pi.ai",
            ToolId::Mcode => "https://www.minimaxi.com",
            ToolId::ClaudeDesktop => "https://claude.ai/download",
            ToolId::Hermes => "https://hermes.ai",
            ToolId::Dsh => "https://dsh.ai",
            ToolId::Agents => "",
        };
        if !official_url.is_empty() {
            return official_url.to_string();
        }
    }

    // 3. 最后显示 接口地址
    let (endpoint_url, _) = p.resolve_credentials(tool);
    if !endpoint_url.is_empty() {
        return endpoint_url;
    }

    String::new()
}

pub(super) fn provider_row(
    tool: ToolId,
    p: &ProviderRecord,
    index: usize,
    _total: usize,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let pid = p.id.clone();
    let pid2 = p.id.clone();
    let pid4 = p.id.clone();
    let pid_models = p.id.clone();
    let pid_test = p.id.clone();

    let card_cli_key = match tool {
        ToolId::ClaudeCode => Some(aitoolplus_core::gateway::GatewayCliKey::Claude),
        ToolId::Codex => Some(aitoolplus_core::gateway::GatewayCliKey::Codex),
        _ => None,
    };
    let card_manifest = card_cli_key
        .and_then(|cli| aitoolplus_core::gateway::CliProxyManifest::read(&ws.paths, cli));
    let is_gateway_taken_over = card_manifest.as_ref().map(|m| m.enabled).unwrap_or(false);
    let is_gateway_aggregate = card_manifest.as_ref().map(|m| m.mode == aitoolplus_core::gateway::GatewayProxyMode::Aggregate).unwrap_or(false);

    let avatar_spec = crate::icons::provider_avatar_spec(tool, &p.name, &p.category, &t);
    let subtitle = extract_provider_subtitle(tool, p, &i);

    let test_badge = ws.ui.provider_test_results.get(&p.id).map(|result| {
        let pid = p.id.clone();
        if result.ok {
            let msg = if result.models_count > 0 {
                format!("测试连通成功 ({}ms, 可用模型: {})", result.latency_ms, result.models_count)
            } else {
                format!("测试连通成功 ({}ms)", result.latency_ms)
            };
            div()
                .id(gpui::SharedString::from(format!("provider-test-ok-{pid}")))
                .flex()
                .items_center()
                .gap(px(5.0))
                .px(px(7.0))
                .py(px(2.0))
                .rounded(px(6.0))
                .bg(t.row_hover)
                .border_1()
                .border_color(t.card_border)
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_secondary)
                .child(div().size(px(6.0)).flex_none().rounded_full().bg(t.success))
                .child(format!("{}ms", result.latency_ms))
                .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(msg.clone())).into())
                .into_any_element()
        } else {
            let err_msg = if result.message.trim().is_empty() {
                "连通测试失败，请检查网络或 API密钥".to_string()
            } else {
                format!("测试失败: {}", result.message)
            };
            let parsed = crate::components::parse_generic_error(&err_msg);
            crate::components::error_badge_tooltip(
                format!("provider-test-fail-{pid}"),
                i.t("tool_providers.failed"),
                parsed.detail,
                &t,
            )
        }
    });

    let is_official =
        p.category == "official" || aitoolplus_core::providers::is_official_provider(tool, &p.id);

    let rank_num = index + 1;
    let is_this_being_dragged = matches!(
        ws.ui.drag_reorder,
        Some(crate::pages::DragReorderState::Provider { tool: dt, from_index, .. }) if dt == tool && from_index == index
    );

    let drag_handle = div()
        .id(gpui::SharedString::from(format!("drag-handle-{}", p.id)))
        .flex()
        .items_center()
        .gap(px(5.0))
        .px(px(7.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .bg(if is_this_being_dragged {
            t.accent_subtle
        } else {
            t.row_hover
        })
        .border_1()
        .border_color(if is_this_being_dragged { t.accent.opacity(0.4) } else { t.card_border })
        .cursor_grab()
        .hover(|s| s.bg(t.row_selected).border_color(t.card_border_hover))
        .active(|s| s.cursor_grabbing())
        .on_mouse_down(MouseButton::Left, cx.listener(move |ws, _, _, cx| {
            ws.ui.drag_reorder = Some(crate::pages::DragReorderState::Provider {
                tool,
                from_index: index,
                hover_index: Some(index),
            });
            cx.notify();
        }))
        .tooltip(move |_win, cx| {
            cx.new(|_| Tooltip::new(format!("第 {} 顺位 · 拖拽调整顺序", rank_num))).into()
        })
        .child(
            gpui::svg()
                .data(crate::icons::GRIP_VERTICAL_SVG)
                .size(px(13.0))
                .text_color(if is_this_being_dragged { t.accent } else { t.text_muted }),
        )
        .child(
            div()
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(if is_this_being_dragged { t.accent } else { t.text_secondary })
                .child(format!("#{}", rank_num)),
        );

    let is_additive = matches!(
        tool,
        ToolId::Pi
            | ToolId::OpenCode
            | ToolId::OpenClaw
            | ToolId::Mcode
            | ToolId::Hermes
            | ToolId::Dsh
    );
    let is_additive_inactive = is_additive && !p.is_applied;

    let active_bar_color = if p.is_applied {
        if is_additive {
            t.success.opacity(0.85)
        } else {
            t.accent
        }
    } else {
        crate::rgba_const(0x00000000)
    };

    let left = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .min_w(px(0.0))
        .flex_1()
        .child(
            div()
                .w(px(3.0))
                .h(px(22.0))
                .flex_none()
                .rounded_full()
                .bg(active_bar_color),
        )
        .child(drag_handle)
        .child(match avatar_spec {
            crate::icons::ProviderAvatarSpec::Svg { svg_data, bg, fg } => {
                div()
                    .size(px(38.0))
                    .flex_shrink_0()
                    .rounded(px(8.0))
                    .bg(bg)
                    .border_1()
                    .border_color(if t.is_dark { crate::rgba_const(0xffffff18) } else { t.card_border })
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(is_additive_inactive, |el| el.opacity(0.55))
                    .child(
                        gpui::svg()
                            .data(svg_data)
                            .size(px(20.0))
                            .text_color(fg)
                            .flex_none(),
                    )
            }
            crate::icons::ProviderAvatarSpec::Initials { text, .. } => {
                let font_size = if text.chars().count() > 1 { px(12.5) } else { px(15.0) };
                div()
                    .size(px(38.0))
                    .flex_shrink_0()
                    .rounded(px(8.0))
                    .bg(t.row_hover)
                    .border_1()
                    .border_color(t.card_border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(is_additive_inactive, |el| el.opacity(0.55))
                    .child(
                        div()
                            .text_size(font_size)
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(t.text_secondary)
                            .child(text),
                    )
            }
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.5))
                .min_w(px(0.0))
                .flex_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(if p.is_applied {
                                    gpui::FontWeight::SEMIBOLD
                                } else {
                                    gpui::FontWeight::MEDIUM
                                })
                                .text_color(if is_additive_inactive {
                                    t.text_secondary
                                } else {
                                    t.text_primary
                                })
                                .child(p.name.clone()),
                        )
                        .when(tool == ToolId::Codex && is_gateway_taken_over && is_gateway_aggregate, |el| {
                            let prefix = aitoolplus_core::gateway::cli_proxy::codex::sanitize_prefix(&p.name);
                            el.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.5))
                                    .rounded(px(4.0))
                                    .bg(t.row_hover)
                                    .border_1()
                                    .border_color(t.card_border)
                                    .text_size(px(11.0))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.text_secondary)
                                    .child(format!("{prefix}.*"))
                            )
                        })
                        .children(is_official.then(|| {
                            crate::components::badge(&t, i.t("tool_providers.official"), crate::components::BadgeKind::Neutral)
                        }))
                        .children(p.is_disabled.then(|| {
                            crate::components::badge(&t, i.t("tool_providers.disabled_2"), crate::components::BadgeKind::Danger)
                        }))
                        .children(p.website_url.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|web_url| {
                            let web_url_for_click = web_url.to_string();
                            div()
                                .id(gpui::SharedString::from(format!("provider-site-{}", p.id)))
                                .flex()
                                .items_center()
                                .gap(px(3.5))
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .bg(t.card_bg)
                                .border_1()
                                .border_color(t.card_border)
                                .cursor_pointer()
                                .hover(|s| s.border_color(t.card_border_hover).bg(t.card_hover))
                                .tooltip({
                                    let tip = format!("官网: {web_url_for_click}");
                                    move |_window, cx| cx.new(|_| Tooltip::new(tip.clone())).into()
                                })
                                .on_click(cx.listener(move |_ws, _ev, _w, _cx| {
                                    open_in_browser(&web_url_for_click);
                                }))
                                .child(
                                    gpui::svg()
                                        .data(crate::icons::EXTERNAL_LINK_SVG)
                                        .size(px(10.5))
                                        .text_color(t.text_muted),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(t.text_secondary)
                                        .child(i.t("tool_providers.website")),
                                )
                        })),
                )
                .children((!subtitle.is_empty()).then(|| {
                    let is_url = subtitle.starts_with("http://") || subtitle.starts_with("https://");
                    if is_url {
                        let open_url = subtitle.clone();
                        div()
                            .id(gpui::SharedString::from(format!("provider-sub-link-{}", p.id)))
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.text_color(t.accent).underline())
                            .tooltip({
                                let tip = format!("在浏览器中打开: {open_url}");
                                move |_window, cx| cx.new(|_| Tooltip::new(tip.clone())).into()
                            })
                            .on_click(cx.listener(move |_ws, _ev, _w, _cx| {
                                open_in_browser(&open_url);
                            }))
                            .child(
                                gpui::svg()
                                    .data(crate::icons::EXTERNAL_LINK_SVG)
                                    .size(px(10.5))
                                    .text_color(t.text_muted),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(t.text_muted)
                                    .hover(|s| s.text_color(t.accent))
                                    .child(subtitle),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(subtitle)
                            .into_any_element()
                    }
                })),
        );

    let mut actions = div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .flex_shrink_0();

    if let Some(tb) = test_badge {
        actions = actions.child(tb);
    }

    if is_additive {
        let pid_toggle = p.id.clone();
        let is_enabled = p.is_applied;
        actions = actions.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .when(is_enabled, |el| {
                            el.child(div().size(px(5.5)).flex_none().rounded_full().bg(t.success))
                        })
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(if is_enabled { t.text_primary } else { t.text_muted })
                                .child(if is_enabled {
                                    i.t("tool_providers.enabled")
                                } else {
                                    i.t("tool_providers.disabled")
                                }),
                        ),
                )
                .child(components::toggle(
                    gpui::SharedString::from(format!("{}-prov-toggle-{}", tool.key(), p.id)),
                    is_enabled,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        match tool {
                            ToolId::Pi => ws.set_pi_provider_enabled(&pid_toggle, !is_enabled, cx),
                            ToolId::OpenCode => ws.set_opencode_provider_enabled(&pid_toggle, !is_enabled, cx),
                            ToolId::OpenClaw => ws.set_openclaw_provider_enabled(&pid_toggle, !is_enabled, cx),
                            ToolId::Mcode => ws.set_mcode_provider_enabled(&pid_toggle, !is_enabled, cx),
                            ToolId::Hermes => ws.set_hermes_provider_enabled(&pid_toggle, !is_enabled, cx),
                            ToolId::Dsh => ws.set_dsh_provider_enabled(&pid_toggle, !is_enabled, cx),
                            _ => {}
                        }
                    },
                ))
        );
    } else if p.is_applied {
        let in_use_text = if is_gateway_taken_over {
            gpui::SharedString::from(if is_gateway_aggregate { "P0 · 聚合主控" } else { "P0 · 当前接管" })
        } else {
            i.t("tool_providers.in_use")
        };
        actions = actions.child(
            div()
                .px(px(12.0))
                .py(px(5.0))
                .rounded(px(16.0))
                .bg(t.accent_subtle)
                .border_1()
                .border_color(t.accent.opacity(0.28))
                .text_size(px(12.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(t.accent)
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(
                    gpui::svg()
                        .data(crate::icons::CHECK_SVG)
                        .size(px(11.5))
                        .text_color(t.accent)
                        .flex_none(),
                )
                .child(in_use_text),
        );
    } else {
        let (apply_text, is_p0_action) = if is_gateway_taken_over {
            (gpui::SharedString::from("设为 P0"), true)
        } else {
            (i.t("tool_providers.enable"), false)
        };
        actions = actions.child(
            div()
                .id(gpui::SharedString::from(format!("prov-apply-{pid}")))
                .cursor_pointer()
                .px(px(12.0))
                .py(px(5.0))
                .rounded(px(16.0))
                .bg(t.row_hover)
                .border_1()
                .border_color(t.card_border)
                .text_size(px(12.0))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_secondary)
                .hover(|h| h.bg(t.row_selected).border_color(t.card_border_hover).text_color(t.text_primary))
                .on_click(cx.listener(move |ws, _, _, cx| {
                    if is_gateway_taken_over {
                        if let Some(cli) = card_cli_key {
                            ws.set_gateway_primary_provider(cli, &pid, cx);
                        }
                    } else {
                        ws.apply_provider(tool, &pid, cx);
                    }
                }))
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(
                    gpui::svg()
                        .data(if is_p0_action { crate::icons::ZAP_SVG } else { crate::icons::PLAY_SVG })
                        .size(px(10.5))
                        .text_color(t.text_muted)
                        .flex_none(),
                )
                .child(apply_text),
        );
    }

    actions = actions.child(card_icon_btn(
        format!("prov-edit-{pid2}"),
        crate::icons::PENCIL_SVG,
        i.t("tool_providers.edit_provider"),
        false,
        &t,
        cx,
        move |ws, _ev, window, cx| {
            super::provider_dialog::open_provider_dialog(Some(pid2.clone()), tool, ws, cx);
            if let Some(dlg) = &ws.ui.provider_dialog {
                dlg.name.update(cx, |name, cx| {
                    name.focus_handle.focus(window, cx);
                    name.start_blink(cx);
                });
            }
        },
    ));

    actions = actions.child(card_icon_btn(
        format!("prov-test-{pid_test}"),
        crate::icons::ZAP_SVG,
        i.t("tool_providers.test_connection"),
        false,
        &t,
        cx,
        move |ws, _ev, _w, cx| {
            test_single_provider_action(tool, pid_test.clone(), ws, cx);
        },
    ));

    actions = actions.child(card_icon_btn(
        format!("prov-models-{pid_models}"),
        crate::icons::BAR_CHART_SVG,
        i.t("tool_providers.fetch_models"),
        false,
        &t,
        cx,
        move |ws, _ev, _w, cx| {
            fetch_models_action(tool, pid_models.clone(), ws, cx);
        },
    ));

    if aitoolplus_core::cli_launch::command_name(tool).is_some() {
        let launch_id = p.id.clone();
        actions = actions.child(card_icon_btn(
            format!("prov-launch-{launch_id}"),
            crate::icons::TERMINAL_SVG,
            i.t("tool_providers.launch_cli"),
            false,
            &t,
            cx,
            move |ws, _ev, _w, cx| {
                if !ws
                    .store
                    .store()
                    .tool(tool)
                    .providers
                    .iter()
                    .any(|provider| provider.id == launch_id && provider.is_applied)
                {
                    match tool {
                        ToolId::Pi => ws.set_pi_provider_enabled(&launch_id, true, cx),
                        ToolId::OpenCode => ws.set_opencode_provider_enabled(&launch_id, true, cx),
                        ToolId::OpenClaw => ws.set_openclaw_provider_enabled(&launch_id, true, cx),
                        ToolId::Mcode => ws.set_mcode_provider_enabled(&launch_id, true, cx),
                        ToolId::Hermes => ws.set_hermes_provider_enabled(&launch_id, true, cx),
                        ToolId::Dsh => ws.set_dsh_provider_enabled(&launch_id, true, cx),
                        _ => ws.apply_provider(tool, &launch_id, cx),
                    }
                }
                match aitoolplus_core::cli_launch::launch(
                    &ws.paths,
                    tool,
                    None,
                    ws.settings.claude_cli_launch_full_access,
                ) {
                    Ok(_) => ws
                        .ui
                        .toast(ws.i18n.t("tool_providers.cli_launched").to_string(), false),
                    Err(error) => ws.ui.toast(error, true),
                }
                cx.notify();
            },
        ));
    }

    if !is_official {
        actions = actions.child(card_icon_btn(
            format!("prov-del-{pid4}"),
            crate::icons::TRASH_SVG,
            i.t("tool_providers.delete_provider"),
            true,
            &t,
            cx,
            move |ws, _ev, _w, cx| {
                ws.ui.confirm = Some(crate::pages::ConfirmState {
                    title: ws.i18n.t("tool_providers.delete_provider").to_string(),
                    message: ws
                        .i18n
                        .t("tool_providers.delete_this_provider")
                        .to_string(),
                    action: crate::pages::ConfirmAction::DeleteProvider {
                        tool,
                        id: pid4.clone(),
                    },
                });
                cx.notify();
            },
        ));
    }

    let border_color = if p.is_applied && !is_additive {
        t.accent.opacity(if t.is_dark { 0.45 } else { 0.38 })
    } else if p.is_applied && is_additive {
        t.card_border_hover
    } else {
        t.card_border
    };
    let bg_color = if is_additive_inactive {
        if t.is_dark {
            t.card_bg.opacity(0.55)
        } else {
            t.bg
        }
    } else {
        t.card_bg
    };
    let hover_bg = t.card_hover;
    let hover_border = if p.is_applied && !is_additive {
        t.accent.opacity(if t.is_dark { 0.6 } else { 0.5 })
    } else {
        t.card_border_hover
    };

    div()
        .id(gpui::SharedString::from(format!("provider-card-{}", p.id)))
        .flex()
        .items_center()
        .justify_between()
        .w_full()
        .min_w(px(0.0))
        .gap(px(14.0))
        .px(px(18.0))
        .py(px(14.0))
        .rounded(px(12.0))
        .bg(if is_this_being_dragged {
            bg_color.opacity(0.55)
        } else {
            bg_color
        })
        .border_1()
        .border_color(if is_this_being_dragged {
            t.accent
        } else {
            border_color
        })
        .when(p.is_applied && !is_additive, |el| el.shadow_sm())
        .when(!is_additive_inactive && !(p.is_applied && !is_additive), |el| el.shadow_xs())
        .when(is_this_being_dragged, |el| el.opacity(0.65))
        .on_mouse_move(cx.listener(move |ws, _, _, cx| {
            if let Some(crate::pages::DragReorderState::Provider { tool: dt, from_index, hover_index }) = ws.ui.drag_reorder {
                if dt == tool && hover_index != Some(index) {
                    ws.ui.drag_reorder = Some(crate::pages::DragReorderState::Provider {
                        tool,
                        from_index,
                        hover_index: Some(index),
                    });
                    cx.notify();
                }
            }
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(move |ws, _, _, cx| {
            if let Some(crate::pages::DragReorderState::Provider { tool: dt, from_index, hover_index }) = ws.ui.drag_reorder.take() {
                if dt == tool {
                    let to = hover_index.unwrap_or(index);
                    if from_index != to {
                        ws.reorder_provider(tool, from_index, to, cx);
                    }
                }
                cx.notify();
            }
        }))
        .hover(move |h| {
            h.bg(hover_bg).border_color(hover_border)
        })
        .child(left)
        .child(actions)
        .into_any_element()
}

#[allow(dead_code)]
pub(super) fn import_providers(tool: ToolId, _ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let dialog = rfd::AsyncFileDialog::new().add_filter("JSON", &["json"]);
    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        if let Some(file) = dialog.pick_file().await {
            let path = file.path().to_path_buf();
            let result = std::fs::read_to_string(&path);
            let _ =
                weak.update(cx, |ws, cx| {
                    match result {
                        Ok(json) => {
                            let mut imported = 0;
                            let mut error = None;
                            let _ = ws.store.update(|store| {
                                match aitoolplus_core::providers::import_json(
                                    &mut store.tool_mut(tool).providers,
                                    &json,
                                ) {
                                    Ok(count) => imported = count,
                                    Err(message) => error = Some(message),
                                }
                            });
                            if let Some(error) = error {
                                ws.ui.toast(error, true);
                            } else {
                                ws.persist_store();
                                ws.ui.toast(
                                    ws.i18n
                                        .raw(
                                            &format!("已导入 {imported} 条供应商"),
                                            &format!("imported {imported} providers"),
                                        )
                                        .to_string(),
                                    false,
                                );
                            }
                        }
                        Err(error) => ws.ui.toast(format!("import failed: {error}"), true),
                    }
                    cx.notify();
                });
        }
    })
    .detach();
}

#[allow(dead_code)]
pub(super) fn export_providers(tool: ToolId, ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let providers = ws.tool_providers(tool);
    let json = aitoolplus_core::providers::export(&providers);
    if let Some(dir) = ws.paths.app_data.to_str() {
        let path = format!("{dir}/providers-{}.json", tool.key());
        match std::fs::write(&path, &json) {
            Ok(()) => {
                let i = ws.i18n;
                let msg = i
                    .raw(&format!("已导出到 {path}"), &format!("exported to {path}"))
                    .to_string();
                ws.ui.toast(msg, false);
            }
            Err(e) => {
                let msg = format!("export failed: {e}");
                ws.ui.toast(msg, true);
            }
        }
    }
    cx.notify();
}

// ---------------------------------------------------------------------------
// Common config tab
// ---------------------------------------------------------------------------

#[allow(dead_code)]
pub(super) fn test_single_provider_action(
    tool: ToolId,
    provider_id: String,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) {
    let settings = ws
        .store
        .store()
        .tool(tool)
        .providers
        .iter()
        .find(|p| p.id == provider_id)
        .map(|p| p.settings())
        .unwrap_or_default();

    let pid = provider_id.clone();
    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        let result = cx
            .background_spawn(async move {
                aitoolplus_core::api_hub::test_connectivity(&settings)
            })
            .await;
        let _ = weak.update(cx, |ws, cx| {
            let msg = if result.ok {
                format!("连接成功 ({}ms)", result.latency_ms)
            } else {
                format!("连接失败: {}", result.message)
            };
            ws.ui.toast(msg, !result.ok);
            ws.ui.provider_test_results.insert(pid, result);
            cx.notify();
        });
    })
    .detach();
}

/// Fetch this provider's live model list (API Hub) and toast the result.
pub(super) fn batch_test_providers(tool: ToolId, ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let providers: Vec<(String, Value)> = ws
        .store
        .store()
        .tool(tool)
        .providers
        .into_iter()
        .filter(|provider| !provider.is_disabled)
        .map(|provider| {
            let settings = provider.settings();
            (provider.id, settings)
        })
        .collect();
    if providers.is_empty() {
        ws.ui.toast(
            ws.i18n
                .t("tool_providers.no_providers_to_test")
                .to_string(),
            true,
        );
        cx.notify();
        return;
    }
    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        let results = cx
            .background_spawn(async move {
                providers
                    .into_iter()
                    .map(|(id, settings)| {
                        (id, aitoolplus_core::api_hub::test_connectivity(&settings))
                    })
                    .collect::<Vec<_>>()
            })
            .await;
        let _ = weak.update(cx, |ws, cx| {
            let passed = results.iter().filter(|(_, result)| result.ok).count();
            let total = results.len();
            for (id, result) in results {
                ws.ui.provider_test_results.insert(id, result);
            }
            ws.ui.toast(
                ws.i18n
                    .raw(
                        &format!("测试完成：{passed}/{total} 通过"),
                        &format!("test complete: {passed}/{total} passed"),
                    )
                    .to_string(),
                passed != total,
            );
            cx.notify();
        });
    })
    .detach();
}

pub(super) fn fetch_models_action(
    tool: ToolId,
    provider_id: String,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) {
    let provider = ws
        .store
        .store()
        .tool(tool)
        .providers
        .iter()
        .find(|p| p.id == provider_id)
        .cloned();
    let settings = provider.as_ref().map(|p| p.settings()).unwrap_or_default();
    let api_format = provider
        .as_ref()
        .and_then(|p| p.parsed_meta().api_format)
        .or_else(|| {
            match tool {
                ToolId::Pi | ToolId::Mcode | ToolId::OpenClaw | ToolId::Dsh => {
                    settings.get("api").and_then(Value::as_str).map(|fmt| {
                        match fmt {
                            "anyrouter-claude" | "anthropic-messages" => "anthropic".to_string(),
                            "anyrouter-codex" | "openai-responses" => "openai_responses".to_string(),
                            "openai-completions" => "openai".to_string(),
                            "google-generative-ai" => "gemini".to_string(),
                            other => other.to_string(),
                        }
                    })
                }
                ToolId::Hermes => {
                    settings.get("api_mode").and_then(Value::as_str).map(|mode| {
                        match mode {
                            "anthropic_messages" => "anthropic".to_string(),
                            "codex_responses" => "openai_responses".to_string(),
                            _ => "openai".to_string(),
                        }
                    })
                }
                ToolId::Codex => {
                    let toml_str = settings.get("config").or_else(|| settings.get("toml")).and_then(Value::as_str);
                    if let Some(t) = toml_str {
                        if t.contains("wire_api = \"anthropic\"") {
                            Some("anthropic".to_string())
                        } else {
                            Some("openai_responses".to_string())
                        }
                    } else {
                        Some("openai_responses".to_string())
                    }
                }
                ToolId::ClaudeCode | ToolId::ClaudeDesktop => Some("anthropic".to_string()),
                ToolId::OpenCode => {
                    let npm = settings
                        .get("npm")
                        .and_then(Value::as_str)
                        .unwrap_or("@ai-sdk/openai-compatible");
                    Some(match npm {
                        "@ai-sdk/anthropic" => "anthropic".to_string(),
                        "@ai-sdk/google" => "gemini".to_string(),
                        "@ai-sdk/openai" => "openai_responses".to_string(),
                        _ => "openai".to_string(),
                    })
                }
                _ => None,
            }
        });
    let custom_headers = provider.as_ref().and_then(|p| {
        let meta = p.parsed_meta();
        let mut map = std::collections::BTreeMap::new();
        if let Some(list) = meta.custom_headers {
            for item in list {
                let k = item.name.trim();
                let v = item.value.trim();
                if !k.is_empty() && !v.is_empty() {
                    map.insert(k.to_string(), v.to_string());
                }
            }
        }
        if let Some(ua) = meta.custom_user_agent {
            let ua = ua.trim();
            if !ua.is_empty() {
                map.insert("User-Agent".to_string(), ua.to_string());
            }
        }
        (!map.is_empty()).then_some(map)
    });

    let Some((base_url, api_key)) = aitoolplus_core::api_hub::provider_endpoint(&settings) else {
        let msg = ws
            .i18n
            .t("tool_providers.provider_config_lacks_baseurl")
            .to_string();
        ws.ui.toast(msg, true);
        cx.notify();
        return;
    };

    let weak = cx.entity().downgrade();
    cx.spawn(async move |this, cx| {
        let result = cx
            .background_spawn(async move {
                aitoolplus_core::api_hub::fetch_models_advanced(
                    &base_url,
                    &api_key,
                    api_format.as_deref(),
                    custom_headers.as_ref(),
                    None,
                )
            })
            .await;
        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            let i = ws.i18n;
            match result {
                Ok(res) => {
                    ws.ui.provider_test_results.insert(
                        provider_id.clone(),
                        aitoolplus_core::api_hub::ConnectivityResult {
                            ok: true,
                            latency_ms: 0,
                            status: Some(200),
                            message: "ok".into(),
                            models_count: res.models.len(),
                        },
                    );
                    let names: Vec<String> = res.models.iter().map(|m| m.id.clone()).collect();
                    let shown: String =
                        names.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
                    let suffix = if names.len() > 8 { " …" } else { "" };
                    let msg = i
                        .raw(
                            &format!("获取到 {} 个模型：{shown}{suffix}", res.models.len()),
                            &format!("fetched {} models: {shown}{suffix}", res.models.len()),
                        )
                        .to_string();
                    ws.ui.toast(msg, false);
                }
                Err(e) => {
                    let msg = match e {
                        aitoolplus_core::api_hub::ModelsFetchError::Auth => i
                            .t("tool_providers.auth_failed_401_403")
                            .to_string(),
                        aitoolplus_core::api_hub::ModelsFetchError::Network(d) => {
                            format!("network error: {d}")
                        }
                        aitoolplus_core::api_hub::ModelsFetchError::Parse(d) => {
                            format!("parse error: {d}")
                        }
                        aitoolplus_core::api_hub::ModelsFetchError::Unsupported(d) => {
                            format!("unsupported: {d}")
                        }
                    };
                    ws.ui.provider_test_results.insert(
                        provider_id.clone(),
                        aitoolplus_core::api_hub::ConnectivityResult {
                            ok: false,
                            latency_ms: 0,
                            status: None,
                            message: msg.clone(),
                            models_count: 0,
                        },
                    );
                    ws.ui.toast(msg, true);
                }
            }
            let _ = this;
            cx.notify();
        });
    })
    .detach();
}

// ---------------------------------------------------------------------------
// OpenCode companion add-ons
// ---------------------------------------------------------------------------

