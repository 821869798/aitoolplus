//! Local Proxy Gateway page matching GPUI layout:
//! - Flat bottom-bordered header with status dot pill + Master Gateway & Failover Apple toggles
//! - Icon segmented tabs (概览与接管 | 故障转移队列 | 请求审计 | 网关设置)
//! - Overview: 4 three-line KPI cards + CLI takeover rows with Apple toggle switches & Codex Failover/Aggregate
//! - Failover: resolves real provider names/URLs from store + `设为 P0` quick button
//! - Requests: toolbar + 8-column bordered table + structured Request Detail modal
//! - Settings: Apple `settings_card` with hairline-divided instant-save Apple toggles

use aitoolplus_core::ToolId;
use aitoolplus_core::gateway::{
    GatewayCliKey, GatewayCliTakeoverStatus, GatewayProxyMode, GatewayRequestLogSummary,
};
use nsh_base::{button, theme};
use nsh_core::prelude::*;

use crate::store::{AppStore, GatewayTab};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

pub fn render_gateway_page(app: AppStore) -> View {
    view().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
        scroll().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
            view()
                .w_full()
                .min_w(px(0.0))
                .p(px(24.0))
                .gap(px(16.0))
                .child(flat_header(app))
                .child(tabs_bar(app))
                .child(dynamic(move || {
                    let tab = app.gw_tab.get();
                    untracked(|| match tab {
                        GatewayTab::Overview => overview_tab(app),
                        GatewayTab::Failover => failover_tab(app),
                        GatewayTab::Requests => requests_tab(app),
                        GatewayTab::Settings => settings_tab(app),
                    })
                })),
        ),
    )
}

fn flat_header(app: AppStore) -> View {
    view()
        .w_full()
        .pb(px(16.0))
        .border_b_1()
        .border_color(move || theme().border)
        .child(dynamic(move || {
            let status = app.gw_status.get();
            let settings = app.gw_settings.get();
            let busy = app.gw_busy.get();
            let running = status.as_ref().is_some_and(|s| s.running);
            let addr = status
                .as_ref()
                .map(|s| format!("{}:{}", s.host, s.port))
                .unwrap_or_else(|| format!("{}:{}", settings.host, settings.port));
            let failover_on = settings.failover_enabled;

            untracked(|| {
                view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(240.0))
                            .gap(px(4.0))
                            .child(
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(12.0))
                                    .child(ui::status_dot_badge(
                                        if running {
                                            app.raw(&format!("运行中（{addr}）"), &format!("Running ({addr})"))
                                        } else {
                                            app.raw("已停止", "Stopped")
                                        },
                                        if running { ut::success } else { || theme().muted_foreground },
                                    ))
                                    .child(
                                        text(move || {
                                            app.raw(
                                                "统一接管本地 CLI 流量，支持故障自动转移、多站聚合与请求审计",
                                                "Unified local CLI proxy supporting failover, model aggregation, and audit logs",
                                            )
                                        })
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_size(px(12.0))
                                        .text_color(move || theme().muted_foreground)
                                        .number_of_lines(2),
                                    ),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(8.0))
                            .child(ui::app_button_icon(
                                icons::REFRESH_SVG,
                                move || app.raw("刷新", "Refresh"),
                                ButtonVariant::Secondary,
                                ButtonSize::Md,
                                move || app.refresh_gateway_state(),
                            ))
                            .child(running.then(|| {
                                view()
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .rounded(px(8.0))
                                    .bg(ut::accent_subtle)
                                    .border_1()
                                    .border_color(move || theme().border)
                                    .child(
                                        text(move || app.raw("故障转移", "Failover"))
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::NORMAL)
                                            .text_color(ut::accent_text),
                                    )
                                    .child(ui::app_switch_sm(
                                        move || failover_on,
                                        "Toggle automatic failover",
                                        move |v| {
                                            let mut next = app.gw_settings.get_untracked();
                                            next.failover_enabled = v;
                                            app.save_gateway_settings(next);
                                        },
                                    ))
                            }))
                            // Master Gateway toggle control
                            .child(
                                view()
                                    .test_id("gw-toggle")
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .rounded(px(8.0))
                                    .bg(if running { ut::success_subtle } else { ut::row_hover })
                                    .border_1()
                                    .border_color(move || theme().border)
                                    .child(
                                        text(if running {
                                            app.raw("网关运行中", "Gateway ON")
                                        } else if busy {
                                            app.raw("启动中…", "Starting…")
                                        } else {
                                            app.raw("网关已关闭", "Gateway OFF")
                                        })
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(move || if running { ut::success() } else { theme().foreground }),
                                    )
                                    .child(
                                        ui::app_switch_sm(
                                            move || running,
                                            "Toggle local gateway",
                                            move |want_on| {
                                                if want_on {
                                                    app.start_gateway();
                                                } else {
                                                    app.stop_gateway();
                                                }
                                            },
                                        )
                                        .disabled(busy),
                                    ),
                            ),
                    )
            })
        }))
}

fn tabs_bar(app: AppStore) -> impl IntoElement {
    let items = vec![
        (GatewayTab::Overview, Some(icons::LAYOUT_GRID_SVG), app.raw("概览与接管", "Overview"), false),
        (GatewayTab::Failover, Some(icons::REPEAT_SVG), app.raw("故障转移队列", "Failover"), false),
        (GatewayTab::Requests, Some(icons::ACTIVITY_SVG), app.raw("请求审计", "Requests"), false),
        (GatewayTab::Settings, Some(icons::SETTINGS_SVG), app.raw("网关设置", "Settings"), false),
    ];
    ui::segmented_tabs_icons(
        "gw",
        items,
        move || app.gw_tab.get(),
        move |t| app.gw_tab.set(t),
    )
}

fn overview_tab(app: AppStore) -> View {
    view()
        .w_full()
        .gap(px(16.0))
        .child(dynamic(move || {
            let s = app.gw_status.get().unwrap_or_default();
            let cfg = app.gw_settings.get();
            let running = s.running;
            let addr = if running {
                format!("{}:{}", s.host, s.port)
            } else {
                format!("{}:{}", cfg.host, cfg.port)
            };
            let uptime = if running {
                format!("{}m {}s", s.uptime_seconds / 60, s.uptime_seconds % 60)
            } else {
                "—".into()
            };
            let outcome_sub = if !running {
                app.raw("网关未启动", "Gateway stopped")
            } else if cfg.failover_enabled {
                app.raw("故障转移已开启", "Failover enabled")
            } else {
                app.raw("直连主供应商", "Direct primary")
            };

            let kpi = |label: SharedString, val: SharedString, sub: SharedString, mono_sub: bool| {
                let mut sub_t = text(sub)
                    .text_size(px(11.0))
                    .text_color(move || theme().muted_foreground)
                    .number_of_lines(1);
                if mono_sub {
                    sub_t = sub_t.font_family(ui::mono_font_family());
                }
                ui::card()
                    .flex_1()
                    .min_w(px(180.0))
                    .p(px(16.0))
                    .gap(px(4.0))
                    .child(text(label).text_size(px(12.0)).text_color(move || theme().muted_foreground))
                    .child(
                        text(val)
                            .font_family(ui::mono_font_family())
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground)
                            .number_of_lines(1),
                    )
                    .child(sub_t)
            };
            untracked(|| {
                view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(12.0))
                    .child(kpi(app.raw("运行时间", "Uptime"), SharedString::from(uptime), SharedString::from(addr), true))
                    .child(kpi(app.raw("请求总数", "Total Requests"), SharedString::from(format!("{}", s.total_requests)), app.raw("本地环回代理", "Loopback proxy"), false))
                    .child(kpi(app.raw("成功 / 失败", "OK / Failed"), SharedString::from(format!("{} / {}", s.success_requests, s.failed_requests)), outcome_sub, false))
            })
        }))
        .child(dynamic(move || {
            let running = app.gw_status.get().is_some_and(|s| s.running);
            let busy = app.gw_busy.get();
            let takeovers = app.gw_takeovers.get();
            untracked(|| {
                let mut rows = Vec::new();
                for t in takeovers {
                    rows.push(takeover_row(app, t, running, busy));
                }
                let mut col = view().w_full().gap(px(10.0));
                if !running {
                    col = col.child(ui::callout_banner(
                        BadgeTone::Warning,
                        icons::ALERT_SVG,
                        move || {
                            app.raw(
                                "网关已停止 · 请先打开右上角网关开关再启用 CLI 接管",
                                "Gateway is stopped · Turn on the gateway switch above to engage CLI takeover",
                            )
                        },
                    ));
                }
                col.child(ui::settings_card(
                    app.raw("CLI 接管管理", "CLI Takeover"),
                    Some(app.raw("将 CLI 工具请求路由至本地网关，随时可切换回官方直连", "Route CLI requests through the local gateway or restore direct mode anytime")),
                    rows,
                ))
            })
        }))
}

fn takeover_row(app: AppStore, status: GatewayCliTakeoverStatus, gw_running: bool, gw_busy: bool) -> View {
    let cli = status.cli_key;
    let enabled = status.enabled;
    let mode = status.mode;
    let subtitle = if let Some(ref p) = status.primary_provider_name {
        app.raw(&format!("当前主供应商：{p}"), &format!("Primary provider: {p}")).to_string()
    } else if enabled {
        app.raw(&format!("接管模式：{}", mode.as_str()), &format!("Mode: {}", mode.as_str())).to_string()
    } else {
        app.raw("直连上游配置", "Direct upstream config").to_string()
    };

    let row = view()
        .w_full()
        .min_h(px(54.0))
        .px(px(16.0))
        .py(px(12.0))
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.0))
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
                        .child(
                            text(cli.display_name())
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(ui::status_dot_badge(
                            if enabled && gw_running {
                                app.raw("已接管", "Active")
                            } else if enabled {
                                app.raw("已暂停", "Paused")
                            } else {
                                app.raw("直连", "Direct")
                            },
                            if enabled && gw_running {
                                ut::success
                            } else if enabled {
                                ut::warning
                            } else {
                                || theme().muted_foreground
                            },
                        )),
                )
                .child(
                    text(subtitle)
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground)
                        .number_of_lines(1),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_shrink_0()
                .items_center()
                .gap(px(10.0))
                .child((cli == GatewayCliKey::Codex && enabled && gw_running).then(|| {
                    ui::segmented_tabs(
                        "gw-codex-mode",
                        vec![
                            (GatewayProxyMode::Failover, app.raw("容灾", "Failover")),
                            (GatewayProxyMode::Aggregate, app.raw("聚合", "Aggregate")),
                        ],
                        move || mode,
                        move |next| app.switch_gateway_cli_mode(cli, next),
                    )
                }))
                .child(
                    ui::app_switch(
                        move || enabled,
                        format!("Toggle takeover for {}", cli.display_name()),
                        move |want_on| {
                            if gw_busy || !gw_running {
                                app.show_toast(
                                    app.raw("请先开启本地网关再切换接管", "Start the local gateway first"),
                                    true,
                                );
                                return;
                            }
                            if want_on {
                                app.engage_cli_takeover(cli);
                            } else {
                                app.restore_cli_takeover(cli);
                            }
                        },
                    )
                    .disabled(!gw_running || gw_busy),
                ),
        );
    row
}

fn failover_tab(app: AppStore) -> View {
    view()
        .w_full()
        .gap(px(14.0))
        .child(when(
            move || !app.gw_settings.with(|s| s.failover_enabled),
            move || {
                ui::callout_banner(
                    BadgeTone::Warning,
                    icons::ALERT_SVG,
                    move || {
                        app.raw(
                            "自动故障转移当前已关闭，仅使用 P0 主渠道",
                            "Automatic failover is OFF; only P0 primary will be used",
                        )
                    },
                )
            },
        ))
        .child(failover_cli_card(app, GatewayCliKey::Claude, ToolId::ClaudeCode))
        .child(failover_cli_card(app, GatewayCliKey::Codex, ToolId::Codex))
}

fn failover_cli_card(app: AppStore, cli: GatewayCliKey, tool: ToolId) -> View {
    let key = cli.as_str().to_owned();
    ui::card()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(app.raw(
                        &format!("{} 故障转移队列", cli.display_name()),
                        &format!("{} Failover Queue", cli.display_name()),
                    ))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
                )
                .child(
                    text(move || app.raw("拖拽调整优先级", "Drag to reorder"))
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(dynamic(move || {
            let fo_on = app.gw_settings.with(|s| s.failover_enabled);
            let saved_order = app
                .gw_settings
                .with(|s| s.failover_priorities.get(&key).cloned().unwrap_or_default());
            let active_primary = app.gw_takeovers.with(|list| {
                list.iter()
                    .find(|t| t.cli_key == cli && t.enabled)
                    .and_then(|t| t.primary_provider_id.clone())
            });
            let provs = app.tool_providers(tool);
            let mut active_provs: Vec<_> = provs.iter().filter(|p| !p.is_disabled).collect();
            active_provs.sort_by_key(|p| p.sort_index);

            let mut list: Vec<String> = Vec::with_capacity(active_provs.len());
            if let Some(ref pid) = active_primary
                && active_provs.iter().any(|p| &p.id == pid)
            {
                list.push(pid.clone());
            }
            for id in &saved_order {
                if !list.contains(id) && active_provs.iter().any(|p| &p.id == id) {
                    list.push(id.clone());
                }
            }
            for p in &active_provs {
                if !list.contains(&p.id) {
                    list.push(p.id.clone());
                }
            }

            if list.is_empty() {
                return untracked(|| {
                    ui::empty_state(
                        icons::REPEAT_SVG,
                        move || app.raw("暂无故障转移队列", "No failover entries"),
                        move || app.raw("请在供应商页面配置或启用网关接管", "Configure providers or enable gateway takeover"),
                    )
                });
            }
            let len = list.len();
            untracked(|| {
                let mut rows: Vec<View> = Vec::with_capacity(len);
                for (idx, prov_id) in list.into_iter().enumerate() {
                    let resolved = provs.iter().find(|p| p.id == prov_id);
                    let display_name = resolved
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| prov_id.clone());
                    let url_str = resolved
                        .map(|p| p.resolve_credentials(tool).0)
                        .unwrap_or_default();
                    let is_primary = idx == 0;

                    rows.push(
                        view()
                            .test_id(&format!("gw-failover-row-{}-{prov_id}", cli.as_str()))
                            .w_full()
                            .px(px(12.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .bg(move || theme().sidebar)
                            .border_1()
                            .border_color(move || theme().border)
                            .style_when(!is_primary && !fo_on, |s| s.opacity(0.62))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(ui::badge(
                                        if is_primary { format!("P0（{}）", app.raw("主", "Main")) } else { format!("P{idx}") },
                                        if is_primary { BadgeTone::Accent } else { BadgeTone::Neutral },
                                    ))
                                    .child(
                                        text(display_name)
                                            .flex_shrink_0()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::NORMAL)
                                            .text_color(move || theme().foreground)
                                            .number_of_lines(1),
                                    )
                                    .child((!url_str.is_empty()).then(|| {
                                        text(url_str)
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .font_family(ui::mono_font_family())
                                            .text_size(px(11.0))
                                            .text_color(move || theme().muted_foreground)
                                            .number_of_lines(1)
                                    })),
                            )
                            .child(
                                (!is_primary).then(|| {
                                    let pid_p0 = prov_id.clone();
                                    ui::app_button_icon(
                                        icons::CHECK_SVG,
                                        move || app.raw("设为 P0", "Make P0"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Sm,
                                        move || app.set_gateway_primary_provider(cli, &pid_p0),
                                    )
                                }),
                            ),
                    );
                }
                ui::drag_reorder_list(rows, 8.0, 44.0, len > 1, move |from, to| {
                    app.reorder_failover_item(cli, from, to);
                })
            })
        }))
}

fn requests_tab(app: AppStore) -> View {
    view()
        .w_full()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || {
                        let n = app.gw_requests.with(Vec::len);
                        app.raw(&format!("实时审计日志（{n} 条）"), &format!("Audit Logs ({n})"))
                    })
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            ui::app_button_icon(
                                icons::TRASH_SVG,
                                move || app.raw("清空日志", "Clear Logs"),
                                ButtonVariant::Danger,
                                ButtonSize::Md,
                                move || app.clear_gateway_request_logs(),
                            )
                            .disabled(move || app.gw_requests.with(Vec::is_empty)),
                        )
                        .child(ui::app_button_icon(
                            icons::REFRESH_SVG,
                            move || app.raw("刷新日志", "Refresh"),
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || app.refresh_gateway_state(),
                        )),
                ),
        )
        .child(dynamic(move || {
            let reqs: Vec<GatewayRequestLogSummary> = app.gw_requests.get();
            if reqs.is_empty() {
                return untracked(|| {
                    ui::empty_state(
                        icons::SERVER_SVG,
                        move || app.raw("暂无网关请求日志", "No gateway request logs"),
                        move || app.raw("启动网关并产生流量后将在此显示", "Start the gateway and send traffic to inspect logs"),
                    )
                });
            }
            untracked(|| {
                let header = view()
                    .w_full()
                    .h(px(36.0))
                    .px(px(12.0))
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::table_th(move || app.raw("时间", "Time"), Some(88.0), false))
                    .child(ui::table_th("CLI", Some(76.0), false))
                    .child(ui::table_th(move || app.raw("供应商", "Provider"), Some(96.0), false))
                    .child(ui::table_th(move || app.raw("模型", "Model"), None, false))
                    .child(ui::table_th(move || app.raw("状态", "Status"), Some(56.0), false))
                    .child(ui::table_th(move || app.raw("耗时", "Latency"), Some(64.0), true))
                    .child(ui::table_th("Tokens", Some(60.0), true))
                    .child(ui::table_th(move || app.raw("操作", "Action"), Some(56.0), true));

                let rows: Vec<View> = reqs.into_iter().map(|r| request_table_row(app, r)).collect();
                ui::table_card(header, rows)
            })
        }))
}

fn request_table_row(app: AppStore, r: GatewayRequestLogSummary) -> View {
    let status_tone = if r.status_code >= 400 {
        BadgeTone::Danger
    } else if r.status_code >= 200 {
        BadgeTone::Success
    } else {
        BadgeTone::Neutral
    };
    let cli_label = GatewayCliKey::from_str(&r.cli_key)
        .map(|k| k.display_name().to_owned())
        .unwrap_or_else(|| r.cli_key.clone());
    let ts = chrono::DateTime::from_timestamp(r.timestamp, 0)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%m-%d %H:%M").to_string())
        .unwrap_or_default();
    let req_id = r.id.clone();

    view()
        .w_full()
        .min_h(px(40.0))
        .px(px(12.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .transition()
        .duration(150.0)
        .ease_out()
        .hover(|s| s.bg(ut::row_hover))
        .child(ui::table_td(
            text(ts)
                .font_family(ui::mono_font_family())
                .text_size(px(11.0))
                .text_color(move || theme().muted_foreground)
                .number_of_lines(1),
            Some(88.0),
            false,
        ))
        .child(ui::table_td(
            text(cli_label)
                .text_size(px(12.0))
                .text_color(move || theme().secondary)
                .number_of_lines(1),
            Some(76.0),
            false,
        ))
        .child(ui::table_td(
            text(r.provider_name).text_size(px(12.0)).text_color(move || theme().foreground).number_of_lines(1),
            Some(96.0),
            false,
        ))
        .child(ui::table_td(
            text(r.model).min_w(px(72.0)).text_size(px(12.0)).text_color(move || theme().secondary).number_of_lines(1),
            None,
            false,
        ))
        .child(ui::table_td(ui::badge(format!("{}", r.status_code), status_tone), Some(56.0), false))
        .child(ui::table_td(
            text(format!("{} ms", r.duration_ms))
                .font_family(ui::mono_font_family())
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
            Some(64.0),
            true,
        ))
        .child(ui::table_td(
            text(format!("{}", r.total_tokens))
                .font_family(ui::mono_font_family())
                .text_size(px(12.0))
                .text_color(move || theme().secondary),
            Some(60.0),
            true,
        ))
        .child(ui::table_td(
            button()
                .on_press(move || app.open_gateway_request_detail(req_id.clone()))
                .h(px(24.0))
                .px(px(6.0))
                .rounded(px(5.0))
                .flex_row()
                .items_center()
                .cursor(Cursor::Pointer)
                .transition()
                .duration(150.0)
                .ease_out()
                .hover(|s| s.bg(ut::accent_subtle))
                .active(|s| s.scale(0.96))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(
                    text(move || app.raw("查看详情", "Inspect"))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(ut::accent_text),
                ),
            Some(58.0),
            true,
        ))
}

fn settings_tab(app: AppStore) -> View {
    let settings = app.gw_settings.get_untracked();
    let port_draft = signal(format!("{}", settings.port));
    let retry_draft = signal(settings.retryable_status_codes.clone());
    let save_port = move || {
        let raw = port_draft.get_untracked();
        match raw.trim().parse::<u16>() {
            Ok(p) if p >= 1024 => {
                port_draft.set(format!("{p}"));
                let mut next = app.gw_settings.get_untracked();
                next.port = p;
                let was_running = app.gw_status.with_untracked(|s| s.as_ref().is_some_and(|st| st.running));
                app.save_gateway_settings(next);
                if was_running {
                    app.show_toast(
                        app.raw(
                            "监听端口已保存，重启网关后生效",
                            "Listen port saved; restart gateway to apply",
                        ),
                        false,
                    );
                }
            }
            _ => {
                app.show_toast(
                    app.raw(
                        "监听端口无效，请输入 1024–65535 之间的整数",
                        "Invalid port; enter a number between 1024 and 65535",
                    ),
                    true,
                );
            }
        }
    };
    let save_retryable = move || {
        let raw = retry_draft.get_untracked();
        match aitoolplus_core::gateway::retryable_status::normalize_retryable_status_codes(&raw) {
            Ok(normalized) => {
                retry_draft.set(normalized.clone());
                let mut next = app.gw_settings.get_untracked();
                next.retryable_status_codes = normalized;
                app.save_gateway_settings(next);
            }
            Err(e) => {
                app.show_toast(
                    app.raw(
                        &format!("可重试状态码格式无效：{e}"),
                        &format!("Invalid retryable status codes: {e}"),
                    ),
                    true,
                );
            }
        }
    };
    ui::settings_card(
        app.raw("网关网络与启动设置", "Gateway Network & Audit Settings"),
        Some(app.raw("所有开关变更即时保存生效", "All toggle changes save immediately")),
        vec![
            ui::settings_row(
                app.raw("监听端口", "Listen Port"),
                move || {
                    let (host, port) = app.gw_settings.with(|s| (s.host.clone(), s.port));
                    app.raw(&format!("本地地址 {host}:{port}（重启网关后生效）"), &format!("Local endpoint {host}:{port} (restart to apply)"))
                },
                view()
                    .flex_row()
                    .flex_wrap()
                    .justify_end()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        ui::app_input(
                            move || port_draft.get(),
                            "15721",
                            move |v| port_draft.set(v.to_owned()),
                        )
                        .w(px(96.0))
                        .on_submit(move |_: &str| save_port())
                        .test_id("gw-port-input"),
                    )
                    .child(
                        ui::app_button(
                            move || app.raw("保存", "Save"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || save_port(),
                        )
                        .test_id("gw-port-save"),
                    ),
            ),
            ui::settings_row(
                app.raw("端口冲突自动顺延", "Auto-select available port"),
                app.raw("默认端口被占用时自动递增查找可用端口", "Automatically pick the next free port when occupied"),
                ui::app_switch(
                    move || app.gw_settings.with(|d| d.port_auto_select),
                    "Auto select port",
                    move |v| {
                        let mut next = app.gw_settings.get_untracked();
                        next.port_auto_select = v;
                        app.save_gateway_settings(next);
                    },
                ),
            ),
            ui::settings_row(
                app.raw("启用自动故障转移", "Enable automatic failover"),
                app.raw("P0 请求失败后自动按队列顺延重试备用渠道", "Automatically retry backup providers when P0 fails"),
                ui::app_switch(
                    move || app.gw_settings.with(|d| d.failover_enabled),
                    "Enable automatic failover",
                    move |v| {
                        let mut next = app.gw_settings.get_untracked();
                        next.failover_enabled = v;
                        app.save_gateway_settings(next);
                    },
                ),
            ),
            ui::settings_row(
                app.raw("可重试状态码", "Retryable Status Codes"),
                app.raw(
                    "逗号分隔或区间（400-599），点击保存或回车生效",
                    "Comma-separated codes or ranges (400-599)",
                ),
                view()
                    .flex_row()
                    .flex_wrap()
                    .justify_end()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        ui::app_input(
                            move || retry_draft.get(),
                            "400-404,408,429,500-599",
                            move |v| retry_draft.set(v.to_owned()),
                        )
                        .w(px(176.0))
                        .on_submit(move |_: &str| save_retryable())
                        .test_id("gw-retryable-status-input"),
                    )
                    .child(
                        ui::app_button(
                            move || app.raw("保存", "Save"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || save_retryable(),
                        )
                        .test_id("gw-retryable-status-save"),
                    )
                    .child(
                        ui::app_button(
                            move || app.raw("恢复默认", "Reset"),
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || {
                                let def = aitoolplus_core::gateway::retryable_status::default_retryable_status_codes_compact();
                                retry_draft.set(def.clone());
                                let mut next = app.gw_settings.get_untracked();
                                next.retryable_status_codes = def;
                                app.save_gateway_settings(next);
                            },
                        )
                        .test_id("gw-retryable-status-reset"),
                    ),
            ),
            ui::settings_row(
                app.raw("记录请求日志", "Record request logs"),
                app.raw("写入网关请求摘要与延迟数据供审计查看", "Write summary and latency metadata for audit logs"),
                ui::app_switch(
                    move || app.gw_settings.with(|d| d.request_log_enabled),
                    "Record request logs",
                    move |v| {
                        let mut next = app.gw_settings.get_untracked();
                        next.request_log_enabled = v;
                        app.save_gateway_settings(next);
                    },
                ),
            ),
            ui::settings_row(
                app.raw("记录完整请求/响应体", "Record full request bodies"),
                app.raw("保留 JSON 请求与响应体便于排障（占用更多磁盘）", "Save full JSON bodies for debugging (uses more disk)"),
                ui::app_switch(
                    move || app.gw_settings.with(|d| d.request_log_body_enabled),
                    "Record request bodies",
                    move |v| {
                        let mut next = app.gw_settings.get_untracked();
                        next.request_log_body_enabled = v;
                        app.save_gateway_settings(next);
                    },
                ),
            ),
        ],
    )
}

pub fn gateway_modals_overlay(app: AppStore) -> impl IntoElement {
    fn safe_json_fence(raw: &str) -> String {
        let pretty = serde_json::from_str::<serde_json::Value>(raw)
            .ok()
            .and_then(|v| serde_json::to_string_pretty(&v).ok())
            .unwrap_or_else(|| raw.to_owned());
        ui::safe_code_fence("json", &pretty, 16 * 1024).0
    }

    when(
        move || app.gw_selected_request.with(Option::is_some),
        move || {
            let detail = app.gw_selected_request.get_untracked().unwrap_or_default();
            let s = detail.summary.clone();
            let req_raw = detail.inbound_body.clone().unwrap_or_else(|| "—".into());
            let resp_raw = detail
                .client_response_body
                .clone()
                .or(detail.upstream_response_body.clone())
                .unwrap_or_else(|| "—".into());
            let req_copy = req_raw.clone();
            let resp_copy = resp_raw.clone();
            let req_md = safe_json_fence(&req_raw);
            let resp_md = safe_json_fence(&resp_raw);
            let attempts = detail.attempts.clone();

            let cli_display = GatewayCliKey::from_str(&s.cli_key)
                .map(|k| k.display_name().to_owned())
                .unwrap_or_else(|| s.cli_key.clone());
            let latency_summary = match s.first_token_ms {
                Some(ttft) => app.raw(
                    &format!("{} ms（首字 {ttft} ms）", s.duration_ms),
                    &format!("{} ms (TTFT {ttft} ms)", s.duration_ms),
                ),
                None => SharedString::from(format!("{} ms", s.duration_ms)),
            };
            let meta_pair = |label: SharedString, val: View| {
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        text(label)
                            .w(px(56.0))
                            .flex_shrink_0()
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(view().flex_1().min_w(px(0.0)).child(val))
            };
            let body = view()
                .w_full()
                .gap(px(12.0))
                .child(
                    view()
                        .w_full()
                        .p(px(12.0))
                        .gap(px(8.0))
                        .rounded(px(8.0))
                        .bg(move || theme().sidebar)
                        .border_1()
                        .border_color(move || theme().border)
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(12.0))
                                .child(meta_pair(
                                    app.raw("状态", "Status"),
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(ui::badge(
                                            format!("HTTP {}", s.status_code),
                                            if s.status_code >= 400 { BadgeTone::Danger } else { BadgeTone::Success },
                                        ))
                                        .child(s.failover.then(|| {
                                            ui::badge(app.raw("已故障转移", "Failover"), BadgeTone::Warning)
                                        })),
                                ))
                                .child(meta_pair(
                                    app.raw("耗时", "Latency"),
                                    view().child(
                                        text(latency_summary)
                                            .font_family(ui::mono_font_family())
                                            .text_size(px(12.0))
                                            .text_color(move || theme().foreground)
                                            .number_of_lines(1),
                                    ),
                                )),
                        )
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(12.0))
                                .child(meta_pair(
                                    SharedString::from("CLI"),
                                    view().child(
                                        text(cli_display)
                                            .text_size(px(12.0))
                                            .text_color(move || theme().foreground)
                                            .number_of_lines(1),
                                    ),
                                ))
                                .child(meta_pair(
                                    app.raw("供应商", "Provider"),
                                    view().child(
                                        text(if s.provider_name.is_empty() { "—".to_owned() } else { s.provider_name.clone() })
                                            .text_size(px(12.0))
                                            .text_color(move || theme().foreground)
                                            .number_of_lines(1),
                                    ),
                                )),
                        )
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(12.0))
                                .child(meta_pair(
                                    app.raw("模型", "Model"),
                                    view().child(
                                        text(if s.model.is_empty() { "—".to_owned() } else { s.model.clone() })
                                            .font_family(ui::mono_font_family())
                                            .text_size(px(12.0))
                                            .text_color(move || theme().foreground)
                                            .number_of_lines(1),
                                    ),
                                ))
                                .child(meta_pair(
                                    SharedString::from("Tokens"),
                                    view().child(
                                        text(format!("{} ({} / {})", s.total_tokens, s.input_tokens, s.output_tokens))
                                            .font_family(ui::mono_font_family())
                                            .text_size(px(12.0))
                                            .text_color(move || theme().foreground)
                                            .number_of_lines(1),
                                    ),
                                )),
                        )
                        .child(
                            text(app.raw(&format!("上游地址：{}", detail.upstream_url), &format!("Upstream: {}", detail.upstream_url)))
                                .font_family(ui::mono_font_family())
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground)
                                .number_of_lines(1),
                        ),
                )
                .child((!attempts.is_empty()).then(|| {
                    let mut list_v = view().w_full().gap(px(4.0));
                    for (idx, a) in attempts.into_iter().enumerate() {
                        let tone = if a.status_code.is_some_and(|c| c >= 400) || a.error.is_some() {
                            BadgeTone::Danger
                        } else {
                            BadgeTone::Success
                        };
                        list_v = list_v.child(
                            view()
                                .w_full()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(6.0))
                                .bg(move || theme().sidebar)
                                .border_1()
                                .border_color(move || theme().border)
                                .gap(px(2.0))
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            text(format!("#{}", idx + 1))
                                                .font_family(ui::mono_font_family())
                                                .text_size(px(11.0))
                                                .text_color(move || theme().muted_foreground),
                                        )
                                        .child(text(a.provider_name).text_size(px(12.0)).font_weight(FontWeight::NORMAL).text_color(move || theme().foreground))
                                        .child(ui::badge(
                                            a.status_code
                                                .map(|c| format!("HTTP {c}"))
                                                .unwrap_or_else(|| "ERR".into()),
                                            tone,
                                        ))
                                        .child(
                                            text(format!("{} ms", a.duration_ms))
                                                .font_family(ui::mono_font_family())
                                                .text_size(px(11.0))
                                                .text_color(move || theme().muted_foreground),
                                        ),
                                )
                                .child(a.error.map(|err| {
                                    text(err)
                                        .text_size(px(11.0))
                                        .text_color(move || theme().destructive)
                                        .number_of_lines(2)
                                })),
                        );
                    }
                    ui::field_group(
                        move || app.raw("故障转移链路", "Failover Trace"),
                        list_v,
                    )
                }))
                .child(ui::field_group(
                    move || app.raw("请求体", "Request Body"),
                    view()
                        .w_full()
                        .gap(px(8.0))
                        .child(
                            view().flex_row().justify_end().child(ui::app_compact_action_pill(
                                icons::COPY_SVG,
                                move || app.raw("复制请求体", "Copy Request"),
                                false,
                                move || {
                                    let c = req_copy.clone();
                                    app.spawn_app(async move {
                                        let _ = nsh_core::prelude::set_clipboard_text(c).await;
                                    });
                                    app.show_toast(app.raw("已复制请求体", "Request body copied"), false);
                                },
                            )),
                        )
                        .child(
                            view()
                                .w_full()
                                .min_w(px(0.0))
                                .p(px(12.0))
                                .rounded(px(8.0))
                                .bg(move || theme().background)
                                .border_1()
                                .border_color(move || theme().border)
                                .overflow_hidden()
                                .child(ui::app_markdown_view(Some(SharedString::from(req_md)))),
                        ),
                ))
                .child(ui::field_group(
                    move || app.raw("响应体", "Response Body"),
                    view()
                        .w_full()
                        .gap(px(8.0))
                        .child(
                            view().flex_row().justify_end().child(ui::app_compact_action_pill(
                                icons::COPY_SVG,
                                move || app.raw("复制响应体", "Copy Response"),
                                false,
                                move || {
                                    let c = resp_copy.clone();
                                    app.spawn_app(async move {
                                        let _ = nsh_core::prelude::set_clipboard_text(c).await;
                                    });
                                    app.show_toast(app.raw("已复制响应体", "Response body copied"), false);
                                },
                            )),
                        )
                        .child(
                            view()
                                .w_full()
                                .min_w(px(0.0))
                                .p(px(12.0))
                                .rounded(px(8.0))
                                .bg(move || theme().background)
                                .border_1()
                                .border_color(move || theme().border)
                                .overflow_hidden()
                                .child(ui::app_markdown_view(Some(SharedString::from(resp_md)))),
                        ),
                ));

            ui::modal_dialog(
                "gw-request-detail-dialog",
                move || app.raw(&format!("请求详情 {}", detail.id), &format!("Request {}", detail.id)),
                760.0,
                640.0,
                move || app.gw_selected_request.set(None),
                body,
                ui::app_button(
                    move || app.raw("关闭", "Close"),
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || app.gw_selected_request.set(None),
                ),
            )
        },
    )
}
