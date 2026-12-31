//! Providers tab matching GPUI workbench layout:
//! - Additive tools (Pi, OpenCode, OpenClaw, Mcode, Hermes, Dsh) use Apple toggle switches
//! - Exclusive tools (ClaudeCode, Codex, etc.) use rounded-16px status/apply pills
//! - Inline Gateway takeover capsule for ClaudeCode & Codex
//! - 3px active vertical indicator bar, #rank grip handle, 38px brand avatar, Pi/OpenCode/OpenClaw model cards

use aitoolplus_core::ToolId;
use aitoolplus_core::gateway::{GatewayCliKey, GatewayProxyMode};
use aitoolplus_core::pi_pages::{KNOWN_CACHE_WARMING, KNOWN_THINKING_LEVELS, KNOWN_TRANSPORTS};
use aitoolplus_core::providers::{self, ProviderRecord};
use nsh_base::{SelectItem, button, theme};
use nsh_core::prelude::*;

use crate::store::AppStore;
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

use super::is_additive_tool;

pub fn providers_section(app: AppStore, tool: ToolId) -> View {
    let disabled_collapsed = signal(false);
    let mut col = view().w_full().min_w(px(0.0)).gap(px(10.0));

    if tool == ToolId::Pi {
        col = col.child(pi_model_settings_card(app));
    }
    if tool == ToolId::OpenCode {
        col = col.child(opencode_model_settings_card(app));
    }
    if tool == ToolId::OpenClaw {
        col = col.child(openclaw_model_settings_card(app));
    }

    // Header actions row (GPUI layout: count left, inline gateway capsule / Hermes toggle / Test All / Add right)
    col = col.child(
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
                        text(move || {
                            let count = app.tool_providers(tool).len();
                            app.raw(
                                &format!("已配置 {count} 个供应商"),
                                &format!("{count} providers configured"),
                            )
                        })
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground)
                        .number_of_lines(1),
                    )
                    .child(when(
                        move || !is_additive_tool(tool) && app.tool_providers(tool).len() > 1,
                        move || {
                            text(move || app.raw("· 拖拽可排序", "· Drag to reorder"))
                                .text_size(px(11.5))
                                .text_color(move || theme().muted_foreground)
                                .number_of_lines(1)
                        },
                    )),
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(8.0))
                    .child(matches!(tool, ToolId::ClaudeCode | ToolId::Codex).then(|| {
                        gateway_capsule_pill(app, tool)
                    }))
                    .child((tool == ToolId::Hermes).then(|| {
                        let mem_rev = signal(0u32);
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                text(move || app.raw("记忆", "Memory"))
                                    .text_size(px(12.0))
                                    .text_color(move || theme().secondary),
                            )
                            .child(ui::app_switch(
                                move || {
                                    let _ = mem_rev.get();
                                    let h = aitoolplus_core::HermesRuntimePaths::from_paths(&app.paths());
                                    aitoolplus_core::hermes::memory_enabled(&h).unwrap_or(false)
                                },
                                "Hermes Memory",
                                move |next| {
                                    let h = aitoolplus_core::HermesRuntimePaths::from_paths(&app.paths());
                                    match aitoolplus_core::hermes::set_memory_enabled(&h, next) {
                                        Ok(()) => {
                                            mem_rev.update(|v| *v += 1);
                                            let msg = if next {
                                                app.raw("已开启 Hermes 记忆", "Hermes memory enabled")
                                            } else {
                                                app.raw("已关闭 Hermes 记忆", "Hermes memory disabled")
                                            };
                                            app.show_toast(msg, false);
                                        }
                                        Err(e) => app.show_toast(e, true),
                                    }
                                },
                            ))
                    }))
                    .child(
                        ui::app_button_icon_loading(
                            icons::GAUGE_SVG,
                            move || {
                                if app.provider_testing.get() {
                                    app.raw("测试中…", "Testing…")
                                } else {
                                    app.tr("tool_providers.test_all")
                                }
                            },
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || app.provider_testing.get(),
                            move || app.test_all_providers(tool),
                        )
                        .test_id("prov-test-all"),
                    )
                    .child(
                        ui::app_button_icon(
                            icons::PLUS_SVG,
                            move || app.tr("tool_providers.add_provider"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || app.open_new_provider(tool),
                        )
                        .test_id("prov-add"),
                    ),
            ),
    );

    // Provider card list (reactively subscribed to Gateway takeover status!)
    col = col.child(dynamic(move || {
        let list = app.tool_providers(tool);
        let _gw_st = app.gw_status.get();
        let gw_takeovers = app.gw_takeovers.get();
        let total = list.len();
        if list.is_empty() {
            return untracked(|| {
                ui::empty_state(
                    icons::SERVER_SVG,
                    move || app.raw("暂无供应商配置", "No providers yet"),
                    move || {
                        app.raw(
                            "点击右上角“新增供应商”创建你的第一个配置",
                            "Click Add Provider to create your first configuration",
                        )
                    },
                )
            });
        }
        if !is_additive_tool(tool) {
            let cards: Vec<View> = list
                .into_iter()
                .map(|rec| {
                    let takeovers_ref = gw_takeovers.clone();
                    untracked(|| provider_card(app, tool, rec, &takeovers_ref))
                })
                .collect();
            return ui::drag_reorder_list(cards, 6.0, 56.0, total > 1, move |from, to| {
                app.reorder_provider(tool, from, to);
            });
        }

        let (enabled, disabled): (Vec<ProviderRecord>, Vec<ProviderRecord>) =
            list.into_iter().partition(|rec| rec.is_applied);
        let en_count = enabled.len();
        let dis_count = disabled.len();

        let enabled_body = if enabled.is_empty() {
            view()
                .w_full()
                .rounded(px(10.0))
                .bg(move || theme().card)
                .border_1()
                .border_color(move || theme().border)
                .px(px(14.0))
                .py(px(14.0))
                .child(
                    text(move || {
                        app.raw(
                            "暂无已启用的供应商，开启下方开关即可启用",
                            "No enabled providers yet. Turn on a switch below to enable one.",
                        )
                    })
                    .text_size(px(12.5))
                    .text_color(move || theme().muted_foreground),
                )
        } else {
            let enabled_ids: Vec<String> = enabled.iter().map(|r| r.id.clone()).collect();
            let drag_enabled = enabled_ids.len() > 1;
            let enabled_ids_sig = signal(enabled_ids);
            let enabled_cards: Vec<View> = enabled
                .into_iter()
                .map(|rec| {
                    let takeovers_ref = gw_takeovers.clone();
                    untracked(|| provider_card(app, tool, rec, &takeovers_ref))
                })
                .collect();
            ui::drag_reorder_list(enabled_cards, 6.0, 56.0, drag_enabled, move |from, to| {
                enabled_ids_sig.with_untracked(|ids| {
                    app.reorder_provider_subset(tool, ids, from, to);
                });
            })
        };

        let enabled_section = view()
            .test_id("providers-enabled-section")
            .w_full()
            .min_w(px(0.0))
            .gap(px(5.0))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(4.0))
                    .child(
                        text(move || {
                            app.raw(
                                &format!("已启用 · {en_count}"),
                                &format!("Enabled · {en_count}"),
                            )
                        })
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().muted_foreground)
                        .number_of_lines(1),
                    )
                    .child((en_count > 1).then(|| {
                        text(move || app.raw("拖动调整顺序", "Drag to reorder"))
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground)
                            .number_of_lines(1)
                    })),
            )
            .child(enabled_body);

        let disabled_section = (!disabled.is_empty()).then(|| {
            let disabled_for_expand = disabled;
            let takeovers_for_expand = gw_takeovers;
            view()
                .test_id("providers-disabled-section")
                .w_full()
                .min_w(px(0.0))
                .gap(px(5.0))
                .child(
                    view().flex_row().items_center().child(
                        button()
                            .test_id("providers-disabled-toggle")
                            .accessibility_label(move || {
                                app.raw(
                                    &format!("未启用 · {dis_count}"),
                                    &format!("Disabled · {dis_count}"),
                                )
                            })
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .px(px(4.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .cursor(Cursor::Pointer)
                            .hover(|s| s.bg(ut::row_hover))
                            .active(|s| s.bg(ut::row_selected))
                            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                            .on_press(move || disabled_collapsed.update(|v| *v = !*v))
                            .child(
                                when(
                                    move || disabled_collapsed.get(),
                                    || icons::icon(icons::CHEVRON_RIGHT_SVG, 12.0, || theme().muted_foreground),
                                )
                                .otherwise(|| {
                                    icons::icon(icons::CHEVRON_DOWN_SVG, 12.0, || theme().muted_foreground)
                                }),
                            )
                            .child(
                                text(move || {
                                    app.raw(
                                        &format!("未启用 · {dis_count}"),
                                        &format!("Disabled · {dis_count}"),
                                    )
                                })
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().muted_foreground)
                                .number_of_lines(1),
                            ),
                    ),
                )
                .child(when(
                    move || !disabled_collapsed.get(),
                    move || {
                        let cards: Vec<View> = disabled_for_expand
                            .iter()
                            .cloned()
                            .map(|rec| {
                                let takeovers_ref = takeovers_for_expand.clone();
                                untracked(|| provider_card(app, tool, rec, &takeovers_ref))
                            })
                            .collect();
                        view()
                            .test_id("providers-disabled-list")
                            .w_full()
                            .min_w(px(0.0))
                            .gap(px(6.0))
                            .children(cards)
                    },
                ))
        });

        view()
            .w_full()
            .min_w(px(0.0))
            .gap(px(11.0))
            .child(enabled_section)
            .child(disabled_section)
    }));

    col
}

fn gateway_capsule_pill(app: AppStore, tool: ToolId) -> View {
    let cli = if tool == ToolId::ClaudeCode {
        GatewayCliKey::Claude
    } else {
        GatewayCliKey::Codex
    };
    view().child(dynamic(move || {
        let running = app.gw_status.get().is_some_and(|s| s.running);
        let takeover = app
            .gw_takeovers
            .get()
            .into_iter()
            .find(|t| t.cli_key == cli);
        let engaged = takeover.as_ref().is_some_and(|t| t.enabled);
        let mode = takeover.as_ref().map(|t| t.mode).unwrap_or(GatewayProxyMode::Failover);

        let dot_color = if engaged && running {
            ut::success
        } else if engaged && !running {
            ut::warning
        } else {
            || theme().muted_foreground
        };
        let label = if engaged && running {
            let m = if mode == GatewayProxyMode::Aggregate {
                app.raw("聚合模式", "Aggregate")
            } else {
                app.raw("故障转移", "Failover")
            };
            app.raw(&format!("网关接管（{m}）· 恢复直连"), &format!("Gateway ({m}) · Restore"))
        } else if engaged {
            app.raw("网关已停止（点击启动）", "Gateway Stopped (Start)")
        } else {
            app.raw("官方直连 · 启用网关", "Direct · Enable Gateway")
        };

        untracked(|| {
            view()
                .test_id("prov-gateway-capsule")
                .flex_row()
                .flex_shrink_0()
                .items_center()
                .gap(px(6.0))
                .child(
                    button()
                        .on_press(move || {
                            if engaged && running {
                                app.restore_cli_takeover(cli);
                            } else if engaged {
                                app.start_gateway();
                            } else {
                                app.engage_cli_takeover(cli);
                            }
                        })
                        .h(px(30.0))
                        .px(px(11.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(6.0))
                        .rounded(px(16.0))
                        .cursor(Cursor::Pointer)
                        .transition()
                        .duration(150.0)
                        .ease_out()
                        .bg(if engaged && !running {
                            ut::warning_subtle
                        } else {
                            || theme().card
                        })
                        .border_1()
                        .border_color(move || theme().border)
                        .hover(|s| s.bg(ut::card_hover).border_color(ut::card_border_hover))
                        .active(|s| s.scale(0.97))
                        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                        .child(view().size(px(7.0)).flex_shrink_0().rounded_full().bg(dot_color))
                        .child(
                            text(label)
                                .text_size(px(11.5))
                                .line_height(ui::safe_line_height(11.5))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(move || theme().foreground)
                                .number_of_lines(1),
                        ),
                )
                .child((tool == ToolId::Codex && engaged && running).then(|| {
                    let next_mode = if mode == GatewayProxyMode::Aggregate {
                        GatewayProxyMode::Failover
                    } else {
                        GatewayProxyMode::Aggregate
                    };
                    button()
                        .on_press(move || app.switch_gateway_cli_mode(cli, next_mode))
                        .h(px(30.0))
                        .px(px(10.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(4.0))
                        .rounded(px(16.0))
                        .cursor(Cursor::Pointer)
                        .transition()
                        .duration(150.0)
                        .ease_out()
                        .bg(move || theme().card)
                        .border_1()
                        .border_color(move || theme().border)
                        .hover(|s| s.bg(ut::card_hover).border_color(ut::card_border_hover))
                        .active(|s| s.scale(0.97))
                        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                        .child(icons::icon(icons::LAYOUT_GRID_SVG, 12.0, || theme().muted_foreground))
                        .child(
                            text(if mode == GatewayProxyMode::Aggregate {
                                app.raw("切为故障转移", "Failover")
                            } else {
                                app.raw("切为聚合模式", "Aggregate")
                            })
                            .text_size(px(11.5))
                            .line_height(ui::safe_line_height(11.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || theme().secondary),
                        )
                }))
        })
    }))
}

fn official_url_for_tool(tool: ToolId) -> Option<&'static str> {
    match tool {
        ToolId::ClaudeCode | ToolId::ClaudeDesktop => Some("https://console.anthropic.com"),
        ToolId::Codex => Some("https://platform.openai.com"),
        ToolId::Grok => Some("https://console.x.ai"),
        ToolId::Kimi => Some("https://platform.moonshot.cn"),
        ToolId::Mcode => Some("https://platform.minimaxi.com"),
        ToolId::Dsh => Some("https://platform.deepseek.com"),
        _ => None,
    }
}

fn provider_card(
    app: AppStore,
    tool: ToolId,
    rec: ProviderRecord,
    gw_takeovers: &[aitoolplus_core::gateway::GatewayCliTakeoverStatus],
) -> View {
    let id = rec.id.clone();
    let name = rec.name.clone();
    let category = rec.category.clone();
    let is_applied = rec.is_applied;
    let is_disabled = rec.is_disabled;
    let is_official = providers::is_official_provider(tool, &id);
    let additive = is_additive_tool(tool);
    let (base_url, _) = rec.resolve_credentials(tool);
    let model = rec.resolve_model(tool);
    let website_url = rec.website_url.clone().filter(|s| !s.trim().is_empty());

    let subtitle = if let Some(ref n) = rec.notes
        && !n.trim().is_empty()
    {
        n.clone()
    } else if let Some(ref w) = website_url {
        w.clone()
    } else if is_official
        && let Some(off) = official_url_for_tool(tool)
    {
        off.to_owned()
    } else if !base_url.trim().is_empty() && !model.trim().is_empty() {
        format!("{base_url}  ·  {model}")
    } else if !base_url.trim().is_empty() {
        base_url
    } else if !model.trim().is_empty() {
        model
    } else {
        app.raw("未配置端点", "No endpoint configured").to_string()
    };
    let subtitle_is_url =
        subtitle.starts_with("https://") || subtitle.starts_with("http://");

    let id_apply = id.clone();
    let id_edit = id.clone();
    let id_test = id.clone();
    let id_fetch = id.clone();
    let id_dup = id.clone();
    let id_toggle = id.clone();
    let id_launch = id.clone();
    let id_del = id.clone();
    let id_res = id.clone();
    let id_busy_sig = signal(id.clone());
    let name_del = name.clone();
    let active_on = is_applied;
    let is_additive_inactive = additive && !is_applied;
    let card_cli = match tool {
        ToolId::ClaudeCode => Some(GatewayCliKey::Claude),
        ToolId::Codex => Some(GatewayCliKey::Codex),
        _ => None,
    };
    let takeover_entry = card_cli.and_then(|c| gw_takeovers.iter().find(|t| t.cli_key == c));
    let gw_taken_over = takeover_entry.is_some_and(|t| t.enabled);
    let gw_aggregate = takeover_entry.is_some_and(|t| t.mode == GatewayProxyMode::Aggregate);
    let codex_prefix = if tool == ToolId::Codex && gw_taken_over && gw_aggregate {
        Some(aitoolplus_core::gateway::cli_proxy::codex::sanitize_prefix(&name))
    } else {
        None
    };

    view()
        .test_id(&format!("provider-card-{id}"))
        .w_full()
        .min_w(px(0.0))
        .px(px(12.0))
        .py(px(9.0))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .rounded(px(10.0))
        .bg(move || {
            if is_additive_inactive {
                theme().background
            } else {
                theme().card
            }
        })
        .border_1()
        .border_color(move || {
            if active_on && !additive {
                ut::accent_border()
            } else {
                theme().border
            }
        })
        .hover(|s| s.bg(ut::card_hover).border_color(ut::card_border_hover))
        .style_when(!is_additive_inactive, |s| s.shadow_xs())
        .style_when(is_disabled && !additive, |s| s.opacity(0.6))
        // Left: active vertical bar + 32px brand avatar + title/subtitle
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(9.0))
                .child(
                    view()
                        .w(px(3.0))
                        .h(px(18.0))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(move || {
                            if active_on {
                                if additive {
                                    ut::success()
                                } else {
                                    theme().primary
                                }
                            } else {
                                nsh_core::Color::TRANSPARENT.into()
                            }
                        }),
                )
                .child(icons::provider_avatar(
                    tool,
                    &name,
                    &category,
                    is_additive_inactive || (additive && is_disabled),
                ))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(1.5))
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    text(name.clone())
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || {
                                            if is_additive_inactive {
                                                theme().secondary
                                            } else {
                                                theme().foreground
                                            }
                                        })
                                        .number_of_lines(1),
                                )
                                .child(codex_prefix.map(|pfx| {
                                    ui::badge(format!("{pfx}.*"), BadgeTone::Accent)
                                }))
                                .child(is_official.then(|| {
                                    ui::badge(move || app.raw("官方", "Official"), BadgeTone::Neutral)
                                }))
                                .child(is_disabled.then(|| {
                                    ui::badge(move || app.raw("已禁用", "Disabled"), BadgeTone::Danger)
                                }))
                                .child(website_url.clone().map(|url| {
                                    let tip = url.clone();
                                    button()
                                        .tooltip(ui::app_tooltip(tip))
                                        .on_press(move || {
                                            let _ = nsh_core::prelude::open_url(&url);
                                        })
                                        .h(px(19.0))
                                        .px(px(6.0))
                                        .flex_row()
                                        .flex_shrink_0()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(3.0))
                                        .rounded(px(5.0))
                                        .cursor(Cursor::Pointer)
                                        .transition()
                                        .duration(150.0)
                                        .ease_out()
                                        .bg(ut::row_hover)
                                        .border_1()
                                        .border_color(move || theme().border)
                                        .hover(|s| s.border_color(ut::accent_border))
                                        .active(|s| s.scale(0.95))
                                        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                                        .child(icons::icon(icons::EXTERNAL_LINK_SVG, 9.5, ut::accent_text))
                                        .child(
                                            text(move || app.raw("官网", "Site"))
                                                .text_size(px(10.0))
                                                .font_weight(FontWeight::NORMAL)
                                                .text_color(ut::accent_text),
                                        )
                                })),
                        )
                        .child(if subtitle_is_url {
                            let url_open = subtitle.clone();
                            let url_tip = subtitle.clone();
                            view().child(
                                button()
                                    .tooltip(ui::app_tooltip(url_tip))
                                    .on_press(move || {
                                        let _ = nsh_core::prelude::open_url(&url_open);
                                    })
                                    .min_w(px(0.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .self_start()
                                    .cursor(Cursor::Pointer)
                                    .rounded(px(4.0))
                                    .transition()
                                    .duration(150.0)
                                    .ease_out()
                                    .hover(|s| s.opacity(0.75))
                                    .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                                    .child(icons::icon(icons::EXTERNAL_LINK_SVG, 10.5, || {
                                        theme().muted_foreground
                                    }))
                                    .child(
                                        text(subtitle)
                                            .min_w(px(0.0))
                                            .text_size(px(12.0))
                                            .text_color(move || theme().muted_foreground)
                                            .number_of_lines(1),
                                    ),
                            )
                        } else {
                            view().child(
                                text(subtitle)
                                    .text_size(px(12.0))
                                    .text_color(move || theme().muted_foreground)
                                    .number_of_lines(1),
                            )
                        }),
                ),
        )
        // Right: test badge + additive Apple toggle OR exclusive pill + action icon buttons (w/ tooltips!)
        .child(
            view()
                .flex_row()
                .flex_shrink_0()
                .items_center()
                .gap(px(4.0))
                .child(when(
                    {
                        let id_chk = id_res.clone();
                        move || app.provider_test_results.with(|m| m.contains_key(&id_chk))
                    },
                    {
                        let id_r = id_res.clone();
                        move || {
                            let res = app.provider_test_results.with(|m| m.get(&id_r).cloned());
                            match res {
                                Some(r) if r.ok => {
                                    let ms = r.latency_ms;
                                    let mc = r.models_count;
                                    let tip = if ms > 0 && mc > 0 {
                                        app.raw(
                                            &format!("测试连通成功（{ms} ms，可用模型：{mc}）"),
                                            &format!("Reachable ({ms} ms, {mc} models)"),
                                        )
                                    } else if ms > 0 {
                                        app.raw(
                                            &format!("测试连通成功（{ms} ms）"),
                                            &format!("Reachable ({ms} ms)"),
                                        )
                                    } else if mc > 0 {
                                        app.raw(
                                            &format!("已获取可用模型：{mc}"),
                                            &format!("Fetched {mc} models"),
                                        )
                                    } else {
                                        app.raw("测试连通成功", "Reachable")
                                    };
                                    let label = if ms > 0 {
                                        SharedString::from(format!("{ms} ms"))
                                    } else if mc > 0 {
                                        app.raw(&format!("{mc} 模型"), &format!("{mc} models"))
                                    } else {
                                        SharedString::from("OK")
                                    };
                                    ui::with_tooltip(ui::status_dot_badge(label, ut::success), tip)
                                }
                                Some(r) => {
                                    let err = if r.message.trim().is_empty() {
                                        app.raw("不可达", "Unreachable").to_string()
                                    } else {
                                        r.message.clone()
                                    };
                                    ui::with_tooltip(
                                        ui::badge(
                                            move || app.raw("不可达", "Unreachable"),
                                            BadgeTone::Danger,
                                        ),
                                        err,
                                    )
                                }
                                None => view(),
                            }
                        }
                    },
                ))
                .child(if additive {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .pr(px(4.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .child(is_applied.then(|| {
                                    view()
                                        .size(px(5.5))
                                        .flex_shrink_0()
                                        .rounded_full()
                                        .bg(ut::success)
                                }))
                                .child(
                                    text(if is_applied {
                                        app.raw("已启用", "Enabled")
                                    } else {
                                        app.raw("未启用", "Disabled")
                                    })
                                    .text_size(px(11.5))
                                    .line_height(ui::safe_line_height(11.5))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(move || {
                                        if is_applied {
                                            theme().foreground
                                        } else {
                                            theme().muted_foreground
                                        }
                                    }),
                                ),
                        )
                        .child(
                            ui::app_switch(
                                move || is_applied,
                                format!("Toggle provider {name}"),
                                move |next| app.set_additive_provider_enabled(tool, &id_toggle, next),
                            )
                            .test_id(&format!("prov-toggle-{id}")),
                        )
                } else {
                    let pill_label = if is_applied {
                        if gw_taken_over {
                            if gw_aggregate {
                                app.raw("P0 · 聚合主控", "P0 · Aggregate")
                            } else {
                                app.raw("P0 · 当前接管", "P0 · Primary")
                            }
                        } else {
                            app.raw("当前使用", "In Use")
                        }
                    } else if gw_taken_over {
                        app.raw("设为 P0", "Set P0")
                    } else {
                        app.raw("应用", "Apply")
                    };
                    view().child(
                        button()
                            .test_id(&format!("prov-apply-{id}"))
                            .disabled(is_applied || is_disabled)
                            .on_press(move || {
                                if gw_taken_over {
                                    if let Some(cli) = card_cli {
                                        app.set_gateway_primary_provider(cli, &id_apply);
                                    }
                                } else {
                                    app.apply_provider(tool, &id_apply);
                                }
                            })
                            .h(px(28.0))
                            .px(px(12.0))
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .gap(px(5.0))
                            .rounded(px(16.0))
                            .cursor(Cursor::Pointer)
                            .transition()
                            .duration(150.0)
                            .ease_out()
                            .bg(if is_applied {
                                ut::accent_subtle
                            } else {
                                ut::row_hover
                            })
                            .border_1()
                            .border_color(move || {
                                if is_applied {
                                    theme().primary
                                } else {
                                    theme().border
                                }
                            })
                            .hover(|s| s.opacity(0.88))
                            .active(|s| s.scale(0.96))
                            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                            .disabled_style(move |s| s.opacity(if is_disabled { 0.45 } else { 0.85 }))
                            .child(icons::icon(
                                if is_applied {
                                    icons::CHECK_SVG
                                } else if gw_taken_over {
                                    icons::CHECK_SVG
                                } else {
                                    icons::PLAY_SVG
                                },
                                12.0,
                                move || {
                                    if is_applied {
                                        ut::accent_text()
                                    } else {
                                        theme().foreground
                                    }
                                },
                            ))
                            .child(
                                text(pill_label)
                                    .text_size(px(12.0))
                                    .line_height(ui::safe_line_height(12.0))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(move || {
                                        if is_applied {
                                            ut::accent_text()
                                        } else {
                                            theme().foreground
                                        }
                                    }),
                            ),
                    )
                })
                .child(
                    ui::app_icon_button_loading(
                        icons::ACTIVITY_SVG,
                        "Test connectivity",
                        move || app.raw("测试连通性", "Test connectivity"),
                        false,
                        move || {
                            id_busy_sig.with_untracked(|pid| {
                                app.provider_testing_ids.with(|s| s.contains(pid))
                            }) || app.provider_testing.get()
                        },
                        move || app.test_single_provider(tool, id_test.clone()),
                    )
                    .test_id(&format!("prov-test-{id}")),
                )
                .child(
                    ui::app_icon_button_loading(
                        icons::DOWNLOAD_SVG,
                        "Fetch models",
                        move || app.raw("获取可用模型列表", "Fetch live models"),
                        false,
                        move || {
                            id_busy_sig.with_untracked(|pid| {
                                app.provider_fetching_ids.with(|s| s.contains(pid))
                            })
                        },
                        move || app.fetch_provider_models(tool, id_fetch.clone()),
                    )
                    .test_id(&format!("prov-models-{id}")),
                )
                .child(
                    ui::app_icon_button_tip(
                        icons::PENCIL_SVG,
                        "Edit provider",
                        move || app.raw("编辑供应商", "Edit provider"),
                        false,
                        move || app.open_edit_provider(tool, &id_edit),
                    )
                    .test_id(&format!("prov-edit-{id}")),
                )
                .child(aitoolplus_core::cli_launch::command_name(tool).map(|_| {
                    ui::app_icon_button_tip(
                        icons::TERMINAL_SVG,
                        "Launch CLI",
                        move || app.raw("启动 CLI 终端", "Launch CLI"),
                        false,
                        move || {
                            if additive && !is_applied {
                                app.set_additive_provider_enabled(tool, &id_launch, true);
                            } else if !additive && !is_applied {
                                app.apply_provider(tool, &id_launch);
                            }
                            let full = app.with_settings(|s| s.claude_cli_launch_full_access);
                            match aitoolplus_core::cli_launch::launch(&app.paths(), tool, None, full) {
                                Ok(_) => app.show_toast(app.raw("已启动 CLI 终端", "CLI launched"), false),
                                Err(e) => app.show_toast(format!("{e}"), true),
                            }
                        },
                    )
                    .disabled(is_disabled)
                }))
                .child(
                    ui::app_icon_button_tip(
                        icons::COPY_SVG,
                        "Duplicate provider",
                        move || app.raw("复制供应商", "Duplicate provider"),
                        false,
                        move || app.duplicate_provider(tool, &id_dup),
                    )
                    .test_id(&format!("prov-dup-{id}")),
                )
                .child(if !is_official {
                    view().child(
                        ui::app_icon_button_tip(
                            icons::TRASH_SVG,
                            "Delete provider",
                            move || app.raw("删除供应商", "Delete provider"),
                            true,
                            move || {
                                app.request_delete_provider(tool, id_del.clone(), name_del.clone())
                            },
                        )
                        .test_id(&format!("prov-del-{id}")),
                    )
                } else {
                    // Reserve the fixed delete slot so sibling cards' action icons stay aligned.
                    view().size(px(28.0)).flex_shrink_0()
                }),
        )
}

fn opencode_model_settings_card(app: AppStore) -> View {
    use aitoolplus_core::adapters::opencode;

    let initial = opencode::read_model_settings(&app.paths()).unwrap_or_default();
    let model = signal(initial.model);
    let small_model = signal(initial.small_model);
    let model_query = signal(String::new());
    let small_query = signal(String::new());
    effect(move || {
        let _ = app.runtime_rev.get();
        let next = opencode::read_model_settings(&app.paths()).unwrap_or_default();
        model.set(next.model);
        small_model.set(next.small_model);
    });

    let build_items = move |selected: Option<String>, query: String| -> Vec<SelectItem> {
        let _ = app.runtime_rev.get();
        let _ = app.tool_providers(ToolId::OpenCode);
        let entries = opencode::models_catalog_entries(&app.paths()).unwrap_or_default();
        let mut items: Vec<SelectItem> = entries
            .iter()
            .map(|opt| {
                SelectItem::new(opt.value.clone(), opt.display_label())
                    .group(opt.provider_name.clone())
            })
            .collect();
        if let Some(val) = selected
            && !val.trim().is_empty()
            && !entries.iter().any(|e| e.value == val)
        {
            items.push(SelectItem::new(
                val.clone(),
                opencode::format_model_display(&val, &entries),
            ));
        }
        let q = query.trim();
        if opencode::split_model_value(q).is_some()
            && !items.iter().any(|i| i.value.as_ref() == q)
        {
            items.push(SelectItem::new(
                q.to_owned(),
                opencode::format_model_display(q, &entries),
            ));
        }
        items
    };

    ui::card()
        .p(px(12.0))
        .gap(px(9.0))
        .rounded(px(10.0))
        .test_id("opencode-model-settings-card")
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
                            text(move || app.raw("OpenCode 默认模型", "OpenCode Default Models"))
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || {
                                app.raw(
                                    "写入 opencode.json 顶层 model / small_model",
                                    "Writes opencode.json model & small_model",
                                )
                            })
                            .text_size(px(11.5))
                            .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(ui::app_button(
                    move || app.raw("保存模型设置", "Save Model Settings"),
                    ButtonVariant::Primary,
                    ButtonSize::Md,
                    move || {
                        let settings = opencode::OpenCodeModelSettings {
                            model: model
                                .get_untracked()
                                .map(|s| s.trim().to_owned())
                                .filter(|s| !s.is_empty()),
                            small_model: small_model
                                .get_untracked()
                                .map(|s| s.trim().to_owned())
                                .filter(|s| !s.is_empty()),
                        };
                        match opencode::write_model_settings(&app.paths(), &settings) {
                            Ok(_) => {
                                app.runtime_rev.update(|r| *r = r.wrapping_add(1));
                                app.show_toast(
                                    app.raw("OpenCode 模型已保存", "OpenCode models saved"),
                                    false,
                                );
                            }
                            Err(e) => app.show_toast(e, true),
                        }
                    },
                )),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .gap(px(12.0))
                .child(view().flex_1().min_w(px(220.0)).child(ui::field_group(
                    move || app.raw("主模型（model）", "Primary Model (model)"),
                    ui::app_combobox(
                        move || build_items(model.get(), model_query.get()),
                        move || model.get().map(SharedString::from),
                        move || Some(app.raw("选择或搜索默认模型", "Select or search default model")),
                        move || app.raw("未找到匹配模型", "No matching models"),
                        "OpenCode primary model",
                        move |next| model.set(next.map(|s| s.to_string()).filter(|s| !s.is_empty())),
                    )
                    .on_query_change(move |q: &SharedString| model_query.set(q.to_string()))
                    .test_id("opencode-model-select"),
                )))
                .child(view().flex_1().min_w(px(220.0)).child(ui::field_group(
                    move || app.raw("轻量模型 (small_model)", "Small Model (small_model)"),
                    ui::app_combobox(
                        move || build_items(small_model.get(), small_query.get()),
                        move || small_model.get().map(SharedString::from),
                        move || Some(app.raw("选择或搜索轻量模型…", "Select or search small model…")),
                        move || app.raw("未找到匹配模型", "No matching models"),
                        "OpenCode small model",
                        move |next| {
                            small_model.set(next.map(|s| s.to_string()).filter(|s| !s.is_empty()))
                        },
                    )
                    .on_query_change(move |q: &SharedString| small_query.set(q.to_string()))
                    .test_id("opencode-small-model-select"),
                ))),
        )
}

fn openclaw_model_settings_card(app: AppStore) -> View {
    use aitoolplus_core::adapters::openclaw;

    let initial = openclaw::read_model_settings(&app.paths()).unwrap_or_default();
    let primary = signal(initial.primary);
    let primary_query = signal(String::new());
    let fallbacks = signal(initial.fallbacks.join(", "));
    effect(move || {
        let _ = app.runtime_rev.get();
        let next = openclaw::read_model_settings(&app.paths()).unwrap_or_default();
        primary.set(next.primary);
        fallbacks.set(next.fallbacks.join(", "));
    });

    let build_primary_items = move |selected: Option<String>, query: String| -> Vec<SelectItem> {
        let _ = app.runtime_rev.get();
        let store_names: std::collections::HashMap<String, String> = app
            .tool_providers(ToolId::OpenClaw)
            .into_iter()
            .filter(|p| !p.name.trim().is_empty())
            .map(|p| (openclaw::provider_key_for(&p), p.name.trim().to_owned()))
            .collect();
        let entries =
            openclaw::models_catalog_entries(&app.paths(), &store_names).unwrap_or_default();
        let mut items: Vec<SelectItem> = entries
            .iter()
            .map(|opt| {
                SelectItem::new(opt.value.clone(), opt.display_label())
                    .group(opt.provider_name.clone())
            })
            .collect();
        if let Some(val) = selected
            && !val.trim().is_empty()
            && !entries.iter().any(|e| e.value == val)
        {
            items.push(SelectItem::new(
                val.clone(),
                openclaw::format_model_display(&val, &entries),
            ));
        }
        let q = query.trim();
        if openclaw::split_model_value(q).is_some()
            && !items.iter().any(|i| i.value.as_ref() == q)
        {
            items.push(SelectItem::new(
                q.to_owned(),
                openclaw::format_model_display(q, &entries),
            ));
        }
        items
    };

    ui::card()
        .p(px(12.0))
        .gap(px(9.0))
        .rounded(px(10.0))
        .test_id("openclaw-model-settings-card")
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
                            text(move || app.raw("OpenClaw 默认模型", "OpenClaw Default Models"))
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || {
                                app.raw(
                                    "写入 openclaw.json 默认主模型与回退链",
                                    "Writes openclaw.json primary model and fallbacks",
                                )
                            })
                            .text_size(px(11.5))
                            .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(ui::app_button(
                    move || app.raw("保存模型设置", "Save Model Settings"),
                    ButtonVariant::Primary,
                    ButtonSize::Md,
                    move || {
                        let fbs: Vec<String> = fallbacks
                            .get_untracked()
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect();
                        let settings = openclaw::OpenClawModelSettings {
                            primary: primary
                                .get_untracked()
                                .map(|s| s.trim().to_owned())
                                .filter(|s| !s.is_empty()),
                            fallbacks: fbs,
                        };
                        match openclaw::write_model_settings(&app.paths(), &settings) {
                            Ok(_) => {
                                app.runtime_rev.update(|r| *r = r.wrapping_add(1));
                                app.show_toast(
                                    app.raw("OpenClaw 模型已保存", "OpenClaw models saved"),
                                    false,
                                );
                            }
                            Err(e) => app.show_toast(e, true),
                        }
                    },
                )),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .gap(px(12.0))
                .child(view().flex_1().min_w(px(220.0)).child(ui::field_group(
                    move || app.raw("主模型（primary）", "Primary Model"),
                    ui::app_combobox(
                        move || build_primary_items(primary.get(), primary_query.get()),
                        move || primary.get().map(SharedString::from),
                        move || Some(app.raw("选择或搜索默认模型", "Select or search default model")),
                        move || app.raw("未找到匹配模型", "No matching models"),
                        "OpenClaw primary model",
                        move |next| {
                            primary.set(next.map(|s| s.to_string()).filter(|s| !s.is_empty()))
                        },
                    )
                    .on_query_change(move |q: &SharedString| primary_query.set(q.to_string()))
                    .test_id("openclaw-primary-select"),
                )))
                .child(view().flex_1().min_w(px(220.0)).child(ui::field_group(
                    move || app.raw("备用模型（fallbacks，逗号分隔）", "Fallbacks (comma separated)"),
                    ui::app_input(
                        move || fallbacks.get(),
                        move || {
                            app.raw(
                                "选择或输入备用模型（逗号分隔）",
                                "provider/m2, provider/m3",
                            )
                            .to_string()
                        },
                        move |v| fallbacks.set(v.to_owned()),
                    ),
                ))),
        )
}

fn pi_model_settings_card(app: AppStore) -> View {
    let draft = signal(app.pi_model_settings.get_untracked());
    // Keep draft reactively synced whenever app.pi_model_settings reloads (e.g. toggling a Pi provider).
    effect(move || {
        draft.set(app.pi_model_settings.get());
    });
    let prov_query = signal(String::new());
    let model_query = signal(String::new());

    let provider_items = move || {
        let _ = app.runtime_rev.get();
        let _ = app.tool_providers(ToolId::Pi);
        let catalog = aitoolplus_core::pi_pages::models_catalog(&app.paths()).unwrap_or_default();
        let mut items: Vec<SelectItem> = catalog
            .keys()
            .map(|k| SelectItem::new(k.clone(), k.clone()))
            .collect();
        if let Some(sel) = draft.with(|d| d.provider_key.clone())
            && !sel.trim().is_empty()
            && !items.iter().any(|i| i.value.as_ref() == sel.as_str())
        {
            items.push(SelectItem::new(sel.clone(), sel));
        }
        let q = prov_query.get();
        let qt = q.trim();
        if !qt.is_empty() && !items.iter().any(|i| i.value.as_ref() == qt) {
            items.push(SelectItem::new(qt.to_owned(), qt.to_owned()));
        }
        items
    };

    let model_items = move || {
        let _ = app.runtime_rev.get();
        let _ = app.tool_providers(ToolId::Pi);
        let catalog = aitoolplus_core::pi_pages::models_catalog(&app.paths()).unwrap_or_default();
        let pkey = draft.with(|d| d.provider_key.clone());
        let mut items: Vec<SelectItem> = if let Some(ref k) = pkey
            && !k.trim().is_empty()
        {
            catalog
                .get(k)
                .into_iter()
                .flatten()
                .map(|m| SelectItem::new(m.clone(), m.clone()))
                .collect()
        } else {
            catalog
                .iter()
                .flat_map(|(k, ms)| {
                    ms.iter()
                        .map(move |m| SelectItem::new(m.clone(), m.clone()).group(k.clone()))
                })
                .collect()
        };
        if let Some(sel) = draft.with(|d| d.model_id.clone())
            && !sel.trim().is_empty()
            && !items.iter().any(|i| i.value.as_ref() == sel.as_str())
        {
            items.push(SelectItem::new(sel.clone(), sel));
        }
        let q = model_query.get();
        let qt = q.trim();
        if !qt.is_empty() && !items.iter().any(|i| i.value.as_ref() == qt) {
            items.push(SelectItem::new(qt.to_owned(), qt.to_owned()));
        }
        items
    };

    let thinking_items = move || {
        KNOWN_THINKING_LEVELS
            .iter()
            .map(|lvl| SelectItem::new(*lvl, *lvl))
            .collect::<Vec<_>>()
    };

    ui::card()
        .p(px(12.0))
        .gap(px(9.0))
        .rounded(px(10.0))
        .test_id("pi-model-settings-card")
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
                            text(move || app.raw("Pi 默认模型与推理参数", "Pi Default Model & Reasoning"))
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || app.raw("配置默认供应商、模型、7 档思考强度与传输协议", "Configure default provider, model, 7 thinking levels, and transport"))
                                .text_size(px(11.5))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(ui::app_button(
                    move || app.raw("保存设置", "Save Settings"),
                    ButtonVariant::Primary,
                    ButtonSize::Md,
                    move || app.save_pi_model_settings(draft.get_untracked()),
                )),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .gap(px(10.0))
                .child(view().flex_1().min_w(px(160.0)).child(ui::field_group(
                    move || app.raw("默认供应商", "Default Provider"),
                    ui::app_combobox(
                        provider_items,
                        move || {
                            draft.with(|d| {
                                d.provider_key
                                    .clone()
                                    .filter(|s| !s.is_empty())
                                    .map(SharedString::from)
                            })
                        },
                        move || Some(app.raw("选择或搜索默认供应商…", "Select or search provider…")),
                        move || app.raw("未找到匹配供应商", "No matching providers"),
                        "Pi default provider",
                        move |next| {
                            draft.update(|d| {
                                let next_key = next.map(|s| s.to_string()).filter(|s| !s.is_empty());
                                if d.provider_key != next_key {
                                    d.provider_key = next_key;
                                    d.model_id = None;
                                }
                            });
                        },
                    )
                    .on_query_change(move |q: &SharedString| prov_query.set(q.to_string()))
                    .test_id("pi-provider-select"),
                )))
                .child(view().flex_1().min_w(px(160.0)).child(ui::field_group(
                    move || app.raw("默认模型", "Default Model"),
                    ui::app_combobox(
                        model_items,
                        move || {
                            draft.with(|d| {
                                d.model_id
                                    .clone()
                                    .filter(|s| !s.is_empty())
                                    .map(SharedString::from)
                            })
                        },
                        move || Some(app.raw("选择或搜索默认模型…", "Select or search model…")),
                        move || app.raw("未找到匹配模型", "No matching models"),
                        "Pi default model",
                        move |next| {
                            let picked = next.map(|s| s.to_string()).filter(|s| !s.is_empty());
                            draft.update(|d| {
                                if d.provider_key.as_deref().is_none_or(|k| k.trim().is_empty())
                                    && let Some(ref m_id) = picked
                                    && let Ok(cat) =
                                        aitoolplus_core::pi_pages::models_catalog(&app.paths())
                                    && let Some((pk, _)) =
                                        cat.iter().find(|(_, ms)| ms.iter().any(|m| m == m_id))
                                {
                                    d.provider_key = Some(pk.clone());
                                }
                                d.model_id = picked;
                            });
                        },
                    )
                    .on_query_change(move |q: &SharedString| model_query.set(q.to_string()))
                    .test_id("pi-model-select"),
                )))
                .child(view().flex_1().min_w(px(160.0)).child(ui::field_group(
                    move || app.raw("思考等级（7 档）", "Thinking Level"),
                    ui::app_combobox(
                        thinking_items,
                        move || {
                            draft.with(|d| {
                                d.thinking_level
                                    .clone()
                                    .filter(|s| !s.is_empty())
                                    .map(SharedString::from)
                            })
                        },
                        move || Some(app.raw("选择思考等级…", "Select thinking level…")),
                        move || app.raw("未找到匹配等级", "No matching levels"),
                        "Pi thinking level",
                        move |next| {
                            draft.update(|d| {
                                d.thinking_level =
                                    next.map(|s| s.to_string()).filter(|s| !s.is_empty());
                            });
                        },
                    )
                    .test_id("pi-thinking-select"),
                ))),
        )
        // Row 2: inline pill groups for Transport & Cache Warming (GPUI parity)
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(16.0))
                .child(inline_pill_group(
                    app,
                    "pi-transport-select",
                    app.raw("传输协议", "Transport"),
                    KNOWN_TRANSPORTS,
                    move || draft.with(|d| d.transport.clone()),
                    move |val| draft.update(|d| d.transport = val),
                ))
                .child(inline_pill_group(
                    app,
                    "pi-warming-select",
                    app.raw("缓存预热", "Cache Warming"),
                    KNOWN_CACHE_WARMING,
                    move || draft.with(|d| d.cache_warming.clone()),
                    move |val| draft.update(|d| d.cache_warming = val),
                )),
        )
}

fn solid_pill_btn(
    test_id: String,
    label: impl IntoReactive<SharedString>,
    selected: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(&test_id)
        .selected(selected)
        .on_press(on_press)
        .h(px(26.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
        .bg(move || {
            if selected() {
                theme().primary
            } else {
                ut::btn_secondary()
            }
        })
        .border_1()
        .border_color(move || {
            if selected() {
                theme().primary
            } else {
                theme().border
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    ut::primary_hover()
                } else {
                    ut::btn_secondary_hover()
                }
            })
        })
        .active(move |s| {
            s.bg(move || {
                if selected() {
                    ut::primary_active()
                } else {
                    ut::btn_secondary_active()
                }
            })
        })
        .child(
            text(label)
                .text_size(px(11.5))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || {
                    if selected() {
                        theme().primary_foreground
                    } else {
                        theme().foreground
                    }
                }),
        )
}

fn inline_pill_group<const N: usize>(
    app: AppStore,
    test_id: &'static str,
    label: SharedString,
    options: [&'static str; N],
    get: impl Fn() -> Option<String> + Copy + 'static,
    set: impl Fn(Option<String>) + Copy + 'static,
) -> View {
    let mut pills = view()
        .test_id(test_id)
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(4.0));

    let is_def = move || get().is_none_or(|s| s.is_empty());
    pills = pills.child(solid_pill_btn(
        format!("{test_id}-default"),
        move || app.raw("默认", "Default"),
        is_def,
        move || set(None),
    ));
    for opt in options {
        let is_on = move || get().as_deref() == Some(opt);
        pills = pills.child(solid_pill_btn(
            format!("{test_id}-{opt}"),
            opt,
            is_on,
            move || set(Some(opt.to_owned())),
        ));
    }

    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .child(
            text(label)
                .text_size(px(11.5))
                .text_color(move || theme().secondary),
        )
        .child(pills)
}
