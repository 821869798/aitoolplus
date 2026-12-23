//! Usage Analytics Dashboard benchmarked against `farion1231/cc-switch` v4:
//! - Slim filter bar: Date range picker popover | App icon strip | Provider & Model comboboxes
//!   + Split action pill `[Sync Now / N m ago | Settings]`
//! - Unified Overview panel: 4 clickable Hero KPI cells (Cost / Requests / Tokens / Cache Hit Rate)
//!   driving the visualization metric + collapsible 4-col breakdown + Trend Chart / 53-week Heatmap
//! - Unified Detail panel: Tabs w/ count badges, customizable log columns, clickable rows opening
//!   RequestDetailDrawer, sortable Provider/Model tables, and Pricing management tab
//! - Slide-over UsageSettingsDrawer (Data sources, Codex rebuild, Currency/Rates, Chart style)

mod date_picker;
mod drawers;
pub(crate) mod format;
mod heatmap;
mod hero_chart;
mod pricing;
mod tables;

use aitoolplus_core::ToolId;
use aitoolplus_core::usage;
use chrono::{Local, TimeZone};
use nsh_base::{SelectItem, button, theme};
use nsh_core::prelude::*;

use crate::store::{AppStore, UsageRangeSelection};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

use self::format::format_relative_sync_time;

pub(super) const USAGE_APP_CATALOG: &[(&str, &str, &str)] = &[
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

pub(super) fn app_meta(db_key: &str) -> (&'static str, &'static str) {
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

pub(super) fn range_label(app: AppStore, sel: UsageRangeSelection) -> SharedString {
    match sel {
        UsageRangeSelection::Today => app.raw("今天", "Today"),
        UsageRangeSelection::Hours24 => app.raw("近 24 小时", "24 Hours"),
        UsageRangeSelection::Days7 => app.raw("近 7 天", "7 Days"),
        UsageRangeSelection::Days14 => app.raw("近 14 天", "14 Days"),
        UsageRangeSelection::Days30 => app.raw("近 30 天", "30 Days"),
        UsageRangeSelection::All => app.raw("全部", "All Time"),
        UsageRangeSelection::Custom { start_ts, end_ts } => {
            let s = Local
                .timestamp_opt(start_ts, 0)
                .earliest()
                .map(|d| d.format("%m/%d").to_string())
                .unwrap_or_default();
            let e = Local
                .timestamp_opt(end_ts, 0)
                .earliest()
                .map(|d| d.format("%m/%d").to_string())
                .unwrap_or_default();
            if s == e {
                SharedString::from(s)
            } else {
                SharedString::from(format!("{s} – {e}"))
            }
        }
    }
}

pub fn render_usage_page(app: AppStore) -> View {
    app.ensure_usage_background_worker();
    if app.usage_summary.with_untracked(Option::is_none)
        && !app.usage_refreshing.get_untracked()
        && !app.usage_load_failed.get_untracked()
    {
        app.catch_up_usage_if_due(true);
    }
    app.refresh_exchange_rates(false);

    view().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
        scroll().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
            view().w_full().items_center().child(
                view()
                    .w_full()
                    .max_w(px(1240.0))
                    .min_w(px(0.0))
                    .p(px(24.0))
                    .pb(px(32.0))
                    .gap(px(16.0))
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
                                            let detail =
                                                app.usage_load_error.get().unwrap_or_default();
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
                    .child(hero_chart::overview_panel(app))
                    .child(tables::detail_panel(app)),
            ),
        ),
    )
}

fn header_toolbar(app: AppStore) -> View {
    let visible_apps =
        app.with_settings(|s| usage::usage_app_types_for_visible_tools(&s.visible_tools));
    let mut app_strip = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(1.0))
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
                app.usage_provider_page.set(0);
                app.usage_model_page.set(0);
                app.usage_hovered_idx.set(None);
                app.refresh_usage();
            })
            .w(px(24.0))
            .h(px(25.0))
            .flex_row()
            .items_center()
            .justify_center()
            .rounded(px(5.5))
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
            .active(|s| s.scale(0.95))
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
            .child(icons::icon(icons::LAYOUT_GRID_SVG, 13.0, move || {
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
                    app.usage_provider_page.set(0);
                    app.usage_model_page.set(0);
                    app.usage_hovered_idx.set(None);
                    app.refresh_usage();
                })
                .w(px(24.0))
                .h(px(25.0))
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(5.5))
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
                .active(|s| s.scale(0.95))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(icons::icon(svg, 13.0, move || {
                    if is_on() {
                        ut::accent_text()
                    } else {
                        theme().muted_foreground
                    }
                })),
        );
    }

    let prov_filter_ctrl = view()
        .w(px(116.0))
        .test_id("usage-provider-filter")
        .child(ui::app_combobox(
            move || {
                let lang = app.language();
                let mut opts = vec![SelectItem::new("__all__", app.raw("全部供应商", "All Providers"))];
                let list = app.usage_provider_options.get();
                let src = if list.is_empty() {
                    app.usage_provider_stats.get()
                } else {
                    list
                };
                for p in src {
                    let raw_lbl = if p.provider_name.trim().is_empty() {
                        p.provider_id.clone()
                    } else {
                        p.provider_name.clone()
                    };
                    let pl = format::format_usage_provider_label(Some(&raw_lbl), lang);
                    opts.push(SelectItem::new(p.provider_id, pl.label));
                }
                if let Some(cur) = app.usage_provider_filter.get()
                    && !cur.is_empty()
                    && !opts.iter().any(|o| o.value.as_ref() == cur.as_str())
                {
                    let pl = format::format_usage_provider_label(Some(&cur), lang);
                    opts.push(SelectItem::new(cur, pl.label));
                }
                opts
            },
            move || app.usage_provider_filter.get().map(SharedString::from),
            move || Some(app.raw("全部供应商", "All Providers")),
            move || app.raw("无匹配供应商", "No providers"),
            "Provider filter",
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

    let model_filter_ctrl = view()
        .w(px(132.0))
        .test_id("usage-model-filter")
        .child(ui::app_combobox(
            move || {
                let mut opts = vec![SelectItem::new("__all__", app.raw("全部模型", "All Models"))];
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

    // Split action pill matching cc-switch v4: [Sync Now / Last Sync | Settings]
    let split_actions = view()
        .flex_shrink_0()
        .h(px(30.0))
        .flex_row()
        .items_stretch()
        .rounded(px(8.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .overflow_hidden()
        .child(
            button()
                .test_id("usage-sync")
                .disabled(move || app.usage_syncing.get())
                .tooltip(ui::app_tooltip(move || {
                    app.raw(
                        "扫描本地 CLI 会话日志并刷新用量看板",
                        "Scan local CLI session logs and refresh usage",
                    )
                }))
                .on_press(move || app.sync_usage_sessions())
                .h_full()
                .px(px(10.0))
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .hover(|s| s.bg(ut::row_hover))
                .active(|s| s.bg(ut::row_selected))
                .child(dynamic(move || {
                    if app.usage_syncing.get() {
                        untracked(|| view().child(icons::spinner(12.5, || theme().secondary)))
                    } else {
                        untracked(|| view().child(icons::icon(icons::REFRESH_SVG, 12.5, || theme().secondary)))
                    }
                }))
                .child(
                    text(move || {
                        if app.usage_syncing.get() {
                            app.raw("同步中…", "Syncing…")
                        } else {
                            SharedString::from(format_relative_sync_time(
                                app.usage_last_sync_epoch.get(),
                                app.language(),
                            ))
                        }
                    })
                    .text_size(px(11.5))
                    .line_height(ui::safe_line_height(11.5))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(move || theme().foreground)
                    .number_of_lines(1),
                ),
        )
        .child(view().w(px(1.0)).h_full().bg(move || theme().border))
        .child(
            button()
                .test_id("usage-settings-btn")
                .accessibility_label("Usage Settings")
                .tooltip(ui::app_tooltip(move || app.raw("用量设置", "Usage Settings")))
                .on_press(move || app.usage_settings_open.set(true))
                .w(px(30.0))
                .h_full()
                .flex_row()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(ut::row_hover))
                .active(|s| s.bg(ut::row_selected))
                .child(icons::icon(icons::SLIDERS_SVG, 13.0, || theme().secondary)),
        );

    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .min_w(px(0.0))
                .flex_shrink(1.0)
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(date_picker::usage_date_range_picker(app))
                .child(view().w(px(1.0)).h(px(18.0)).bg(move || theme().border))
                .child(app_strip)
                .child(prov_filter_ctrl)
                .child(model_filter_ctrl),
        )
        .child(split_actions)
}

pub fn usage_modals_overlay(app: AppStore) -> impl IntoElement {
    view()
        .w(px(0.0))
        .h(px(0.0))
        .child(pricing::pricing_dialog(app))
        .child(pricing::billing_defaults_modal(app))
        .child(pricing::catalog_picker_modal(app))
        .child(pricing::pricing_sync_models_modal(app))
        .child(drawers::request_detail_drawer(app))
        .child(drawers::usage_settings_drawer(app))
}
