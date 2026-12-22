//! Usage analytics page achieving 1:1 GPUI parity:
//! - Single-row toolbar: icon-only App Selector strip (w/ tooltips & visible_tools scoping),
//!   Provider/Source filter dropdown, Model filter dropdown, Auto-Scan dot pill, Sync Sessions,
//!   Auto-Refresh interval cycle (Off/10s/30s/60s), Date Range dropdown (Today default), Secondary Refresh
//! - 2-row 4-column KPI Grid (8 cards, loading `"…"`, exact zh/en formatting, full-precision & `(i)` formula tooltips)
//! - Native `nsh_base::plot` Bar/Area chart w/ range title + legend, 3 nice Y ticks (metric floors),
//!   GPUI width-aware X-axis tick thinning (handles `..` 6m weekly buckets & cross-year `YY/MM/DD`),
//!   and interactive hover highlight + floating pointer tooltip
//! - Sub-tabs: Request Logs (9 cols w/ Source, model rewrite arrow, purple cache R/W subline, localized headers, page_size=20),
//!   Provider Stats, Model Stats, and full Model Pricing tab (models.dev auto-sync + last_sync_at,
//!   Unpriced Used Models amber banner + quick-add chips, Global Pricing Defaults per App, full uncapped rules table)

use aitoolplus_core::ToolId;
use aitoolplus_core::settings::Language;
use aitoolplus_core::usage::{
    self, AppPricingConfig, ModelPricingInfo, ModelStats, ProviderStats, RequestLogDetail,
};
use nsh_base::plot::{
    AxisPlacement, BandScale, BarCornerRadii, Curve, Scale, TickFormat, TooltipPlacement, area, bar,
    grid, line, plot, plot_axis,
};
use nsh_base::{SelectItem, button, theme};
use nsh_core::element::{RowAccessor, Rows};
use nsh_core::prelude::*;

use crate::store::{
    AppStore, ConfirmAction, ConfirmModal, UsageChartMetric, UsageChartType, UsageRangePreset,
    UsageSubTab,
};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

const USAGE_APP_CATALOG: &[(&str, &str, &str)] = &[
    ("claude", "Claude Code", icons::tool_icon(ToolId::ClaudeCode)),
    ("claude_desktop", "Claude Desktop", icons::tool_icon(ToolId::ClaudeDesktop)),
    ("codex", "Codex", icons::tool_icon(ToolId::Codex)),
    ("agy", "Antigravity", icons::GEMINI_SVG),
    ("grok", "Grok", icons::tool_icon(ToolId::Grok)),
    ("kimi", "Kimi", icons::tool_icon(ToolId::Kimi)),
    ("opencode", "OpenCode", icons::tool_icon(ToolId::OpenCode)),
    ("openclaw", "OpenClaw", icons::tool_icon(ToolId::OpenClaw)),
    ("pi", "Pi", icons::tool_icon(ToolId::Pi)),
    ("mcode", "MiniMax Code", icons::tool_icon(ToolId::Mcode)),
    ("hermes", "Hermes", icons::tool_icon(ToolId::Hermes)),
    ("dsh", "DSH", icons::tool_icon(ToolId::Dsh)),
];

fn app_meta(db_key: &str) -> (&'static str, &'static str) {
    let norm = match db_key {
        "grokbuild" => "grok",
        other => other,
    };
    USAGE_APP_CATALOG
        .iter()
        .find(|(k, _, _)| *k == norm)
        .map(|(_, label, svg)| (*label, *svg))
        .unwrap_or(("Unknown", icons::CPU_SVG))
}

fn range_label(app: AppStore, preset: UsageRangePreset) -> SharedString {
    match preset {
        UsageRangePreset::Today => app.raw("今天", "Today"),
        UsageRangePreset::Days7 => app.raw("近 7 天", "7 Days"),
        UsageRangePreset::Days30 => app.raw("近 30 天", "30 Days"),
        UsageRangePreset::Months6 => app.raw("近 6 个月", "6 Months"),
    }
}

pub fn render_usage_page(app: AppStore) -> View {
    app.ensure_usage_background_worker();
    // Ensure cold startup onto Usage loads & catches up automatically (GPUI parity).
    if app.usage_summary.with_untracked(Option::is_none)
        && !app.usage_refreshing.get_untracked()
        && !app.usage_load_failed.get_untracked()
    {
        app.catch_up_usage_if_due(true);
    }

    view().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
        scroll().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
            view()
                .w_full()
                .items_center()
                .child(
                    view()
                        .w_full()
                        .max_w(px(1200.0))
                        .min_w(px(0.0))
                        .p(px(24.0))
                        .pb(px(32.0))
                        .gap(px(18.0))
                        .child(header_toolbar(app))
                        .child(when(
                            move || app.usage_load_failed.get(),
                            move || {
                                view()
                                    .w_full()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        view().flex_1().min_w(px(0.0)).child(ui::callout_banner(
                                            BadgeTone::Danger,
                                            icons::ALERT_SVG,
                                            move || {
                                                let detail = app
                                                    .usage_load_error
                                                    .get()
                                                    .unwrap_or_default();
                                                if detail.is_empty() {
                                                    app.raw(
                                                        "用量统计查询失败，请点击重试",
                                                        "Failed to load usage stats. Please retry.",
                                                    )
                                                } else {
                                                    app.raw(
                                                        &format!("用量统计查询失败：{detail}"),
                                                        &format!("Usage query failed: {detail}"),
                                                    )
                                                }
                                            },
                                        )),
                                    )
                                    .child(ui::app_button_icon(
                                        icons::REFRESH_SVG,
                                        move || app.raw("重试", "Retry"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Sm,
                                        move || app.refresh_usage(),
                                    ))
                            },
                        ))
                        .child(when(
                            move || app.usage_subtab.get() != UsageSubTab::Pricing,
                            move || {
                                view()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .gap(px(18.0))
                                    .child(kpi_8_grid(app))
                                    .child(chart_card(app))
                            },
                        ))
                        .child(subtabs_section(app)),
                ),
        ),
    )
}

fn header_toolbar(app: AppStore) -> View {
    // Icon-only App Selector pill strip matching GPUI (filtered by visible_tools)
    let visible_apps = app.with_settings(|s| usage::usage_app_types_for_visible_tools(&s.visible_tools));
    let mut app_strip = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(move || theme().sidebar)
        .border_1()
        .border_color(move || theme().border);

    let all_on = move || app.usage_app_filter.get().is_none();
    app_strip = app_strip.child(
        button()
            .selected(all_on)
            .accessibility_label("All Apps")
            .tooltip(ui::app_tooltip(move || app.raw("全部应用", "All Apps")))
            .on_press(move || {
                app.usage_app_filter.set(None);
                app.usage_provider_filter.set(None);
                app.usage_model_filter.set(None);
                app.usage_page_num.set(0);
                app.usage_hovered_idx.set(None);
                app.refresh_usage();
            })
            .w(px(28.0))
            .h(px(26.0))
            .flex_row()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .transition()
            .duration(150.0)
            .ease_out()
            .bg(move || {
                if all_on() {
                    ut::tab_active()
                } else {
                    nsh_core::element::AdaptiveColor::TRANSPARENT
                }
            })
            .style_when(all_on, |s| s.shadow_xs())
            .hover(move |s| {
                s.bg(move || {
                    if all_on() {
                        ut::tab_active()
                    } else {
                        ut::row_hover()
                    }
                })
            })
            .active(move |s| {
                s.bg(move || {
                    if all_on() {
                        ut::tab_active()
                    } else {
                        ut::row_selected()
                    }
                })
                .scale(0.95)
            })
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
            .child(icons::icon(icons::LAYOUT_GRID_SVG, 13.5, move || {
                if all_on() {
                    ut::accent_text()
                } else {
                    theme().muted_foreground
                }
            })),
    );
    for &(db_key, label, svg) in USAGE_APP_CATALOG {
        if !visible_apps.iter().any(|a| a == db_key) {
            continue;
        }
        let is_on = move || app.usage_app_filter.with(|f| f.as_deref() == Some(db_key));
        app_strip = app_strip.child(
            button()
                .selected(is_on)
                .accessibility_label(label)
                .tooltip(ui::app_tooltip(label))
                .on_press(move || {
                    app.usage_app_filter.set(Some(db_key.to_owned()));
                    app.usage_provider_filter.set(None);
                    app.usage_model_filter.set(None);
                    app.usage_page_num.set(0);
                    app.usage_hovered_idx.set(None);
                    app.refresh_usage();
                })
                .w(px(28.0))
                .h(px(26.0))
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .transition()
                .duration(150.0)
                .ease_out()
                .bg(move || {
                    if is_on() {
                        ut::tab_active()
                    } else {
                        nsh_core::element::AdaptiveColor::TRANSPARENT
                    }
                })
                .style_when(is_on, |s| s.shadow_xs())
                .hover(move |s| {
                    s.bg(move || {
                        if is_on() {
                            ut::tab_active()
                        } else {
                            ut::row_hover()
                        }
                    })
                })
                .active(move |s| {
                    s.bg(move || {
                        if is_on() {
                            ut::tab_active()
                        } else {
                            ut::row_selected()
                        }
                    })
                    .scale(0.95)
                })
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(icons::icon(svg, 13.5, move || {
                    if is_on() {
                        ut::accent_text()
                    } else {
                        theme().muted_foreground
                    }
                })),
        );
    }

    // Provider / Source Filter Dropdown
    let prov_filter_ctrl = view()
        .w(px(148.0))
        .test_id("usage-provider-filter")
        .child(ui::app_combobox(
            move || {
                let mut opts = vec![SelectItem::new(
                    "__all__",
                    app.raw("全部来源", "All Sources"),
                )];
                let list = app.usage_provider_options.get();
                let src = if list.is_empty() {
                    app.usage_provider_stats.get()
                } else {
                    list
                };
                for p in src {
                    let lbl = if p.provider_name.trim().is_empty() {
                        p.provider_id.clone()
                    } else {
                        p.provider_name.clone()
                    };
                    opts.push(SelectItem::new(p.provider_id, lbl));
                }
                if let Some(cur) = app.usage_provider_filter.get()
                    && !cur.is_empty()
                    && !opts.iter().any(|o| o.value.as_ref() == cur.as_str())
                {
                    opts.push(SelectItem::new(cur.clone(), cur));
                }
                opts
            },
            move || {
                app.usage_provider_filter
                    .get()
                    .map(SharedString::from)
            },
            move || Some(app.raw("全部来源", "All Sources")),
            move || app.raw("无匹配来源", "No sources"),
            "Provider source filter",
            move |next| {
                let val = next
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty() && s != "__all__");
                if val == app.usage_provider_filter.get_untracked() {
                    return;
                }
                app.usage_provider_filter.set(val);
                app.usage_model_filter.set(None);
                app.usage_page_num.set(0);
                app.usage_hovered_idx.set(None);
                app.refresh_usage();
            },
        ));

    // Model Filter Dropdown
    let model_filter_ctrl = view()
        .w(px(176.0))
        .test_id("usage-model-filter")
        .child(ui::app_combobox(
            move || {
                let mut opts = vec![SelectItem::new(
                    "__all__",
                    app.raw("全部模型", "All Models"),
                )];
                let list = app.usage_model_options.get();
                let src = if list.is_empty() {
                    app.usage_model_stats.get()
                } else {
                    list
                };
                for m in src {
                    opts.push(SelectItem::new(m.model.clone(), m.model));
                }
                if let Some(cur) = app.usage_model_filter.get()
                    && !cur.is_empty()
                    && !opts.iter().any(|o| o.value.as_ref() == cur.as_str())
                {
                    opts.push(SelectItem::new(cur.clone(), cur));
                }
                opts
            },
            move || app.usage_model_filter.get().map(SharedString::from),
            move || Some(app.raw("全部模型", "All Models")),
            move || app.raw("无匹配模型", "No models"),
            "Model filter",
            move |next| {
                let val = next
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty() && s != "__all__");
                if val == app.usage_model_filter.get_untracked() {
                    return;
                }
                app.usage_model_filter.set(val);
                app.usage_page_num.set(0);
                app.usage_hovered_idx.set(None);
                app.refresh_usage();
            },
        ));

    let range_items = vec![
        SelectItem::new("today", app.raw("今天", "Today")),
        SelectItem::new("7d", app.raw("近 7 天", "7 Days")),
        SelectItem::new("30d", app.raw("近 30 天", "30 Days")),
        SelectItem::new("6m", app.raw("近 6 个月", "6 Months")),
    ];

    let auto_scan_on = move || app.with_settings(|s| s.usage_auto_scan_sessions);
    let interval_secs = move || app.usage_refresh_interval_secs.get();

    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        // Left cluster: App Strip + Provider Dropdown + Model Dropdown
        .child(
            view()
                .min_w(px(0.0))
                .flex_shrink(1.0)
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(app_strip)
                .child(prov_filter_ctrl)
                .child(model_filter_ctrl),
        )
        // Right cluster (GPUI order): Auto-Scan pill, Sync, Auto-Refresh cycle, Date Range, Secondary Refresh
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(7.0))
                .child(
                    button()
                        .tooltip(ui::app_tooltip(move || {
                            app.raw(
                                "自动扫描各客户端本地会话历史并同步用量记录",
                                "Automatically scan local CLI session logs for usage",
                            )
                        }))
                        .on_press(move || {
                            let next = !app.with_settings(|s| s.usage_auto_scan_sessions);
                            app.update_settings(|s| s.usage_auto_scan_sessions = next);
                            app.show_toast(
                                if next {
                                    app.raw("已开启自动扫描会话记录", "Auto-scan enabled")
                                } else {
                                    app.raw("已关闭自动扫描会话记录", "Auto-scan disabled")
                                },
                                false,
                            );
                            if next {
                                app.sync_usage_sessions();
                            }
                        })
                        .h(px(30.0))
                        .px(px(9.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(5.0))
                        .rounded(px(7.0))
                        .bg(move || theme().card)
                        .border_1()
                        .border_color(move || theme().border)
                        .hover(|s| s.bg(ut::card_hover))
                        .child(icons::icon(icons::DATABASE_SVG, 12.5, move || {
                            if auto_scan_on() {
                                ut::success()
                            } else {
                                theme().muted_foreground
                            }
                        }))
                        .child(
                            text(move || app.raw("自动扫描", "Auto Scan"))
                                .text_size(px(11.5))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(move || theme().secondary),
                        )
                        .child(view().size(px(6.5)).rounded_full().bg(move || {
                            if auto_scan_on() {
                                ut::success()
                            } else {
                                theme().muted_foreground
                            }
                        })),
                )
                .child(
                    ui::app_button_icon_loading(
                        icons::REFRESH_SVG,
                        move || {
                            if app.usage_syncing.get() {
                                app.raw("同步中…", "Syncing…")
                            } else {
                                app.raw("同步会话", "Sync Sessions")
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.usage_syncing.get(),
                        move || app.sync_usage_sessions(),
                    )
                    .test_id("usage-sync"),
                )
                .child(
                    button()
                        .on_press(move || {
                            let next = match app.usage_refresh_interval_secs.get_untracked() {
                                0 => 10,
                                10 => 30,
                                30 => 60,
                                _ => 0,
                            };
                            app.usage_refresh_interval_secs.set(next);
                            if next > 0 {
                                app.catch_up_usage_if_due(false);
                            }
                            let msg = if next == 0 {
                                app.raw("已关闭自动刷新", "Auto-refresh disabled")
                            } else {
                                app.raw(
                                    &format!("自动刷新间隔：{next}s"),
                                    &format!("Auto-refresh every {next}s"),
                                )
                            };
                            app.show_toast(msg, false);
                        })
                        .h(px(30.0))
                        .px(px(9.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(4.0))
                        .rounded(px(7.0))
                        .bg(move || {
                            if interval_secs() > 0 {
                                ut::accent_subtle()
                            } else {
                                theme().card
                            }
                        })
                        .border_1()
                        .border_color(move || {
                            if interval_secs() > 0 {
                                theme().primary
                            } else {
                                theme().border
                            }
                        })
                        .hover(|s| s.opacity(0.9))
                        .child(icons::icon(icons::CLOCK_SVG, 12.0, move || {
                            if interval_secs() > 0 {
                                theme().primary
                            } else {
                                theme().muted_foreground
                            }
                        }))
                        .child(
                            text(move || {
                                let s = interval_secs();
                                if s == 0 {
                                    app.raw("自动: 关", "Auto: Off")
                                } else {
                                    app.raw(&format!("自动: {s}s"), &format!("Auto: {s}s"))
                                }
                            })
                            .text_size(px(11.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || {
                                if interval_secs() > 0 {
                                    theme().foreground
                                } else {
                                    theme().secondary
                                }
                            }),
                        ),
                )
                .child(
                    view()
                        .w(px(128.0))
                        .child(
                            ui::app_select(
                                range_items,
                                move || {
                                    Some(SharedString::from(match app.usage_range.get() {
                                        UsageRangePreset::Today => "today",
                                        UsageRangePreset::Days7 => "7d",
                                        UsageRangePreset::Days30 => "30d",
                                        UsageRangePreset::Months6 => "6m",
                                    }))
                                },
                                "Today",
                                "Date range",
                                move || range_label(app, app.usage_range.get()),
                                move |next| {
                                    let preset = match next.as_deref() {
                                        Some("7d") => UsageRangePreset::Days7,
                                        Some("30d") => UsageRangePreset::Days30,
                                        Some("6m") => UsageRangePreset::Months6,
                                        _ => UsageRangePreset::Today,
                                    };
                                    app.usage_range.set(preset);
                                    app.usage_page_num.set(0);
                                    app.usage_hovered_idx.set(None);
                                    app.refresh_usage();
                                },
                            )
                            .test_id("usage-range-select"),
                        ),
                )
                .child(
                    ui::app_button_icon_loading(
                        icons::REFRESH_SVG,
                        move || {
                            if app.usage_refreshing.get() {
                                app.raw("刷新中…", "Refreshing…")
                            } else {
                                app.raw("刷新", "Refresh")
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.usage_refreshing.get(),
                        move || app.refresh_usage(),
                    )
                    .test_id("usage-refresh"),
                ),
        )
}

fn kpi_8_grid(app: AppStore) -> View {
    let primary_card = move |label: SharedString,
                             value: SharedString,
                             val_tip: SharedString,
                             info_tip: Option<SharedString>| {
        view()
            .flex_1()
            .min_w(px(160.0))
            .h(px(74.0))
            .px(px(16.0))
            .py(px(11.0))
            .justify_between()
            .rounded(px(8.0))
            .bg(move || theme().card)
            .border_1()
            .border_color(move || theme().border)
            .tooltip(ui::app_tooltip(val_tip))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .child(
                        text(label)
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(12.0))
                            .text_color(move || theme().secondary)
                            .number_of_lines(1),
                    )
                    .child(info_tip.map(|tip| {
                        ui::with_tooltip(
                            icons::icon(icons::INFO_SVG, 12.5, || theme().muted_foreground),
                            tip,
                        )
                    })),
            )
            .child(
                text(value)
                    .text_size(px(22.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground)
                    .number_of_lines(1),
            )
    };

    let mini_card = move |label: SharedString,
                          value: SharedString,
                          val_tip: SharedString,
                          muted: bool| {
        view()
            .flex_1()
            .min_w(px(140.0))
            .h(px(52.0))
            .px(px(14.0))
            .py(px(7.0))
            .justify_between()
            .rounded(px(8.0))
            .bg(move || theme().card)
            .border_1()
            .border_color(move || theme().border)
            .tooltip(ui::app_tooltip(val_tip))
            .child(
                text(label)
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground)
                    .number_of_lines(1),
            )
            .child(
                text(value)
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || {
                        if muted {
                            theme().muted_foreground
                        } else {
                            theme().foreground
                        }
                    })
                    .number_of_lines(1),
            )
    };

    view().w_full().min_w(px(0.0)).child(dynamic(move || {
        let lang = app.language();
        let sum_opt = app.usage_summary.get();
        let is_loading = sum_opt.is_none() && app.usage_refreshing.get();
        let s = sum_opt.unwrap_or_default();

        let (cost, cost_tip) = if is_loading {
            ("…".into(), "…".into())
        } else {
            let v = s.total_cost.parse::<f64>().unwrap_or(0.0);
            (format_kpi_cost(v), format!("${v:.6}"))
        };
        let reqs = if is_loading {
            "…".into()
        } else {
            format_comma_u64(s.total_requests)
        };
        let (real_tok, real_tip) = if is_loading {
            ("…".into(), "…".into())
        } else {
            (
                format_tokens_locale(s.real_total_tokens, lang),
                format_comma_u64(s.real_total_tokens),
            )
        };
        let hit_rate = if is_loading {
            "…".into()
        } else {
            let pct = s.cache_hit_rate * 100.0;
            if pct >= 99.95 {
                "100%".into()
            } else {
                format!("{pct:.1}%")
            }
        };
        let fmt_tok_pair = |n: u64| {
            if is_loading {
                ("…".into(), "…".into())
            } else {
                (format_tokens_locale(n, lang), format_comma_u64(n))
            }
        };
        let (fresh_in, fresh_tip) = fmt_tok_pair(s.total_input_tokens);
        let (out_t, out_tip) = fmt_tok_pair(s.total_output_tokens);
        let (cache_w, cw_tip) = fmt_tok_pair(s.total_cache_creation_tokens);
        let (cache_r, cr_tip) = fmt_tok_pair(s.total_cache_read_tokens);
        let cw_muted = is_loading;

        untracked(|| {
            view()
                .w_full()
                .gap(px(10.0))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(primary_card(
                            app.raw("总成本 (USD)", "Total Cost"),
                            SharedString::from(cost),
                            SharedString::from(cost_tip),
                            None,
                        ))
                        .child(primary_card(
                            app.raw("总请求数", "Total Requests"),
                            SharedString::from(reqs.clone()),
                            SharedString::from(reqs),
                            None,
                        ))
                        .child(primary_card(
                            app.raw("真实消耗 Tokens", "Real Consumption Tokens"),
                            SharedString::from(real_tok),
                            SharedString::from(real_tip),
                            Some(app.raw(
                                "真实消耗 Tokens = 新增输入 + 输出 + 缓存写入 + 缓存命中",
                                "Real Tokens = Fresh Input + Output + Cache Write + Cache Read",
                            )),
                        ))
                        .child(primary_card(
                            app.raw("缓存命中率", "Cache Hit Rate"),
                            SharedString::from(hit_rate.clone()),
                            SharedString::from(hit_rate),
                            Some(app.raw(
                                "缓存命中率 = 缓存命中 / (新增输入 + 缓存写入 + 缓存命中)",
                                "Cache Hit Rate = Cache Read / (Fresh Input + Cache Write + Cache Read)",
                            )),
                        )),
                )
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(mini_card(
                            app.raw("新增输入", "Fresh Input"),
                            SharedString::from(fresh_in),
                            SharedString::from(fresh_tip),
                            is_loading,
                        ))
                        .child(mini_card(
                            app.raw("输出 Tokens", "Output"),
                            SharedString::from(out_t),
                            SharedString::from(out_tip),
                            is_loading,
                        ))
                        .child(mini_card(
                            app.raw("缓存写入", "Cache Write"),
                            SharedString::from(cache_w),
                            SharedString::from(cw_tip),
                            cw_muted,
                        ))
                        .child(mini_card(
                            app.raw("缓存命中", "Cache Read"),
                            SharedString::from(cache_r),
                            SharedString::from(cr_tip),
                            is_loading,
                        )),
                )
        })
    }))
}

fn chart_card(app: AppStore) -> View {
    let plot_w = signal(820.0_f32);
    let metric_items = vec![
        (UsageChartMetric::Tokens, SharedString::from("Tokens")),
        (UsageChartMetric::Requests, app.raw("请求数", "Requests")),
        (UsageChartMetric::Cost, app.raw("成本", "Cost")),
    ];
    let type_items = vec![
        (UsageChartType::Bar, app.raw("柱状", "Bar")),
        (UsageChartType::Area, app.raw("面积", "Area")),
    ];

    ui::card()
        .test_id("usage-chart-card")
        .p(px(16.0))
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
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || {
                                let r = range_label(app, app.usage_range.get());
                                app.raw(
                                    &format!("{r} 使用趋势"),
                                    &format!("{r} Usage Trends"),
                                )
                            })
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .px(px(7.0))
                                .h(px(20.0))
                                .rounded(px(5.0))
                                .bg(ut::row_hover)
                                .child(
                                    view()
                                        .size(px(8.0))
                                        .rounded(px(2.0))
                                        .bg(move || theme().primary),
                                )
                                .child(
                                    text(move || match app.usage_chart_metric.get() {
                                        UsageChartMetric::Tokens => SharedString::from("Tokens"),
                                        UsageChartMetric::Requests => app.raw("请求数", "Requests"),
                                        UsageChartMetric::Cost => app.raw("成本", "Cost"),
                                    })
                                    .text_size(px(11.0))
                                    .text_color(move || theme().secondary),
                                ),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(ui::segmented_tabs(
                            "usage-metric",
                            metric_items,
                            move || app.usage_chart_metric.get(),
                            move |m| {
                                app.usage_chart_metric.set(m);
                                app.usage_hovered_idx.set(None);
                            },
                        ))
                        .child(ui::segmented_tabs(
                            "usage-type",
                            type_items,
                            move || app.usage_chart_type.get(),
                            move |t| app.usage_chart_type.set(t),
                        )),
                ),
        )
        .child(dynamic(move || {
            let trends = app.usage_trends.get();
            let metric = app.usage_chart_metric.get();
            let chart_type = app.usage_chart_type.get();
            let range = app.usage_range.get();
            let lang = app.language();

            if trends.is_empty() {
                return untracked(|| {
                    view()
                        .w_full()
                        .py(px(28.0))
                        .items_center()
                        .justify_center()
                        .gap(px(6.0))
                        .child(icons::icon(icons::BAR_CHART_SVG, 22.0, || theme().muted_foreground))
                        .child(
                            text(move || {
                                app.raw(
                                    "暂无趋势数据 — 点击「同步会话」导入记录",
                                    "No trend data yet — click Sync Sessions to import logs",
                                )
                            })
                            .text_size(px(12.5))
                            .text_color(move || theme().muted_foreground),
                        )
                });
            }

            let values: Vec<f64> = trends
                .iter()
                .map(|d| match metric {
                    UsageChartMetric::Tokens => {
                        (d.total_input_tokens
                            + d.total_output_tokens
                            + d.total_cache_creation_tokens
                            + d.total_cache_read_tokens) as f64
                    }
                    UsageChartMetric::Requests => d.request_count as f64,
                    UsageChartMetric::Cost => d.total_cost.parse::<f64>().unwrap_or(0.0),
                })
                .collect();
            let len = values.len();
            let max_val = values.iter().copied().fold(0.0_f64, f64::max);
            let all_zero = max_val <= 0.0;
            let min_floor = match metric {
                UsageChartMetric::Tokens => 10_000.0,
                UsageChartMetric::Requests => 10.0,
                UsageChartMetric::Cost => 0.10,
            };
            let y_max = nice_ceil((max_val * 1.15).max(min_floor));
            // Clean 3-level Y ticks (0%, 50%, 100%) matching GPUI; omit midpoint & top ticks when empty.
            let y_ticks = if all_zero {
                vec![0.0]
            } else {
                vec![0.0, y_max * 0.5, y_max]
            };

            let (spans_multi_days, spans_multi_years) = detect_date_spans(&trends);
            let tick_labels: Vec<String> = trends
                .iter()
                .map(|d| format_x_tick_date(&d.date, range, spans_multi_days, spans_multi_years))
                .collect();
            let tip_labels: Vec<String> = trends
                .iter()
                .map(|d| format_tooltip_date(&d.date))
                .collect();
            let tip_values = values.clone();

            // Width-aware tick thinning with tail-gap protection (GPUI compute_x_tick_indices)
            let est_plot_w = plot_w.get();
            let x_ticks: Vec<f64> = compute_x_tick_indices(len, est_plot_w, spans_multi_years)
                .into_iter()
                .map(|i| i as f64)
                .collect();

            let rows = Rows::from_columns(len, [(SharedString::from("y"), values)]);

            let x_fmt = TickFormat::from_fn(move |val, _idx| {
                let i = val
                    .round()
                    .clamp(0.0, tick_labels.len().saturating_sub(1) as f64) as usize;
                SharedString::from(tick_labels.get(i).cloned().unwrap_or_default())
            });
            let y_fmt = TickFormat::from_fn(move |val, _idx| {
                SharedString::from(format_y_axis_value(val.max(0.0), metric, lang))
            });

            let x_scale = match chart_type {
                UsageChartType::Area => Scale::Point { reverse: false },
                UsageChartType::Bar => {
                    let mut band = BandScale::default();
                    // 65% bar / 35% gap with clean outer margins & 36px cap (GPUI parity)
                    band.padding_inner = nsh_core::geometry::Percentage(0.35);
                    band.padding_outer = nsh_core::geometry::Percentage(0.18);
                    band.max_band_width = Some(px(36.0));
                    Scale::Band(band)
                }
            };
            let grid_y = y_ticks.clone();

            let hovered_idx = app.usage_hovered_idx;
            let last_hovered_idx = signal(0usize);
            let tooltip_el = view()
                .px(px(10.0))
                .py(px(7.0))
                .gap(px(3.0))
                .rounded(px(8.0))
                .bg(move || theme().popover)
                .border_1()
                .border_color(move || theme().border)
                .shadow_md()
                .child(
                    text(move || {
                        let i = hovered_idx.get().unwrap_or_else(|| last_hovered_idx.get());
                        SharedString::from(tip_labels.get(i).cloned().unwrap_or_default())
                    })
                    .text_size(px(11.0))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(move || theme().popover_foreground),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(view().size(px(7.0)).rounded(px(2.0)).bg(move || theme().primary))
                        .child(
                            text(move || {
                                let i = hovered_idx.get().unwrap_or_else(|| last_hovered_idx.get());
                                let v = tip_values.get(i).copied().unwrap_or(0.0);
                                let formatted = match metric {
                                    UsageChartMetric::Tokens => {
                                        format!("{} Tokens", format_comma_u64(v.round().max(0.0) as u64))
                                    }
                                    UsageChartMetric::Requests => {
                                        let n = format_comma_u64(v.round().max(0.0) as u64);
                                        if crate::i18n::is_zh(lang) {
                                            format!("{n} 次")
                                        } else {
                                            format!("{n} reqs")
                                        }
                                    }
                                    UsageChartMetric::Cost => format!("${v:.4}"),
                                };
                                SharedString::from(formatted)
                            })
                            .text_size(px(11.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || theme().foreground),
                        ),
                );

            untracked(|| {
                let mut chart_el = plot()
                    .test_id("usage-trend-plot")
                    .w_full()
                    .h_full()
                    .data(rows)
                    .y(Some(RowAccessor::key("y")))
                    .x_scale(Some(x_scale))
                    .y_scale(Some(Scale::Linear {
                        domain: Some([0.0, y_max]),
                        reverse: false,
                    }))
                    .on_layout(move |b: &Bounds<Points>| {
                        if b.size.width.0 > 1.0 && (b.size.width.0 - plot_w.get_untracked()).abs() > 8.0 {
                            plot_w.set(b.size.width.0);
                        }
                    })
                    .on_hover_change(move |idx: &Option<u32>| {
                        if let Some(n) = idx {
                            last_hovered_idx.set(*n as usize);
                        }
                        hovered_idx.set(idx.map(|n| n as usize));
                    })
                    .tooltip_placement(TooltipPlacement::Pointer)
                    .tooltip_offset(px(8.0))
                    .tooltip_content(tooltip_el)
                    .child(grid().y(Some(grid_y)).app_class("stroke-border"));

                if !all_zero {
                    chart_el = match chart_type {
                        UsageChartType::Area => chart_el
                            .cross_line_class(Some(SharedString::from("w-px bg-foreground/20")))
                            .dot_class(Some(SharedString::from("size-2 rounded-full bg-primary")))
                            .child(area().curve(Curve::Linear).fill_color(ut::accent_subtle))
                            .child(
                                line()
                                    .curve(Curve::Linear)
                                    .stroke_width(px(1.75))
                                    .stroke_color(move || theme().primary),
                            ),
                        UsageChartType::Bar => chart_el
                            .cross_line_class(Some(SharedString::from("rounded-t bg-foreground/8")))
                            .cross_line_style(move |s| {
                                s.w(move || {
                                    let step = plot_w.get() / (len as f32 + 0.01).max(1.0);
                                    px((step - 2.0).max(10.0))
                                })
                            })
                            .child(
                                bar()
                                    .corner_radii(BarCornerRadii::from(
                                        nsh_core::geometry::Corners {
                                            top_left: px(3.0),
                                            top_right: px(3.0),
                                            bottom_right: px(0.0),
                                            bottom_left: px(0.0),
                                        },
                                    ))
                                    .inactive_opacity(Some(nsh_core::geometry::Percentage(0.75)))
                                    .fill_color(move || theme().primary),
                            ),
                    };
                }

                view()
                    .w_full()
                    .h(px(176.0))
                    .relative()
                    .pl(px(56.0))
                    .pr(px(18.0))
                    .pt(px(12.0))
                    .pb(px(28.0))
                    .child(
                        chart_el
                            .child(
                                plot_axis()
                                    .placement(AxisPlacement::Bottom)
                                    .tick_values(Some(x_ticks))
                                    .format(Some(x_fmt))
                                    .label_class(Some(SharedString::from(
                                        "text-[11px] text-muted-foreground pt-1.5",
                                    )))
                                    .line_class(Some(SharedString::from("h-px bg-input"))),
                            )
                            .child(
                                plot_axis()
                                    .placement(AxisPlacement::Left)
                                    .tick_values(Some(y_ticks))
                                    .format(Some(y_fmt))
                                    .label_class(Some(SharedString::from(
                                        "text-[11px] text-muted-foreground pr-2",
                                    )))
                                    .line_class(Some(SharedString::from("w-px bg-input"))),
                            ),
                    )
                    .child(all_zero.then(|| {
                        view()
                            .absolute()
                            .left(px(56.0))
                            .right(px(18.0))
                            .top(px(12.0))
                            .bottom(px(28.0))
                            .pointer_events(PointerEvents::None)
                            .items_center()
                            .justify_center()
                            .child(
                                text(move || {
                                    app.raw(
                                        "当前时间范围内暂无用量记录",
                                        "No usage records in this range",
                                    )
                                })
                                .text_size(px(11.5))
                                .text_color(move || theme().muted_foreground),
                            )
                    }))
            })
        }))
}

fn subtabs_section(app: AppStore) -> View {
    let tab_items = vec![
        (UsageSubTab::Logs, app.raw("请求日志", "Request Logs")),
        (UsageSubTab::Providers, app.raw("来源统计", "Provider Stats")),
        (UsageSubTab::Models, app.raw("模型统计", "Model Stats")),
        (UsageSubTab::Pricing, app.raw("价格设置", "Model Pricing")),
    ];

    view()
        .w_full()
        .min_w(px(0.0))
        .gap(px(12.0))
        .child(ui::segmented_tabs(
            "usage-subtab",
            tab_items,
            move || app.usage_subtab.get(),
            move |t| {
                app.usage_subtab.set(t);
                if t == UsageSubTab::Pricing {
                    app.refresh_usage();
                }
            },
        ))
        .child(dynamic(move || {
            let tab = app.usage_subtab.get();
            untracked(|| match tab {
                UsageSubTab::Logs => logs_tab(app),
                UsageSubTab::Providers => providers_tab(app),
                UsageSubTab::Models => models_tab(app),
                UsageSubTab::Pricing => pricing_tab(app),
            })
        }))
}

fn logs_tab(app: AppStore) -> View {
    let status_pills = {
        let mut row = view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0));
        let opts: &[(Option<u16>, &str, &str)] = &[
            (None, "全部状态", "All Status"),
            (Some(200), "200 成功", "200 OK"),
            (Some(400), "400 请求错误", "400 Bad Request"),
            (Some(401), "401 未授权", "401 Unauthorized"),
            (Some(429), "429 限流", "429 Rate Limit"),
            (Some(500), "500 服务错误", "500 Server Error"),
        ];
        for &(code, zh, en) in opts {
            let is_on = move || app.usage_status_filter.get() == code;
            row = row.child(
                button()
                    .selected(is_on)
                    .on_press(move || {
                        app.usage_status_filter.set(code);
                        app.usage_page_num.set(0);
                        app.refresh_usage();
                    })
                    .h(px(26.0))
                    .px(px(9.0))
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(move || {
                        if is_on() {
                            theme().primary
                        } else {
                            theme().border
                        }
                    })
                    .bg(move || {
                        if is_on() {
                            ut::accent_subtle()
                        } else {
                            theme().card
                        }
                    })
                    .hover(move |s| {
                        s.bg(move || {
                            if is_on() {
                                ut::accent_subtle()
                            } else {
                                ut::btn_secondary_hover()
                            }
                        })
                    })
                    .active(move |s| {
                        s.bg(move || {
                            if is_on() {
                                ut::accent_subtle()
                            } else {
                                ut::btn_secondary_active()
                            }
                        })
                    })
                    .child(
                        text(move || app.raw(zh, en))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || {
                                if is_on() {
                                    theme().foreground
                                } else {
                                    theme().secondary
                                }
                            }),
                    ),
            );
        }
        row
    };

    view()
        .w_full()
        .gap(px(10.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(status_pills)
                .child(
                    text(move || {
                        let n = app.usage_logs.with(|l| l.data.len());
                        app.raw(
                            &format!("当前页展示：{n} 条"),
                            &format!("Showing: {n}"),
                        )
                    })
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground),
                ),
        )
        .child(dynamic(move || {
            let page_data = app.usage_logs.get();
            if page_data.data.is_empty() {
                let cur_page = page_data.page;
                return untracked(|| {
                    view()
                        .w_full()
                        .gap(px(8.0))
                        .items_center()
                        .child(ui::empty_state(
                            icons::FILE_TEXT_SVG,
                            move || app.raw("暂无请求日志", "No request logs"),
                            move || {
                                app.raw(
                                    "调整筛选条件或点击「同步会话」导入记录",
                                    "Adjust filters or click Sync Sessions to import records",
                                )
                            },
                        ))
                        .child((cur_page > 0).then(|| {
                            ui::app_button(
                                move || app.raw("返回第一页", "Back to Page 1"),
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || {
                                    app.usage_page_num.set(0);
                                    app.refresh_usage();
                                },
                            )
                        }))
                });
            }
            let total = page_data.total;
            let page = page_data.page;
            let total_pages = (total.max(1) + page_data.page_size.max(1) - 1) / page_data.page_size.max(1);
            let items: Vec<RequestLogDetail> = page_data.data;

            untracked(|| {
                let header = view()
                    .w_full()
                    .px(px(12.0))
                    .py(px(8.0))
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .child(ui::table_th(app.raw("时间", "Time"), Some(108.0), false))
                    .child(ui::table_th(app.raw("来源", "Provider"), Some(118.0), false))
                    .child(ui::table_th(app.raw("模型", "Model"), None, false))
                    .child(ui::table_th(app.raw("输入", "Input"), Some(104.0), true))
                    .child(ui::table_th(app.raw("输出", "Output"), Some(72.0), true))
                    .child(ui::table_th(app.raw("费用", "Cost"), Some(78.0), true))
                    .child(ui::table_th(app.raw("耗时", "Latency"), Some(64.0), true))
                    .child(ui::table_th(app.raw("状态", "Status"), Some(58.0), true))
                    .child(ui::table_th(app.raw("渠道", "Source"), Some(78.0), true));

                let rows: Vec<View> = items
                    .into_iter()
                    .map(|log| {
                        let ts = chrono::DateTime::from_timestamp(log.created_at, 0)
                            .map(|d| d.with_timezone(&chrono::Local).format("%m-%d %H:%M:%S").to_string())
                            .unwrap_or_else(|| "—".into());
                        let status_tone = if (200..300).contains(&log.status_code) {
                            BadgeTone::Success
                        } else {
                            BadgeTone::Danger
                        };
                        let latency = format!("{:.1}s", log.latency_ms as f64 / 1000.0);
                        let prov_label = log
                            .provider_name
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(&log.provider_id)
                            .to_owned();
                        let model_label = if let Some(ref req_m) = log.request_model
                            && !req_m.trim().is_empty()
                            && req_m != &log.model
                        {
                            format!("{req_m} → {}", log.model)
                        } else {
                            log.model.clone()
                        };
                        let has_cache = log.cache_read_tokens > 0 || log.cache_creation_tokens > 0;
                        let cache_sub = if crate::i18n::is_zh(app.language()) {
                            format!(
                                "读:{} · 写:{}",
                                format_comma_u64(log.cache_read_tokens.into()),
                                format_comma_u64(log.cache_creation_tokens.into())
                            )
                        } else {
                            format!(
                                "R:{} · W:{}",
                                format_comma_u64(log.cache_read_tokens.into()),
                                format_comma_u64(log.cache_creation_tokens.into())
                            )
                        };
                        let cost_val = log.total_cost_usd.parse::<f64>().unwrap_or(0.0);
                        let is_zero_cost_tokens =
                            cost_val == 0.0 && (log.input_tokens > 0 || log.output_tokens > 0);
                        let data_src = match log
                            .data_source
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or("proxy")
                        {
                            "session_log" | "session log" | "session" => app.raw("会话日志", "Session"),
                            "proxy" | "gateway" => app.raw("本地代理", "Proxy"),
                            other => SharedString::from(other.to_owned()),
                        };

                        view()
                            .w_full()
                            .px(px(12.0))
                            .py(px(8.0))
                            .flex_row()
                            .items_center()
                            .gap(px(12.0))
                            .transition()
                            .duration(120.0)
                            .ease_out()
                            .hover(|s| s.bg(ut::row_hover))
                            .child(ui::table_td(
                                text(ts)
                                    .text_size(px(11.0))
                                    .text_color(move || theme().muted_foreground)
                                    .number_of_lines(1),
                                Some(108.0),
                                false,
                            ))
                            .child(ui::table_td(
                                text(prov_label)
                                    .text_size(px(12.0))
                                    .text_color(move || theme().foreground)
                                    .number_of_lines(1),
                                Some(118.0),
                                false,
                            ))
                            .child(ui::table_td(
                                text(model_label)
                                    .text_size(px(11.0))
                                    .text_color(move || theme().secondary)
                                    .number_of_lines(1),
                                None,
                                false,
                            ))
                            .child(ui::table_td(
                                view()
                                    .items_end()
                                    .gap(px(1.0))
                                    .child(
                                        text(format_comma_u64(log.input_tokens.into()))
                                            .text_size(px(11.5))
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(has_cache.then(|| {
                                        text(cache_sub)
                                            .text_size(px(9.5))
                                            .text_color(move || theme().secondary)
                                            .number_of_lines(1)
                                    })),
                                Some(104.0),
                                true,
                            ))
                            .child(ui::table_td(
                                text(format_comma_u64(log.output_tokens.into()))
                                    .text_size(px(11.5))
                                    .text_color(move || theme().foreground),
                                Some(72.0),
                                true,
                            ))
                            .child(ui::table_td(
                                if is_zero_cost_tokens {
                                    ui::with_tooltip(
                                        text(format!("${cost_val:.4}"))
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::NORMAL)
                                            .text_color(ut::warning),
                                        app.raw("费用为 $0（可前往「价格设置」检查定价规则并补全）", "Cost is $0 (check Pricing tab to configure & backfill)"),
                                    )
                                } else {
                                    view().child(
                                        text(format!("${cost_val:.4}"))
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::NORMAL)
                                            .text_color(ut::success),
                                    )
                                },
                                Some(78.0),
                                true,
                            ))
                            .child(ui::table_td(
                                text(latency)
                                    .text_size(px(11.5))
                                    .text_color(move || theme().muted_foreground),
                                Some(64.0),
                                true,
                            ))
                            .child(ui::table_td(
                                ui::badge(format!("{}", log.status_code), status_tone),
                                Some(58.0),
                                true,
                            ))
                            .child(ui::table_td(
                                ui::badge(data_src, BadgeTone::Neutral),
                                Some(78.0),
                                true,
                            ))
                    })
                    .collect();

                view()
                    .w_full()
                    .gap(px(8.0))
                    .child(ui::table_card(header, rows))
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                text(app.raw(
                                    &format!("总记录数：{total} ({} / {total_pages})", page + 1),
                                    &format!("Total: {total} ({} / {total_pages})", page + 1),
                                ))
                                .text_size(px(11.5))
                                .text_color(move || theme().muted_foreground),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        ui::app_button(
                                            move || app.raw("上一页", "Prev"),
                                            ButtonVariant::Secondary,
                                            ButtonSize::Sm,
                                            move || {
                                                if page > 0 {
                                                    app.usage_page_num.set(page - 1);
                                                    app.refresh_usage();
                                                }
                                            },
                                        )
                                        .disabled(page == 0),
                                    )
                                    .child(
                                        ui::app_button(
                                            move || app.raw("下一页", "Next"),
                                            ButtonVariant::Secondary,
                                            ButtonSize::Sm,
                                            move || {
                                                if page + 1 < total_pages {
                                                    app.usage_page_num.set(page + 1);
                                                    app.refresh_usage();
                                                }
                                            },
                                        )
                                        .disabled(page + 1 >= total_pages),
                                    ),
                            ),
                    )
            })
        }))
}

fn providers_tab(app: AppStore) -> View {
    view().w_full().child(dynamic(move || {
        let stats: Vec<ProviderStats> = app.usage_provider_stats.get();
        if stats.is_empty() {
            return untracked(|| {
                ui::empty_state(
                    icons::SERVER_SVG,
                    move || app.raw("暂无来源统计", "No provider stats"),
                    move || app.raw("当前时间范围内没有记录", "No records in this range"),
                )
            });
        }
        untracked(|| {
            let header = view()
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(ui::table_th(app.raw("来源名称", "Provider Name"), None, false))
                .child(ui::table_th(app.raw("请求数", "Requests"), Some(100.0), true))
                .child(ui::table_th(app.raw("Tokens", "Tokens"), Some(124.0), true))
                .child(ui::table_th(app.raw("总费用", "Total Cost"), Some(110.0), true))
                .child(ui::table_th(app.raw("成功率", "Success Rate"), Some(100.0), true))
                .child(ui::table_th(app.raw("平均耗时", "Avg Latency"), Some(96.0), true));

            let rows: Vec<View> = stats
                .into_iter()
                .map(|p| {
                    let pname = if p.provider_name.trim().is_empty() {
                        p.provider_id.clone()
                    } else {
                        p.provider_name.clone()
                    };
                    let cost_val = p.total_cost.parse::<f64>().unwrap_or(0.0);
                    view()
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .transition()
                        .duration(120.0)
                        .ease_out()
                        .hover(|s| s.bg(ut::row_hover))
                        .child(ui::table_td(
                            text(pname)
                                .text_size(px(12.5))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(move || theme().foreground)
                                .number_of_lines(1),
                            None,
                            false,
                        ))
                        .child(ui::table_td(
                            text(format_comma_u64(p.request_count))
                                .text_size(px(12.0))
                                .text_color(move || theme().foreground),
                            Some(100.0),
                            true,
                        ))
                        .child(ui::table_td(
                            text(format_comma_u64(p.total_tokens))
                                .text_size(px(12.0))
                                .text_color(move || theme().secondary),
                            Some(124.0),
                            true,
                        ))
                        .child(ui::table_td(
                            text(format!("${cost_val:.4}"))
                                .text_size(px(12.0))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(ut::success),
                            Some(110.0),
                            true,
                        ))
                        .child(ui::table_td(
                            text(format!("{:.1}%", p.success_rate))
                                .text_size(px(12.0))
                                .text_color(move || theme().secondary),
                            Some(100.0),
                            true,
                        ))
                        .child(ui::table_td(
                            text(format!("{}ms", p.avg_latency_ms))
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                            Some(96.0),
                            true,
                        ))
                })
                .collect();

            ui::table_card(header, rows)
        })
    }))
}

fn models_tab(app: AppStore) -> View {
    view().w_full().child(dynamic(move || {
        let stats: Vec<ModelStats> = app.usage_model_stats.get();
        if stats.is_empty() {
            return untracked(|| {
                ui::empty_state(
                    icons::CPU_SVG,
                    move || app.raw("暂无模型统计", "No model stats"),
                    move || app.raw("当前时间范围内没有记录", "No records in this range"),
                )
            });
        }
        untracked(|| {
            let header = view()
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(ui::table_th(app.raw("模型名称", "Model Name"), None, false))
                .child(ui::table_th(app.raw("请求数", "Requests"), Some(100.0), true))
                .child(ui::table_th(app.raw("Tokens", "Tokens"), Some(130.0), true))
                .child(ui::table_th(app.raw("总费用", "Total Cost"), Some(120.0), true))
                .child(ui::table_th(app.raw("单次均价", "Avg Cost/Req"), Some(120.0), true));

            let rows: Vec<View> = stats
                .into_iter()
                .map(|m| {
                    let cost_val = m.total_cost.parse::<f64>().unwrap_or(0.0);
                    let avg_val = m.avg_cost_per_request.parse::<f64>().unwrap_or(0.0);
                    view()
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .transition()
                        .duration(120.0)
                        .ease_out()
                        .hover(|s| s.bg(ut::row_hover))
                        .child(ui::table_td(
                            text(m.model)
                                .text_size(px(11.5))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(move || theme().foreground)
                                .number_of_lines(1),
                            None,
                            false,
                        ))
                        .child(ui::table_td(
                            text(format_comma_u64(m.request_count))
                                .text_size(px(12.0))
                                .text_color(move || theme().foreground),
                            Some(100.0),
                            true,
                        ))
                        .child(ui::table_td(
                            text(format_comma_u64(m.total_tokens))
                                .text_size(px(12.0))
                                .text_color(move || theme().secondary),
                            Some(130.0),
                            true,
                        ))
                        .child(ui::table_td(
                            text(format!("${cost_val:.4}"))
                                .text_size(px(12.0))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(ut::success),
                            Some(120.0),
                            true,
                        ))
                        .child(ui::table_td(
                            text(format!("${avg_val:.6}"))
                                .text_size(px(11.5))
                                .text_color(move || theme().muted_foreground),
                            Some(120.0),
                            true,
                        ))
                })
                .collect();

            ui::table_card(header, rows)
        })
    }))
}

fn pricing_tab(app: AppStore) -> View {
    // 1. models.dev Online Sync Card
    let sync_card = ui::card().p(px(14.0)).child(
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
                        text(move || app.raw("models.dev 在线价格库同步", "models.dev Online Pricing Sync"))
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(
                        text(move || {
                            let ts = app.with_settings(|s| s.usage_models_dev_last_sync_at);
                            if ts <= 0 {
                                app.raw("尚未执行在线同步", "Not synced yet")
                            } else {
                                let dt = chrono::DateTime::from_timestamp(ts, 0)
                                    .map(|d| d.with_timezone(&chrono::Local).format("%m-%d %H:%M").to_string())
                                    .unwrap_or_else(|| "—".into());
                                app.raw(
                                    &format!("上次同步：{dt}"),
                                    &format!("Last synced: {dt}"),
                                )
                            }
                        })
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                text(move || app.raw("自动同步", "Auto Sync"))
                                    .text_size(px(11.5))
                                    .text_color(move || theme().secondary),
                            )
                            .child(ui::app_switch(
                                move || app.with_settings(|s| s.usage_models_dev_auto_sync),
                                "Auto sync models.dev",
                                move |v| {
                                    app.update_settings(|s| s.usage_models_dev_auto_sync = v);
                                    if v {
                                        app.sync_models_dev_pricing();
                                    }
                                },
                            )),
                    )
                    .child(
                        ui::app_button_icon_loading(
                            icons::REFRESH_SVG,
                            move || {
                                if app.usage_models_dev_syncing.get() {
                                    app.raw("同步中…", "Syncing…")
                                } else {
                                    app.raw("从 models.dev 同步", "Sync models.dev")
                                }
                            },
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            move || app.usage_models_dev_syncing.get(),
                            move || app.sync_models_dev_pricing(),
                        ),
                    )
                    .child(ui::app_button_loading(
                        move || {
                            if app.usage_backfilling.get() {
                                app.raw("补全中…", "Backfilling…")
                            } else {
                                app.raw("补全费用", "Backfill")
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        move || app.usage_backfilling.get(),
                        move || app.backfill_usage_costs(),
                    )),
            ),
    );

    // 2. Unpriced Used Models Warning Banner
    let unpriced_banner = dynamic(move || {
        let missing = app.usage_unpriced_models.get();
        if missing.is_empty() {
            return view();
        }
        let total = missing.len();
        untracked(|| {
            let mut chips = view().w_full().flex_row().flex_wrap().items_center().gap(px(6.0));
            for mid in missing.into_iter().take(12) {
                let m_norm = usage::normalize_models_dev_model_id(&mid);
                let label = format!("+ {mid}");
                chips = chips.child(
                    button()
                        .on_press(move || {
                            app.usage_pricing_dialog.set(Some(ModelPricingInfo {
                                model_id: m_norm.clone(),
                                display_name: m_norm.clone(),
                                input_cost_per_million: "0".into(),
                                output_cost_per_million: "0".into(),
                                cache_read_cost_per_million: "0".into(),
                                cache_creation_cost_per_million: "0".into(),
                            }));
                        })
                        .h(px(23.0))
                        .px(px(8.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.0))
                        .bg(move || theme().card)
                        .border_1()
                        .border_color(ut::warning)
                        .hover(|s| s.opacity(0.88))
                        .child(
                            text(label)
                                .text_size(px(11.0))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(ut::warning),
                        ),
                );
            }
            view()
                .w_full()
                .p(px(12.0))
                .gap(px(8.0))
                .rounded(px(10.0))
                .bg(ut::warning_subtle)
                .border_1()
                .border_color(ut::warning)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(icons::icon(icons::ALERT_SVG, 14.0, ut::warning))
                        .child(
                            text(app.raw(
                                &format!("检测到 {total} 个已使用但未匹配定价的模型（点击可一键配置单价并回填历史成本）："),
                                &format!("{total} used model(s) have no pricing rule (click to configure & backfill):"),
                            ))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || theme().foreground),
                        ),
                )
                .child(chips)
        })
    });

    // 3. Global Pricing Defaults per App Card
    let global_defaults_card = global_pricing_defaults_card(app);

    // 4. Model Pricing Rules Table Card
    let list_items = signal_with(Vec::<ModelPricingInfo>::new(), SignalEquals::Never);
    let is_empty_sig = signal(true);
    effect(move || {
        let q = app.usage_pricing_search.get().trim().to_lowercase();
        let mut filtered: Vec<ModelPricingInfo> = app
            .usage_pricing
            .get()
            .into_iter()
            .filter(|m| {
                q.is_empty()
                    || m.model_id.to_lowercase().contains(&q)
                    || m.display_name.to_lowercase().contains(&q)
            })
            .collect();
        // Prefix-first relevance sort matching GPUI
        if !q.is_empty() {
            filtered.sort_by_key(|m| {
                let id = m.model_id.to_lowercase();
                let dn = m.display_name.to_lowercase();
                if id == q {
                    0u8
                } else if id.starts_with(&q) {
                    1
                } else if dn.starts_with(&q) {
                    2
                } else {
                    3
                }
            });
        }
        let empty = filtered.is_empty();
        list_items.set(filtered);
        if is_empty_sig.get_untracked() != empty {
            is_empty_sig.set(empty);
        }
    });

    let rules_card = view()
        .w_full()
        .gap(px(10.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    text(move || {
                        let q = app.usage_pricing_search.get().trim().to_lowercase();
                        let all = app.usage_pricing.get();
                        let total = all.len();
                        if q.is_empty() {
                            app.raw(
                                &format!("模型定价规则库：{total} 个已配置"),
                                &format!("Model Pricing Rules: {total} configured"),
                            )
                        } else {
                            let matched = all
                                .iter()
                                .filter(|m| {
                                    m.model_id.to_lowercase().contains(&q)
                                        || m.display_name.to_lowercase().contains(&q)
                                })
                                .count();
                            app.raw(
                                &format!("模型定价规则库：{matched} / {total} 个已配置"),
                                &format!("Model Pricing Rules: {matched} / {total} configured"),
                            )
                        }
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
                            ui::app_search_input(
                                None,
                                32.0,
                                move || app.usage_pricing_search.get(),
                                move || app.raw("搜索模型定价…", "Search pricing…").to_string(),
                                move |v| app.usage_pricing_search.set(v.to_owned()),
                                move || app.usage_pricing_search.set(String::new()),
                                None,
                            )
                            .w(px(230.0)),
                        )
                        .child(ui::app_button_icon(
                            icons::PLUS_SVG,
                            move || app.raw("添加模型定价", "Add Model Pricing"),
                            ButtonVariant::Primary,
                            ButtonSize::Sm,
                            move || {
                                let q = app.usage_pricing_search.get_untracked().trim().to_owned();
                                app.usage_pricing_dialog.set(Some(ModelPricingInfo {
                                    model_id: q.clone(),
                                    display_name: q,
                                    input_cost_per_million: "0".into(),
                                    output_cost_per_million: "0".into(),
                                    cache_read_cost_per_million: "0".into(),
                                    cache_creation_cost_per_million: "0".into(),
                                }));
                            },
                        )),
                ),
        )
        .child(dynamic(move || {
            if is_empty_sig.get() {
                let query_raw = app.usage_pricing_search.get().trim().to_owned();
                return untracked(|| {
                    view()
                        .w_full()
                        .gap(px(8.0))
                        .items_center()
                        .child(ui::empty_state(
                            icons::SEARCH_SVG,
                            move || app.raw("未找到匹配的定价规则", "No pricing rules found"),
                            move || app.raw("点击右上角或下方按钮添加自定义模型单价", "Add a custom model price below"),
                        ))
                        .child((!query_raw.is_empty()).then(|| {
                            let qr = query_raw.clone();
                            ui::app_button_icon(
                                icons::PLUS_SVG,
                                app.raw(
                                    &format!("为「{query_raw}」添加定价"),
                                    &format!("Add pricing for \"{query_raw}\""),
                                ),
                                ButtonVariant::Primary,
                                ButtonSize::Sm,
                                move || {
                                    let norm = usage::normalize_models_dev_model_id(&qr);
                                    app.usage_pricing_dialog.set(Some(ModelPricingInfo {
                                        model_id: norm.clone(),
                                        display_name: norm,
                                        input_cost_per_million: "0".into(),
                                        output_cost_per_million: "0".into(),
                                        cache_read_cost_per_million: "0".into(),
                                        cache_creation_cost_per_million: "0".into(),
                                    }));
                                },
                            )
                        }))
                });
            }

            untracked(|| {
                let header = view()
                    .w_full()
                    .px(px(12.0))
                    .py(px(8.0))
                    .bg(ut::table_header)
                    .border_b_1()
                    .border_color(move || theme().border)
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .child(ui::table_th(app.raw("模型名称", "Model Name"), None, false))
                    .child(ui::table_th(app.raw("输入 $/1M", "Input $/1M"), Some(92.0), true))
                    .child(ui::table_th(app.raw("输出 $/1M", "Output $/1M"), Some(92.0), true))
                    .child(ui::table_th(app.raw("缓存命中", "Cache R"), Some(84.0), true))
                    .child(ui::table_th(app.raw("缓存写入", "Cache W"), Some(84.0), true))
                    .child(ui::table_th(app.raw("操作", "Actions"), Some(78.0), true));

                let vlist = nsh_core::prelude::list(
                    move || list_items.with(Vec::len),
                    move |at| {
                        dynamic(move || {
                            let Some(item) = list_items.with(|v| v.get(at.index()).cloned()) else {
                                return view();
                            };
                            let idx = at.index();
                            untracked(|| {
                                let edit_item = item.clone();
                                let del_id = item.model_id.clone();
                                let disp = if item.display_name.trim().is_empty() {
                                    item.model_id.clone()
                                } else {
                                    item.display_name.clone()
                                };
                                let mid = item.model_id.clone();
                                view()
                                    .w_full()
                                    .h(px(46.0))
                                    .px(px(12.0))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.0))
                                    .style_when(move || idx > 0, |s| {
                                        s.border_t_1().border_color(move || theme().border)
                                    })
                                    .hover(|s| s.bg(ut::row_hover))
                                    .child(ui::table_td(
                                        view()
                                            .min_w(px(0.0))
                                            .gap(px(1.0))
                                            .child(
                                                text(disp)
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::NORMAL)
                                                    .text_color(move || theme().foreground)
                                                    .number_of_lines(1),
                                            )
                                            .child(
                                                text(mid)
                                                    .text_size(px(10.5))
                                                    .text_color(move || theme().muted_foreground)
                                                    .number_of_lines(1),
                                            ),
                                        None,
                                        false,
                                    ))
                                    .child(ui::table_td(
                                        text(format_price_cell(&item.input_cost_per_million))
                                            .text_size(px(12.0))
                                            .text_color(move || theme().secondary),
                                        Some(92.0),
                                        true,
                                    ))
                                    .child(ui::table_td(
                                        text(format_price_cell(&item.output_cost_per_million))
                                            .text_size(px(12.0))
                                            .text_color(move || theme().secondary),
                                        Some(92.0),
                                        true,
                                    ))
                                    .child(ui::table_td(
                                        text(format_price_cell(&item.cache_read_cost_per_million))
                                            .text_size(px(12.0))
                                            .text_color(ut::success),
                                        Some(84.0),
                                        true,
                                    ))
                                    .child(ui::table_td(
                                        text(format_price_cell(&item.cache_creation_cost_per_million))
                                            .text_size(px(12.0))
                                            .text_color(ut::warning),
                                        Some(84.0),
                                        true,
                                    ))
                                    .child(ui::table_td(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(ui::app_icon_button(
                                                icons::PENCIL_SVG,
                                                "Edit pricing",
                                                false,
                                                move || app.usage_pricing_dialog.set(Some(edit_item.clone())),
                                            ))
                                            .child(ui::app_icon_button(
                                                icons::TRASH_SVG,
                                                "Delete pricing",
                                                true,
                                                move || {
                                                    app.confirm_modal.set(Some(ConfirmModal {
                                                        title: app.raw("删除模型定价", "Delete Pricing"),
                                                        message: app.raw(
                                                            &format!("确定删除「{del_id}」的定价？"),
                                                            &format!("Delete pricing for \"{del_id}\"?"),
                                                        ),
                                                        action: ConfirmAction::DeletePricing(del_id.clone()),
                                                    }));
                                                },
                                            )),
                                        Some(78.0),
                                        true,
                                    ))
                            })
                        })
                    },
                )
                .key_at(move |i| list_items.with(|v| v.get(i).map(|m| m.model_id.clone())))
                .estimated_item_size(px(46.0))
                .h(px(420.0))
                .w_full();

                view()
                    .w_full()
                    .min_w(px(0.0))
                    .rounded(px(12.0))
                    .bg(move || theme().card)
                    .border_1()
                    .border_color(move || theme().border)
                    .shadow_xs()
                    .overflow_hidden()
                    .child(header)
                    .child(vlist)
            })
        }));

    view()
        .w_full()
        .gap(px(12.0))
        .child(sync_card)
        .child(unpriced_banner)
        .child(global_defaults_card)
        .child(rules_card)
}

fn global_pricing_defaults_card(app: AppStore) -> View {
    let draft = signal_with(Vec::<AppPricingConfig>::new(), SignalEquals::Never);
    let dirty = signal(false);
    let visible_keys = computed(move || {
        app.with_settings(|s| usage::usage_app_types_for_visible_tools(&s.visible_tools))
    });
    effect(move || {
        let visible_apps = visible_keys.get();
        let loaded = app.usage_app_pricing.get();
        if dirty.get_untracked() {
            return;
        }
        let next: Vec<AppPricingConfig> = visible_apps
            .into_iter()
            .map(|app_type| {
                loaded
                    .iter()
                    .find(|c| c.app_type == app_type)
                    .cloned()
                    .unwrap_or(AppPricingConfig {
                        app_type,
                        cost_multiplier: "1.0".into(),
                        pricing_model_source: "response".into(),
                    })
            })
            .collect();
        draft.set(next);
    });

    ui::card().p(px(14.0)).gap(px(10.0)).child(
        view()
            .w_full()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                view()
                    .gap(px(2.0))
                    .child(
                        text(move || app.raw("全局计费默认配置", "Global Pricing Defaults"))
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(
                        text(move || {
                            app.raw(
                                "当供应商未开启独立计费时，按各应用的默认倍率与计价模型来源结算",
                                "Applied when a provider has no custom billing override",
                            )
                        })
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(ui::app_button_icon(
                icons::CHECK_SVG,
                move || app.raw("保存全局配置", "Save Configuration"),
                ButtonVariant::Primary,
                ButtonSize::Sm,
                move || {
                    dirty.set(false);
                    app.save_app_pricing_configs(draft.get_untracked());
                },
            )),
    ).child(dynamic(move || {
        let apps = visible_keys.get();
        let len = apps.len();
        if len == 0 {
            return view();
        }
        untracked(|| {
            let header = view()
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(ui::table_th(app.raw("应用名称", "Application"), Some(190.0), false))
                .child(ui::table_th(app.raw("成本倍率", "Multiplier"), Some(104.0), false))
                .child(ui::table_th(app.raw("定价模型来源", "Model Source"), Some(210.0), false))
                .child(ui::table_th(app.raw("计费解析说明", "Description"), None, false));

            let rows: Vec<View> = apps
                .into_iter()
                .enumerate()
                .map(|(idx, app_type)| {
                    let (label, svg) = app_meta(&app_type);
                    let is_resp = move || {
                        draft.with(|v| v.get(idx).is_none_or(|c| c.pricing_model_source != "request"))
                    };
                    view()
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(ui::table_td(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(7.0))
                                .child(icons::icon(svg, 14.0, || theme().secondary))
                                .child(
                                    view()
                                        .child(
                                            text(label)
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::NORMAL)
                                                .text_color(move || theme().foreground),
                                        )
                                        .child(
                                            text(app_type)
                                                .text_size(px(10.0))
                                                .text_color(move || theme().muted_foreground),
                                        ),
                                ),
                            Some(190.0),
                            false,
                        ))
                        .child(ui::table_td(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    ui::app_input(
                                        move || {
                                            draft.with(|v| {
                                                v.get(idx)
                                                    .map(|c| c.cost_multiplier.clone())
                                                    .unwrap_or_else(|| "1.0".into())
                                            })
                                        },
                                        "1.0",
                                        move |val| {
                                            dirty.set(true);
                                            draft.update(|v| {
                                                if let Some(c) = v.get_mut(idx) {
                                                    c.cost_multiplier = val.to_owned();
                                                }
                                            });
                                        },
                                    )
                                    .on_submit(move |_: &str| {
                                        dirty.set(false);
                                        app.save_app_pricing_configs(draft.get_untracked());
                                    })
                                    .test_id(&format!("usage-global-mult-{idx}"))
                                    .h(px(28.0))
                                    .w(px(64.0)),
                                )
                                .child(
                                    text("x")
                                        .text_size(px(11.5))
                                        .text_color(move || theme().muted_foreground),
                                ),
                            Some(104.0),
                            false,
                        ))
                        .child(ui::table_td(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    ui::app_pill_button(
                                        move || app.raw("响应优先", "Response"),
                                        is_resp,
                                        move || {
                                            dirty.set(true);
                                            draft.update(|v| {
                                                if let Some(c) = v.get_mut(idx) {
                                                    c.pricing_model_source = "response".into();
                                                }
                                            });
                                        },
                                    )
                                    .h(px(28.0)),
                                )
                                .child(
                                    ui::app_pill_button(
                                        move || app.raw("请求模型", "Request"),
                                        move || !is_resp(),
                                        move || {
                                            dirty.set(true);
                                            draft.update(|v| {
                                                if let Some(c) = v.get_mut(idx) {
                                                    c.pricing_model_source = "request".into();
                                                }
                                            });
                                        },
                                    )
                                    .h(px(28.0)),
                                ),
                            Some(210.0),
                            false,
                        ))
                        .child(ui::table_td(
                            text(move || {
                                if is_resp() {
                                    app.raw(
                                        "优先使用响应返回模型计价，缺失时回退请求模型",
                                        "Uses response model first, falls back to request model",
                                    )
                                } else {
                                    app.raw(
                                        "固定按客户端发起请求时的模型计价",
                                        "Always prices using the client's requested model",
                                    )
                                }
                            })
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground)
                            .number_of_lines(1),
                            None,
                            false,
                        ))
                })
                .collect();

            ui::table_card(header, rows)
        })
    }))
}

pub fn usage_modals_overlay(app: AppStore) -> impl IntoElement {
    when(
        move || app.usage_pricing_dialog.with(Option::is_some),
        move || {
            let is_new = app.usage_pricing_dialog.with_untracked(|d| {
                d.as_ref().is_none_or(|x| {
                    let id = x.model_id.trim();
                    id.is_empty()
                        || !app
                            .usage_pricing
                            .with_untracked(|list| list.iter().any(|p| p.model_id == id))
                })
            });
            let title = if is_new {
                app.raw("添加模型定价", "Add Model Pricing")
            } else {
                app.raw("编辑模型定价", "Edit Model Pricing")
            };

            let body = view()
                .w_full()
                .gap(px(10.0))
                .child(
                    view()
                        .gap(px(4.0))
                        .child(ui::field_group(
                            move || app.raw("模型 ID（已规范化）", "Model ID (Normalized)"),
                            ui::app_input(
                                move || app.usage_pricing_dialog.with(|d| d.as_ref().map(|x| x.model_id.clone()).unwrap_or_default()),
                                "claude-sonnet-4-5",
                                move |v| app.usage_pricing_dialog.update(|d| { if let Some(x) = d.as_mut() { x.model_id = v.to_owned(); } }),
                            )
                            .on_submit(move |_: &str| app.save_model_pricing()),
                        ))
                        .child(
                            text(move || {
                                app.raw(
                                    "保存时会自动规范化 ID（去除 vendor/ 前缀、:variant 与 [1m] 后缀），并回填历史 $0 记录",
                                    "ID is normalized on save (strips vendor/, :variant, [1m]) and backfills historical $0 rows",
                                )
                            })
                            .text_size(px(10.5))
                            .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(ui::field_group(
                    move || app.raw("显示名称", "Display Name"),
                    ui::app_input(
                        move || app.usage_pricing_dialog.with(|d| d.as_ref().map(|x| x.display_name.clone()).unwrap_or_default()),
                        "Claude Sonnet 4.5",
                        move |v| app.usage_pricing_dialog.update(|d| { if let Some(x) = d.as_mut() { x.display_name = v.to_owned(); } }),
                    )
                    .on_submit(move |_: &str| app.save_model_pricing()),
                ))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .gap(px(10.0))
                        .child(view().flex_1().min_w(px(0.0)).child(ui::field_group(
                            move || app.raw("输入 $/1M", "Input $/1M"),
                            ui::app_input(
                                move || app.usage_pricing_dialog.with(|d| d.as_ref().map(|x| x.input_cost_per_million.clone()).unwrap_or_default()),
                                "3.0",
                                move |v| app.usage_pricing_dialog.update(|d| { if let Some(x) = d.as_mut() { x.input_cost_per_million = v.to_owned(); } }),
                            )
                            .on_submit(move |_: &str| app.save_model_pricing()),
                        )))
                        .child(view().flex_1().min_w(px(0.0)).child(ui::field_group(
                            move || app.raw("输出 $/1M", "Output $/1M"),
                            ui::app_input(
                                move || app.usage_pricing_dialog.with(|d| d.as_ref().map(|x| x.output_cost_per_million.clone()).unwrap_or_default()),
                                "15.0",
                                move |v| app.usage_pricing_dialog.update(|d| { if let Some(x) = d.as_mut() { x.output_cost_per_million = v.to_owned(); } }),
                            )
                            .on_submit(move |_: &str| app.save_model_pricing()),
                        ))),
                )
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .gap(px(10.0))
                        .child(view().flex_1().min_w(px(0.0)).child(ui::field_group(
                            move || app.raw("缓存读取 $/1M", "Cache Read $/1M"),
                            ui::app_input(
                                move || app.usage_pricing_dialog.with(|d| d.as_ref().map(|x| x.cache_read_cost_per_million.clone()).unwrap_or_default()),
                                "0.3",
                                move |v| app.usage_pricing_dialog.update(|d| { if let Some(x) = d.as_mut() { x.cache_read_cost_per_million = v.to_owned(); } }),
                            )
                            .on_submit(move |_: &str| app.save_model_pricing()),
                        )))
                        .child(view().flex_1().min_w(px(0.0)).child(ui::field_group(
                            move || app.raw("缓存写入 $/1M", "Cache Write $/1M"),
                            ui::app_input(
                                move || app.usage_pricing_dialog.with(|d| d.as_ref().map(|x| x.cache_creation_cost_per_million.clone()).unwrap_or_default()),
                                "3.75",
                                move |v| app.usage_pricing_dialog.update(|d| { if let Some(x) = d.as_mut() { x.cache_creation_cost_per_million = v.to_owned(); } }),
                            )
                            .on_submit(move |_: &str| app.save_model_pricing()),
                        ))),
                );

            ui::modal_dialog(
                "usage-pricing-dialog",
                title,
                500.0,
                480.0,
                move || app.usage_pricing_dialog.set(None),
                body,
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.usage_pricing_dialog.set(None),
                    ))
                    .child(ui::app_button(
                        move || app.raw("保存", "Save"),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || app.save_model_pricing(),
                    )),
            )
        },
    )
}

// ---------------------------------------------------------------------------
// Date Tick Thinning & Locale-Aware Formatting (GPUI parity)
// ---------------------------------------------------------------------------

fn detect_date_spans(trends: &[aitoolplus_core::usage::DailyStats]) -> (bool, bool) {
    let mut first_day: Option<String> = None;
    let mut first_year: Option<String> = None;
    let mut multi_day = false;
    let mut multi_year = false;

    for d in trends {
        let base = d.date.split("..").next().unwrap_or(&d.date);
        let day_part = base.split(['T', ' ']).next().unwrap_or(base);
        if day_part.len() >= 10 {
            let day = &day_part[..10];
            let yr = &day_part[..4];
            if let Some(ref fd) = first_day {
                if fd != day {
                    multi_day = true;
                }
            } else {
                first_day = Some(day.to_owned());
            }
            if let Some(ref fy) = first_year {
                if fy != yr {
                    multi_year = true;
                }
            } else {
                first_year = Some(yr.to_owned());
            }
        }
        if let Some((_, end)) = d.date.split_once("..")
            && end.len() >= 4
        {
            if let Some(ref fy) = first_year {
                if fy != &end[..4] {
                    multi_year = true;
                }
            }
        }
    }
    (multi_day, multi_year)
}

fn format_x_tick_date(
    raw: &str,
    range: UsageRangePreset,
    spans_multi_days: bool,
    spans_multi_years: bool,
) -> String {
    let start = raw.split("..").next().unwrap_or(raw);
    if range == UsageRangePreset::Today {
        if let Some((date_part, time_part)) = start.split_once('T').or_else(|| start.split_once(' ')) {
            let hhmm: String = time_part.chars().take(5).collect();
            if spans_multi_days && date_part.len() >= 10 {
                return format!("{}/{} {hhmm}", &date_part[5..7], &date_part[8..10]);
            }
            return hhmm;
        }
    }
    if start.len() >= 10 {
        if spans_multi_years {
            return format!("{}/{}/{}", &start[2..4], &start[5..7], &start[8..10]);
        }
        return format!("{}/{}", &start[5..7], &start[8..10]);
    }
    start.to_owned()
}

fn format_price_cell(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches('$').trim();
    if trimmed.is_empty() {
        "$0".into()
    } else {
        format!("${trimmed}")
    }
}

fn format_tooltip_date(raw: &str) -> String {
    if let Some((s, e)) = raw.split_once("..") {
        let s_fmt = s.replace('-', "/");
        let e_fmt = if e.len() >= 10 {
            if s.len() >= 4 && &s[..4] != &e[..4] {
                e.replace('-', "/")
            } else {
                format!("{}/{}", &e[5..7], &e[8..10])
            }
        } else {
            e.replace('-', "/")
        };
        return format!("{s_fmt} - {e_fmt}");
    }
    if let Some((d, t)) = raw.split_once('T').or_else(|| raw.split_once(' ')) {
        let hhmm: String = t.chars().take(5).collect();
        return format!("{} {hhmm}", d.replace('-', "/"));
    }
    raw.replace('-', "/")
}

/// Width-aware tick thinning with tail-gap protection matching GPUI `compute_x_tick_indices`.
fn compute_x_tick_indices(len: usize, plot_width: f32, multi_year: bool) -> Vec<usize> {
    if len == 0 {
        return Vec::new();
    }
    if len <= 2 {
        return (0..len).collect();
    }
    let min_px_per_tick = if multi_year { 110.0 } else { 85.0 };
    let width_cap = ((plot_width / min_px_per_tick).floor() as usize).clamp(3, 8);
    if len <= width_cap {
        return (0..len).collect();
    }
    let step = ((len - 1) as f32 / (width_cap - 1) as f32).ceil() as usize;
    let step = step.max(1);
    let mut idxs = Vec::new();
    let mut i = 0;
    while i < len {
        idxs.push(i);
        i += step;
    }
    let last = len - 1;
    let min_tail_gap = ((step as f32) * 0.5).ceil() as usize;
    if let Some(&prev) = idxs.last()
        && prev != last
        && last.saturating_sub(prev) >= min_tail_gap
    {
        idxs.push(last);
    }
    idxs
}

fn format_comma_u64(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn format_tokens_locale(n: u64, lang: Language) -> String {
    if crate::i18n::is_zh(lang) {
        if n >= 100_000_000 {
            format!("{:.2} 亿", n as f64 / 100_000_000.0)
        } else if n >= 10_000 {
            format!("{:.1} 万", n as f64 / 10_000.0)
        } else {
            format_comma_u64(n)
        }
    } else if n >= 1_000_000_000 {
        format!("{:.2}B", n as f64 / 1_000_000_000.0)
    } else if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        format_comma_u64(n)
    }
}

fn format_kpi_cost(val: f64) -> String {
    if !val.is_finite() || val == 0.0 {
        "$0.00".into()
    } else if val >= 0.01 {
        format!("${val:.2}")
    } else {
        format!("${val:.4}")
    }
}

fn format_y_axis_value(val: f64, metric: UsageChartMetric, lang: Language) -> String {
    if val <= 0.0 {
        return if metric == UsageChartMetric::Cost {
            "$0".into()
        } else {
            "0".into()
        };
    }
    match metric {
        UsageChartMetric::Cost => {
            if val >= 10.0 {
                format!("${val:.0}")
            } else if val >= 1.0 {
                format!("${val:.1}")
            } else {
                format!("${val:.2}")
            }
        }
        UsageChartMetric::Tokens => format_tokens_locale(val.round() as u64, lang),
        UsageChartMetric::Requests => {
            let n = val.round() as u64;
            if crate::i18n::is_zh(lang) && n >= 10_000 {
                format!("{:.1}万", n as f64 / 10_000.0)
            } else if !crate::i18n::is_zh(lang) && n >= 1_000 {
                format!("{:.1}K", n as f64 / 1_000.0)
            } else {
                format_comma_u64(n)
            }
        }
    }
}

fn nice_ceil(max_val: f64) -> f64 {
    if !max_val.is_finite() || max_val <= 0.0 {
        return 1.0;
    }
    let exp = max_val.log10().floor();
    let mag = 10.0_f64.powf(exp);
    let norm = max_val / mag;
    let nice = if norm <= 1.0 {
        1.0
    } else if norm <= 2.0 {
        2.0
    } else if norm <= 4.0 {
        4.0
    } else if norm <= 6.0 {
        6.0
    } else if norm <= 8.0 {
        8.0
    } else {
        10.0
    };
    nice * mag
}
