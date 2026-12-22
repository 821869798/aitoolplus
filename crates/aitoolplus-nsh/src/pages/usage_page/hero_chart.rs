//! Unified Overview Panel mirroring `cc-switch` v4:
//! - Top `usage_hero`: 4 clickable primary metric cells (Cost / Requests / Real Tokens / Cache Hit Rate)
//!   driving the chart/heatmap metric directly + collapsible 4-column breakdown row toggled by a
//!   centered circular chevron on the divider.
//! - Bottom panel: 53-week `usage_heatmap` when Range == All, or native `nsh_base::plot` trend chart.

use nsh_base::plot::{
    AxisPlacement, BandScale, BarCornerRadii, Curve, Scale, TickFormat, TooltipPlacement, area, bar,
    grid, line, plot, plot_axis,
};
use nsh_base::{button, theme};
use nsh_core::element::{RowAccessor, Rows};
use nsh_core::prelude::*;

use crate::store::{AppStore, UsageChartMetric, UsageChartType};
use crate::ui::{self, icons, theme as ut};

use super::format::{
    compute_x_tick_indices, currency_and_rate, daily_hit_rate_pct, detect_date_spans,
    format_comma_u64, format_hit_rate, format_money_compact, format_money_tooltip,
    format_tokens_locale, format_tooltip_date, format_x_tick_date, format_y_axis_value, nice_ceil,
};
use super::{heatmap, range_label};

pub fn overview_panel(app: AppStore) -> View {
    let is_all_sig = computed(move || app.usage_range.get().is_all());
    ui::card()
        .test_id("usage-chart-card")
        .p(px(0.0))
        .gap(px(0.0))
        .overflow_hidden()
        .child(usage_hero(app))
        .child(dynamic(move || {
            let is_all = is_all_sig.get();
            untracked(|| {
                if is_all {
                    heatmap::usage_heatmap(app)
                } else {
                    usage_trend_chart(app)
                }
            })
        }))
}

fn usage_hero(app: AppStore) -> View {
    let metric_cell = move |test_id: &'static str,
                            metric: UsageChartMetric,
                            label: SharedString,
                            value: SharedString,
                            val_tip: SharedString,
                            info_tip: Option<SharedString>,
                            has_left_border: bool| {
        let is_selected = move || app.usage_chart_metric.get() == metric;
        button()
            .test_id(test_id)
            .selected(is_selected)
            .tooltip(ui::app_tooltip(val_tip))
            .on_press(move || {
                app.usage_chart_metric.set(metric);
                app.usage_hovered_idx.set(None);
            })
            .flex_1()
            .min_w(px(140.0))
            .h(px(78.0))
            .relative()
            .px(px(16.0))
            .pt(px(12.0))
            .pb(px(16.0))
            .flex_col()
            .items_start()
            .justify_between()
            .style_when(move || has_left_border, |s| {
                s.border_l_1().border_color(move || theme().border)
            })
            .bg(move || {
                if is_selected() {
                    ut::accent_subtle()
                } else {
                    nsh_core::element::AdaptiveColor::TRANSPARENT
                }
            })
            .hover(move |s| {
                s.bg(move || {
                    if is_selected() {
                        ut::accent_subtle()
                    } else {
                        ut::row_hover()
                    }
                })
            })
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
            .child(when(is_selected, move || {
                view()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .h(px(2.0))
                    .bg(move || theme().primary)
            }))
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
                            .line_height(ui::safe_line_height(12.0))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || {
                                if is_selected() {
                                    theme().foreground
                                } else {
                                    theme().secondary
                                }
                            })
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
                    .line_height(ui::safe_line_height(22.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground)
                    .number_of_lines(1),
            )
    };

    let sub_metric = move |label: SharedString,
                           value: SharedString,
                           val_tip: SharedString,
                           has_left_border: bool| {
        view()
            .flex_1()
            .min_w(px(140.0))
            .px(px(16.0))
            .py(px(10.0))
            .gap(px(3.0))
            .style_when(move || has_left_border, |s| {
                s.border_l_1().border_color(move || theme().border)
            })
            .tooltip(ui::app_tooltip(val_tip))
            .child(
                text(label)
                    .text_size(px(11.0))
                    .line_height(ui::safe_line_height(11.0))
                    .text_color(move || theme().muted_foreground)
                    .number_of_lines(1),
            )
            .child(
                text(value)
                    .text_size(px(14.5))
                    .line_height(ui::safe_line_height(14.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().secondary)
                    .number_of_lines(1),
            )
    };

    view()
        .w_full()
        .relative()
        .border_b_1()
        .border_color(move || theme().border)
        .child(dynamic(move || {
            let lang = app.language();
            let sum_opt = app.usage_summary.get();
            let is_loading = sum_opt.is_none() && app.usage_refreshing.get();
            let s = sum_opt.unwrap_or_default();
            let is_empty = !is_loading && s.total_requests == 0;
            let (meta, rate) = currency_and_rate(app);

            let (cost, cost_tip) = if is_loading {
                ("…".into(), "…".into())
            } else if is_empty {
                ("—".into(), app.raw("当前范围无请求", "No requests in range").to_string())
            } else {
                let v = s.total_cost.parse::<f64>().unwrap_or(0.0);
                (
                    format_money_compact(v, meta, rate),
                    format_money_tooltip(v, meta, rate),
                )
            };
            let (reqs, reqs_tip) = if is_loading {
                ("…".into(), "…".into())
            } else if is_empty {
                ("—".into(), "—".into())
            } else {
                let r = format_comma_u64(s.total_requests);
                (r.clone(), r)
            };
            let (real_tok, real_tip) = if is_loading {
                ("…".into(), "…".into())
            } else if is_empty {
                ("—".into(), "—".into())
            } else {
                (
                    format_tokens_locale(s.real_total_tokens, lang),
                    format_comma_u64(s.real_total_tokens),
                )
            };
            let hit_known = s.total_input_tokens + s.total_cache_creation_tokens + s.total_cache_read_tokens > 0;
            let hit_rate = if is_loading {
                "…".into()
            } else if is_empty || !hit_known {
                "—".into()
            } else {
                format_hit_rate(s.cache_hit_rate)
            };
            let fmt_tok_pair = |n: u64| {
                if is_loading {
                    ("…".into(), "…".into())
                } else if is_empty {
                    ("—".into(), "—".into())
                } else {
                    (format_tokens_locale(n, lang), format_comma_u64(n))
                }
            };
            let (fresh_in, fresh_tip) = fmt_tok_pair(s.total_input_tokens);
            let (out_t, out_tip) = fmt_tok_pair(s.total_output_tokens);
            let (cache_w, cw_tip) = fmt_tok_pair(s.total_cache_creation_tokens);
            let (cache_r, cr_tip) = fmt_tok_pair(s.total_cache_read_tokens);

            untracked(|| {
                view()
                    .w_full()
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .flex_wrap()
                            .child(metric_cell(
                                "usage-hero-cost",
                                UsageChartMetric::Cost,
                                app.raw("总成本", "Total Cost"),
                                SharedString::from(cost),
                                SharedString::from(cost_tip),
                                None,
                                false,
                            ))
                            .child(metric_cell(
                                "usage-hero-requests",
                                UsageChartMetric::Requests,
                                app.raw("总请求数", "Total Requests"),
                                SharedString::from(reqs),
                                SharedString::from(reqs_tip),
                                None,
                                true,
                            ))
                            .child(metric_cell(
                                "usage-hero-tokens",
                                UsageChartMetric::Tokens,
                                app.raw("真实消耗 Tokens", "Real Tokens"),
                                SharedString::from(real_tok),
                                SharedString::from(real_tip),
                                Some(app.raw(
                                    "真实消耗 Tokens = 新增输入 + 输出 + 缓存写入 + 缓存命中",
                                    "Real Tokens = Fresh Input + Output + Cache Write + Cache Read",
                                )),
                                true,
                            ))
                            .child(metric_cell(
                                "usage-hero-hitrate",
                                UsageChartMetric::HitRate,
                                app.raw("缓存命中率", "Cache Hit Rate"),
                                SharedString::from(hit_rate.clone()),
                                SharedString::from(hit_rate),
                                Some(app.raw(
                                    "缓存命中率 = 缓存命中 / (新增输入 + 缓存写入 + 缓存命中)",
                                    "Cache Hit Rate = Cache Read / (Fresh Input + Cache Write + Cache Read)",
                                )),
                                true,
                            )),
                    )
                    .child(when(
                        move || app.usage_hero_more_open.get(),
                        move || {
                            view()
                                .test_id("usage-hero-submetrics")
                                .w_full()
                                .flex_row()
                                .flex_wrap()
                                .border_t_1()
                                .border_color(move || theme().border)
                                .pb(px(6.0))
                                .child(sub_metric(
                                    app.raw("新增输入", "Fresh Input"),
                                    SharedString::from(fresh_in.clone()),
                                    SharedString::from(fresh_tip.clone()),
                                    false,
                                ))
                                .child(sub_metric(
                                    app.raw("输出 Tokens", "Output"),
                                    SharedString::from(out_t.clone()),
                                    SharedString::from(out_tip.clone()),
                                    true,
                                ))
                                .child(sub_metric(
                                    app.raw("缓存写入", "Cache Write"),
                                    SharedString::from(cache_w.clone()),
                                    SharedString::from(cw_tip.clone()),
                                    true,
                                ))
                                .child(sub_metric(
                                    app.raw("缓存命中", "Cache Read"),
                                    SharedString::from(cache_r.clone()),
                                    SharedString::from(cr_tip.clone()),
                                    true,
                                ))
                        },
                    ))
            })
        }))
        // Centered circular chevron straddling the divider to toggle sub-metrics
        .child(
            view()
                .w_full()
                .h(px(0.0))
                .items_center()
                .justify_center()
                .child(
                    button()
                        .test_id("usage-hero-more")
                        .accessibility_label("Toggle token breakdown")
                        .tooltip(ui::app_tooltip(move || {
                            if app.usage_hero_more_open.get() {
                                app.raw("收起细分指标", "Hide breakdown")
                            } else {
                                app.raw("展开更多指标", "Show more metrics")
                            }
                        }))
                        .on_press(move || {
                            app.usage_hero_more_open.update(|v| *v = !*v);
                        })
                        .size(px(22.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(move || theme().card)
                        .border_1()
                        .border_color(move || theme().border)
                        .shadow_xs()
                        .hover(|s| s.bg(ut::row_hover))
                        .child(dynamic(move || {
                            let open = app.usage_hero_more_open.get();
                            let svg = if open {
                                icons::CHEVRON_UP_SVG
                            } else {
                                icons::CHEVRON_DOWN_SVG
                            };
                            untracked(|| icons::icon(svg, 11.5, || theme().secondary))
                        })),
                ),
        )
}

fn usage_trend_chart(app: AppStore) -> View {
    let plot_w = signal(820.0_f32);
    let type_items = vec![
        (UsageChartType::Bar, app.raw("柱状", "Bar")),
        (UsageChartType::Area, app.raw("面积", "Area")),
    ];

    view()
        .w_full()
        .min_w(px(0.0))
        .px(px(18.0))
        .pt(px(20.0))
        .pb(px(14.0))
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
                            .text_size(px(13.0))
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
                                .child(view().size(px(7.5)).rounded(px(2.0)).bg(move || theme().primary))
                                .child(
                                    text(move || match app.usage_chart_metric.get() {
                                        UsageChartMetric::Tokens => SharedString::from("Tokens"),
                                        UsageChartMetric::Requests => app.raw("请求数", "Requests"),
                                        UsageChartMetric::Cost => app.raw("成本", "Cost"),
                                        UsageChartMetric::HitRate => app.raw("缓存命中率", "Cache Hit Rate"),
                                    })
                                    .text_size(px(11.0))
                                    .text_color(move || theme().secondary),
                                ),
                        ),
                )
                .child(ui::segmented_tabs(
                    "usage-type",
                    type_items,
                    move || app.usage_chart_type.get(),
                    move |t| {
                        app.usage_chart_type.set(t);
                        let key = if t == UsageChartType::Area { "area" } else { "bar" };
                        app.update_settings(|s| s.usage_chart_type = key.into());
                    },
                )),
        )
        .child(dynamic(move || {
            let trends = app.usage_trends.get();
            let metric = app.usage_chart_metric.get();
            let chart_type = app.usage_chart_type.get();
            let range = app.usage_range.get_untracked();
            let lang = app.language();
            let (meta, rate) = currency_and_rate(app);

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
                                    "暂无趋势数据 — 点击「同步」按钮导入记录",
                                    "No trend data yet — click Sync to import logs",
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
                    UsageChartMetric::Tokens => d.total_tokens as f64,
                    UsageChartMetric::Requests => d.request_count as f64,
                    UsageChartMetric::Cost => d.total_cost.parse::<f64>().unwrap_or(0.0),
                    UsageChartMetric::HitRate => daily_hit_rate_pct(d).unwrap_or(0.0),
                })
                .collect();
            let len = values.len();
            let max_val = values.iter().copied().fold(0.0_f64, f64::max);
            let all_zero = max_val <= 0.0;
            let y_max = if metric == UsageChartMetric::HitRate {
                100.0
            } else {
                let min_floor = match metric {
                    UsageChartMetric::Tokens => 10_000.0,
                    UsageChartMetric::Requests => 10.0,
                    UsageChartMetric::Cost => 0.10,
                    UsageChartMetric::HitRate => 100.0,
                };
                nice_ceil((max_val * 1.15).max(min_floor))
            };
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
                SharedString::from(format_y_axis_value(val.max(0.0), metric, lang, meta, rate))
            });

            let x_scale = match chart_type {
                UsageChartType::Area => Scale::Point { reverse: false },
                UsageChartType::Bar => {
                    let mut band = BandScale::default();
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
                                    UsageChartMetric::Cost => format_money_compact(v, meta, rate),
                                    UsageChartMetric::HitRate => format_hit_rate(v / 100.0),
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
                    .h(px(184.0))
                    .relative()
                    .pl(px(58.0))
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
                            .left(px(58.0))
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
