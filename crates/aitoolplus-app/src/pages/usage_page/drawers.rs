//! Slide-over drawers for Usage Dashboard mirroring `cc-switch` v4:
//! - `request_detail_drawer`: Overview, Tokens breakdown, Cost breakdown, Performance metrics
//! - `usage_settings_drawer`: Data sources (auto-scan, interval, routing status, Codex rebuild),
//!   Display settings (currency, auto/manual exchange rates, chart style), Pricing shortcut

use nsh_base::{SelectItem, button, theme};
use nsh_core::prelude::*;

use crate::store::{AppStore, ConfirmAction, ConfirmModal, UsageChartType, UsageSubTab};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

use super::app_meta;
use super::format::{
    CURRENCIES, currency_and_rate, detect_pricing_marks, format_comma_u64, format_hit_rate,
    format_latency_ms, format_money_tooltip, format_reasoning_effort, format_relative_sync_time,
    format_speed_tok_s, format_ttft_ms, format_usage_provider_label, resolve_currency_rate,
};

fn detail_section(title: SharedString, rows: Vec<View>) -> View {
    let mut card = ui::card().p(px(0.0)).gap(px(0.0)).overflow_hidden();
    for (idx, row) in rows.into_iter().enumerate() {
        card = card.child(
            view()
                .w_full()
                .style_when(move || idx > 0, |s| s.border_t_1().border_color(move || theme().border))
                .child(row),
        );
    }
    view()
        .w_full()
        .gap(px(6.0))
        .child(
            text(title)
                .px(px(2.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().muted_foreground),
        )
        .child(card)
}

fn kv_row(label: SharedString, value: SharedString, copy_val: Option<String>, app: AppStore) -> View {
    view()
        .w_full()
        .px(px(14.0))
        .py(px(9.0))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            text(label)
                .flex_shrink_0()
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(
                    text(value)
                        .min_w(px(0.0))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(move || theme().foreground)
                        .number_of_lines(2),
                )
                .child(copy_val.map(|cv| {
                    ui::app_icon_button_tip(
                        icons::COPY_SVG,
                        "Copy",
                        move || app.raw("复制", "Copy"),
                        false,
                        move || {
                            let txt = cv.clone();
                            app.spawn_app(async move {
                                let _ = nsh_core::prelude::set_clipboard_text(txt).await;
                                app.show_toast(
                                    app.raw("已复制到剪贴板", "Copied to clipboard"),
                                    false,
                                );
                            });
                        },
                    )
                })),
        )
}

pub fn request_detail_drawer(app: AppStore) -> impl IntoElement {
    when(
        move || app.usage_detail_log.with(Option::is_some),
        move || {
            let Some(log) = app.usage_detail_log.get_untracked() else {
                return view();
            };
            let (meta, rate) = app.with_settings(resolve_currency_rate);
            let (app_lbl, _) = app_meta(&log.app_type);
            let full_time = chrono::DateTime::from_timestamp(log.created_at, 0)
                .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_else(|| "—".into());
            let raw_prov = log
                .provider_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&log.provider_id);
            let prov_info = format_usage_provider_label(Some(raw_prov), app.language());
            let src_label = match log
                .data_source
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("proxy")
            {
                "session_log" | "session log" | "session" => app.raw("会话日志", "Session Log"),
                "proxy" | "gateway" => app.raw("本地路由", "Local Proxy"),
                other => SharedString::from(other.to_owned()),
            };
            let status_tone = if (200..300).contains(&log.status_code) {
                BadgeTone::Success
            } else {
                BadgeTone::Danger
            };

            let mut overview_rows = vec![
                kv_row(app.raw("时间", "Time"), SharedString::from(full_time), None, app),
                kv_row(app.raw("应用", "App"), SharedString::from(app_lbl), None, app),
                {
                    let tip = prov_info.hint.clone();
                    let row = kv_row(
                        app.raw("供应商", "Provider"),
                        SharedString::from(prov_info.label),
                        None,
                        app,
                    );
                    if let Some(h) = tip {
                        row.tooltip(ui::app_tooltip(h))
                    } else {
                        row
                    }
                },
                view()
                    .w_full()
                    .px(px(14.0))
                    .py(px(9.0))
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(app.raw("渠道 / 状态", "Source / Status"))
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(ui::badge(src_label, BadgeTone::Neutral))
                            .child(ui::badge(format!("{}", log.status_code), status_tone)),
                    ),
                kv_row(
                    app.raw("请求 ID", "Request ID"),
                    SharedString::from(log.request_id.clone()),
                    Some(log.request_id.clone()),
                    app,
                ),
                kv_row(
                    app.raw("响应模型", "Model"),
                    SharedString::from(log.model.clone()),
                    Some(log.model.clone()),
                    app,
                ),
            ];
            if let Some(ref req_m) = log.request_model
                && !req_m.trim().is_empty()
                && req_m != &log.model
            {
                overview_rows.push(kv_row(
                    app.raw("请求模型", "Request Model"),
                    SharedString::from(req_m.clone()),
                    Some(req_m.clone()),
                    app,
                ));
            }
            if let Some(ref pm) = log.pricing_model
                && !pm.trim().is_empty()
            {
                overview_rows.push(kv_row(
                    app.raw("计价模型", "Pricing Model"),
                    SharedString::from(pm.clone()),
                    None,
                    app,
                ));
            }
            let marks = detect_pricing_marks(&log);
            if let Some(ref eff) = log.reasoning_effort
                && !eff.trim().is_empty()
            {
                overview_rows.push(kv_row(
                    app.raw("思考强度", "Reasoning Effort"),
                    SharedString::from(format_reasoning_effort(eff, app.language())),
                    None,
                    app,
                ));
            }
            if marks.fast {
                overview_rows.push(kv_row(
                    app.raw("加速模式", "Fast Mode"),
                    app.raw("是 (Fast)", "Yes (Fast)"),
                    None,
                    app,
                ));
            }
            overview_rows.push(kv_row(
                app.raw("流式传输", "Streaming"),
                if log.is_streaming {
                    app.raw("是", "Yes")
                } else {
                    app.raw("否", "No")
                },
                None,
                app,
            ));
            if let Some(ref err) = log.error_message
                && !err.trim().is_empty()
            {
                overview_rows.push(kv_row(
                    app.raw("错误信息", "Error"),
                    SharedString::from(err.clone()),
                    Some(err.clone()),
                    app,
                ));
            }

            let real_total =
                log.input_tokens as u64 + log.output_tokens as u64 + log.cache_creation_tokens as u64 + log.cache_read_tokens as u64;
            let cacheable = log.input_tokens as u64 + log.cache_creation_tokens as u64 + log.cache_read_tokens as u64;
            let hit_str = if cacheable > 0 {
                format!(
                    "{} ({} / {})",
                    format_hit_rate(log.cache_read_tokens as f64 / cacheable as f64),
                    format_comma_u64(log.cache_read_tokens.into()),
                    format_comma_u64(cacheable)
                )
            } else {
                "—".into()
            };
            let token_rows = vec![
                kv_row(app.raw("真实消耗总量", "Real Total"), SharedString::from(format_comma_u64(real_total)), None, app),
                kv_row(app.raw("新增输入", "Fresh Input"), SharedString::from(format_comma_u64(log.input_tokens.into())), None, app),
                kv_row(app.raw("输出 Tokens", "Output"), SharedString::from(format_comma_u64(log.output_tokens.into())), None, app),
                kv_row(app.raw("缓存写入", "Cache Write"), SharedString::from(format_comma_u64(log.cache_creation_tokens.into())), None, app),
                kv_row(app.raw("缓存命中", "Cache Read"), SharedString::from(format_comma_u64(log.cache_read_tokens.into())), None, app),
                kv_row(app.raw("缓存命中率", "Cache Hit Rate"), SharedString::from(hit_str), None, app),
            ];

            let tot_c = log.total_cost_usd.parse::<f64>().unwrap_or(0.0);
            let in_c = log.input_cost_usd.parse::<f64>().unwrap_or(0.0);
            let out_c = log.output_cost_usd.parse::<f64>().unwrap_or(0.0);
            let cr_c = log.cache_read_cost_usd.parse::<f64>().unwrap_or(0.0);
            let cc_c = log.cache_creation_cost_usd.parse::<f64>().unwrap_or(0.0);
            let mut cost_rows = vec![
                kv_row(app.raw("总费用", "Total Cost"), SharedString::from(format_money_tooltip(tot_c, meta, rate)), None, app),
                kv_row(app.raw("输入费用", "Input Cost"), SharedString::from(format_money_tooltip(in_c, meta, rate)), None, app),
                kv_row(app.raw("输出费用", "Output Cost"), SharedString::from(format_money_tooltip(out_c, meta, rate)), None, app),
                kv_row(app.raw("缓存读取费用", "Cache Read Cost"), SharedString::from(format_money_tooltip(cr_c, meta, rate)), None, app),
                kv_row(app.raw("缓存写入费用", "Cache Write Cost"), SharedString::from(format_money_tooltip(cc_c, meta, rate)), None, app),
                kv_row(app.raw("计费倍率", "Multiplier"), SharedString::from(format!("{}x", log.cost_multiplier)), None, app),
            ];
            let mut tier_tags = Vec::new();
            if marks.long_context {
                tier_tags.push(app.raw("长上下文 (>272K)", "Long-Context (>272K)").to_string());
            }
            if let Some(is_peak) = marks.deepseek_peak {
                tier_tags.push(
                    if is_peak {
                        app.raw("DeepSeek V4 高峰", "DeepSeek V4 Peak")
                    } else {
                        app.raw("DeepSeek V4 错峰", "DeepSeek V4 Off-Peak")
                    }
                    .to_string(),
                );
            }
            if !tier_tags.is_empty() {
                cost_rows.push(kv_row(
                    app.raw("计费标记", "Pricing Tier"),
                    SharedString::from(tier_tags.join(" · ")),
                    None,
                    app,
                ));
            }

            let total_ms = log.duration_ms.unwrap_or(log.latency_ms);
            let is_proxy = log
                .data_source
                .as_deref()
                .is_none_or(|s| s.trim().is_empty() || s == "proxy" || s == "gateway");
            let speed_txt = if (200..300).contains(&log.status_code) {
                if is_proxy {
                    log.first_token_ms
                        .filter(|&ttft| log.output_tokens >= 100 && total_ms > ttft)
                        .and_then(|ttft| format_speed_tok_s(log.output_tokens.into(), total_ms - ttft, false))
                } else if log.output_tokens >= 200 && total_ms > 0 {
                    format_speed_tok_s(log.output_tokens.into(), total_ms, true)
                } else {
                    None
                }
            } else {
                None
            }
            .unwrap_or_else(|| "—".into());

            let perf_rows = vec![
                kv_row(app.raw("生成速度", "Speed"), SharedString::from(speed_txt), None, app),
                kv_row(app.raw("首字时间 (TTFT)", "First Token (TTFT)"), SharedString::from(format_ttft_ms(log.first_token_ms)), None, app),
                kv_row(app.raw("总耗时", "Total Latency"), SharedString::from(format_latency_ms(total_ms)), None, app),
            ];

            let body = view()
                .w_full()
                .gap(px(14.0))
                .child(detail_section(app.raw("请求概览", "Overview"), overview_rows))
                .child(detail_section(app.raw("Tokens 明细", "Token Breakdown"), token_rows))
                .child(detail_section(app.raw("费用明细", "Cost Breakdown"), cost_rows))
                .child(detail_section(app.raw("性能指标", "Performance"), perf_rows));

            view().child(ui::detail_drawer(
                "usage-request-detail-drawer",
                app.raw("请求详情", "Request Details"),
                move || app.usage_detail_log.set(None),
                body,
                ui::app_button(
                    move || app.raw("关闭", "Close"),
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || app.usage_detail_log.set(None),
                ),
            ))
        },
    )
}

pub fn usage_settings_drawer(app: AppStore) -> impl IntoElement {
    when(
        move || app.usage_settings_open.get(),
        move || {
            let interval_items = vec![
                SelectItem::new("0", app.raw("关闭自动刷新", "Off")),
                SelectItem::new("10", app.raw("每 10 秒", "Every 10s")),
                SelectItem::new("30", app.raw("每 30 秒", "Every 30s")),
                SelectItem::new("60", app.raw("每 60 秒", "Every 60s")),
            ];

            let currency_items: Vec<SelectItem> = CURRENCIES
                .iter()
                .map(|c| {
                    SelectItem::new(
                        c.code,
                        app.raw(c.label_zh, c.label_en),
                    )
                })
                .collect();

            let rate_draft = signal(String::new());
            let init_rate = app.with_settings(|s| {
                let (_, r) = resolve_currency_rate(s);
                format!("{r}")
            });
            rate_draft.set(init_rate);

            let auto_scan_on = move || app.with_settings(|s| s.usage_auto_scan_sessions);
            let gw_running = move || app.gw_status.with(|st| st.as_ref().is_some_and(|s| s.running));

            let data_sources_card = ui::settings_card(
                app.raw("数据来源", "Data Sources"),
                None,
                vec![
                    view()
                        .w_full()
                        .px(px(16.0))
                        .py(px(12.0))
                        .gap(px(10.0))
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
                                        .gap(px(2.0))
                                        .child(
                                            text(move || app.raw("自动扫描会话日志", "Auto-Scan Session Logs"))
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(move || theme().foreground),
                                        )
                                        .child(
                                            text(move || {
                                                let rel = format_relative_sync_time(
                                                    app.usage_last_sync_epoch.get(),
                                                    app.language(),
                                                );
                                                app.raw(
                                                    &format!("无需本地路由也能统计 CLI 历史 · {rel}"),
                                                    &format!("Reads local CLI logs without proxy · {rel}"),
                                                )
                                            })
                                            .text_size(px(11.0))
                                            .text_color(move || theme().muted_foreground),
                                        ),
                                )
                                .child(ui::app_switch(
                                    auto_scan_on,
                                    "Auto scan session logs",
                                    move |next| {
                                        app.update_settings(|s| s.usage_auto_scan_sessions = next);
                                        if next {
                                            app.sync_usage_sessions();
                                        }
                                    },
                                )),
                        )
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    view().w(px(140.0)).child(ui::app_select(
                                        interval_items,
                                        move || Some(SharedString::from(app.usage_refresh_interval_secs.get().to_string())),
                                        "60s",
                                        "Refresh interval",
                                        move || match app.usage_refresh_interval_secs.get() {
                                            0 => app.raw("关闭自动刷新", "Off"),
                                            10 => app.raw("每 10 秒", "Every 10s"),
                                            30 => app.raw("每 30 秒", "Every 30s"),
                                            _ => app.raw("每 60 秒", "Every 60s"),
                                        },
                                        move |next| {
                                            let secs = next.as_deref().and_then(|s| s.parse::<u64>().ok()).unwrap_or(60);
                                            app.usage_refresh_interval_secs.set(secs);
                                            app.update_settings(|s| s.usage_refresh_interval_secs = secs);
                                            if secs > 0 {
                                                app.catch_up_usage_if_due(false);
                                            }
                                        },
                                    )),
                                )
                                .child(ui::app_button_icon_loading(
                                    icons::REFRESH_SVG,
                                    move || app.raw("立即同步", "Sync Now"),
                                    ButtonVariant::Secondary,
                                    ButtonSize::Sm,
                                    move || app.usage_syncing.get(),
                                    move || app.sync_usage_sessions(),
                                )),
                        ),
                    view().w_full().child(
                        button()
                            .on_press(move || {
                                app.usage_settings_open.set(false);
                                app.navigate(crate::store::Page::Gateway);
                            })
                            .w_full()
                            .px(px(16.0))
                            .py(px(12.0))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .hover(|s| s.bg(ut::row_hover))
                            .child(
                                text(move || app.raw("本地路由请求记录", "Local Proxy Logging"))
                                    .text_size(px(13.0))
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        text(move || {
                                            if gw_running() {
                                                app.raw("运行中", "Running")
                                            } else {
                                                app.raw("未启动", "Stopped")
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .text_color(move || {
                                            if gw_running() {
                                                ut::success()
                                            } else {
                                                theme().muted_foreground
                                            }
                                        }),
                                    )
                                    .child(icons::icon(icons::CHEVRON_RIGHT_SVG, 13.0, || theme().muted_foreground)),
                            ),
                    ),
                    view()
                        .w_full()
                        .px(px(16.0))
                        .py(px(12.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(2.0))
                                .child(
                                    text(move || app.raw("Codex 用量维护", "Codex Usage Maintenance"))
                                        .text_size(px(13.0))
                                        .text_color(move || theme().foreground),
                                )
                                .child(
                                    text(move || {
                                        app.raw(
                                            "自动备份数据库后清空 Codex 会话明细并重新扫描",
                                            "Backs up DB, clears Codex session rows, and re-scans",
                                        )
                                    })
                                    .text_size(px(11.0))
                                    .text_color(move || theme().muted_foreground),
                                ),
                        )
                        .child(
                            ui::app_button_loading(
                                move || {
                                    if app.usage_rebuilding_codex.get() {
                                        app.raw("重建中…", "Rebuilding…")
                                    } else {
                                        app.raw("重建 Codex 用量", "Rebuild Codex")
                                    }
                                },
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || app.usage_rebuilding_codex.get(),
                                move || {
                                    app.confirm_modal.set(Some(ConfirmModal {
                                        title: app.raw("重建 Codex 用量", "Rebuild Codex Usage"),
                                        message: app.raw(
                                            "将先自动备份 usage.db，随后清除 Codex 会话日志明细与汇总并从本地重新导入。是否继续？",
                                            "A backup of usage.db will be created, then Codex session rows and rollups will be cleared and re-imported. Continue?",
                                        ),
                                        action: ConfirmAction::RebuildCodexUsage,
                                    }));
                                },
                            )
                            .test_id("usage-rebuild-codex-btn"),
                        ),
                ],
            );

            let display_card = ui::settings_card(
                app.raw("显示设置", "Display"),
                None,
                vec![
                    ui::settings_row(
                        app.raw("显示币种", "Display Currency"),
                        app.raw("仅影响界面换算显示，数据库仍按美元存储", "UI display only; database stores USD"),
                        view().w(px(164.0)).child(
                            ui::app_select(
                                currency_items,
                                move || Some(SharedString::from(app.with_settings(|s| s.usage_currency.clone()))),
                                "USD",
                                "Currency",
                                move || {
                                    let (m, _) = currency_and_rate(app);
                                    app.raw(m.label_zh, m.label_en)
                                },
                                move |next| {
                                    let code = next.as_deref().unwrap_or("USD").to_string();
                                    app.update_settings(|s| s.usage_currency = code.clone());
                                    let (_, r) = app.with_settings(resolve_currency_rate);
                                    rate_draft.set(format!("{r}"));
                                    if code != "USD" {
                                        app.refresh_exchange_rates(false);
                                    }
                                },
                            )
                            .test_id("usage-currency-select"),
                        ),
                    ),
                    view().w_full().child(when(
                        move || app.with_settings(|s| s.usage_currency != "USD"),
                        move || {
                            let is_auto = move || app.with_settings(|s| s.usage_rate_source != "manual");
                            view()
                                .w_full()
                                .px(px(16.0))
                                .py(px(12.0))
                                .gap(px(10.0))
                                .child(
                                    view()
                                        .w_full()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            text(move || app.raw("汇率来源", "Rate Source"))
                                                .text_size(px(13.0))
                                                .text_color(move || theme().foreground),
                                        )
                                        .child(ui::segmented_tabs(
                                            "usage-rate-source",
                                            vec![
                                                (true, app.raw("自动获取", "Auto")),
                                                (false, app.raw("手动设置", "Manual")),
                                            ],
                                            is_auto,
                                            move |auto_sel| {
                                                app.update_settings(|s| {
                                                    s.usage_rate_source = if auto_sel { "auto" } else { "manual" }.into();
                                                });
                                                if auto_sel {
                                                    app.refresh_exchange_rates(false);
                                                }
                                            },
                                        )),
                                )
                                .child(dynamic(move || {
                                    let auto_mode = is_auto();
                                    let (meta, rate) = currency_and_rate(app);
                                    let fetched_at = app.with_settings(|s| s.usage_rates_fetched_at);
                                    if auto_mode {
                                        let time_str = if fetched_at > 0 {
                                            chrono::DateTime::from_timestamp(fetched_at, 0)
                                                .map(|d| d.with_timezone(&chrono::Local).format("%m-%d %H:%M").to_string())
                                                .unwrap_or_else(|| "—".into())
                                        } else {
                                            app.raw("使用内置参考汇率", "Built-in fallback rate").to_string()
                                        };
                                        untracked(|| {
                                            view()
                                                .w_full()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    text(format!("1 USD = {rate:.4} {} · {time_str}", meta.code))
                                                        .text_size(px(11.5))
                                                        .text_color(move || theme().muted_foreground),
                                                )
                                                .child(ui::app_button_icon_loading(
                                                    icons::REFRESH_SVG,
                                                    move || app.raw("立即更新", "Update"),
                                                    ButtonVariant::Secondary,
                                                    ButtonSize::Sm,
                                                    move || app.usage_rates_fetching.get(),
                                                    move || app.refresh_exchange_rates(true),
                                                ))
                                        })
                                    } else {
                                        let code = meta.code;
                                        untracked(|| {
                                            view()
                                                .w_full()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(
                                                    text("1 USD =")
                                                        .text_size(px(12.0))
                                                        .text_color(move || theme().secondary),
                                                )
                                                .child(
                                                    ui::app_input(
                                                        move || rate_draft.get(),
                                                        "7.25",
                                                        move |v| rate_draft.set(v.to_owned()),
                                                    )
                                                    .w(px(100.0))
                                                    .h(px(28.0)),
                                                )
                                                .child(text(code).text_size(px(12.0)).text_color(move || theme().secondary))
                                                .child(ui::app_button(
                                                    move || app.raw("保存", "Save"),
                                                    ButtonVariant::Primary,
                                                    ButtonSize::Sm,
                                                    move || {
                                                        if let Ok(parsed) = rate_draft.get_untracked().trim().parse::<f64>()
                                                            && parsed.is_finite()
                                                            && parsed > 0.0
                                                        {
                                                            app.update_settings(|s| {
                                                                s.usage_manual_rates.insert(code.to_string(), parsed);
                                                            });
                                                            app.show_toast(app.raw("汇率已保存", "Exchange rate saved"), false);
                                                        } else {
                                                            app.show_toast(app.raw("请输入有效的正数汇率", "Enter a positive number"), true);
                                                        }
                                                    },
                                                ))
                                        })
                                    }
                                }))
                        },
                    )),
                    ui::settings_row(
                        app.raw("趋势图样式", "Chart Style"),
                        app.raw("同步应用于使用趋势图", "Applies to the usage trend chart"),
                        ui::segmented_tabs(
                            "usage-settings-chart-type",
                            vec![
                                (UsageChartType::Bar, app.raw("柱状", "Bar")),
                                (UsageChartType::Area, app.raw("面积", "Area")),
                            ],
                            move || app.usage_chart_type.get(),
                            move |t| {
                                app.usage_chart_type.set(t);
                                let key = if t == UsageChartType::Area { "area" } else { "bar" };
                                app.update_settings(|s| s.usage_chart_type = key.into());
                            },
                        ),
                    ),
                    view()
                        .test_id("usage-sidebar-today-config")
                        .w_full()
                        .px(px(16.0))
                        .py(px(12.0))
                        .gap(px(8.0))
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    text(move || app.raw("侧栏今日用量", "Sidebar Today Usage"))
                                        .text_size(px(13.0))
                                        .text_color(move || theme().foreground),
                                )
                                .child(
                                    text(move || app.raw("最多选 2 项", "Up to 2 items"))
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground),
                                ),
                        )
                        .child({
                            let choices: &[(&str, &str, &str)] = &[
                                ("cost", "总成本", "Cost"),
                                ("tokens", "Tokens", "Tokens"),
                                ("requests", "请求数", "Requests"),
                                ("hitRate", "命中率", "Hit Rate"),
                            ];
                            let mut row = view().w_full().flex_row().flex_wrap().gap(px(6.0));
                            for &(key, zh, en) in choices {
                                let is_on = move || {
                                    app.usage_sidebar_today_items
                                        .with(|v| v.iter().any(|x| x == key))
                                };
                                let is_disabled = move || {
                                    !is_on()
                                        && app.usage_sidebar_today_items.with(|v| v.len() >= 2)
                                };
                                row = row.child(
                                    ui::app_pill_button(
                                        move || app.raw(zh, en),
                                        is_on,
                                        move || {
                                            let mut next = app
                                                .usage_sidebar_today_items
                                                .get_untracked();
                                            if let Some(pos) =
                                                next.iter().position(|x| x == key)
                                            {
                                                next.remove(pos);
                                            } else if next.len() < 2 {
                                                next.push(key.to_string());
                                            }
                                            let should_fetch = !next.is_empty();
                                            app.update_settings(|s| {
                                                s.usage_sidebar_today_items = next;
                                            });
                                            if should_fetch {
                                                app.refresh_today_usage_summary();
                                            }
                                        },
                                    )
                                    .test_id(&format!("usage-sidebar-today-opt-{key}"))
                                    .disabled(is_disabled)
                                    .h(px(26.0)),
                                );
                            }
                            row
                        }),
                ],
            );

            let pricing_card = ui::settings_card(
                app.raw("定价配置", "Pricing"),
                None,
                vec![
                    view().w_full().child(
                        button()
                            .on_press(move || {
                                app.usage_settings_open.set(false);
                                app.usage_subtab.set(UsageSubTab::Pricing);
                                app.refresh_usage();
                            })
                            .w_full()
                            .px(px(16.0))
                            .py(px(12.0))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .hover(|s| s.bg(ut::row_hover))
                            .child(
                                text(move || app.raw("管理模型定价与计费倍率", "Manage model pricing & multipliers"))
                                    .text_size(px(13.0))
                                    .text_color(move || theme().foreground),
                            )
                            .child(icons::icon(icons::CHEVRON_RIGHT_SVG, 13.0, || theme().muted_foreground)),
                    ),
                ],
            );

            let body = view()
                .w_full()
                .gap(px(16.0))
                .child(data_sources_card)
                .child(display_card)
                .child(pricing_card);

            view().child(ui::detail_drawer(
                "usage-settings-drawer",
                app.raw("用量设置", "Usage Settings"),
                move || app.usage_settings_open.set(false),
                body,
                ui::app_button(
                    move || app.raw("完成", "Done"),
                    ButtonVariant::Primary,
                    ButtonSize::Md,
                    move || app.usage_settings_open.set(false),
                ),
            ))
        },
    )
}
