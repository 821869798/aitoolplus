//! GitHub-style 53-week Usage Heatmap + inline Day / Range drilldown drawer
//! mirroring `farion1231/cc-switch` v4 `UsageHeatmap.tsx`.

use std::collections::HashMap;

use aitoolplus_core::usage::DailyStats;
use chrono::{Datelike, Local, NaiveDate, TimeZone};
use nsh_base::plot::{
    AxisPlacement, BandScale, BarCornerRadii, Scale, TickFormat, TooltipPlacement, bar, grid, plot,
    plot_axis,
};
use nsh_base::theme;
use nsh_core::element::{RowAccessor, Rows};
use nsh_core::prelude::*;

use crate::store::{AppStore, UsageChartMetric, UsageRangeSelection};
use crate::ui::{self, ButtonSize, ButtonVariant, icons, theme as ut};

use super::format::{
    currency_and_rate, daily_hit_rate_pct, format_comma_u64, format_hit_rate, format_money_compact,
    format_tokens_locale, format_y_axis_value, nice_ceil,
};

fn heat_value(stat: Option<&DailyStats>, metric: UsageChartMetric) -> Option<f64> {
    let d = stat?;
    match metric {
        UsageChartMetric::Cost => {
            let v = d.total_cost.parse::<f64>().unwrap_or(0.0);
            (v > 0.0).then_some(v)
        }
        UsageChartMetric::Requests => (d.request_count > 0).then_some(d.request_count as f64),
        UsageChartMetric::Tokens => (d.total_tokens > 0).then_some(d.total_tokens as f64),
        UsageChartMetric::HitRate => daily_hit_rate_pct(d),
    }
}

fn build_thresholds(values: &[Option<f64>]) -> [f64; 3] {
    let mut sorted: Vec<f64> = values.iter().copied().flatten().collect();
    if sorted.is_empty() {
        return [f64::INFINITY, f64::INFINITY, f64::INFINITY];
    }
    sorted.sort_by(|a, b| a.total_cmp(b));
    let at = |q: f64| sorted[((sorted.len() as f64 * q).floor() as usize).min(sorted.len() - 1)];
    [at(0.25), at(0.5), at(0.75)]
}

fn level_of(val: Option<f64>, thresholds: [f64; 3]) -> u8 {
    let Some(v) = val else {
        return 0;
    };
    if v <= thresholds[0] {
        1
    } else if v <= thresholds[1] {
        2
    } else if v <= thresholds[2] {
        3
    } else {
        4
    }
}

fn day_boundary_ts(day: NaiveDate, end: bool) -> i64 {
    let hms = if end { (23, 59, 59) } else { (0, 0, 0) };
    day.and_hms_opt(hms.0, hms.1, hms.2)
        .and_then(|n| {
            if end {
                Local.from_local_datetime(&n).latest()
            } else {
                Local.from_local_datetime(&n).earliest()
            }
        })
        .map(|dt| dt.timestamp())
        .unwrap_or(0)
}

pub fn usage_heatmap(app: AppStore) -> View {
    let hovered_tip: Signal<Option<SharedString>> = signal(None);
    let metric_label = move || match app.usage_chart_metric.get() {
        UsageChartMetric::Cost => app.raw("总成本", "Cost"),
        UsageChartMetric::Requests => app.raw("请求数", "Requests"),
        UsageChartMetric::Tokens => SharedString::from("Tokens"),
        UsageChartMetric::HitRate => app.raw("缓存命中率", "Cache Hit Rate"),
    };

    let has_earlier = move || {
        let Some(fd_str) = app.usage_first_date.get() else {
            return false;
        };
        let Ok(fd) = NaiveDate::parse_from_str(&fd_str, "%Y-%m-%d") else {
            return false;
        };
        let today = Local::now().date_naive();
        let this_mon = today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64);
        let default_start = this_mon - chrono::Duration::days(52 * 7);
        fd < default_start
    };

    let legend = {
        let mut row = view()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .child(
                text(move || app.raw("少", "Less"))
                    .text_size(px(10.5))
                    .text_color(move || theme().muted_foreground),
            );
        for lvl in 0..=4u8 {
            row = row.child(
                view()
                    .size(px(10.0))
                    .rounded(px(3.0))
                    .bg(move || ut::heat_level(lvl)),
            );
        }
        row.child(
            text(move || app.raw("多", "More"))
                .text_size(px(10.5))
                .text_color(move || theme().muted_foreground),
        )
    };

    view()
        .test_id("usage-heatmap")
        .w_full()
        .min_w(px(0.0))
        .px(px(18.0))
        .pt(px(20.0))
        .pb(px(16.0))
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || {
                                if app.usage_heatmap_show_earlier.get() {
                                    app.raw("用量热力图（全部历史）", "Usage Heatmap (All History)")
                                } else {
                                    app.raw("用量热力图（近 53 周）", "Usage Heatmap (53 Weeks)")
                                }
                            })
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                        )
                        .child(ui::badge(metric_label, ui::BadgeTone::Neutral))
                        .child(when(
                            move || hovered_tip.with(Option::is_some),
                            move || {
                                text(move || hovered_tip.get().unwrap_or_default())
                                    .text_size(px(11.0))
                                    .line_height(ui::safe_line_height(11.0))
                                    .text_color(move || theme().secondary)
                                    .number_of_lines(1)
                            },
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(when(has_earlier, move || {
                            ui::app_pill_button(
                                move || {
                                    if app.usage_heatmap_show_earlier.get() {
                                        app.raw("仅近 53 周", "Last 53w")
                                    } else {
                                        app.raw("显示更早年份", "Earlier Years")
                                    }
                                },
                                move || app.usage_heatmap_show_earlier.get(),
                                move || {
                                    app.usage_heatmap_show_earlier.update(|v| *v = !*v);
                                    app.refresh_usage();
                                },
                            )
                            .h(px(24.0))
                        }))
                        .child(
                            ui::app_pill_button(
                                move || app.raw("区间选择", "Range Select"),
                                move || app.usage_heatmap_range_mode.get(),
                                move || {
                                    app.usage_heatmap_range_mode.update(|v| *v = !*v);
                                },
                            )
                            .test_id("usage-heatmap-range-mode")
                            .h(px(24.0)),
                        )
                        .child(legend),
                ),
        )
        .child(dynamic(move || {
            let days = app.usage_heatmap_days.get();
            let metric = app.usage_chart_metric.get();
            let lang = app.language();
            let (cur_meta, cur_rate) = currency_and_rate(app);
            let today = Local::now().date_naive();

            let mut by_day: HashMap<NaiveDate, DailyStats> = HashMap::with_capacity(days.len());
            for d in days {
                if let Ok(nd) = NaiveDate::parse_from_str(&d.date, "%Y-%m-%d") {
                    by_day.insert(nd, d);
                }
            }

            let this_mon =
                today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64);
            let default_start = this_mon - chrono::Duration::days(52 * 7);
            let grid_start = if app.usage_heatmap_show_earlier.get() {
                by_day
                    .keys()
                    .copied()
                    .min()
                    .map(|d| {
                        let mon = d - chrono::Duration::days(d.weekday().num_days_from_monday() as i64);
                        mon.min(default_start)
                    })
                    .unwrap_or(default_start)
            } else {
                default_start
            };

            let total_weeks = ((this_mon.signed_duration_since(grid_start).num_days() / 7) + 1)
                .max(1) as usize;

            let mut raw_vals = Vec::with_capacity(total_weeks * 7);
            for w in 0..total_weeks {
                for dow in 0..7 {
                    let day = grid_start + chrono::Duration::days((w * 7 + dow) as i64);
                    if day > today {
                        raw_vals.push(None);
                    } else {
                        raw_vals.push(heat_value(by_day.get(&day), metric));
                    }
                }
            }
            let thresholds = build_thresholds(&raw_vals);
            let by_day_arc = std::sync::Arc::new(by_day);

            untracked(|| {
                let cell_sz = 13.0_f32;
                let cell_gap = 3.0_f32;
                let col_pitch = cell_sz + cell_gap;

                let weekday_col = view()
                    .flex_shrink_0()
                    .pt(px(18.0))
                    .pr(px(6.0))
                    .gap(px(cell_gap))
                    .child(view().h(px(cell_sz)).justify_center().child(
                        text(move || app.raw("周一", "Mon"))
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                    ))
                    .child(view().h(px(cell_sz)))
                    .child(view().h(px(cell_sz)).justify_center().child(
                        text(move || app.raw("周三", "Wed"))
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                    ))
                    .child(view().h(px(cell_sz)))
                    .child(view().h(px(cell_sz)).justify_center().child(
                        text(move || app.raw("周五", "Fri"))
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                    ))
                    .child(view().h(px(cell_sz)))
                    .child(view().h(px(cell_sz)).justify_center().child(
                        text(move || app.raw("周日", "Sun"))
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                    ));

                let mut month_row = view().flex_row().h(px(16.0)).items_center().gap(px(cell_gap));
                let mut weeks_row = view().flex_row().gap(px(cell_gap));
                let mut last_month: Option<u32> = None;

                for w in 0..total_weeks {
                    let week_start = grid_start + chrono::Duration::days((w * 7) as i64);
                    let m = week_start.month();
                    let next_month_soon = w == 0
                        && (1..=3).any(|off| {
                            (week_start + chrono::Duration::days(off * 7)).month() != m
                        });
                    let show_month = last_month != Some(m) && !next_month_soon;
                    last_month = Some(m);
                    let m_label = if show_month {
                        if crate::i18n::is_zh(lang) {
                            format!("{m}月")
                        } else {
                            week_start.format("%b").to_string()
                        }
                    } else {
                        String::new()
                    };
                    month_row = month_row.child(
                        view().w(px(cell_sz)).child(
                            (!m_label.is_empty()).then(|| {
                                text(m_label)
                                    .w(px(col_pitch * 3.0))
                                    .text_size(px(11.0))
                                    .text_color(move || theme().muted_foreground)
                                    .number_of_lines(1)
                            }),
                        ),
                    );

                    let mut col = view().gap(px(cell_gap));
                    for dow in 0..7 {
                        let day = week_start + chrono::Duration::days(dow as i64);
                        let future = day > today;
                        let stat = by_day_arc.get(&day);
                        let val = if future {
                            None
                        } else {
                            heat_value(stat, metric)
                        };
                        let lvl = level_of(val, thresholds);
                        let d_str = day.format("%Y-%m-%d").to_string();
                        let tip = if future {
                            d_str.clone()
                        } else {
                            let val_str = match (stat, metric) {
                                (Some(s), UsageChartMetric::Cost) => {
                                    let c = s.total_cost.parse::<f64>().unwrap_or(0.0);
                                    format_money_compact(c, cur_meta, cur_rate)
                                }
                                (Some(s), UsageChartMetric::Requests) => {
                                    if crate::i18n::is_zh(lang) {
                                        format!("{} 次请求", format_comma_u64(s.request_count))
                                    } else {
                                        format!("{} reqs", format_comma_u64(s.request_count))
                                    }
                                }
                                (Some(s), UsageChartMetric::Tokens) => {
                                    format!("{} Tokens", format_tokens_locale(s.total_tokens, lang))
                                }
                                (Some(s), UsageChartMetric::HitRate) => {
                                    daily_hit_rate_pct(s)
                                        .map(|p| format_hit_rate(p / 100.0))
                                        .unwrap_or_else(|| "—".into())
                                }
                                (None, _) => app.raw("无记录", "No usage").to_string(),
                            };
                            format!("{d_str} · {val_str}")
                        };
                        let is_selected = move || {
                            app.usage_heatmap_selection
                                .get()
                                .is_some_and(|(s, e)| day >= s && day <= e)
                        };
                        let is_endpoint = move || {
                            app.usage_heatmap_selection
                                .get()
                                .is_some_and(|(s, e)| day == s || day == e)
                        };

                        let mut cell = view()
                            .size(px(cell_sz))
                            .rounded(px(3.0))
                            .bg(move || ut::heat_level(lvl));
                        if future {
                            cell = cell.opacity(0.28);
                        } else {
                            let tip_shared = SharedString::from(tip);
                            cell = cell
                                .on_mouse_enter(move |_: &MouseEvent| {
                                    hovered_tip.set(Some(tip_shared.clone()));
                                })
                                .on_press(move || {
                                    let range_mode = app.usage_heatmap_range_mode.get_untracked();
                                    let cur = app.usage_heatmap_selection.get_untracked();
                                    let next = if range_mode {
                                        match cur {
                                            Some((s, e)) if s == e && s != day => {
                                                if s <= day {
                                                    Some((s, day))
                                                } else {
                                                    Some((day, s))
                                                }
                                            }
                                            _ => Some((day, day)),
                                        }
                                    } else if cur == Some((day, day)) {
                                        None
                                    } else {
                                        Some((day, day))
                                    };
                                    app.usage_heatmap_selection.set(next);
                                    if let Some((s, e)) = next {
                                        app.load_heatmap_selection_trends(s, e);
                                    } else {
                                        app.usage_heatmap_drawer_trends.set(Vec::new());
                                    }
                                })
                                .style_when(is_selected, move |s| {
                                    let edge = is_endpoint();
                                    s.outline(px(1.5)).outline_color(move || {
                                        if edge {
                                            theme().foreground
                                        } else {
                                            ut::chart_usage()
                                        }
                                    })
                                })
                                .hover(|s| {
                                    s.outline(px(1.5)).outline_color(ut::chart_usage)
                                });
                        }
                        if day == today {
                            cell = cell.test_id("usage-heatmap-today");
                        } else if stat.is_some_and(|s| s.request_count > 0) {
                            cell = cell.test_id(&format!("usage-hm-{d_str}"));
                        }
                        col = col.child(cell);
                    }
                    weeks_row = weeks_row.child(col);
                }

                let weeks_row = weeks_row.on_mouse_leave(move |_: &MouseEvent| hovered_tip.set(None));
                let grid_body = view()
                    .w_full()
                    .min_w(px(0.0))
                    .child(
                        scroll()
                            .horizontal()
                            .w_full()
                            .child(
                                view()
                                    .flex_row()
                                    .items_start()
                                    .pb(px(6.0))
                                    .child(weekday_col)
                                    .child(view().gap(px(2.0)).child(month_row).child(weeks_row)),
                            ),
                    );

                grid_body
            })
        }))
        .child(heatmap_selection_drawer(app))
}

fn heatmap_selection_drawer(app: AppStore) -> impl IntoElement {
    dynamic(move || {
        let Some((start, end)) = app.usage_heatmap_selection.get() else {
            return view();
        };
        let is_single = start == end;
        let heading = if is_single {
            start.format("%Y-%m-%d").to_string()
        } else {
            format!("{} – {}", start.format("%Y-%m-%d"), end.format("%Y-%m-%d"))
        };

        let mut total_req: u64 = 0;
        let mut total_cost: f64 = 0.0;
        let mut total_in: u64 = 0;
        let mut total_out: u64 = 0;
        let mut total_cc: u64 = 0;
        let mut total_cr: u64 = 0;
        app.usage_heatmap_days.with_untracked(|days| {
            for d in days {
                if let Ok(nd) = NaiveDate::parse_from_str(&d.date, "%Y-%m-%d")
                    && nd >= start
                    && nd <= end
                {
                    total_req += d.request_count;
                    total_cost += d.total_cost.parse::<f64>().unwrap_or(0.0);
                    total_in += d.total_input_tokens;
                    total_out += d.total_output_tokens;
                    total_cc += d.total_cache_creation_tokens;
                    total_cr += d.total_cache_read_tokens;
                }
            }
        });
        let total_tokens = total_in + total_out + total_cc + total_cr;
        let cacheable = total_in + total_cc + total_cr;
        let hit_rate_str = if cacheable > 0 {
            format_hit_rate(total_cr as f64 / cacheable as f64)
        } else {
            "—".into()
        };

        let mini_metric = move |label: SharedString, value: SharedString| {
            view()
                .flex_1()
                .min_w(px(110.0))
                .gap(px(2.0))
                .child(
                    text(label)
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    text(value)
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
        };

        untracked(|| {
            view()
                .test_id("usage-heatmap-drawer")
                .w_full()
                .p(px(12.0))
                .gap(px(12.0))
                .rounded(px(10.0))
                .bg(move || theme().sidebar)
                .border_1()
                .border_color(move || theme().border)
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(icons::icon(icons::CALENDAR_SVG, 14.0, || theme().muted_foreground))
                                .child(
                                    text(heading)
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground),
                                )
                                .child(ui::badge(
                                    if is_single {
                                        app.raw("按小时", "Hourly")
                                    } else {
                                        app.raw("按天", "Daily")
                                    },
                                    ui::BadgeTone::Neutral,
                                )),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    ui::app_button_icon(
                                        icons::FILTER_SVG,
                                        move || app.raw("应用到主筛选", "Apply to Filter"),
                                        ButtonVariant::Secondary,
                                        ButtonSize::Sm,
                                        move || {
                                            app.usage_range.set(UsageRangeSelection::Custom {
                                                start_ts: day_boundary_ts(start, false),
                                                end_ts: day_boundary_ts(end, true),
                                            });
                                            app.usage_page_num.set(0);
                                            app.usage_heatmap_selection.set(None);
                                            app.refresh_usage();
                                        },
                                    )
                                    .test_id("usage-heatmap-apply-range"),
                                )
                                .child(ui::app_icon_button(
                                    icons::X_SVG,
                                    "Close",
                                    false,
                                    move || {
                                        app.usage_heatmap_selection.set(None);
                                        app.usage_heatmap_drawer_trends.set(Vec::new());
                                    },
                                )),
                        ),
                )
                .child(dynamic(move || {
                    let lang = app.language();
                    let (meta, rate) = currency_and_rate(app);
                    let cost_str = if total_req == 0 {
                        "—".into()
                    } else {
                        format_money_compact(total_cost, meta, rate)
                    };
                    let req_str = if total_req == 0 {
                        "—".into()
                    } else {
                        format_comma_u64(total_req)
                    };
                    let tok_str = if total_req == 0 {
                        "—".into()
                    } else {
                        format_tokens_locale(total_tokens, lang)
                    };
                    untracked(|| {
                        view()
                            .w_full()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(10.0))
                            .child(mini_metric(app.raw("总成本", "Total Cost"), SharedString::from(cost_str)))
                            .child(mini_metric(app.raw("请求数", "Requests"), SharedString::from(req_str)))
                            .child(mini_metric(app.raw("真实 Tokens", "Real Tokens"), SharedString::from(tok_str)))
                            .child(mini_metric(app.raw("缓存命中率", "Cache Hit Rate"), SharedString::from(hit_rate_str.clone())))
                    })
                }))
                .child(dynamic(move || {
                    if app.usage_heatmap_drawer_loading.get() {
                        return untracked(|| {
                            view()
                                .w_full()
                                .h(px(110.0))
                                .items_center()
                                .justify_center()
                                .child(icons::spinner(16.0, || theme().muted_foreground))
                        });
                    }
                    let list = app.usage_heatmap_drawer_trends.get();
                    if list.is_empty() {
                        return view();
                    }
                    let metric = app.usage_chart_metric.get();
                    let lang = app.language();
                    let (meta, rate) = currency_and_rate(app);
                    let values: Vec<f64> = list
                        .iter()
                        .map(|d| match metric {
                            UsageChartMetric::Cost => d.total_cost.parse::<f64>().unwrap_or(0.0),
                            UsageChartMetric::Requests => d.request_count as f64,
                            UsageChartMetric::Tokens => d.total_tokens as f64,
                            UsageChartMetric::HitRate => daily_hit_rate_pct(d).unwrap_or(0.0),
                        })
                        .collect();
                    let len = values.len();
                    let max_val = values.iter().copied().fold(0.0_f64, f64::max);
                    if max_val <= 0.0 {
                        return untracked(|| {
                            view()
                                .w_full()
                                .py(px(16.0))
                                .items_center()
                                .justify_center()
                                .child(
                                    text(move || {
                                        app.raw(
                                            "所选时段无明细数据（超保留期日期仅显示日汇总）",
                                            "No detailed trend data for this range",
                                        )
                                    })
                                    .text_size(px(11.5))
                                    .text_color(move || theme().muted_foreground),
                                )
                        });
                    }
                    let y_max = if metric == UsageChartMetric::HitRate {
                        100.0
                    } else {
                        nice_ceil((max_val * 1.15).max(match metric {
                            UsageChartMetric::Tokens => 1000.0,
                            UsageChartMetric::Requests => 4.0,
                            UsageChartMetric::Cost => 0.04,
                            UsageChartMetric::HitRate => 100.0,
                        }))
                    };
                    let y_ticks = vec![0.0, y_max];
                    let labels: Vec<String> = list
                        .iter()
                        .map(|d| {
                            if let Some((_, t)) = d.date.split_once('T') {
                                t.chars().take(5).collect()
                            } else if d.date.len() >= 10 {
                                format!("{}/{}", &d.date[5..7], &d.date[8..10])
                            } else {
                                d.date.clone()
                            }
                        })
                        .collect();
                    let tip_labels = labels.clone();
                    let tip_vals = values.clone();
                    let x_ticks: Vec<f64> = if len <= 8 {
                        (0..len).map(|i| i as f64).collect()
                    } else {
                        let step = (len / 6).max(1);
                        let mut ts: Vec<f64> = (0..len).step_by(step).map(|i| i as f64).collect();
                        if ts.last().copied() != Some((len - 1) as f64) {
                            ts.push((len - 1) as f64);
                        }
                        ts
                    };
                    let rows = Rows::from_columns(len, [(SharedString::from("y"), values)]);
                    let x_fmt = TickFormat::from_fn(move |v, _| {
                        let i = v.round().clamp(0.0, labels.len().saturating_sub(1) as f64) as usize;
                        SharedString::from(labels.get(i).cloned().unwrap_or_default())
                    });
                    let y_fmt = TickFormat::from_fn(move |v, _| {
                        SharedString::from(format_y_axis_value(v.max(0.0), metric, lang, meta, rate))
                    });
                    let hovered = signal(0usize);
                    let tip = view()
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(move || theme().popover)
                        .border_1()
                        .border_color(move || theme().border)
                        .shadow_sm()
                        .child(
                            text(move || {
                                let i = hovered.get();
                                let lbl = tip_labels.get(i).cloned().unwrap_or_default();
                                let v = tip_vals.get(i).copied().unwrap_or(0.0);
                                let vs = match metric {
                                    UsageChartMetric::Cost => format_money_compact(v, meta, rate),
                                    UsageChartMetric::Requests => format_comma_u64(v.round().max(0.0) as u64),
                                    UsageChartMetric::Tokens => format_tokens_locale(v.round().max(0.0) as u64, lang),
                                    UsageChartMetric::HitRate => format_hit_rate(v / 100.0),
                                };
                                format!("{lbl} · {vs}")
                            })
                            .text_size(px(11.0))
                            .text_color(move || theme().popover_foreground),
                        );

                    let mut band = BandScale::default();
                    band.padding_inner = nsh_core::geometry::Percentage(0.32);
                    band.padding_outer = nsh_core::geometry::Percentage(0.15);
                    band.max_band_width = Some(px(28.0));

                    untracked(|| {
                        view()
                            .w_full()
                            .h(px(124.0))
                            .pl(px(52.0))
                            .pr(px(12.0))
                            .pt(px(8.0))
                            .pb(px(24.0))
                            .child(
                                plot()
                                    .w_full()
                                    .h_full()
                                    .data(rows)
                                    .y(Some(RowAccessor::key("y")))
                                    .x_scale(Some(Scale::Band(band)))
                                    .y_scale(Some(Scale::Linear {
                                        domain: Some([0.0, y_max]),
                                        reverse: false,
                                    }))
                                    .on_hover_change(move |idx: &Option<u32>| {
                                        if let Some(n) = idx {
                                            hovered.set(*n as usize);
                                        }
                                    })
                                    .tooltip_placement(TooltipPlacement::Pointer)
                                    .tooltip_content(tip)
                                    .child(grid().y(Some(y_ticks.clone())).app_class("stroke-border"))
                                    .child(bar().corner_radii(BarCornerRadii::from(
                                        nsh_core::geometry::Corners {
                                            top_left: px(2.0),
                                            top_right: px(2.0),
                                            bottom_right: px(0.0),
                                            bottom_left: px(0.0),
                                        },
                                    )).fill_color(ut::chart_usage))
                                    .child(
                                        plot_axis()
                                            .placement(AxisPlacement::Bottom)
                                            .tick_values(Some(x_ticks))
                                            .format(Some(x_fmt))
                                            .label_class(Some(SharedString::from("text-[11px] text-muted-foreground pt-1")))
                                            .line_class(Some(SharedString::from("h-px bg-input"))),
                                    )
                                    .child(
                                        plot_axis()
                                            .placement(AxisPlacement::Left)
                                            .tick_values(Some(y_ticks))
                                            .format(Some(y_fmt))
                                            .label_class(Some(SharedString::from("text-[11px] text-muted-foreground pr-1.5")))
                                            .line_class(Some(SharedString::from("w-px bg-input"))),
                                    ),
                            )
                    })
                }))
        })
    })
}
