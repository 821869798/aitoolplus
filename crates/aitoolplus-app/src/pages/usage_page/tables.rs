//! Unified Detail Panel mirroring `cc-switch` v4:
//! - Header tabs with count badges (`请求日志`, `来源统计`, `模型统计`, `价格设置`)
//! - Trailing status filter popover & custom columns visibility menu on Logs tab
//! - Clickable Request Log rows opening `RequestDetailDrawer`
//! - Sortable Provider Stats & Model Stats tables with cache hit rate, exact/estimated tok/s,
//!   median TTFT, and pagination

use std::collections::BTreeMap;

use aitoolplus_core::usage::{ModelStats, ProviderStats, RequestLogDetail};
use nsh_base::{PopoverEvent, button, popover, theme};
use nsh_core::prelude::*;

use crate::store::{AppStore, SortDir, UsageStatsSortKey, UsageSubTab};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

use super::app_meta;
use super::format::{
    currency_and_rate, detect_pricing_marks, format_comma_u64, format_hit_rate, format_latency_ms,
    format_money, format_reasoning_effort, format_speed_tok_s, format_tokens_locale, format_ttft_ms,
    format_usage_provider_label, usage_provider_tooltip,
};
use super::pricing;

struct LogColSpec {
    id: &'static str,
    zh: &'static str,
    en: &'static str,
    default_visible: bool,
    locked: bool,
    width: Option<f32>,
    align_end: bool,
}

const LOG_COLUMNS: &[LogColSpec] = &[
    LogColSpec { id: "time", zh: "时间", en: "Time", default_visible: true, locked: true, width: Some(92.0), align_end: false },
    LogColSpec { id: "app", zh: "应用", en: "App", default_visible: true, locked: false, width: Some(96.0), align_end: false },
    LogColSpec { id: "provider", zh: "供应商", en: "Provider", default_visible: true, locked: false, width: Some(96.0), align_end: false },
    LogColSpec { id: "model", zh: "模型", en: "Model", default_visible: true, locked: false, width: None, align_end: false },
    LogColSpec { id: "cost", zh: "费用", en: "Cost", default_visible: true, locked: false, width: Some(68.0), align_end: true },
    LogColSpec { id: "fresh_input", zh: "输入", en: "Input", default_visible: true, locked: false, width: Some(64.0), align_end: true },
    LogColSpec { id: "output", zh: "输出", en: "Output", default_visible: true, locked: false, width: Some(58.0), align_end: true },
    LogColSpec { id: "cache_read", zh: "缓存", en: "Cache R", default_visible: true, locked: false, width: Some(64.0), align_end: true },
    LogColSpec { id: "cache_write", zh: "写入", en: "Cache W", default_visible: false, locked: false, width: Some(64.0), align_end: true },
    LogColSpec { id: "hit_rate", zh: "命中率", en: "Hit Rate", default_visible: false, locked: false, width: Some(62.0), align_end: true },
    LogColSpec { id: "speed", zh: "速度", en: "Speed", default_visible: true, locked: false, width: Some(74.0), align_end: true },
    LogColSpec { id: "first_token", zh: "首字", en: "TTFT", default_visible: true, locked: false, width: Some(52.0), align_end: true },
    LogColSpec { id: "duration", zh: "耗时", en: "Duration", default_visible: false, locked: false, width: Some(60.0), align_end: true },
    LogColSpec { id: "status", zh: "状态", en: "Status", default_visible: false, locked: false, width: Some(54.0), align_end: true },
    LogColSpec { id: "source", zh: "渠道", en: "Source", default_visible: false, locked: false, width: Some(68.0), align_end: true },
];

fn is_col_visible(spec: &LogColSpec, overrides: &BTreeMap<String, bool>) -> bool {
    if spec.locked {
        return true;
    }
    overrides
        .get(spec.id)
        .copied()
        .unwrap_or(spec.default_visible)
}

fn calc_log_speed(log: &RequestLogDetail) -> (Option<String>, bool) {
    let is_ok = (200..300).contains(&log.status_code);
    if !is_ok {
        return (None, false);
    }
    let is_proxy = log
        .data_source
        .as_deref()
        .is_none_or(|s| s.trim().is_empty() || s == "proxy" || s == "gateway");
    let total_ms = log.duration_ms.unwrap_or(log.latency_ms);
    if is_proxy {
        if let Some(ttft) = log.first_token_ms
            && log.output_tokens >= 100
            && total_ms > ttft
        {
            return (format_speed_tok_s(log.output_tokens.into(), total_ms - ttft, false), false);
        }
    } else if log.output_tokens >= 200 && total_ms > 0 {
        return (format_speed_tok_s(log.output_tokens.into(), total_ms, true), true);
    }
    (None, false)
}

pub fn detail_panel(app: AppStore) -> View {
    ui::card()
        .p(px(0.0))
        .gap(px(0.0))
        .overflow_hidden()
        .child(detail_panel_header(app))
        .child(dynamic(move || {
            let tab = app.usage_subtab.get();
            untracked(|| match tab {
                UsageSubTab::Logs => logs_tab(app),
                UsageSubTab::Providers => providers_tab(app),
                UsageSubTab::Models => models_tab(app),
                UsageSubTab::Pricing => view().p(px(14.0)).child(pricing::pricing_tab(app)),
            })
        }))
}

fn detail_panel_header(app: AppStore) -> View {
    let tabs: &[(UsageSubTab, usize, &str, &str)] = &[
        (UsageSubTab::Logs, 0, "请求日志", "Request Logs"),
        (UsageSubTab::Providers, 1, "供应商统计", "Providers"),
        (UsageSubTab::Models, 2, "模型统计", "Models"),
        (UsageSubTab::Pricing, 3, "价格设置", "Pricing"),
    ];

    let mut tab_row = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(2.0));

    for &(tab_val, idx, zh, en) in tabs {
        let is_on = move || app.usage_subtab.get() == tab_val;
        let count_sig = move || match tab_val {
            UsageSubTab::Logs => app.usage_logs.with(|l| l.total as usize),
            UsageSubTab::Providers => app.usage_provider_stats.with(Vec::len),
            UsageSubTab::Models => app.usage_model_stats.with(Vec::len),
            UsageSubTab::Pricing => app.usage_pricing.with(Vec::len),
        };
        tab_row = tab_row.child(
            button()
                .test_id(&format!("usage-subtab-tab-{idx}"))
                .selected(is_on)
                .on_press(move || {
                    app.usage_subtab.set(tab_val);
                    if tab_val == UsageSubTab::Pricing {
                        app.refresh_usage_pricing_only();
                    }
                })
                .h(px(44.0))
                .px(px(12.0))
                .relative()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .hover(|s| s.bg(ut::row_hover))
                .child(
                    text(move || app.raw(zh, en))
                        .text_size(px(12.0))
                        .line_height(ui::safe_line_height(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || {
                            if is_on() {
                                theme().foreground
                            } else {
                                theme().secondary
                            }
                        })
                        .number_of_lines(1),
                )
                .child(dynamic(move || {
                    let n = count_sig();
                    if n == 0 && tab_val != UsageSubTab::Logs {
                        return view();
                    }
                    let txt = format_comma_u64(n as u64);
                    untracked(|| {
                        view().child(
                            text(txt)
                                .font_family(ui::mono_font_family())
                                .text_size(px(11.0))
                                .line_height(ui::safe_line_height(11.0))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(move || {
                                    if is_on() {
                                        theme().secondary
                                    } else {
                                        theme().muted_foreground
                                    }
                                }),
                        )
                    })
                }))
                .child(when(is_on, move || {
                    view()
                        .absolute()
                        .bottom(px(0.0))
                        .left(px(10.0))
                        .right(px(10.0))
                        .h(px(2.0))
                        .rounded(px(1.0))
                        .bg(move || theme().foreground)
                })),
        );
    }

    let trailing = when(
        move || app.usage_subtab.get() == UsageSubTab::Logs,
        move || {
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .pr(px(10.0))
                .child(status_filter_popover(app))
                .child(view().w(px(1.0)).h(px(16.0)).bg(move || theme().border))
                .child(columns_menu_popover(app))
        },
    );

    view()
        .w_full()
        .min_h(px(44.0))
        .pl(px(4.0))
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .border_b_1()
        .border_color(move || theme().border)
        .child(tab_row)
        .child(trailing)
}

fn status_filter_popover(app: AppStore) -> View {
    let open = signal(false);
    let opts: &[(Option<u16>, &str, &str)] = &[
        (None, "全部状态", "All Status"),
        (Some(200), "200 成功", "200 OK"),
        (Some(400), "400 请求错误", "400 Bad Request"),
        (Some(401), "401 未授权", "401 Unauthorized"),
        (Some(429), "429 限流", "429 Rate Limit"),
        (Some(500), "500 服务错误", "500 Server Error"),
    ];
    let has_filter = move || app.usage_status_filter.get().is_some();

    let trigger = button()
        .test_id("usage-status-filter-btn")
        .h(px(28.0))
        .px(px(8.0))
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .rounded(px(6.0))
        .bg(move || {
            if has_filter() {
                ut::accent_subtle()
            } else {
                nsh_core::element::AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(ut::row_hover))
        .child(icons::icon(icons::FILTER_SVG, 12.5, move || {
            if has_filter() {
                ut::accent_text()
            } else {
                theme().muted_foreground
            }
        }))
        .child(
            text(move || match app.usage_status_filter.get() {
                None => app.raw("状态码", "Status"),
                Some(code) => app.raw(&format!("状态 · {code}"), &format!("Status · {code}")),
            })
            .text_size(px(11.5))
            .line_height(ui::safe_line_height(11.5))
            .font_weight(FontWeight::NORMAL)
            .text_color(move || {
                if has_filter() {
                    ut::accent_text()
                } else {
                    theme().secondary
                }
            }),
        )
        .child(icons::icon(icons::CHEVRON_DOWN_SVG, 11.0, || theme().muted_foreground));

    let mut menu = view().w_full().gap(px(1.0));
    for &(code, zh, en) in opts {
        let is_on = move || app.usage_status_filter.get() == code;
        menu = menu.child(
            button()
                .on_press(move || {
                    app.usage_status_filter.set(code);
                    app.usage_page_num.set(0);
                    open.set(false);
                    app.refresh_usage_logs_only();
                })
                .w_full()
                .h(px(28.0))
                .px(px(8.0))
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .rounded(px(6.0))
                .hover(|s| s.bg(ut::row_hover))
                .child(
                    view().w(px(12.0)).items_center().justify_center().child(when(is_on, move || {
                        icons::icon(icons::CHECK_SVG, 11.5, ut::accent_text)
                    })),
                )
                .child(
                    text(move || app.raw(zh, en))
                        .text_size(px(12.0))
                        .line_height(ui::safe_line_height(12.0))
                        .text_color(move || theme().popover_foreground),
                ),
        );
    }

    view().child(
        popover()
            .open(move || Some(open.get()))
            .on_open_change(move |ev: &PopoverEvent| {
                if let PopoverEvent::OpenChange(next, _) = ev {
                    open.set(*next);
                }
            })
            .placement(Placement::Bottom)
            .align(Align::End)
            .offset(px(5.0))
            .close_on_escape(true)
            .close_on_press_outside(true)
            .popup_style(|s| {
                s.w(px(164.0))
                    .p(px(4.0))
                    .rounded(px(10.0))
                    .bg(move || theme().popover)
                    .border_1()
                    .border_color(move || theme().border)
                    .shadow_lg()
            })
            .trigger(trigger)
            .child(menu),
    )
}

fn columns_menu_popover(app: AppStore) -> View {
    let open = signal(false);
    let trigger = ui::app_icon_button_tip(
        icons::COLUMNS_SVG,
        "Columns",
        move || app.raw("自定义显示列", "Customize columns"),
        false,
        || {},
    )
    .test_id("usage-log-columns-btn");

    let mut menu = view().test_id("usage-log-columns-menu").w_full().gap(px(1.0)).child(
        text(move || app.raw("显示的列", "Visible Columns"))
            .px(px(8.0))
            .py(px(4.0))
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || theme().muted_foreground),
    );
    for spec in LOG_COLUMNS {
        if spec.locked {
            continue;
        }
        let col_id = spec.id;
        let def_vis = spec.default_visible;
        let zh = spec.zh;
        let en = spec.en;
        let checked = move || {
            app.usage_log_columns.with(|cols| {
                cols.get(col_id).copied().unwrap_or(def_vis)
            })
        };
        menu = menu.child(
            button()
                .test_id(&format!("usage-col-toggle-{col_id}"))
                .on_press(move || {
                    app.update_settings(|s| {
                        let cur = s.usage_log_columns.get(col_id).copied().unwrap_or(def_vis);
                        let next = !cur;
                        if next == def_vis {
                            s.usage_log_columns.remove(col_id);
                        } else {
                            s.usage_log_columns.insert(col_id.to_string(), next);
                        }
                    });
                })
                .w_full()
                .h(px(28.0))
                .px(px(8.0))
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .rounded(px(6.0))
                .hover(|s| s.bg(ut::row_hover))
                .child(
                    view().w(px(12.0)).items_center().justify_center().child(when(checked, move || {
                        icons::icon(icons::CHECK_SVG, 11.5, ut::accent_text)
                    })),
                )
                .child(
                    text(move || app.raw(zh, en))
                        .text_size(px(12.0))
                        .line_height(ui::safe_line_height(12.0))
                        .text_color(move || theme().popover_foreground),
                ),
        );
    }

    view().child(
        popover()
            .open(move || Some(open.get()))
            .on_open_change(move |ev: &PopoverEvent| {
                if let PopoverEvent::OpenChange(next, _) = ev {
                    open.set(*next);
                }
            })
            .placement(Placement::Bottom)
            .align(Align::End)
            .offset(px(5.0))
            .close_on_escape(true)
            .close_on_press_outside(true)
            .popup_style(|s| {
                s.w(px(164.0))
                    .p(px(4.0))
                    .rounded(px(10.0))
                    .bg(move || theme().popover)
                    .border_1()
                    .border_color(move || theme().border)
                    .shadow_lg()
            })
            .trigger(trigger)
            .child(menu),
    )
}

fn logs_tab(app: AppStore) -> View {
    view().w_full().child(dynamic(move || {
        let page_data = app.usage_logs.get();
        let col_overrides = app.usage_log_columns.get();
        let (meta, rate) = currency_and_rate(app);
        let lang = app.language();

        if page_data.data.is_empty() {
            let cur_page = page_data.page;
            return untracked(|| {
                view()
                    .w_full()
                    .p(px(20.0))
                    .gap(px(8.0))
                    .items_center()
                    .child(ui::empty_state(
                        icons::FILE_TEXT_SVG,
                        move || app.raw("暂无请求日志", "No request logs"),
                        move || {
                            app.raw(
                                "调整筛选条件或点击上方“同步”按钮导入记录",
                                "Adjust filters or click Sync above to import records",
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
                                app.refresh_usage_logs_only();
                            },
                        )
                    }))
            });
        }

        let total = page_data.total;
        let page = page_data.page;
        let page_size = page_data.page_size.max(1);
        let total_pages = (total.max(1) + page_size - 1) / page_size;
        let items = page_data.data;
        let active_cols: Vec<&'static LogColSpec> = LOG_COLUMNS
            .iter()
            .filter(|c| is_col_visible(c, &col_overrides))
            .collect();

        untracked(|| {
            let mut header = view()
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .bg(ut::table_header)
                .border_b_1()
                .border_color(move || theme().border)
                .flex_row()
                .items_center()
                .gap(px(8.0));
            for col in &active_cols {
                header = header.child(ui::table_th(app.raw(col.zh, col.en), col.width, col.align_end));
            }

            let mut body = view().w_full();
            for (row_idx, log) in items.into_iter().enumerate() {
                let log_click = log.clone();
                let mut row = button()
                    .test_id(&format!("usage-log-row-{row_idx}"))
                    .on_press(move || app.usage_detail_log.set(Some(log_click.clone())))
                    .w_full()
                    .px(px(12.0))
                    .py(px(8.0))
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .style_when(move || row_idx > 0, |s| {
                        s.border_t_1().border_color(move || theme().border)
                    })
                    .hover(|s| s.bg(ut::row_hover));

                let (spd_str, spd_est) = calc_log_speed(&log);
                let cacheable = (log.input_tokens + log.cache_creation_tokens + log.cache_read_tokens) as f64;
                let cost_val = log.total_cost_usd.parse::<f64>().unwrap_or(0.0);
                let is_unpriced =
                    cost_val == 0.0 && (log.input_tokens > 0 || log.output_tokens > 0);
                let (app_lbl, app_svg) = app_meta(&log.app_type);

                for col in &active_cols {
                    let cell: View = match col.id {
                        "time" => {
                            let ts = chrono::DateTime::from_timestamp(log.created_at, 0)
                                .map(|d| d.with_timezone(&chrono::Local).format("%m-%d %H:%M:%S").to_string())
                                .unwrap_or_else(|| "—".into());
                            ui::table_td(
                                text(ts)
                                    .text_size(px(11.0))
                                    .text_color(move || theme().muted_foreground)
                                    .number_of_lines(1),
                                col.width,
                                col.align_end,
                            )
                        }
                        "app" => ui::table_td(
                            view()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .tooltip(ui::app_tooltip(app_lbl.to_string()))
                                .child(icons::icon(app_svg, 12.5, || theme().secondary))
                                .child(
                                    text(app_lbl)
                                        .min_w(px(0.0))
                                        .text_size(px(11.0))
                                        .text_color(move || theme().secondary)
                                        .number_of_lines(1),
                                ),
                            col.width,
                            col.align_end,
                        ),
                        "provider" => {
                            let raw_prov = log
                                .provider_name
                                .as_deref()
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or(&log.provider_id);
                            let pl = format_usage_provider_label(Some(raw_prov), lang);
                            let tip = usage_provider_tooltip(&pl);
                            ui::table_td(
                                view()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .flex_row()
                                    .items_center()
                                    .tooltip(ui::app_tooltip(tip))
                                    .child(
                                        text(pl.short_label)
                                            .min_w(px(0.0))
                                            .text_size(px(11.5))
                                            .text_color(move || theme().foreground)
                                            .number_of_lines(1),
                                    ),
                                col.width,
                                col.align_end,
                            )
                        }
                        "model" => {
                            let model_label = if let Some(ref req_m) = log.request_model
                                && !req_m.trim().is_empty()
                                && req_m != &log.model
                            {
                                format!("{req_m} → {}", log.model)
                            } else {
                                log.model.clone()
                            };
                            let marks = detect_pricing_marks(&log);
                            let tip_text = if let Some(ref eff) = log.reasoning_effort
                                && !eff.trim().is_empty()
                            {
                                let eff_lbl = format_reasoning_effort(eff, lang);
                                if crate::i18n::is_zh(lang) {
                                    format!("{model_label} · 思考强度：{eff_lbl}")
                                } else {
                                    format!("{model_label} · Effort: {eff_lbl}")
                                }
                            } else {
                                model_label.clone()
                            };
                            let inner = view()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .tooltip(ui::app_tooltip(tip_text))
                                .child(
                                    text(model_label)
                                        .min_w(px(0.0))
                                        .text_size(px(11.0))
                                        .text_color(move || theme().secondary)
                                        .number_of_lines(1),
                                )
                                .child(marks.fast.then(|| {
                                    icons::icon(icons::ACTIVITY_SVG, 12.0, || theme().muted_foreground)
                                }));
                            ui::table_td(inner, col.width, col.align_end)
                        }
                        "cost" => {
                            let marks = detect_pricing_marks(&log);
                            let txt = if is_unpriced {
                                app.raw("未定价", "Unpriced").to_string()
                            } else {
                                format_money(cost_val, 4, meta, rate)
                            };
                            let inner = view()
                                .flex_row()
                                .items_center()
                                .justify_end()
                                .gap(px(4.0))
                                .child(
                                    text(txt)
                                        .font_family(ui::mono_font_family())
                                        .text_size(px(12.0))
                                        .text_color(move || {
                                            if is_unpriced {
                                                ut::warning()
                                            } else {
                                                theme().foreground
                                            }
                                        })
                                        .number_of_lines(1),
                                )
                                .child(marks.long_context.then(|| {
                                    view()
                                        .tooltip(ui::app_tooltip(move || {
                                            app.raw("长上下文计费 (>272K)", "Long-context (>272K)")
                                        }))
                                        .child(icons::icon(icons::LAYERS_SVG, 11.5, || {
                                            theme().secondary
                                        }))
                                }))
                                .child(marks.deepseek_peak.map(|is_peak| {
                                    if is_peak {
                                        view()
                                            .tooltip(ui::app_tooltip(move || {
                                                app.raw("DeepSeek V4 高峰计费", "DeepSeek V4 Peak")
                                            }))
                                            .child(icons::icon(icons::CLOCK_UP_SVG, 11.5, ut::warning))
                                    } else {
                                        view()
                                            .tooltip(ui::app_tooltip(move || {
                                                app.raw("DeepSeek V4 错峰计费", "DeepSeek V4 Off-Peak")
                                            }))
                                            .child(icons::icon(icons::CLOCK_DOWN_SVG, 11.5, ut::success))
                                    }
                                }));
                            ui::table_td(inner, col.width, col.align_end)
                        }
                        "fresh_input" => ui::table_td(
                            text(format_comma_u64(log.input_tokens.into()))
                                .font_family(ui::mono_font_family())
                                .text_size(px(12.0))
                                .text_color(move || theme().foreground),
                            col.width,
                            col.align_end,
                        ),
                        "output" => ui::table_td(
                            text(format_comma_u64(log.output_tokens.into()))
                                .font_family(ui::mono_font_family())
                                .text_size(px(12.0))
                                .text_color(move || theme().foreground),
                            col.width,
                            col.align_end,
                        ),
                        "cache_read" => ui::table_td(
                            text(format_comma_u64(log.cache_read_tokens.into()))
                                .font_family(ui::mono_font_family())
                                .text_size(px(12.0))
                                .text_color(move || {
                                    if log.cache_read_tokens > 0 {
                                        theme().secondary
                                    } else {
                                        theme().muted_foreground
                                    }
                                }),
                            col.width,
                            col.align_end,
                        ),
                        "cache_write" => ui::table_td(
                            text(format_comma_u64(log.cache_creation_tokens.into()))
                                .font_family(ui::mono_font_family())
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                            col.width,
                            col.align_end,
                        ),
                        "hit_rate" => {
                            let s = if cacheable > 0.0 {
                                format_hit_rate(log.cache_read_tokens as f64 / cacheable)
                            } else {
                                "—".into()
                            };
                            ui::table_td(
                                text(s)
                                    .text_size(px(11.5))
                                    .text_color(move || theme().secondary),
                                col.width,
                                col.align_end,
                            )
                        }
                        "speed" => {
                            let has_exact_spd = spd_str.is_some() && !spd_est;
                            ui::table_td(
                                text(spd_str.clone().unwrap_or_else(|| "—".into()))
                                    .text_size(px(11.0))
                                    .text_color(move || {
                                        if has_exact_spd {
                                            theme().foreground
                                        } else {
                                            theme().muted_foreground
                                        }
                                    })
                                    .number_of_lines(1),
                                col.width,
                                col.align_end,
                            )
                        }
                        "first_token" => ui::table_td(
                            text(format_ttft_ms(log.first_token_ms))
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground),
                            col.width,
                            col.align_end,
                        ),
                        "duration" => ui::table_td(
                            text(format_latency_ms(log.duration_ms.unwrap_or(log.latency_ms)))
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground),
                            col.width,
                            col.align_end,
                        ),
                        "status" => {
                            let tone = if (200..300).contains(&log.status_code) {
                                BadgeTone::Success
                            } else {
                                BadgeTone::Danger
                            };
                            ui::table_td(
                                ui::badge(format!("{}", log.status_code), tone),
                                col.width,
                                col.align_end,
                            )
                        }
                        _ => {
                            let src = match log
                                .data_source
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .unwrap_or("proxy")
                            {
                                "session_log" | "session log" | "session" => app.raw("会话", "Session"),
                                "proxy" | "gateway" => app.raw("路由", "Proxy"),
                                other => SharedString::from(other.to_owned()),
                            };
                            ui::table_td(
                                ui::badge(src, BadgeTone::Neutral),
                                col.width,
                                col.align_end,
                            )
                        }
                    };
                    row = row.child(cell);
                }
                body = body.child(row);
            }

            let hint = if crate::i18n::is_zh(lang) {
                format!("共 {total} 条 · 点击行查看详情 · 第 {} / {total_pages} 页", page + 1)
            } else {
                format!("Total: {total} · Click row for details · Page {} / {total_pages}", page + 1)
            };

            view()
                .w_full()
                .child(header)
                .child(body)
                .child(pagination_footer(
                    app,
                    hint,
                    page,
                    total_pages,
                    move || {
                        if page > 0 {
                            app.usage_page_num.set(page - 1);
                            app.refresh_usage_logs_only();
                        }
                    },
                    move || {
                        if page + 1 < total_pages {
                            app.usage_page_num.set(page + 1);
                            app.refresh_usage_logs_only();
                        }
                    },
                ))
        })
    }))
}

fn sortable_th(
    label: SharedString,
    key: UsageStatsSortKey,
    sort_sig: Signal<(UsageStatsSortKey, SortDir)>,
    width: Option<f32>,
    align_end: bool,
    test_id: &'static str,
) -> View {
    let is_active = move || sort_sig.get().0 == key;
    let btn = button()
        .test_id(test_id)
        .on_press(move || {
            let (cur_k, cur_d) = sort_sig.get_untracked();
            if cur_k == key {
                let next_d = if cur_d == SortDir::Desc { SortDir::Asc } else { SortDir::Desc };
                sort_sig.set((key, next_d));
            } else {
                sort_sig.set((key, if key == UsageStatsSortKey::Name { SortDir::Asc } else { SortDir::Desc }));
            }
        })
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .style_when(move || align_end, |s| s.justify_end())
        .hover(|s| s.opacity(0.85))
        .child(
            text(label)
                .text_size(px(11.0))
                .line_height(ui::safe_line_height(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || {
                    if is_active() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                })
                .number_of_lines(1),
        )
        .child(dynamic(move || {
            let (cur_k, cur_d) = sort_sig.get();
            let svg = if cur_k == key {
                if cur_d == SortDir::Asc {
                    icons::CHEVRON_UP_SVG
                } else {
                    icons::CHEVRON_DOWN_SVG
                }
            } else {
                icons::ARROW_UP_DOWN_SVG
            };
            let active = cur_k == key;
            untracked(|| {
                icons::icon(svg, 10.0, move || {
                    if active {
                        ut::accent_text()
                    } else {
                        theme().muted_foreground
                    }
                })
            })
        }));

    let mut wrap = view().min_w(px(0.0)).flex_row().items_center();
    if let Some(w) = width {
        wrap = wrap.w(px(w)).flex_shrink_0();
    } else {
        wrap = wrap.flex_1();
    }
    if align_end {
        wrap = wrap.justify_end();
    }
    wrap.child(btn)
}

fn stats_speed_tps(spd_out: u64, spd_ms: u64, est_out: u64, est_ms: u64) -> (f64, Option<String>) {
    if spd_out > 0 && spd_ms > 0 {
        if let Some(s) = format_speed_tok_s(spd_out, spd_ms, false) {
            return (spd_out as f64 * 1000.0 / spd_ms as f64, Some(s));
        }
    }
    if est_out > 0 && est_ms > 0 {
        if let Some(s) = format_speed_tok_s(est_out, est_ms, true) {
            return (est_out as f64 * 1000.0 / est_ms as f64, Some(s));
        }
    }
    (0.0, None)
}

fn providers_tab(app: AppStore) -> View {
    view().w_full().child(dynamic(move || {
        let mut stats: Vec<ProviderStats> = app.usage_provider_stats.get();
        if stats.is_empty() {
            return untracked(|| {
                view().p(px(20.0)).child(ui::empty_state(
                    icons::SERVER_SVG,
                    move || app.raw("暂无供应商统计", "No provider stats"),
                    move || app.raw("当前时间范围内没有记录", "No records in this range"),
                ))
            });
        }
        let (sort_key, sort_dir) = app.usage_provider_sort.get();
        let (meta, rate) = currency_and_rate(app);
        stats.sort_by(|a, b| {
            let ord = match sort_key {
                UsageStatsSortKey::Name => a.provider_name.to_lowercase().cmp(&b.provider_name.to_lowercase()),
                UsageStatsSortKey::Requests => a.request_count.cmp(&b.request_count),
                UsageStatsSortKey::Cost => a.total_cost.parse::<f64>().unwrap_or(0.0).total_cmp(&b.total_cost.parse::<f64>().unwrap_or(0.0)),
                UsageStatsSortKey::Tokens => a.total_tokens.cmp(&b.total_tokens),
                UsageStatsSortKey::HitRate => {
                    let ha = if a.cacheable_input_tokens > 0 { a.cache_read_tokens as f64 / a.cacheable_input_tokens as f64 } else { -1.0 };
                    let hb = if b.cacheable_input_tokens > 0 { b.cache_read_tokens as f64 / b.cacheable_input_tokens as f64 } else { -1.0 };
                    ha.total_cmp(&hb)
                }
                UsageStatsSortKey::SuccessRate => a.success_rate.total_cmp(&b.success_rate),
                UsageStatsSortKey::Speed => {
                    let sa = stats_speed_tps(a.speed_output_tokens, a.speed_generation_ms, a.est_speed_output_tokens, a.est_speed_duration_ms).0;
                    let sb = stats_speed_tps(b.speed_output_tokens, b.speed_generation_ms, b.est_speed_output_tokens, b.est_speed_duration_ms).0;
                    sa.total_cmp(&sb)
                }
                UsageStatsSortKey::FirstToken => a.first_token_median_ms.unwrap_or(u64::MAX).cmp(&b.first_token_median_ms.unwrap_or(u64::MAX)),
                UsageStatsSortKey::AvgCost => a.request_count.cmp(&b.request_count),
            };
            if sort_dir == SortDir::Asc { ord } else { ord.reverse() }
        });

        let total = stats.len() as u32;
        let page_size = 20u32;
        let total_pages = (total.max(1) + page_size - 1) / page_size;
        let cur_page = app.usage_provider_page.get().min(total_pages.saturating_sub(1));
        let start = (cur_page * page_size) as usize;
        let slice: Vec<ProviderStats> = stats.into_iter().skip(start).take(page_size as usize).collect();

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
                .gap(px(8.0))
                .child(sortable_th(app.raw("供应商名称", "Provider"), UsageStatsSortKey::Name, app.usage_provider_sort, None, false, "usage-prov-sort-name"))
                .child(sortable_th(app.raw("请求数", "Requests"), UsageStatsSortKey::Requests, app.usage_provider_sort, Some(72.0), true, "usage-prov-sort-reqs"))
                .child(sortable_th(app.raw("总费用", "Cost"), UsageStatsSortKey::Cost, app.usage_provider_sort, Some(88.0), true, "usage-prov-sort-cost"))
                .child(sortable_th(SharedString::from("Tokens"), UsageStatsSortKey::Tokens, app.usage_provider_sort, Some(92.0), true, "usage-prov-sort-tokens"))
                .child(sortable_th(app.raw("命中率", "Hit Rate"), UsageStatsSortKey::HitRate, app.usage_provider_sort, Some(72.0), true, "usage-prov-sort-hit"))
                .child(sortable_th(app.raw("成功率", "Success"), UsageStatsSortKey::SuccessRate, app.usage_provider_sort, Some(72.0), true, "usage-prov-sort-succ"))
                .child(sortable_th(app.raw("速度", "Speed"), UsageStatsSortKey::Speed, app.usage_provider_sort, Some(82.0), true, "usage-prov-sort-spd"))
                .child(sortable_th(app.raw("首字", "TTFT"), UsageStatsSortKey::FirstToken, app.usage_provider_sort, Some(64.0), true, "usage-prov-sort-ttft"));

            let mut body = view().w_full();
            for (i, p) in slice.into_iter().enumerate() {
                let raw_pname = if p.provider_name.trim().is_empty() { p.provider_id.clone() } else { p.provider_name.clone() };
                let pl = format_usage_provider_label(Some(&raw_pname), app.language());
                let p_tip = usage_provider_tooltip(&pl);
                let cost_val = p.total_cost.parse::<f64>().unwrap_or(0.0);
                let hit_str = if p.cacheable_input_tokens > 0 {
                    format_hit_rate(p.cache_read_tokens as f64 / p.cacheable_input_tokens as f64)
                } else {
                    "—".into()
                };
                let (_, spd_opt) = stats_speed_tps(p.speed_output_tokens, p.speed_generation_ms, p.est_speed_output_tokens, p.est_speed_duration_ms);
                let avg_lat_tip = app.raw(
                    &format!("平均耗时：{}", format_latency_ms(p.avg_latency_ms)),
                    &format!("Avg Latency: {}", format_latency_ms(p.avg_latency_ms)),
                );
                body = body.child(
                    view()
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .style_when(move || i > 0, |s| s.border_t_1().border_color(move || theme().border))
                        .hover(|s| s.bg(ut::row_hover))
                        .child(ui::table_td(
                            ui::with_tooltip(
                                text(pl.label).min_w(px(0.0)).text_size(px(12.0)).text_color(move || theme().foreground).number_of_lines(1),
                                p_tip,
                            ),
                            None,
                            false,
                        ))
                        .child(ui::table_td(text(format_comma_u64(p.request_count)).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().foreground), Some(72.0), true))
                        .child(ui::table_td(text(format_money(cost_val, 4, meta, rate)).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().foreground), Some(88.0), true))
                        .child(ui::table_td(text(format_tokens_locale(p.total_tokens, app.language())).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().secondary), Some(92.0), true))
                        .child(ui::table_td(text(hit_str).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().secondary), Some(72.0), true))
                        .child(ui::table_td(text(format!("{:.1}%", p.success_rate)).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().secondary), Some(72.0), true))
                        .child(ui::table_td(text(spd_opt.unwrap_or_else(|| "—".into())).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().muted_foreground), Some(82.0), true))
                        .child(ui::table_td(
                            ui::with_tooltip(
                                text(format_ttft_ms(p.first_token_median_ms)).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().muted_foreground),
                                avg_lat_tip,
                            ),
                            Some(64.0),
                            true,
                        )),
                );
            }

            view()
                .w_full()
                .child(header)
                .child(body)
                .child((total > page_size).then(|| {
                    pagination_footer(
                        app,
                        format!("{} / {total_pages} ({total})", cur_page + 1),
                        cur_page,
                        total_pages,
                        move || if cur_page > 0 { app.usage_provider_page.set(cur_page - 1); },
                        move || if cur_page + 1 < total_pages { app.usage_provider_page.set(cur_page + 1); },
                    )
                }))
        })
    }))
}

fn models_tab(app: AppStore) -> View {
    view().w_full().child(dynamic(move || {
        let mut stats: Vec<ModelStats> = app.usage_model_stats.get();
        if stats.is_empty() {
            return untracked(|| {
                view().p(px(20.0)).child(ui::empty_state(
                    icons::CPU_SVG,
                    move || app.raw("暂无模型统计", "No model stats"),
                    move || app.raw("当前时间范围内没有记录", "No records in this range"),
                ))
            });
        }
        let (sort_key, sort_dir) = app.usage_model_sort.get();
        let (meta, rate) = currency_and_rate(app);
        stats.sort_by(|a, b| {
            let ord = match sort_key {
                UsageStatsSortKey::Name => a.model.to_lowercase().cmp(&b.model.to_lowercase()),
                UsageStatsSortKey::Requests => a.request_count.cmp(&b.request_count),
                UsageStatsSortKey::Cost => a.total_cost.parse::<f64>().unwrap_or(0.0).total_cmp(&b.total_cost.parse::<f64>().unwrap_or(0.0)),
                UsageStatsSortKey::AvgCost => a.avg_cost_per_request.parse::<f64>().unwrap_or(0.0).total_cmp(&b.avg_cost_per_request.parse::<f64>().unwrap_or(0.0)),
                UsageStatsSortKey::Tokens => a.total_tokens.cmp(&b.total_tokens),
                UsageStatsSortKey::HitRate => {
                    let ha = if a.cacheable_input_tokens > 0 { a.cache_read_tokens as f64 / a.cacheable_input_tokens as f64 } else { -1.0 };
                    let hb = if b.cacheable_input_tokens > 0 { b.cache_read_tokens as f64 / b.cacheable_input_tokens as f64 } else { -1.0 };
                    ha.total_cmp(&hb)
                }
                UsageStatsSortKey::SuccessRate => a.success_rate.total_cmp(&b.success_rate),
                UsageStatsSortKey::Speed => {
                    let sa = stats_speed_tps(a.speed_output_tokens, a.speed_generation_ms, a.est_speed_output_tokens, a.est_speed_duration_ms).0;
                    let sb = stats_speed_tps(b.speed_output_tokens, b.speed_generation_ms, b.est_speed_output_tokens, b.est_speed_duration_ms).0;
                    sa.total_cmp(&sb)
                }
                UsageStatsSortKey::FirstToken => a.first_token_median_ms.unwrap_or(u64::MAX).cmp(&b.first_token_median_ms.unwrap_or(u64::MAX)),
            };
            if sort_dir == SortDir::Asc { ord } else { ord.reverse() }
        });

        let total = stats.len() as u32;
        let page_size = 20u32;
        let total_pages = (total.max(1) + page_size - 1) / page_size;
        let cur_page = app.usage_model_page.get().min(total_pages.saturating_sub(1));
        let start = (cur_page * page_size) as usize;
        let slice: Vec<ModelStats> = stats.into_iter().skip(start).take(page_size as usize).collect();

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
                .gap(px(8.0))
                .child(sortable_th(app.raw("模型名称", "Model"), UsageStatsSortKey::Name, app.usage_model_sort, None, false, "usage-model-sort-name"))
                .child(sortable_th(app.raw("请求数", "Requests"), UsageStatsSortKey::Requests, app.usage_model_sort, Some(68.0), true, "usage-model-sort-reqs"))
                .child(sortable_th(app.raw("总费用", "Cost"), UsageStatsSortKey::Cost, app.usage_model_sort, Some(80.0), true, "usage-model-sort-cost"))
                .child(sortable_th(app.raw("均价", "Avg"), UsageStatsSortKey::AvgCost, app.usage_model_sort, Some(78.0), true, "usage-model-sort-avg"))
                .child(sortable_th(SharedString::from("Tokens"), UsageStatsSortKey::Tokens, app.usage_model_sort, Some(84.0), true, "usage-model-sort-tokens"))
                .child(sortable_th(app.raw("命中率", "Hit Rate"), UsageStatsSortKey::HitRate, app.usage_model_sort, Some(68.0), true, "usage-model-sort-hit"))
                .child(sortable_th(app.raw("成功率", "Success"), UsageStatsSortKey::SuccessRate, app.usage_model_sort, Some(68.0), true, "usage-model-sort-succ"))
                .child(sortable_th(app.raw("速度", "Speed"), UsageStatsSortKey::Speed, app.usage_model_sort, Some(78.0), true, "usage-model-sort-spd"))
                .child(sortable_th(app.raw("首字", "TTFT"), UsageStatsSortKey::FirstToken, app.usage_model_sort, Some(60.0), true, "usage-model-sort-ttft"));

            let mut body = view().w_full();
            for (i, m) in slice.into_iter().enumerate() {
                let cost_val = m.total_cost.parse::<f64>().unwrap_or(0.0);
                let avg_val = m.avg_cost_per_request.parse::<f64>().unwrap_or(0.0);
                let hit_str = if m.cacheable_input_tokens > 0 {
                    format_hit_rate(m.cache_read_tokens as f64 / m.cacheable_input_tokens as f64)
                } else {
                    "—".into()
                };
                let (_, spd_opt) = stats_speed_tps(m.speed_output_tokens, m.speed_generation_ms, m.est_speed_output_tokens, m.est_speed_duration_ms);
                body = body.child(
                    view()
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .style_when(move || i > 0, |s| s.border_t_1().border_color(move || theme().border))
                        .hover(|s| s.bg(ut::row_hover))
                        .child(ui::table_td(
                            text(m.model).text_size(px(12.0)).text_color(move || theme().foreground).number_of_lines(1),
                            None,
                            false,
                        ))
                        .child(ui::table_td(text(format_comma_u64(m.request_count)).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().foreground), Some(68.0), true))
                        .child(ui::table_td(text(format_money(cost_val, 4, meta, rate)).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().foreground), Some(80.0), true))
                        .child(ui::table_td(text(format_money(avg_val, 4, meta, rate)).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().muted_foreground), Some(78.0), true))
                        .child(ui::table_td(text(format_tokens_locale(m.total_tokens, app.language())).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().secondary), Some(84.0), true))
                        .child(ui::table_td(text(hit_str).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().secondary), Some(68.0), true))
                        .child(ui::table_td(text(format!("{:.1}%", m.success_rate)).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().secondary), Some(68.0), true))
                        .child(ui::table_td(text(spd_opt.unwrap_or_else(|| "—".into())).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().muted_foreground), Some(78.0), true))
                        .child(ui::table_td(text(format_ttft_ms(m.first_token_median_ms)).font_family(ui::mono_font_family()).text_size(px(12.0)).text_color(move || theme().muted_foreground), Some(60.0), true)),
                );
            }

            view()
                .w_full()
                .child(header)
                .child(body)
                .child((total > page_size).then(|| {
                    pagination_footer(
                        app,
                        format!("{} / {total_pages} ({total})", cur_page + 1),
                        cur_page,
                        total_pages,
                        move || if cur_page > 0 { app.usage_model_page.set(cur_page - 1); },
                        move || if cur_page + 1 < total_pages { app.usage_model_page.set(cur_page + 1); },
                    )
                }))
        })
    }))
}

fn pagination_footer(
    app: AppStore,
    hint: String,
    page: u32,
    total_pages: u32,
    on_prev: impl Fn() + Copy + 'static,
    on_next: impl Fn() + Copy + 'static,
) -> View {
    view()
        .w_full()
        .px(px(14.0))
        .py(px(10.0))
        .border_t_1()
        .border_color(move || theme().border)
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            text(hint)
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
                        on_prev,
                    )
                    .disabled(page == 0),
                )
                .child(
                    ui::app_button(
                        move || app.raw("下一页", "Next"),
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        on_next,
                    )
                    .disabled(page + 1 >= total_pages),
                ),
        )
}
