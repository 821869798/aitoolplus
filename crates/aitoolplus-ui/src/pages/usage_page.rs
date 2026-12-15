//! Usage statistics dashboard: hero summary, trend charts, request logs,
//! provider/model breakdowns, pricing configuration, and session log synchronization.
//!
//! Replicates CC-Switch's UsageDashboard functionality with GPUI Kit native UI.

use gpui::{Context, IntoElement, div, prelude::*, px};

use crate::components::{ButtonVariant, button_l, button_with_icon_l, button_with_icon_loading_l, toggle};
use crate::theme::Theme;
use crate::workspace::Workspace;

use super::{UsageChartMetric, UsageRangePreset, UsageSubTab};
use crate::text_input::TextInput;

pub fn render_usage_page(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    // Lazy initial load if summary hasn't been fetched yet
    if ws.ui.usage_summary.is_none() && !ws.ui.usage_refreshing && !ws.ui.usage_load_failed {
        ws.refresh_usage_data(cx);
    }

    let header = render_top_header(ws, cx);
    let hero = render_usage_hero(ws, cx);
    let chart = render_trend_chart(ws, cx);
    let tables = render_usage_tables(ws, cx);
    let session_sync = render_session_sync_card(ws, cx);

    div()
        .flex()
        .flex_col()
        .w_full()
        .gap(px(20.0))
        .pb(px(32.0))
        .on_mouse_move(cx.listener(|ws, _, _, cx| {
            if ws.ui.usage_hovered_bucket.is_some() {
                ws.ui.usage_hovered_bucket = None;
                cx.notify();
            }
        }))
        .child(header)
        .child(hero)
        .child(chart)
        .child(tables)
        .child(session_sync)
        .into_any_element()
}

// ---------------------------------------------------------------------------
// 1. Top Header & Global Filter Toolbar
// ---------------------------------------------------------------------------

struct UsageAppUiMeta {
    key: &'static str,
    icon: &'static [u8],
    zh: &'static str,
    en: &'static str,
    brand_color: u32,
}

const USAGE_APP_CATALOG: &[UsageAppUiMeta] = &[
    UsageAppUiMeta { key: "claude", icon: crate::icons::CLAUDE_SVG, zh: "Claude Code", en: "Claude Code", brand_color: 0xd97757ff },
    UsageAppUiMeta { key: "codex", icon: crate::icons::OPENAI_SVG, zh: "Codex", en: "Codex", brand_color: 0x10a37fff },
    UsageAppUiMeta { key: "agy", icon: crate::icons::GEMINI_SVG, zh: "Antigravity", en: "Antigravity", brand_color: 0x3186ffff },
    UsageAppUiMeta { key: "grok", icon: crate::icons::GROK_SVG, zh: "Grok", en: "Grok", brand_color: 0xf43f5eff },
    UsageAppUiMeta { key: "opencode", icon: crate::icons::OPENCODE_SVG, zh: "OpenCode", en: "OpenCode", brand_color: 0x6366f1ff },
    UsageAppUiMeta { key: "pi", icon: crate::icons::PI_SVG, zh: "Pi", en: "Pi", brand_color: 0x8b5cf6ff },
    UsageAppUiMeta { key: "mcode", icon: crate::icons::MINIMAX_SVG, zh: "MiniMax Code", en: "MiniMax Code", brand_color: 0xfe603cff },
    UsageAppUiMeta { key: "kimi", icon: crate::icons::KIMI_SVG, zh: "Kimi", en: "Kimi", brand_color: 0x0ea5e9ff },
    UsageAppUiMeta { key: "openclaw", icon: crate::icons::CLAW_SVG, zh: "OpenClaw", en: "OpenClaw", brand_color: 0xf97316ff },
    UsageAppUiMeta { key: "hermes", icon: crate::icons::HERMES_SVG, zh: "Hermes", en: "Hermes", brand_color: 0x14b8a6ff },
    UsageAppUiMeta { key: "dsh", icon: crate::icons::DEEPSEEK_SVG, zh: "Dsh", en: "Dsh", brand_color: 0x3b82f6ff },
    UsageAppUiMeta { key: "claude_desktop", icon: crate::icons::ANTHROPIC_SVG, zh: "Claude Desktop", en: "Claude Desktop", brand_color: 0xd97757ff },
];

fn visible_usage_apps(visible_tools: &[String]) -> Vec<&'static UsageAppUiMeta> {
    let allowed = aitoolplus_core::usage::usage_app_types_for_visible_tools(visible_tools);
    USAGE_APP_CATALOG
        .iter()
        .filter(|meta| allowed.iter().any(|k| k == meta.key))
        .collect()
}

fn render_top_header(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let visible_apps = visible_usage_apps(&ws.settings.visible_tools);
    let normalized_filter = match ws.ui.usage_app_filter.as_deref() {
        Some("agy") | Some("antigravity") => Some("agy"),
        Some("grok") | Some("grokbuild") => Some("grok"),
        other => other,
    };
    let current_app: &'static str = normalized_filter
        .and_then(|key| visible_apps.iter().find(|meta| meta.key == key).map(|meta| meta.key))
        .unwrap_or("all");

    let mut app_options: Vec<(&'static str, &'static [u8], &'static str, &'static str)> =
        Vec::with_capacity(visible_apps.len() + 1);
    app_options.push(("all", crate::icons::LAYOUT_GRID_SVG, "全部应用", "All Apps"));
    for meta in &visible_apps {
        app_options.push((meta.key, meta.icon, meta.zh, meta.en));
    }

    let app_selector = div()
        .id("usage-app-filter-icons")
        .flex()
        .flex_wrap()
        .items_center()
        .p(px(2.0))
        .gap(px(2.0))
        .rounded(px(8.0))
        .bg(t.input_bg)
        .border_1()
        .border_color(t.card_border)
        .children(app_options.into_iter().map(|(key, icon, zh, en)| {
            let is_sel = current_app == key;
            let tooltip_text = i.raw(zh, en);
            div()
                .id(gpui::ElementId::Name(format!("usage-app-tab-{}", key).into()))
                .cursor_pointer()
                .w(px(28.0))
                .h(px(26.0))
                .rounded(px(5.0))
                .flex()
                .items_center()
                .justify_center()
                .tooltip(move |_window, cx| cx.new(|_| crate::components::Tooltip::new(tooltip_text.clone())).into())
                .bg(if is_sel { t.card_bg } else { crate::rgba_const(0x00000000) })
                .border_1()
                .border_color(if is_sel { t.card_border } else { crate::rgba_const(0x00000000) })
                .when(is_sel, |s| s.shadow_sm())
                .hover(|s| if !is_sel { s.bg(t.card_hover) } else { s })
                .child(crate::icons::svg_icon(
                    icon,
                    px(14.0),
                    if is_sel { t.accent } else { t.text_muted },
                ))
                .on_click(cx.listener(move |ws, _, _, cx| {
                    if key == "all" {
                        ws.ui.usage_app_filter = None;
                    } else {
                        ws.ui.usage_app_filter = Some(key.to_string());
                    }
                    ws.ui.usage_provider_filter = None;
                    ws.ui.usage_model_filter = None;
                    ws.ui.usage_page = 0;
                    ws.ui.usage_hovered_bucket = None;
                    ws.refresh_usage_data(cx);
                    cx.notify();
                }))
        }));

    // Provider Filter Button & Menu
    let current_provider_label: gpui::SharedString = match &ws.ui.usage_provider_filter {
        Some(p) => {
            // Find readable name from provider stats if available
            let display = ws
                .ui
                .usage_provider_options
                .iter()
                .chain(ws.ui.usage_provider_stats.iter())
                .find(|s| &s.provider_id == p)
                .map(|s| s.provider_name.as_str())
                .unwrap_or(p.as_str());
            display.to_string().into()
        }
        None => i.t("usage.all_sources"),
    };

    let provider_trigger = {
        let is_filtered = ws.ui.usage_provider_filter.is_some();
        let is_open = ws.ui.usage_provider_menu_open;
        div()
            .id("usage-provider-filter-btn")
            .cursor_pointer()
            .h(px(30.0))
            .px(px(10.0))
            .rounded(px(8.0))
            .bg(if is_filtered { t.tab_active_bg } else { t.input_bg })
            .border_1()
            .border_color(if is_open { t.card_border_hover } else { t.card_border })
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.0))
            .text_color(if is_filtered { t.text_primary } else { t.text_secondary })
            .hover(|s| s.bg(t.row_hover))
            .child(crate::icons::svg_icon(crate::icons::DATABASE_SVG, px(13.0), if is_filtered { t.accent } else { t.text_muted }))
            .child(
                div()
                    .id(gpui::ElementId::Name(
                        format!("usage-provider-filter-label-{current_provider_label}").into(),
                    ))
                    .max_w(px(140.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(current_provider_label),
            )
            .child(crate::icons::svg_icon(
                if is_open { crate::icons::CHEVRON_UP_SVG } else { crate::icons::CHEVRON_DOWN_SVG },
                px(11.0),
                t.text_muted,
            ))
    };

    // Model Filter Button & Menu
    let current_model_label: gpui::SharedString = match &ws.ui.usage_model_filter {
        Some(m) => m.clone().into(),
        None => i.t("usage.all_models"),
    };

    let model_trigger = {
        let is_filtered = ws.ui.usage_model_filter.is_some();
        let is_open = ws.ui.usage_model_menu_open;
        div()
            .id("usage-model-filter-btn")
            .cursor_pointer()
            .h(px(30.0))
            .px(px(10.0))
            .rounded(px(8.0))
            .bg(if is_filtered { t.tab_active_bg } else { t.input_bg })
            .border_1()
            .border_color(if is_open { t.card_border_hover } else { t.card_border })
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.0))
            .text_color(if is_filtered { t.text_primary } else { t.text_secondary })
            .hover(|s| s.bg(t.row_hover))
            .child(crate::icons::svg_icon(crate::icons::CPU_SVG, px(13.0), if is_filtered { t.accent } else { t.text_muted }))
            .child(
                div()
                    .id(gpui::ElementId::Name(
                        format!("usage-model-filter-label-{current_model_label}").into(),
                    ))
                    .max_w(px(140.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(current_model_label),
            )
            .child(crate::icons::svg_icon(
                if is_open { crate::icons::CHEVRON_UP_SVG } else { crate::icons::CHEVRON_DOWN_SVG },
                px(11.0),
                t.text_muted,
            ))
    };

    // Refresh frequency quick toggle: 0s (Off) -> 10s -> 30s -> 60s
    let refresh_interval_sec = ws.ui.usage_refresh_interval;
    let refresh_interval_label: gpui::SharedString = match refresh_interval_sec {
        0 => i.t("usage.auto_off"),
        10 => i.t("usage.auto_10s"),
        30 => i.t("usage.auto_30s"),
        60 => i.t("usage.auto_60s"),
        other => format!("Auto: {}s", other).into(),
    };

    let refresh_interval_btn = div()
        .id("usage-refresh-interval-toggle")
        .cursor_pointer()
        .h(px(30.0))
        .px(px(9.0))
        .rounded(px(6.0))
        .bg(t.input_bg)
        .border_1()
        .border_color(t.card_border)
        .flex()
        .items_center()
        .gap(px(5.0))
        .text_size(px(11.5))
        .text_color(if refresh_interval_sec > 0 { t.accent } else { t.text_muted })
        .hover(|s| s.bg(t.card_hover))
        .child(crate::icons::svg_icon(
            crate::icons::REFRESH_SVG,
            px(12.0),
            if refresh_interval_sec > 0 { t.accent } else { t.text_muted },
        ))
        .child(refresh_interval_label)
        .on_click(cx.listener(|ws, _, _, cx| {
            ws.ui.usage_refresh_interval = match ws.ui.usage_refresh_interval {
                0 => 10,
                10 => 30,
                30 => 60,
                _ => 0,
            };
            let msg = if ws.ui.usage_refresh_interval > 0 {
                format!("{}: {}s", ws.i18n.t("usage.refresh_interval_set_to"), ws.ui.usage_refresh_interval)
            } else {
                ws.i18n.t("usage.auto_refresh_turned_off").to_string()
            };
            ws.ui.toast(msg, false);
            if ws.ui.usage_refresh_interval > 0 {
                ws.catch_up_usage_if_due(cx, false);
            }
            cx.notify();
        }));

    // Date Range Dropdown Button & Menu (replaces 2-line tabs)
    let current_range = ws.ui.usage_range;
    let date_range_trigger = {
        let is_open = ws.ui.usage_date_menu_open;
        div()
            .id("usage-date-filter-btn")
            .cursor_pointer()
            .h(px(30.0))
            .px(px(10.0))
            .rounded(px(8.0))
            .bg(t.input_bg)
            .border_1()
            .border_color(if is_open { t.card_border_hover } else { t.card_border })
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.0))
            .text_color(t.text_primary)
            .hover(|s| s.bg(t.row_hover))
            .child(crate::icons::svg_icon(crate::icons::CALENDAR_SVG, px(13.0), t.text_muted))
            .child(current_range.label(&i))
            .child(crate::icons::svg_icon(
                if is_open { crate::icons::CHEVRON_UP_SVG } else { crate::icons::CHEVRON_DOWN_SVG },
                px(11.0),
                t.text_muted,
            ))
    };

    let date_menu_list = if ws.ui.usage_date_menu_open {
        let presets = [
            UsageRangePreset::Today,
            UsageRangePreset::Days7,
            UsageRangePreset::Days30,
            UsageRangePreset::Months6,
        ];
        let items: Vec<_> = presets.into_iter().map(|preset| {
            let is_sel = ws.ui.usage_range == preset;
            let label = preset.label(&i);
            div()
                .id(gpui::ElementId::Name(format!("date-menu-item-{:?}", preset).into()))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(6.0))
                .text_size(px(12.0))
                .text_color(t.text_primary)
                .bg(if is_sel { t.row_selected } else { crate::rgba_const(0x00000000) })
                .hover(|s| s.bg(t.row_hover))
                .child(label)
                .children(is_sel.then(|| crate::icons::svg_icon(crate::icons::CHECK_SVG, px(11.0), t.accent)))
                .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |ws, _, _, cx| {
                    cx.stop_propagation();
                    ws.ui.usage_range = preset;
                    ws.ui.usage_date_menu_open = false;
                    ws.ui.usage_page = 0;
                    ws.ui.usage_hovered_bucket = None;
                    ws.refresh_usage_data(cx);
                    cx.notify();
                }))
        }).collect();

        Some(div().flex().flex_col().gap(px(2.0)).children(items))
    } else {
        None
    };

    let date_dropdown = {
        let mut drop = crate::components::MenuDrop::new(
            "usage-date-dropdown",
            ws.ui.usage_date_menu_open,
            &t,
            cx,
        )
        .align_end(true)
        .menu_width(128.0)
        .trigger(date_range_trigger);
        if let Some(menu) = date_menu_list {
            drop = drop.menu(menu);
        }
        drop.render(
            |ws, was_open, _cx| {
                ws.ui.usage_date_menu_open = !was_open;
                ws.ui.usage_provider_menu_open = false;
                ws.ui.usage_model_menu_open = false;
                ws.ui.usage_status_menu_open = false;
            },
            |ws, _cx| {
                ws.ui.usage_date_menu_open = false;
            },
        )
    };

    // Refresh action button
    let refresh_btn = button_with_icon_loading_l(
        "usage-refresh-btn",
        crate::icons::REFRESH_SVG,
        i.t("usage.refresh"),
        ButtonVariant::Secondary,
        ws.ui.usage_refreshing,
        &t,
        cx,
        |ws, _, _, cx| {
            ws.ui.usage_load_failed = false;
            ws.refresh_usage_data(cx);
        },
    );

    // Session sync action button
    let is_syncing = ws.ui.usage_syncing;
    let sync_sessions_btn = button_with_icon_loading_l(
        "usage-header-sync-sessions-btn",
        crate::icons::REFRESH_SVG,
        i.t("usage.sync_sessions"),
        ButtonVariant::Secondary,
        is_syncing,
        &t,
        cx,
        |ws, _, _, cx| {
            ws.trigger_session_sync(cx, true);
        },
    );

    // Auto-scan sessions pill / toggle
    let auto_scan_sessions = ws.settings.usage_auto_scan_sessions;
    let auto_scan_toggle = div()
        .id("usage-header-auto-scan-pill")
        .cursor_pointer()
        .h(px(30.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .bg(if auto_scan_sessions { t.tab_active_bg } else { t.input_bg })
        .border_1()
        .border_color(t.card_border)
        .flex()
        .items_center()
        .gap(px(6.0))
        .tooltip(move |_window, cx| {
            cx.new(|_| crate::components::Tooltip::new(
                i.t("usage.auto_scan_local_cli").to_string()
            )).into()
        })
        .on_click(cx.listener(|ws, _, _, cx| {
            ws.settings.usage_auto_scan_sessions = !ws.settings.usage_auto_scan_sessions;
            ws.persist_settings();
            let msg = if ws.settings.usage_auto_scan_sessions {
                ws.trigger_session_sync(cx, true);
                ws.i18n.t("usage.auto_scan_session_history_2").to_string()
            } else {
                ws.i18n.t("usage.auto_scan_session_history").to_string()
            };
            ws.ui.toast(msg, false);
            cx.notify();
        }))
        .child(crate::icons::svg_icon(
            crate::icons::DATABASE_SVG,
            px(12.5),
            t.text_muted,
        ))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(if auto_scan_sessions { t.text_primary } else { t.text_secondary })
                .child(i.t("usage.auto_scan")),
        )
        .child(
            div()
                .w(px(7.0))
                .h(px(7.0))
                .rounded_full()
                .bg(if auto_scan_sessions { t.success } else { t.text_muted }),
        );

    // Floating Provider Menu (Popup-backed via MenuDrop)
    let provider_menu_list = if ws.ui.usage_provider_menu_open {
        let provider_choices: Vec<(String, String)> = if ws.ui.usage_provider_options.is_empty() {
            ws.ui.usage_provider_stats.iter().map(|s| (s.provider_id.clone(), s.provider_name.clone())).collect()
        } else {
            ws.ui.usage_provider_options.iter().map(|s| (s.provider_id.clone(), s.provider_name.clone())).collect()
        };
        let is_all_sel = ws.ui.usage_provider_filter.is_none();
        let mut list = vec![div()
            .id("prov-menu-item-all")
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .text_size(px(12.0))
            .text_color(t.text_primary)
            .bg(if is_all_sel { t.row_selected } else { crate::rgba_const(0x00000000) })
            .hover(|s| s.bg(t.row_hover))
            .child(i.t("usage.all_sources"))
            .children(is_all_sel.then(|| crate::icons::svg_icon(crate::icons::CHECK_SVG, px(11.0), t.accent)))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|ws, _, _, cx| {
                cx.stop_propagation();
                ws.ui.usage_provider_filter = None;
                ws.ui.usage_model_filter = None;
                ws.ui.usage_provider_menu_open = false;
                ws.ui.usage_page = 0;
                ws.refresh_usage_data(cx);
                cx.notify();
            }))];

        for (idx, (pid, pname)) in provider_choices.into_iter().enumerate() {
            let is_sel = ws.ui.usage_provider_filter.as_deref() == Some(&pid);
            list.push(
                div()
                    .id(gpui::ElementId::Name(format!("prov-menu-item-{}", idx).into()))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .text_size(px(12.0))
                    .text_color(t.text_primary)
                    .bg(if is_sel { t.row_selected } else { crate::rgba_const(0x00000000) })
                    .hover(|s| s.bg(t.row_hover))
                    .child(pname)
                    .children(is_sel.then(|| crate::icons::svg_icon(crate::icons::CHECK_SVG, px(11.0), t.accent)))
                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |ws, _, _, cx| {
                        cx.stop_propagation();
                        ws.ui.usage_provider_filter = Some(pid.clone());
                        ws.ui.usage_model_filter = None;
                        ws.ui.usage_provider_menu_open = false;
                        ws.ui.usage_page = 0;
                        ws.refresh_usage_data(cx);
                        cx.notify();
                    })),
            );
        }

        Some(div().flex().flex_col().gap(px(2.0)).children(list))
    } else {
        None
    };

    let provider_dropdown = {
        let mut drop = crate::components::MenuDrop::new(
            "usage-provider-dropdown",
            ws.ui.usage_provider_menu_open,
            &t,
            cx,
        )
        .menu_width(185.0)
        .max_height(240.0)
        .trigger(provider_trigger);
        if let Some(menu) = provider_menu_list {
            drop = drop.menu(menu);
        }
        drop.render(
            |ws, was_open, _cx| {
                ws.ui.usage_provider_menu_open = !was_open;
                ws.ui.usage_model_menu_open = false;
                ws.ui.usage_date_menu_open = false;
                ws.ui.usage_status_menu_open = false;
            },
            |ws, _cx| {
                ws.ui.usage_provider_menu_open = false;
            },
        )
    };

    // Floating Model Menu (Popup-backed via MenuDrop)
    let model_menu_list = if ws.ui.usage_model_menu_open {
        let model_choices: Vec<String> = if ws.ui.usage_model_options.is_empty() {
            ws.ui.usage_model_stats.iter().map(|s| s.model.clone()).collect()
        } else {
            ws.ui.usage_model_options.iter().map(|s| s.model.clone()).collect()
        };
        let is_all_sel = ws.ui.usage_model_filter.is_none();
        let mut list = vec![div()
            .id("model-menu-item-all")
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .text_size(px(12.0))
            .text_color(t.text_primary)
            .bg(if is_all_sel { t.row_selected } else { crate::rgba_const(0x00000000) })
            .hover(|s| s.bg(t.row_hover))
            .child(i.t("usage.all_models"))
            .children(is_all_sel.then(|| crate::icons::svg_icon(crate::icons::CHECK_SVG, px(11.0), t.accent)))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|ws, _, _, cx| {
                cx.stop_propagation();
                ws.ui.usage_model_filter = None;
                ws.ui.usage_model_menu_open = false;
                ws.ui.usage_page = 0;
                ws.refresh_usage_data(cx);
                cx.notify();
            }))];

        for (idx, mname) in model_choices.into_iter().enumerate() {
            let is_sel = ws.ui.usage_model_filter.as_deref() == Some(&mname);
            list.push(
                div()
                    .id(gpui::ElementId::Name(format!("model-menu-item-{}", idx).into()))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .font_family(".AppleSystemUIFontMonospaced")
                    .text_size(px(11.5))
                    .text_color(t.text_primary)
                    .bg(if is_sel { t.row_selected } else { crate::rgba_const(0x00000000) })
                    .hover(|s| s.bg(t.row_hover))
                    .child(mname.clone())
                    .children(is_sel.then(|| crate::icons::svg_icon(crate::icons::CHECK_SVG, px(11.0), t.accent)))
                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |ws, _, _, cx| {
                        cx.stop_propagation();
                        ws.ui.usage_model_filter = Some(mname.clone());
                        ws.ui.usage_model_menu_open = false;
                        ws.ui.usage_page = 0;
                        ws.refresh_usage_data(cx);
                        cx.notify();
                    })),
            );
        }

        Some(div().flex().flex_col().gap(px(2.0)).children(list))
    } else {
        None
    };

    let model_dropdown = {
        let mut drop = crate::components::MenuDrop::new(
            "usage-model-dropdown",
            ws.ui.usage_model_menu_open,
            &t,
            cx,
        )
        .menu_width(225.0)
        .max_height(240.0)
        .trigger(model_trigger);
        if let Some(menu) = model_menu_list {
            drop = drop.menu(menu);
        }
        drop.render(
            |ws, was_open, _cx| {
                ws.ui.usage_model_menu_open = !was_open;
                ws.ui.usage_provider_menu_open = false;
                ws.ui.usage_date_menu_open = false;
                ws.ui.usage_status_menu_open = false;
            },
            |ws, _cx| {
                ws.ui.usage_model_menu_open = false;
            },
        )
    };

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(app_selector)
                        .child(provider_dropdown)
                        .child(model_dropdown),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(auto_scan_toggle)
                        .child(sync_sessions_btn)
                        .child(refresh_interval_btn)
                        .child(date_dropdown)
                        .child(refresh_btn),
                ),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// 2. Hero Summary Section (UsageHero)
// ---------------------------------------------------------------------------

fn render_metric_card(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    value: impl Into<gpui::SharedString>,
    tooltip_text: Option<gpui::SharedString>,
    help_text: Option<gpui::SharedString>,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let id: gpui::ElementId = id.into();
    let help_id = gpui::ElementId::Name(format!("{}-help", id).into());
    let mut card = div()
        .id(id)
        .h(px(76.0))
        .min_w_0()
        .flex()
        .flex_col()
        .justify_between()
        .rounded(px(8.0))
        .border_1()
        .border_color(t.card_border)
        .bg(t.card_bg)
        .px(px(14.0))
        .py(px(12.0));

    if let Some(tip) = tooltip_text {
        card = card.tooltip(move |_win, cx| {
            cx.new(|_| crate::components::Tooltip::new(tip.clone())).into()
        });
    }

    let mut header = div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .min_w_0()
        .child(
            div()
                .truncate()
                .text_size(px(12.0))
                .text_color(t.text_secondary)
                .child(label.into()),
        );

    if let Some(help) = help_text {
        header = header.child(
            div()
                .id(help_id)
                .flex_none()
                .cursor_pointer()
                .tooltip(move |_win, cx| {
                    cx.new(|_| crate::components::Tooltip::with_max_width(help.clone(), px(320.0))).into()
                })
                .child(crate::icons::svg_icon(crate::icons::INFO_SVG, px(12.0), t.text_muted)),
        );
    }

    card.child(header).child(
        div()
            .truncate()
            .text_size(px(22.0))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(t.text_primary)
            .child(value.into()),
    )
}

fn render_mini_metric(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    value: impl Into<gpui::SharedString>,
    tooltip_text: Option<gpui::SharedString>,
    is_muted: bool,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let mut card = div()
        .id(id)
        .h(px(54.0))
        .min_w_0()
        .flex()
        .flex_col()
        .justify_between()
        .rounded(px(8.0))
        .bg(t.input_bg)
        .border_1()
        .border_color(t.card_border)
        .px(px(14.0))
        .py(px(8.0));

    if let Some(tip) = tooltip_text {
        card = card.tooltip(move |_win, cx| {
            cx.new(|_| crate::components::Tooltip::new(tip.clone())).into()
        });
    }

    card.child(
        div()
            .truncate()
            .text_size(px(11.5))
            .text_color(t.text_muted)
            .child(label.into()),
    )
    .child(
        div()
            .truncate()
            .text_size(px(15.0))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(if is_muted { t.text_muted } else { t.text_primary })
            .child(value.into()),
    )
}

fn render_usage_hero(ws: &Workspace, _cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let is_zh = ws.settings.language == aitoolplus_core::settings::Language::Zh;

    let is_loading = ws.ui.usage_summary.is_none() && ws.ui.usage_refreshing;
    let sum = ws.ui.usage_summary.clone().unwrap_or_default();
    let total_cost_num = sum.total_cost.parse::<f64>().unwrap_or(0.0);

    let (
        total_cost_display,
        total_cost_full,
        total_requests_display,
        real_total_short,
        real_total_full,
        hit_percent_label,
        fresh_input_short,
        fresh_input_full,
        output_short,
        output_full,
        cache_write_short,
        cache_write_full,
        cache_write_muted,
        cache_read_short,
        cache_read_full,
    ) = if is_loading {
        (
            "…".to_string(),
            None,
            "…".to_string(),
            "…".to_string(),
            None,
            "…".to_string(),
            "…".to_string(),
            None,
            "…".to_string(),
            None,
            "…".to_string(),
            None,
            true,
            "…".to_string(),
            None,
        )
    } else {
        let total_cost_display = if total_cost_num == 0.0 {
            "$0.00".to_string()
        } else if total_cost_num >= 0.01 {
            format!("${:.2}", total_cost_num)
        } else {
            format!("${:.4}", total_cost_num)
        };
        let total_cost_full = format!("${:.6}", total_cost_num);
        let total_requests_display = format_tokens_number(sum.total_requests);
        let real_total_short = format_tokens_short(sum.real_total_tokens, is_zh);
        let real_total_full = format_tokens_number(sum.real_total_tokens);
        let hit_rate_pct = (sum.cache_hit_rate * 100.0).clamp(0.0, 100.0);
        let hit_percent_label = if hit_rate_pct >= 99.95 {
            format!("{:.0}%", hit_rate_pct)
        } else {
            format!("{:.1}%", hit_rate_pct)
        };
        (
            total_cost_display,
            Some(total_cost_full.into()),
            total_requests_display,
            real_total_short,
            Some(real_total_full.into()),
            hit_percent_label,
            format_tokens_short(sum.total_input_tokens, is_zh),
            Some(format_tokens_number(sum.total_input_tokens).into()),
            format_tokens_short(sum.total_output_tokens, is_zh),
            Some(format_tokens_number(sum.total_output_tokens).into()),
            format_tokens_short(sum.total_cache_creation_tokens, is_zh),
            Some(format_tokens_number(sum.total_cache_creation_tokens).into()),
            sum.total_cache_creation_tokens == 0,
            format_tokens_short(sum.total_cache_read_tokens, is_zh),
            Some(format_tokens_number(sum.total_cache_read_tokens).into()),
        )
    };

    let primary_grid = div()
        .grid()
        .grid_cols(4)
        .gap(px(10.0))
        .child(render_metric_card(
            "metric-total-cost",
            i.t("usage.total_cost"),
            total_cost_display,
            total_cost_full,
            None,
            &t,
        ))
        .child(render_metric_card(
            "metric-total-requests",
            i.t("usage.total_requests"),
            total_requests_display,
            None,
            None,
            &t,
        ))
        .child(render_metric_card(
            "metric-real-total",
            i.t("usage.real_consumption_tokens"),
            real_total_short,
            real_total_full,
            Some(i.raw(
                "真实消耗 Tokens = 新增输入 + 输出 + 缓存写入 + 缓存命中（和指标卡同口径）",
                "Real Total Tokens = Fresh Input + Output + Cache Creation + Cache Read",
            )),
            &t,
        ))
        .child(render_metric_card(
            "metric-cache-hit-rate",
            i.t("usage.cache_hit_rate"),
            hit_percent_label,
            None,
            Some(i.raw(
                "缓存命中率 = 缓存命中 / (新增输入 + 缓存写入 + 缓存命中)",
                "Cache Hit Rate = Cache Read / (Fresh Input + Cache Write + Cache Read)",
            )),
            &t,
        ));

    let secondary_grid = div()
        .grid()
        .grid_cols(4)
        .gap(px(10.0))
        .child(render_mini_metric(
            "mini-fresh-input",
            i.t("usage.fresh_input"),
            fresh_input_short,
            fresh_input_full,
            is_loading,
            &t,
        ))
        .child(render_mini_metric(
            "mini-output",
            i.t("usage.output_2"),
            output_short,
            output_full,
            is_loading,
            &t,
        ))
        .child(render_mini_metric(
            "mini-cache-write",
            i.t("usage.cache_write_2"),
            cache_write_short,
            cache_write_full,
            cache_write_muted,
            &t,
        ))
        .child(render_mini_metric(
            "mini-cache-read",
            i.t("usage.cache_read"),
            cache_read_short,
            cache_read_full,
            is_loading,
            &t,
        ));

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(primary_grid)
        .child(secondary_grid)
        .into_any_element()
}

// ---------------------------------------------------------------------------
// 3. Trend Chart Section (Single Metric Bar Chart)
// ---------------------------------------------------------------------------

fn calculate_nice_ceiling(max_val: f64) -> f64 {
    if max_val <= 0.000001 {
        return 4.0;
    }
    let exponent = max_val.log10().floor();
    let fraction = max_val / 10.0f64.powf(exponent);
    let nice_fraction = if fraction <= 1.0 {
        1.0
    } else if fraction <= 1.2 {
        1.2
    } else if fraction <= 1.6 {
        1.6
    } else if fraction <= 2.0 {
        2.0
    } else if fraction <= 2.2 {
        2.2
    } else if fraction <= 2.4 {
        2.4
    } else if fraction <= 2.8 {
        2.8
    } else if fraction <= 3.0 {
        3.0
    } else if fraction <= 3.2 {
        3.2
    } else if fraction <= 4.0 {
        4.0
    } else if fraction <= 5.0 {
        5.0
    } else if fraction <= 6.0 {
        6.0
    } else if fraction <= 8.0 {
        8.0
    } else {
        10.0
    };
    nice_fraction * 10.0f64.powf(exponent)
}

fn format_tokens_axis_label(val: u64, is_zh: bool) -> String {
    if val == 0 {
        return "0".to_string();
    }
    if is_zh {
        if val >= 100_000_000 {
            if val % 100_000_000 == 0 {
                format!("{}亿", val / 100_000_000)
            } else {
                format!("{:.1}亿", val as f64 / 100_000_000.0)
            }
        } else if val >= 10_000 {
            if val % 10_000 == 0 {
                format!("{}万", val / 10_000)
            } else {
                format!("{:.1}万", val as f64 / 10_000.0)
            }
        } else {
            val.to_string()
        }
    } else {
        if val >= 1_000_000_000 {
            format!("{:.1}B", val as f64 / 1_000_000_000.0)
        } else if val >= 1_000_000 {
            format!("{:.1}M", val as f64 / 1_000_000.0)
        } else if val >= 1_000 {
            format!("{:.1}K", val as f64 / 1_000.0)
        } else {
            val.to_string()
        }
    }
}

fn format_cost_axis_label(val: f64) -> String {
    if val <= 0.0001 {
        "$0".to_string()
    } else if val >= 10.0 {
        format!("${:.0}", val)
    } else if val >= 1.0 {
        format!("${:.1}", val)
    } else {
        format!("${:.2}", val)
    }
}

fn parse_bucket_dates(raw_date: &str) -> Option<(chrono::NaiveDate, chrono::NaiveDate)> {
    if let Some((a, b)) = raw_date.split_once("..") {
        let da = chrono::NaiveDate::parse_from_str(a, "%Y-%m-%d").ok()?;
        let db = chrono::NaiveDate::parse_from_str(b, "%Y-%m-%d").ok()?;
        Some((da, db))
    } else if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(raw_date, "%Y-%m-%dT%H:%M:%S") {
        let d = ndt.date();
        Some((d, d))
    } else if let Ok(nd) = chrono::NaiveDate::parse_from_str(raw_date, "%Y-%m-%d") {
        Some((nd, nd))
    } else {
        None
    }
}

fn format_tooltip_date(raw_date: &str, is_hourly: bool) -> String {
    use chrono::Datelike;
    if let Some((a, b)) = raw_date.split_once("..") {
        if let (Ok(da), Ok(db)) = (
            chrono::NaiveDate::parse_from_str(a, "%Y-%m-%d"),
            chrono::NaiveDate::parse_from_str(b, "%Y-%m-%d"),
        ) {
            if da.year() == db.year() {
                return format!("{} - {}", da.format("%Y/%m/%d"), db.format("%m/%d"));
            }
            return format!("{} - {}", da.format("%Y/%m/%d"), db.format("%Y/%m/%d"));
        }
    }
    if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(raw_date, "%Y-%m-%dT%H:%M:%S") {
        if is_hourly {
            ndt.format("%Y/%m/%d %H:%M").to_string()
        } else {
            ndt.format("%Y/%m/%d").to_string()
        }
    } else if let Ok(nd) = chrono::NaiveDate::parse_from_str(raw_date, "%Y-%m-%d") {
        nd.format("%Y/%m/%d").to_string()
    } else {
        raw_date.to_string()
    }
}

fn format_x_tick_date(
    raw_date: &str,
    is_hourly: bool,
    spans_multiple_days: bool,
    spans_multiple_years: bool,
) -> String {
    if is_hourly {
        if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(raw_date, "%Y-%m-%dT%H:%M:%S") {
            if spans_multiple_days {
                ndt.format("%m/%d %H:%M").to_string()
            } else {
                ndt.format("%H:%M").to_string()
            }
        } else {
            raw_date.to_string()
        }
    } else if let Some((start, _)) = parse_bucket_dates(raw_date) {
        if spans_multiple_years {
            start.format("%y/%m/%d").to_string()
        } else {
            start.format("%m/%d").to_string()
        }
    } else {
        raw_date.to_string()
    }
}

fn compute_x_tick_indices(
    bucket_count: usize,
    is_hourly: bool,
    spans_multiple_days: bool,
    spans_multiple_years: bool,
    est_plot_w: f32,
) -> Vec<usize> {
    if bucket_count == 0 {
        return Vec::new();
    }
    let min_px_per_tick = if is_hourly && spans_multiple_days {
        110.0f32
    } else if spans_multiple_years {
        105.0f32
    } else {
        85.0f32
    };
    let width_cap = ((est_plot_w.max(320.0) / min_px_per_tick).floor() as usize).clamp(3, 8);
    let tick_interval = if is_hourly {
        bucket_count
            .div_ceil(width_cap.min(if spans_multiple_days { 5 } else { 6 }))
            .max(1)
    } else if !spans_multiple_years && bucket_count <= 8 && width_cap >= bucket_count {
        1
    } else {
        bucket_count
            .div_ceil(width_cap.min(if spans_multiple_years { 6 } else { 7 }))
            .max(1)
    };

    let min_tail_gap = (tick_interval * 3).div_ceil(4).max(1);
    let mut indices = Vec::with_capacity(8);
    let mut last_tick_idx: Option<usize> = None;
    for i in 0..bucket_count {
        let is_regular_tick = i % tick_interval == 0;
        let is_last_tick = i == bucket_count - 1
            && last_tick_idx.is_none_or(|last| i >= last + min_tail_gap);
        if is_regular_tick || is_last_tick {
            last_tick_idx = Some(i);
            indices.push(i);
        }
    }
    indices
}

fn get_metric_stat_value(stat: &aitoolplus_core::usage::DailyStats, metric: UsageChartMetric) -> f64 {
    match metric {
        UsageChartMetric::Tokens => {
            (stat.total_input_tokens
                + stat.total_output_tokens
                + stat.total_cache_creation_tokens
                + stat.total_cache_read_tokens) as f64
        }
        UsageChartMetric::Requests => stat.request_count as f64,
        UsageChartMetric::Cost => stat.total_cost.parse::<f64>().unwrap_or(0.0),
    }
}

fn format_y_tick_label(val: f64, metric: UsageChartMetric, is_zh: bool) -> String {
    if val <= 0.00001 {
        return match metric {
            UsageChartMetric::Cost => "$0".to_string(),
            _ => "0".to_string(),
        };
    }
    match metric {
        UsageChartMetric::Tokens => format_tokens_axis_label(val.round() as u64, is_zh),
        UsageChartMetric::Requests => {
            if val >= 10_000.0 && is_zh {
                format!("{:.1}万", val / 10_000.0)
            } else if val >= 1_000.0 && !is_zh {
                format!("{:.1}K", val / 1_000.0)
            } else {
                format!("{:.0}", val)
            }
        }
        UsageChartMetric::Cost => format_cost_axis_label(val),
    }
}

fn format_metric_value(val: f64, metric: UsageChartMetric, is_zh: bool) -> String {
    match metric {
        UsageChartMetric::Tokens => {
            let num = val.round() as u64;
            format!("{} Tokens", format_tokens_number(num))
        }
        UsageChartMetric::Requests => {
            let num = val.round() as u64;
            if is_zh {
                format!("{} 次", format_tokens_number(num))
            } else {
                format!("{} reqs", format_tokens_number(num))
            }
        }
        UsageChartMetric::Cost => format!("${:.4}", val),
    }
}

fn render_trend_chart(ws: &Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let is_zh = ws.i18n.is_zh();

    let trends = &ws.ui.usage_trends;
    if trends.is_empty() {
        return div()
            .p(px(20.0))
            .rounded(px(10.0))
            .bg(t.card_bg)
            .border_1()
            .border_color(t.card_border)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .py(px(40.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(t.text_muted)
                    .child(i.t("usage.no_trend_data_available")),
            )
            .into_any_element();
    }

    let is_hourly = ws.ui.usage_range == UsageRangePreset::Today;
    let range_label = match ws.ui.usage_range {
        UsageRangePreset::Today => i.t("usage.today"),
        UsageRangePreset::Days7 => i.t("usage.k_7_days"),
        UsageRangePreset::Days30 => i.t("usage.k_30_days"),
        UsageRangePreset::Months6 => i.t("usage.k_6_months"),
    };

    let metric = ws.ui.usage_chart_metric;
    let metric_label = match metric {
        UsageChartMetric::Tokens => "Tokens".into(),
        UsageChartMetric::Requests => i.raw("请求数", "Requests"),
        UsageChartMetric::Cost => i.raw("成本", "Cost"),
    };

    // Card Layout Constants
    let pad_left = 52.0f32;
    let pad_right = 16.0f32;
    let pad_top = 10.0f32;
    let pad_bottom = 24.0f32;
    let plot_h = 120.0f32;
    let total_chart_h = pad_top + plot_h + pad_bottom;

    let bucket_count = trends.len();

    let values: Vec<f64> = trends
        .iter()
        .map(|s| get_metric_stat_value(s, metric))
        .collect();

    let max_val = values.iter().copied().fold(0.0, f64::max);

    let ceiling = match metric {
        UsageChartMetric::Tokens => calculate_nice_ceiling(max_val).max(10_000.0),
        UsageChartMetric::Requests => calculate_nice_ceiling(max_val).max(10.0),
        UsageChartMetric::Cost => calculate_nice_ceiling(max_val).max(0.10),
    };

    // 1. Y-Axis Labels (3 levels: 0%, 50%, 100%)
    let mut y_axis_labels = Vec::new();
    for level in 0..=2 {
        let ratio = level as f32 / 2.0;
        let line_y = pad_top + (1.0 - ratio) * plot_h;
        let tick_val = ceiling * ratio as f64;
        let lbl = format_y_tick_label(tick_val, metric, is_zh);

        y_axis_labels.push(
            div()
                .absolute()
                .top(px(line_y - 8.0))
                .left_0()
                .w(px(pad_left - 8.0))
                .flex()
                .justify_end()
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted)
                        .child(lbl),
                ),
        );
    }

    // 2. Bar Canvas
    let hovered_idx = ws.ui.usage_hovered_bucket;
    let grid_color = t.card_border.opacity(0.40);
    let accent_color = t.accent;
    let subtle_hover_bg = t.text_primary.opacity(0.05);

    let values_for_canvas = values.clone();
    let canvas_bounds = std::rc::Rc::new(std::cell::Cell::new(None::<gpui::Bounds<gpui::Pixels>>));
    let canvas_bounds_prepaint = canvas_bounds.clone();
    let bar_canvas = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .right_0()
        .child(
            gpui::canvas(
                move |bounds, _window, _cx| {
                    canvas_bounds_prepaint.set(Some(bounds));
                    bounds
                },
                move |bounds, _, window, _cx| {
                    let cnt = values_for_canvas.len();
                    if cnt == 0 {
                        return;
                    }
                    let left_x = bounds.origin.x + px(pad_left);
                    let right_x = bounds.origin.x + bounds.size.width - px(pad_right);
                    let plot_w = (right_x.as_f32() - left_x.as_f32()).max(1.0);
                    let top_y = bounds.origin.y + px(pad_top);
                    let bottom_y = bounds.origin.y + px(pad_top + plot_h);

                    // 1. Horizontal dashed grid lines (levels 1, 2)
                    for level in 1..=2 {
                        let ratio = level as f32 / 2.0;
                        let y = bottom_y.as_f32() - ratio * plot_h;
                        let mut grid_b = gpui::PathBuilder::stroke(px(1.0)).dash_array(&[px(3.0), px(3.0)]);
                        grid_b.move_to(gpui::point(left_x, px(y)));
                        grid_b.line_to(gpui::point(right_x, px(y)));
                        if let Ok(p) = grid_b.build() {
                            window.paint_path(p, grid_color);
                        }
                    }

                    // Bottom baseline (level 0)
                    let mut baseline_b = gpui::PathBuilder::stroke(px(1.0));
                    baseline_b.move_to(gpui::point(left_x, bottom_y));
                    baseline_b.line_to(gpui::point(right_x, bottom_y));
                    if let Ok(p) = baseline_b.build() {
                        window.paint_path(p, grid_color);
                    }

                    // 2. Bars and column hover background
                    let bucket_w = plot_w / cnt as f32;
                    let max_bar_w = 36.0f32;
                    let bar_w = (bucket_w * 0.65).clamp(3.0, max_bar_w);

                    for (i, &val) in values_for_canvas.iter().enumerate() {
                        let col_left = left_x.as_f32() + i as f32 * bucket_w;
                        let col_cx = col_left + bucket_w * 0.5;

                        // Hovered column background
                        if hovered_idx == Some(i) {
                            let hover_quad = gpui::Bounds {
                                origin: gpui::point(px(col_left + 1.0), top_y),
                                size: gpui::size(px((bucket_w - 2.0).max(2.0)), px(plot_h)),
                            };
                            window.paint_quad(
                                gpui::fill(hover_quad, subtle_hover_bg).corner_radii(gpui::Corners {
                                    top_left: px(4.0),
                                    top_right: px(4.0),
                                    bottom_right: px(0.0),
                                    bottom_left: px(0.0),
                                }),
                            );
                        }

                        if val > 0.0 {
                            let ratio = (val / ceiling).clamp(0.0, 1.0) as f32;
                            let bar_h = (ratio * plot_h).max(2.0);
                            let bar_bounds = gpui::Bounds {
                                origin: gpui::point(px(col_cx - bar_w * 0.5), px(bottom_y.as_f32() - bar_h)),
                                size: gpui::size(px(bar_w), px(bar_h)),
                            };

                            let bar_color = if hovered_idx == Some(i) {
                                accent_color
                            } else {
                                accent_color.opacity(0.85)
                            };

                            window.paint_quad(
                                gpui::fill(bar_bounds, bar_color).corner_radii(gpui::Corners {
                                    top_left: px(3.0),
                                    top_right: px(3.0),
                                    bottom_right: px(0.0),
                                    bottom_left: px(0.0),
                                }),
                            );
                        }
                    }
                },
            )
            .size_full(),
        );

    // 3. X-Axis Tick Labels
    use chrono::Datelike;
    let first_dates = trends.first().and_then(|s| parse_bucket_dates(&s.date));
    let last_dates = trends.last().and_then(|s| parse_bucket_dates(&s.date));
    let (spans_multiple_days, spans_multiple_years) = match (first_dates, last_dates) {
        (Some((fd, _)), Some((_, ld))) => (fd != ld, fd.year() != ld.year()),
        _ => (false, false),
    };
    let est_plot_w =
        (ws.settings.window_bounds.map(|(_, _, w, _)| w as f32).unwrap_or(1180.0) - 350.0)
            .max(320.0);
    let tick_indices = compute_x_tick_indices(
        bucket_count,
        is_hourly,
        spans_multiple_days,
        spans_multiple_years,
        est_plot_w,
    );
    let mut x_ticks = Vec::with_capacity(tick_indices.len());
    for i in tick_indices {
        let pct = (i as f32 + 0.5) / bucket_count as f32 * 100.0;
        let tick_text = format_x_tick_date(
            &trends[i].date,
            is_hourly,
            spans_multiple_days,
            spans_multiple_years,
        );

        let tick_box = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(96.0))
            .left(gpui::relative(pct / 100.0))
            .ml(px(-48.0))
            .flex()
            .items_center()
            .justify_center();

        x_ticks.push(
            tick_box.child(
                div()
                    .whitespace_nowrap()
                    .text_size(px(11.0))
                    .text_color(t.text_muted)
                    .child(tick_text),
            ),
        );
    }

    let x_axis_row = div()
        .absolute()
        .bottom_0()
        .left(px(pad_left))
        .right(px(pad_right))
        .h(px(pad_bottom))
        .children(x_ticks);

    // 4. Hit-testing overlay (single O(1) coordinate calculation instead of N flex children)
    let hover_area = div()
        .id("trend-hover-area")
        .absolute()
        .top(px(pad_top))
        .bottom(px(pad_bottom))
        .left(px(pad_left))
        .right(px(pad_right))
        .cursor_crosshair()
        .on_mouse_move(cx.listener(move |ws, ev: &gpui::MouseMoveEvent, _, cx| {
            cx.stop_propagation();
            let Some(bounds) = canvas_bounds.get() else {
                return;
            };
            if bucket_count == 0 {
                return;
            }
            let left_x = bounds.origin.x.as_f32() + pad_left;
            let plot_w = (bounds.size.width.as_f32() - pad_left - pad_right).max(1.0);
            let rel_x = (ev.position.x.as_f32() - left_x).clamp(0.0, plot_w - 0.001);
            let idx = ((rel_x / plot_w) * bucket_count as f32) as usize;
            let idx = idx.min(bucket_count - 1);
            if ws.ui.usage_hovered_bucket != Some(idx) {
                ws.ui.usage_hovered_bucket = Some(idx);
                cx.notify();
            }
        }));

    // 5. Floating Tooltip Card
    let floating_tooltip = if let Some(h_idx) = hovered_idx {
        if h_idx < bucket_count {
            let stat = &trends[h_idx];
            let heading = format_tooltip_date(&stat.date, is_hourly);
            let val = get_metric_stat_value(stat, metric);
            let formatted_val = format_metric_value(val, metric, is_zh);

            let pct = (h_idx as f32 + 0.5) / bucket_count as f32 * 100.0;
            let is_right_half = h_idx > bucket_count / 2;

            let mut card = div()
                .absolute()
                .top(px(pad_top + 8.0))
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(t.card_bg)
                .border_1()
                .border_color(t.card_border)
                .shadow_md()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.text_primary)
                        .child(heading),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(12.0))
                        .child(div().size(px(8.0)).rounded(px(2.0)).bg(t.accent))
                        .child(div().text_color(t.text_secondary).child(metric_label.clone()))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.text_primary)
                                .child(formatted_val),
                        ),
                );

            if is_right_half {
                card = card.right(gpui::relative((100.0 - pct) / 100.0)).mr(px(pad_right + 12.0));
            } else {
                card = card.left(gpui::relative(pct / 100.0)).ml(px(pad_left + 12.0));
            }

            Some(card)
        } else {
            None
        }
    } else {
        None
    };

    // Metric selector (Segmented Control)
    let metric_selector = crate::components::segmented_pill_selector(
        "usage-trend-metric",
        vec![
            (UsageChartMetric::Tokens, None, "Tokens".into()),
            (UsageChartMetric::Requests, None, i.raw("请求数", "Requests")),
            (UsageChartMetric::Cost, None, i.raw("成本", "Cost")),
        ],
        metric,
        &t,
        cx,
        |ws, m, _, cx| {
            ws.ui.usage_chart_metric = m;
            cx.notify();
        },
    );

    div()
        .rounded(px(10.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .px(px(16.0))
        .py(px(12.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .on_mouse_move(cx.listener(|ws, _, _, cx| {
            if ws.ui.usage_hovered_bucket.is_some() {
                ws.ui.usage_hovered_bucket = None;
                cx.notify();
            }
        }))
        .child(
            // Header: title + active legend pill on left, metric selector on right
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.text_secondary)
                                .child(format!("{} {}", range_label, i.t("usage.usage_trends"))),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(div().size(px(8.0)).rounded(px(2.0)).bg(t.accent))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.text_secondary)
                                        .child(metric_label),
                                ),
                        ),
                )
                .child(metric_selector),
        )
        .child(
            div()
                .relative()
                .w_full()
                .h(px(total_chart_h))
                .on_mouse_move(cx.listener(|ws, _, _, cx| {
                    if ws.ui.usage_hovered_bucket.is_some() {
                        ws.ui.usage_hovered_bucket = None;
                        cx.notify();
                    }
                }))
                .children(y_axis_labels)
                .child(bar_canvas)
                .children(floating_tooltip)
                .child(hover_area)
                .child(x_axis_row),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// 4. Tabbed Detail Tables (Logs, Providers, Models, Pricing)
// ---------------------------------------------------------------------------

fn render_usage_tables(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let current_subtab = ws.ui.usage_subtab;
    let tabs = vec![
        (UsageSubTab::Logs, UsageSubTab::Logs.label(&i)),
        (UsageSubTab::Providers, UsageSubTab::Providers.label(&i)),
        (UsageSubTab::Models, UsageSubTab::Models.label(&i)),
        (UsageSubTab::Pricing, UsageSubTab::Pricing.label(&i)),
    ];

    let tab_bar = crate::components::segmented_tab_bar(
        "usage-subtabs",
        tabs,
        current_subtab,
        &t,
        cx,
        |ws, tab, _window, cx| {
            ws.ui.usage_subtab = tab;
            if tab == UsageSubTab::Pricing || ws.ui.usage_summary.is_none() {
                ws.refresh_usage_data(cx);
            }
            cx.notify();
        },
    );

    let body = match current_subtab {
        UsageSubTab::Logs => render_logs_table(ws, cx),
        UsageSubTab::Providers => render_providers_table(ws, cx),
        UsageSubTab::Models => render_models_table(ws, cx),
        UsageSubTab::Pricing => render_pricing_table(ws, cx),
    };

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(tab_bar)
        .child(body)
        .into_any_element()
}

fn render_logs_table(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let logs = &ws.ui.usage_logs.data;
    let total = ws.ui.usage_logs.total;
    let page = ws.ui.usage_page;
    let page_size = 20;
    let total_pages = (total + page_size - 1) / page_size;

    // Status code filter toolbar above logs table
    let status_options = vec![
        (None, i.t("usage.all_status")),
        (Some(200), "200 OK".into()),
        (Some(400), "400 Bad Request".into()),
        (Some(401), "401 Unauthorized".into()),
        (Some(429), "429 Rate Limit".into()),
        (Some(500), "500 Server Error".into()),
    ];

    let current_status = ws.ui.usage_status_filter;
    let status_filter_bar = div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .children(status_options.into_iter().map(|(val, lbl)| {
            let is_active = current_status == val;
            let tab_theme = t.clone();
            let item_id = format!("status-filter-{:?}", val);
            div()
                .id(gpui::ElementId::Name(item_id.into()))
                .cursor_pointer()
                .px(px(9.0))
                .py(px(3.5))
                .rounded(px(7.0))
                .text_size(px(11.0))
                .font_weight(if is_active { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::MEDIUM })
                .text_color(if is_active { tab_theme.text_primary } else { tab_theme.text_secondary })
                .bg(if is_active { tab_theme.tab_active_bg } else { tab_theme.input_bg })
                .border_1()
                .border_color(if is_active { tab_theme.card_border_hover } else { tab_theme.card_border })
                .when(is_active, |s| s.shadow_xs())
                .hover(|s| s.bg(tab_theme.row_hover).text_color(tab_theme.text_primary))
                .child(lbl)
                .on_click(cx.listener(move |ws, _, _, cx| {
                    ws.ui.usage_status_filter = val;
                    ws.ui.usage_page = 0;
                    ws.refresh_usage_data(cx);
                    cx.notify();
                }))
        }));

    // Header row
    let thead = div()
        .flex()
        .items_center()
        .px(px(12.0))
        .py(px(8.0))
        .bg(t.input_bg)
        .rounded_t(px(8.0))
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(t.text_secondary)
        .child(div().w(px(110.0)).child(i.t("usage.time")))
        .child(div().w(px(130.0)).child(i.t("usage.provider")))
        .child(div().flex_1().child(i.t("usage.model")))
        .child(div().w(px(85.0)).text_right().child(i.t("usage.input")))
        .child(div().w(px(80.0)).text_right().child(i.t("usage.output")))
        .child(div().w(px(85.0)).text_right().child(i.t("usage.cost")))
        .child(div().w(px(85.0)).text_right().child(i.t("usage.latency")))
        .child(div().w(px(65.0)).text_center().child(i.t("usage.status")))
        .child(div().w(px(60.0)).text_center().child(i.t("usage.source")));

    let tbody = if logs.is_empty() {
        div()
            .py(px(40.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.5))
            .text_color(t.text_muted)
            .child(i.t("usage.no_request_logs_found"))
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .children(logs.iter().map(|log| {
                let time_str = format_timestamp(log.created_at);
                let is_success = log.status_code >= 200 && log.status_code < 300;
                let cost_num = log.total_cost_usd.parse::<f64>().unwrap_or(0.0);
                let latency_sec = log.latency_ms as f64 / 1000.0;

                let model_display = if let Some(req_m) = &log.request_model {
                    if req_m != &log.model && !req_m.is_empty() {
                        format!("{} → {}", req_m, log.model)
                    } else {
                        log.model.clone()
                    }
                } else {
                    log.model.clone()
                };

                let cache_info = if log.cache_read_tokens > 0 || log.cache_creation_tokens > 0 {
                    let mut parts = Vec::new();
                    if log.cache_read_tokens > 0 {
                        parts.push(format!("R:{}", format_tokens_number(log.cache_read_tokens as u64)));
                    }
                    if log.cache_creation_tokens > 0 {
                        parts.push(format!("W:{}", format_tokens_number(log.cache_creation_tokens as u64)));
                    }
                    parts.join(" · ")
                } else {
                    String::new()
                };

                div()
                    .flex()
                    .items_center()
                    .px(px(12.0))
                    .py(px(7.5))
                    .border_b_1()
                    .border_color(t.card_border)
                    .text_size(px(12.0))
                    .text_color(t.text_primary)
                    .hover(|s| s.bg(t.input_bg))
                    .child(div().w(px(110.0)).text_color(t.text_secondary).text_size(px(11.0)).child(time_str))
                    .child(div().w(px(130.0)).text_color(t.accent).font_weight(gpui::FontWeight::MEDIUM).child(log.provider_name.clone().unwrap_or(log.provider_id.clone())))
                    .child(
                        div()
                            .flex_1()
                            .font_family(".AppleSystemUIFontMonospaced")
                            .text_size(px(11.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(model_display),
                    )
                    .child(
                        div()
                            .w(px(85.0))
                            .flex()
                            .flex_col()
                            .items_end()
                            .child(div().child(format_tokens_number(log.input_tokens as u64)))
                            .when(!cache_info.is_empty(), |s| {
                                s.child(div().text_size(px(9.5)).text_color(crate::rgba_const(0xa855f7ff)).child(cache_info))
                            }),
                    )
                    .child(div().w(px(80.0)).text_right().child(format_tokens_number(log.output_tokens as u64)))
                    .child(div().w(px(85.0)).text_right().font_weight(gpui::FontWeight::MEDIUM).text_color(crate::rgba_const(0x10b981ff)).child(format!("${cost_num:.4}")))
                    .child(div().w(px(85.0)).text_right().text_color(t.text_secondary).text_size(px(11.0)).child(format!("{:.1}s", latency_sec)))
                    .child(
                        div()
                            .w(px(65.0))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(if is_success { crate::rgba_const(0x22c55e20) } else { crate::rgba_const(0xef444420) })
                                    .text_color(if is_success { crate::rgba_const(0x22c55eff) } else { crate::rgba_const(0xef4444ff) })
                                    .text_size(px(10.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(log.status_code.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .w(px(60.0))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(t.text_muted)
                                    .child(log.data_source.clone().unwrap_or_else(|| "proxy".to_string())),
                            ),
                    )
            }))
            .into_any_element()
    };

    // Pagination
    let pagination = div()
        .flex()
        .items_center()
        .justify_between()
        .pt(px(8.0))
        .text_size(px(12.0))
        .text_color(t.text_secondary)
        .child(
            div().child(format!(
                "{}: {} ({} / {})",
                i.t("usage.total_records"),
                total,
                if total == 0 { 0 } else { page + 1 },
                total_pages.max(1)
            )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    button_l(
                        "logs-prev-page",
                        i.t("usage.previous"),
                        ButtonVariant::Secondary,
                        &t,
                        cx,
                        move |ws, _, _, cx| {
                            if ws.ui.usage_page > 0 {
                                ws.ui.usage_page -= 1;
                                ws.refresh_usage_data(cx);
                                cx.notify();
                            }
                        },
                    ),
                )
                .child(
                    button_l(
                        "logs-next-page",
                        i.t("usage.next"),
                        ButtonVariant::Secondary,
                        &t,
                        cx,
                        move |ws, _, _, cx| {
                            if (ws.ui.usage_page + 1) < total_pages {
                                ws.ui.usage_page += 1;
                                ws.refresh_usage_data(cx);
                                cx.notify();
                            }
                        },
                    ),
                ),
        );

    div()
        .p(px(16.0))
        .rounded(px(12.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(status_filter_bar)
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(t.text_muted)
                        .child(format!("{}: {} 条", i.t("usage.showing"), logs.len())),
                ),
        )
        .child(thead)
        .child(tbody)
        .child(pagination)
        .into_any_element()
}

fn render_providers_table(ws: &Workspace, _cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let stats = &ws.ui.usage_provider_stats;

    let thead = div()
        .flex()
        .items_center()
        .px(px(12.0))
        .py(px(8.0))
        .bg(t.input_bg)
        .rounded_t(px(8.0))
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(t.text_secondary)
        .child(div().flex_1().child(i.t("usage.provider_name")))
        .child(div().w(px(100.0)).text_right().child(i.t("usage.requests")))
        .child(div().w(px(120.0)).text_right().child(i.t("usage.tokens")))
        .child(div().w(px(110.0)).text_right().child(i.t("usage.total_cost_2")))
        .child(div().w(px(100.0)).text_right().child(i.t("usage.success_rate")))
        .child(div().w(px(90.0)).text_right().child(i.t("usage.avg_latency")));

    let tbody = if stats.is_empty() {
        div()
            .py(px(40.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.5))
            .text_color(t.text_muted)
            .child(i.t("usage.no_provider_statistics_availab"))
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .children(stats.iter().map(|p| {
                let cost_num = p.total_cost.parse::<f64>().unwrap_or(0.0);
                div()
                    .flex()
                    .items_center()
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(t.card_border)
                    .text_size(px(12.0))
                    .text_color(t.text_primary)
                    .hover(|s| s.bg(t.input_bg))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(t.accent)
                            .child(p.provider_name.clone()),
                    )
                    .child(div().w(px(100.0)).text_right().child(format_tokens_number(p.request_count)))
                    .child(div().w(px(120.0)).text_right().child(format_tokens_number(p.total_tokens)))
                    .child(div().w(px(110.0)).text_right().font_weight(gpui::FontWeight::SEMIBOLD).text_color(crate::rgba_const(0x10b981ff)).child(format!("${cost_num:.4}")))
                    .child(div().w(px(100.0)).text_right().child(format!("{:.1}%", p.success_rate)))
                    .child(div().w(px(90.0)).text_right().text_color(t.text_muted).child(format!("{}ms", p.avg_latency_ms)))
            }))
            .into_any_element()
    };

    div()
        .p(px(16.0))
        .rounded(px(12.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(thead)
        .child(tbody)
        .into_any_element()
}

fn render_models_table(ws: &Workspace, _cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let stats = &ws.ui.usage_model_stats;

    let thead = div()
        .flex()
        .items_center()
        .px(px(12.0))
        .py(px(8.0))
        .bg(t.input_bg)
        .rounded_t(px(8.0))
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(t.text_secondary)
        .child(div().flex_1().child(i.t("usage.model_name")))
        .child(div().w(px(100.0)).text_right().child(i.t("usage.requests")))
        .child(div().w(px(130.0)).text_right().child(i.t("usage.tokens")))
        .child(div().w(px(120.0)).text_right().child(i.t("usage.total_cost")))
        .child(div().w(px(120.0)).text_right().child(i.t("usage.avg_cost_req")));

    let tbody = if stats.is_empty() {
        div()
            .py(px(40.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.5))
            .text_color(t.text_muted)
            .child(i.t("usage.no_model_statistics_available"))
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .children(stats.iter().map(|m| {
                let cost_num = m.total_cost.parse::<f64>().unwrap_or(0.0);
                let avg_cost_num = m.avg_cost_per_request.parse::<f64>().unwrap_or(0.0);
                div()
                    .flex()
                    .items_center()
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(t.card_border)
                    .text_size(px(12.0))
                    .text_color(t.text_primary)
                    .hover(|s| s.bg(t.input_bg))
                    .child(
                        div()
                            .flex_1()
                            .font_family(".AppleSystemUIFontMonospaced")
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(m.model.clone()),
                    )
                    .child(div().w(px(100.0)).text_right().child(format_tokens_number(m.request_count)))
                    .child(div().w(px(130.0)).text_right().child(format_tokens_number(m.total_tokens)))
                    .child(div().w(px(120.0)).text_right().font_weight(gpui::FontWeight::SEMIBOLD).text_color(crate::rgba_const(0x10b981ff)).child(format!("${cost_num:.4}")))
                    .child(div().w(px(120.0)).text_right().text_color(t.text_secondary).child(format!("${avg_cost_num:.6}")))
            }))
            .into_any_element()
    };

    div()
        .p(px(16.0))
        .rounded(px(12.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(thead)
        .child(tbody)
        .into_any_element()
}

fn render_pricing_table(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let apps: Vec<(&'static str, &'static str, &'static [u8], gpui::Rgba)> =
        visible_usage_apps(&ws.settings.visible_tools)
            .into_iter()
            .map(|meta| (meta.key, meta.en, meta.icon, crate::rgba_const(meta.brand_color)))
            .collect();
    let save_app_keys: Vec<&'static str> = apps.iter().map(|(k, _, _, _)| *k).collect();

    // Ensure inputs and sources are initialized
    for (app_id, _, _, _) in &apps {
        let app_key = app_id.to_string();
        if !ws.ui.usage_app_pricing_inputs.contains_key(&app_key) {
            let mult = ws.ui.usage_app_pricing_configs
                .iter()
                .find(|c| c.app_type == *app_id)
                .map(|c| c.cost_multiplier.clone())
                .unwrap_or_else(|| "1.0".to_string());
            let ti = cx.new(|cx| {
                let mut inp = TextInput::new("1.0", cx);
                inp.set_text_silent(mult, cx);
                inp
            });
            ws.ui.usage_app_pricing_inputs.insert(app_key.clone(), ti);
        }
        if !ws.ui.usage_app_pricing_sources.contains_key(&app_key) {
            let src = ws.ui.usage_app_pricing_configs
                .iter()
                .find(|c| c.app_type == *app_id)
                .map(|c| c.pricing_model_source.clone())
                .unwrap_or_else(|| "response".to_string());
            ws.ui.usage_app_pricing_sources.insert(app_key, src);
        }
    }

    let save_btn = button_with_icon_l(
        "save-app-pricing-btn",
        crate::icons::CHECK_SVG,
        i.t("usage.save_configuration"),
        ButtonVariant::Primary,
        &t,
        cx,
        move |ws, _, _, cx| {
            let db = match ws.ensure_usage_db() {
                Some(d) => d,
                None => return,
            };
            let mut valid = true;
            for app in &save_app_keys {
                let mult_str = ws.ui.usage_app_pricing_inputs.get(*app)
                    .map(|ti| ti.read(cx).text().trim().to_string())
                    .unwrap_or_else(|| "1.0".to_string());
                if mult_str.is_empty() || mult_str.parse::<f64>().is_err() || mult_str.parse::<f64>().unwrap() < 0.0 {
                    ws.ui.toast(format!("{}: {}", app, ws.i18n.t("usage.multiplier_must_be_a")), true);
                    valid = false;
                    break;
                }
            }
            if valid {
                for app in &save_app_keys {
                    let mult_str = ws.ui.usage_app_pricing_inputs.get(*app)
                        .map(|ti| ti.read(cx).text().trim().to_string())
                        .unwrap_or_else(|| "1.0".to_string());
                    let src = ws.ui.usage_app_pricing_sources.get(*app)
                        .cloned()
                        .unwrap_or_else(|| "response".to_string());
                    let _ = db.set_app_pricing_config(app, &mult_str, &src);
                }
                ws.refresh_usage_data(cx);
                ws.ui.toast(ws.i18n.t("usage.global_pricing_configuration_s").to_string(), false);
                cx.notify();
            }
        },
    );

    let global_thead = div()
        .flex()
        .items_center()
        .px(px(14.0))
        .py(px(8.0))
        .bg(t.input_bg)
        .rounded_t(px(8.0))
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(t.text_secondary)
        .child(div().w(px(160.0)).child(i.t("usage.application")))
        .child(div().w(px(140.0)).child(i.t("usage.cost_multiplier")))
        .child(div().w(px(220.0)).child(i.t("usage.pricing_model_source")))
        .child(div().flex_1().child(i.t("usage.billing_behavior")));

    let mut global_rows = Vec::new();
    for (app_id, app_name, icon, brand_color) in &apps {
        let app_key = app_id.to_string();
        let ti = ws.ui.usage_app_pricing_inputs.get(&app_key).unwrap().clone();
        let current_source = ws.ui.usage_app_pricing_sources.get(&app_key).cloned().unwrap_or_else(|| "response".to_string());
        let is_resp = current_source == "response";

        let source_toggle = {
            let key1 = app_key.clone();
            let key2 = app_key.clone();
            let active_border = if t.is_dark { t.card_border_hover } else { t.card_border };
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .p(px(3.0))
                .rounded(px(9.0))
                .bg(t.tab_bar_bg)
                .border_1()
                .border_color(t.sidebar_border)
                .child(
                    div()
                        .id(gpui::ElementId::Name(format!("source-toggle-resp-{}", app_id).into()))
                        .cursor_pointer()
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(7.0))
                        .text_size(px(11.0))
                        .font_weight(if is_resp { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::MEDIUM })
                        .text_color(if is_resp { t.text_primary } else { t.text_secondary })
                        .bg(if is_resp { t.tab_active_bg } else { crate::rgba_const(0x00000000) })
                        .border_1()
                        .border_color(if is_resp { active_border } else { crate::rgba_const(0x00000000) })
                        .when(is_resp, |s| s.shadow_xs())
                        .hover(|s| s.bg(t.row_hover).text_color(t.text_primary))
                        .child(i.t("usage.response_priority"))
                        .on_click(cx.listener(move |ws, _, _, cx| {
                            ws.ui.usage_app_pricing_sources.insert(key1.clone(), "response".to_string());
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id(gpui::ElementId::Name(format!("source-toggle-req-{}", app_id).into()))
                        .cursor_pointer()
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(7.0))
                        .text_size(px(11.0))
                        .font_weight(if !is_resp { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::MEDIUM })
                        .text_color(if !is_resp { t.text_primary } else { t.text_secondary })
                        .bg(if !is_resp { t.tab_active_bg } else { crate::rgba_const(0x00000000) })
                        .border_1()
                        .border_color(if !is_resp { active_border } else { crate::rgba_const(0x00000000) })
                        .when(!is_resp, |s| s.shadow_xs())
                        .hover(|s| s.bg(t.row_hover).text_color(t.text_primary))
                        .child(i.t("usage.request_model"))
                        .on_click(cx.listener(move |ws, _, _, cx| {
                            ws.ui.usage_app_pricing_sources.insert(key2.clone(), "request".to_string());
                            cx.notify();
                        })),
                )
        };

        let behavior_desc = if is_resp {
            i.t("usage.uses_upstream_response_model")
        } else {
            i.t("usage.uses_client_request_model")
        };

        global_rows.push(
            div()
                .flex()
                .items_center()
                .px(px(14.0))
                .py(px(10.0))
                .border_b_1()
                .border_color(t.card_border)
                .hover(|s| s.bg(t.input_bg.opacity(0.4)))
                .child(
                    div()
                        .w(px(160.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(crate::icons::svg_icon(icon, px(16.0), *brand_color))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(t.text_primary)
                                        .child(*app_name),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_family(".AppleSystemUIFontMonospaced")
                                        .text_color(t.text_muted)
                                        .child(*app_id),
                                ),
                        ),
                )
                .child(
                    div()
                        .w(px(140.0))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .w(px(85.0))
                                .h(px(28.0))
                                .px(px(8.0))
                                .rounded(px(5.0))
                                .bg(t.input_bg)
                                .border_1()
                                .border_color(t.card_border)
                                .flex()
                                .items_center()
                                .child(ti),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(t.text_muted)
                                .child("x"),
                        ),
                )
                .child(div().w(px(220.0)).child(source_toggle))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(11.5))
                        .text_color(t.text_secondary)
                        .child(behavior_desc),
                ),
        );
    }

    let global_pricing_card = div()
        .p(px(16.0))
        .rounded(px(12.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.text_primary)
                                .child(i.t("usage.global_pricing_defaults")),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(t.text_muted)
                                .child(i.t("usage.configure_default_cost_multipl")),
                        ),
                )
                .child(save_btn),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .rounded(px(8.0))
                .overflow_hidden()
                .border_1()
                .border_color(t.card_border)
                .child(global_thead)
                .children(global_rows),
        );

    // 2. models.dev Online Pricing Sync & Unpriced Models Banner
    let is_models_dev_syncing = ws.ui.usage_models_dev_syncing;
    let models_dev_auto = ws.settings.usage_models_dev_auto_sync;
    let last_sync_ts = ws.settings.usage_models_dev_last_sync_at;
    let last_sync_label = if last_sync_ts > 0 {
        i.raw(
            &format!("上次同步：{}", format_timestamp(last_sync_ts)),
            &format!("Last synced: {}", format_timestamp(last_sync_ts)),
        )
        .to_string()
    } else {
        i.raw("尚未执行在线同步", "Not synced yet").to_string()
    };

    let models_dev_toggle = toggle(
        "models-dev-auto-sync-toggle",
        models_dev_auto,
        &t,
        cx,
        |ws, _, _, cx| {
            ws.settings.usage_models_dev_auto_sync = !ws.settings.usage_models_dev_auto_sync;
            ws.persist_settings();
            if ws.settings.usage_models_dev_auto_sync {
                ws.trigger_models_dev_sync(cx, true);
            }
            cx.notify();
        },
    );

    let models_dev_sync_btn = button_with_icon_loading_l(
        "models-dev-sync-now-btn",
        crate::icons::GLOBE_SVG,
        i.raw("从 models.dev 同步", "Sync models.dev"),
        ButtonVariant::Secondary,
        is_models_dev_syncing,
        &t,
        cx,
        |ws, _, _, cx| {
            ws.trigger_models_dev_sync(cx, true);
        },
    );

    let models_dev_card = div()
        .p(px(16.0))
        .rounded(px(12.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .p(px(8.0))
                        .rounded(px(8.0))
                        .bg(crate::rgba_const(0x10b98120))
                        .child(crate::icons::svg_icon(
                            crate::icons::GLOBE_SVG,
                            px(18.0),
                            crate::rgba_const(0x10b981ff),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.text_primary)
                                        .child(i.raw(
                                            "models.dev 在线新模型价格同步",
                                            "models.dev Online Model Pricing Sync",
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(t.text_muted)
                                        .child(last_sync_label),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(t.text_muted)
                                .child(i.raw(
                                    "自动拉取 models.dev 最新发布的官方模型与本地未定价模型单价，并自动回填历史 $0 记录",
                                    "Automatically sync newly released models and unpriced local models from models.dev and backfill $0 history",
                                )),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(t.text_secondary)
                        .child(i.raw("自动同步", "Auto Sync")),
                )
                .child(models_dev_toggle)
                .child(models_dev_sync_btn),
        );

    let unpriced_models = ws.ui.usage_unpriced_models.clone();
    let unpriced_banner = if !unpriced_models.is_empty() {
        let chips: Vec<gpui::AnyElement> = unpriced_models
            .iter()
            .take(12)
            .enumerate()
            .map(|(idx, m)| {
                let model_for_click = m.clone();
                div()
                    .id(gpui::ElementId::Name(format!("unpriced-chip-{idx}").into()))
                    .cursor_pointer()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(5.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(crate::rgba_const(0xf59e0b66))
                    .hover(|s| s.border_color(crate::rgba_const(0xf59e0bff)))
                    .text_size(px(11.0))
                    .font_family(".AppleSystemUIFontMonospaced")
                    .text_color(t.text_primary)
                    .child(format!("+ {m}"))
                    .on_click(cx.listener(move |ws, _, _, cx| {
                        open_usage_pricing_dialog(ws, None, Some(model_for_click.clone()), cx);
                    }))
                    .into_any_element()
            })
            .collect();

        Some(
            div()
                .p(px(12.0))
                .rounded(px(10.0))
                .bg(crate::rgba_const(0xf59e0b14))
                .border_1()
                .border_color(crate::rgba_const(0xf59e0b55))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(crate::rgba_const(0xf59e0bff))
                        .child(i.raw(
                            &format!(
                                "检测到 {} 个已使用但未匹配定价的模型（点击可一键配置单价并回填历史成本）：",
                                unpriced_models.len()
                            ),
                            &format!(
                                "Detected {} used models without pricing rules (click to configure price and backfill historical costs):",
                                unpriced_models.len()
                            ),
                        )),
                )
                .child(div().flex().flex_wrap().gap(px(6.0)).children(chips)),
        )
    } else {
        None
    };

    // 3. Model Pricing Rules Table
    let search_input = if let Some(inp) = &ws.ui.usage_pricing_search {
        inp.clone()
    } else {
        let placeholder = i
            .raw("搜索模型 ID 或名称…", "Search model ID or name…")
            .to_string();
        let inp = cx.new(|cx| TextInput::new(placeholder, cx));
        cx.subscribe(
            &inp,
            |ws, emitter, event: &crate::text_input::TextInputEvent, cx| match event {
                crate::text_input::TextInputEvent::Change(_) => {
                    cx.notify();
                }
                crate::text_input::TextInputEvent::Enter => {
                    let q = emitter.read(cx).text().trim().to_string();
                    if q.is_empty() {
                        return;
                    }
                    let q_lower = q.to_ascii_lowercase();
                    let exact_or_first = ws
                        .ui
                        .usage_pricing
                        .iter()
                        .find(|p| p.model_id.eq_ignore_ascii_case(&q_lower))
                        .or_else(|| {
                            ws.ui.usage_pricing.iter().find(|p| {
                                p.model_id.to_ascii_lowercase().contains(&q_lower)
                                    || p.display_name.to_ascii_lowercase().contains(&q_lower)
                            })
                        })
                        .cloned();
                    if let Some(existing) = exact_or_first {
                        open_usage_pricing_dialog(ws, Some(existing), None, cx);
                    } else {
                        open_usage_pricing_dialog(ws, None, Some(q), cx);
                    }
                }
                _ => {}
            },
        )
        .detach();
        ws.ui.usage_pricing_search = Some(inp.clone());
        inp
    };
    let search_query = search_input.read(cx).text().trim().to_string();
    let search_needle = search_query.to_ascii_lowercase();

    let total_pricing_count = ws.ui.usage_pricing.len();
    let mut filtered_pricing: Vec<aitoolplus_core::usage::ModelPricingInfo> = ws
        .ui
        .usage_pricing
        .iter()
        .filter(|p| {
            if search_needle.is_empty() {
                return true;
            }
            p.model_id.to_ascii_lowercase().contains(&search_needle)
                || p.display_name.to_ascii_lowercase().contains(&search_needle)
        })
        .cloned()
        .collect();
    if !search_needle.is_empty() {
        filtered_pricing.sort_by_key(|p| {
            if p.model_id.eq_ignore_ascii_case(&search_needle) {
                0usize
            } else if p.model_id.to_ascii_lowercase().starts_with(&search_needle)
                || p.display_name.to_ascii_lowercase().starts_with(&search_needle)
            {
                1usize
            } else {
                2usize
            }
        });
    }

    let thead = div()
        .flex()
        .items_center()
        .px(px(12.0))
        .py(px(8.0))
        .bg(t.input_bg)
        .rounded_t(px(8.0))
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(t.text_secondary)
        .child(div().flex_1().child(i.t("usage.model_name")))
        .child(div().w(px(110.0)).text_right().child(i.t("usage.input_1m")))
        .child(div().w(px(110.0)).text_right().child(i.t("usage.output_1m")))
        .child(div().w(px(110.0)).text_right().child(i.t("usage.cache_read_1m")))
        .child(div().w(px(110.0)).text_right().child(i.t("usage.cache_write_1m")))
        .child(
            div()
                .w(px(72.0))
                .text_right()
                .child(i.raw("操作", "Actions")),
        );

    let tbody = if total_pricing_count == 0 {
        div()
            .py(px(40.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.5))
            .text_color(t.text_muted)
            .child(i.t("usage.no_pricing_models_registered"))
            .into_any_element()
    } else if filtered_pricing.is_empty() {
        let query_for_add = search_query.clone();
        div()
            .py(px(32.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(t.text_muted)
                    .child(i.raw(
                        &format!("未找到匹配 \"{search_query}\" 的模型定价"),
                        &format!("No model pricing matches \"{search_query}\""),
                    )),
            )
            .child(button_with_icon_l(
                "add-pricing-for-search-btn",
                crate::icons::PLUS_SVG,
                i.raw(
                    &format!("为 \"{search_query}\" 添加定价"),
                    &format!("Add pricing for \"{search_query}\""),
                ),
                ButtonVariant::Secondary,
                &t,
                cx,
                move |ws, _, _, cx| {
                    open_usage_pricing_dialog(ws, None, Some(query_for_add.clone()), cx);
                },
            ))
            .into_any_element()
    } else {
        div()
            .id("pricing-rows-scroll")
            .flex()
            .flex_col()
            .max_h(px(420.0))
            .overflow_y_scroll()
            .children(filtered_pricing.iter().enumerate().map(|(idx, p)| {
                let item_for_edit = p.clone();
                let model_id_for_del = p.model_id.clone();
                let display_for_del = p.display_name.clone();
                let edit_btn = crate::components::icon_button_svg(
                    gpui::ElementId::Name(format!("edit-pricing-{idx}").into()),
                    crate::icons::PENCIL_SVG,
                    "Edit",
                    true,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        open_usage_pricing_dialog(ws, Some(item_for_edit.clone()), None, cx);
                    },
                );
                let del_btn = crate::components::icon_button_svg(
                    gpui::ElementId::Name(format!("del-pricing-{idx}").into()),
                    crate::icons::TRASH_SVG,
                    "Delete",
                    true,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        let label = if display_for_del.trim().is_empty() {
                            model_id_for_del.as_str()
                        } else {
                            display_for_del.as_str()
                        };
                        ws.ui.confirm = Some(super::ConfirmState {
                            title: ws
                                .i18n
                                .raw("删除模型定价", "Delete Model Pricing")
                                .to_string(),
                            message: ws
                                .i18n
                                .raw(
                                    &format!("确定要删除模型 \"{label}\" ({model_id_for_del}) 的定价规则吗？"),
                                    &format!("Are you sure you want to delete pricing for \"{label}\" ({model_id_for_del})?"),
                                )
                                .to_string(),
                            action: super::ConfirmAction::DeleteModelPricing {
                                model_id: model_id_for_del.clone(),
                                display_name: display_for_del.clone(),
                            },
                        });
                        cx.notify();
                    },
                );

                div()
                    .flex()
                    .items_center()
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(t.card_border)
                    .text_size(px(12.0))
                    .text_color(t.text_primary)
                    .hover(|s| s.bg(t.input_bg))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(div().font_weight(gpui::FontWeight::MEDIUM).child(p.display_name.clone()))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_family(".AppleSystemUIFontMonospaced")
                                    .text_color(t.text_muted)
                                    .child(p.model_id.clone()),
                            ),
                    )
                    .child(div().w(px(110.0)).text_right().child(format!("${}", p.input_cost_per_million)))
                    .child(div().w(px(110.0)).text_right().child(format!("${}", p.output_cost_per_million)))
                    .child(
                        div()
                            .w(px(110.0))
                            .text_right()
                            .text_color(crate::rgba_const(0x10b981ff))
                            .child(format!("${}", p.cache_read_cost_per_million)),
                    )
                    .child(
                        div()
                            .w(px(110.0))
                            .text_right()
                            .text_color(crate::rgba_const(0xf59e0bff))
                            .child(format!("${}", p.cache_creation_cost_per_million)),
                    )
                    .child(
                        div()
                            .w(px(72.0))
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(4.0))
                            .child(edit_btn)
                            .child(del_btn),
                    )
            }))
            .into_any_element()
    };

    let add_pricing_btn = button_with_icon_l(
        "add-model-pricing-btn",
        crate::icons::PLUS_SVG,
        i.raw("添加模型定价", "Add Model Pricing"),
        ButtonVariant::Primary,
        &t,
        cx,
        |ws, _, _, cx| {
            open_usage_pricing_dialog(ws, None, None, cx);
        },
    );

    let count_title = if search_needle.is_empty() {
        format!("{}: {} 个已配置", i.t("usage.model_pricing_rules"), total_pricing_count)
    } else {
        format!(
            "{}: {} / {} 个已配置",
            i.t("usage.model_pricing_rules"),
            filtered_pricing.len(),
            total_pricing_count
        )
    };

    let model_pricing_card = div()
        .p(px(16.0))
        .rounded(px(12.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.text_primary)
                        .child(count_title),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(230.0))
                                .h(px(30.0))
                                .px(px(8.0))
                                .rounded(px(6.0))
                                .bg(t.input_bg)
                                .border_1()
                                .border_color(t.card_border)
                                .flex()
                                .items_center()
                                .child(search_input),
                        )
                        .child(add_pricing_btn),
                ),
        )
        .child(thead)
        .child(tbody);

    let mut stack = div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(models_dev_card);
    if let Some(banner) = unpriced_banner {
        stack = stack.child(banner);
    }
    stack
        .child(global_pricing_card)
        .child(model_pricing_card)
        .into_any_element()
}

pub fn open_usage_pricing_dialog(
    ws: &mut Workspace,
    existing: Option<aitoolplus_core::usage::ModelPricingInfo>,
    prefill_model_id: Option<String>,
    cx: &mut Context<Workspace>,
) {
    let is_new = existing.is_none();
    let (mid, dname, in_c, out_c, cr_c, cw_c) = if let Some(p) = existing {
        (
            p.model_id,
            p.display_name,
            p.input_cost_per_million,
            p.output_cost_per_million,
            p.cache_read_cost_per_million,
            p.cache_creation_cost_per_million,
        )
    } else {
        let raw_id = prefill_model_id.unwrap_or_default();
        let norm_id = aitoolplus_core::usage::normalize_models_dev_model_id(&raw_id);
        let init_id = if norm_id.is_empty() { raw_id.clone() } else { norm_id };
        (
            init_id,
            raw_id,
            "0".to_string(),
            "0".to_string(),
            "0".to_string(),
            "0".to_string(),
        )
    };

    let model_id = cx.new(|cx| {
        let mut inp = TextInput::new("e.g. claude-sonnet-4-6 / gemini-4-neon", cx);
        inp.set_text_silent(mid, cx);
        inp
    });
    let display_name = cx.new(|cx| {
        let mut inp = TextInput::new("e.g. Claude Sonnet 4.6", cx);
        inp.set_text_silent(dname, cx);
        inp
    });
    let input_cost = cx.new(|cx| {
        let mut inp = TextInput::new("0", cx);
        inp.set_text_silent(in_c, cx);
        inp
    });
    let output_cost = cx.new(|cx| {
        let mut inp = TextInput::new("0", cx);
        inp.set_text_silent(out_c, cx);
        inp
    });
    let cache_read_cost = cx.new(|cx| {
        let mut inp = TextInput::new("0", cx);
        inp.set_text_silent(cr_c, cx);
        inp
    });
    let cache_write_cost = cx.new(|cx| {
        let mut inp = TextInput::new("0", cx);
        inp.set_text_silent(cw_c, cx);
        inp
    });

    ws.ui.usage_editing_pricing = Some(super::UsagePricingDialogState {
        is_new,
        model_id,
        display_name,
        input_cost,
        output_cost,
        cache_read_cost,
        cache_write_cost,
    });
    cx.notify();
}

pub fn render_usage_pricing_dialog(
    state: super::UsagePricingDialogState,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let title = if state.is_new {
        i.raw("添加模型定价", "Add Model Pricing")
    } else {
        i.raw("编辑模型定价", "Edit Model Pricing")
    };

    let field_box = |label: gpui::SharedString, hint: Option<gpui::SharedString>, input: gpui::Entity<TextInput>| {
        let mut col = div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(t.text_primary)
                    .child(label),
            )
            .child(
                div()
                    .h(px(32.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .bg(t.input_bg)
                    .border_1()
                    .border_color(t.card_border)
                    .flex()
                    .items_center()
                    .child(input),
            );
        if let Some(h) = hint {
            col = col.child(div().text_size(px(11.0)).text_color(t.text_muted).child(h));
        }
        col
    };

    let state_for_save = state.clone();
    let body = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(field_box(
            i.raw("模型 ID (Normalized ID)", "Model ID (Normalized)"),
            Some(i.raw(
                "用于匹配请求与会话日志中的模型标识（会自动匹配同前缀日期/思考变体）",
                "Matches model IDs in gateway and session logs (prefix/date variants match automatically)",
            )),
            state.model_id,
        ))
        .child(field_box(
            i.raw("显示名称", "Display Name"),
            None,
            state.display_name,
        ))
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .child(field_box(i.t("usage.input_1m"), None, state.input_cost))
                .child(field_box(i.t("usage.output_1m"), None, state.output_cost)),
        )
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .child(field_box(i.t("usage.cache_read_1m"), None, state.cache_read_cost))
                .child(field_box(i.t("usage.cache_write_1m"), None, state.cache_write_cost)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .pt(px(8.0))
                .border_t_1()
                .border_color(t.card_border)
                .child(button_l(
                    "usage-pricing-cancel-btn",
                    i.t("pages.cancel"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        ws.ui.usage_editing_pricing = None;
                        cx.notify();
                    },
                ))
                .child(button_l(
                    "usage-pricing-save-btn",
                    i.t("pages.save"),
                    ButtonVariant::Primary,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        let raw_id = state_for_save.model_id.read(cx).text().trim().to_string();
                        let model_id = aitoolplus_core::usage::normalize_models_dev_model_id(&raw_id);
                        let model_id = if model_id.is_empty() { raw_id } else { model_id };
                        if model_id.is_empty() {
                            let msg = ws
                                .i18n
                                .raw("模型 ID 不能为空", "Model ID cannot be empty")
                                .to_string();
                            ws.ui.toast(msg, true);
                            cx.notify();
                            return;
                        }
                        let raw_display = state_for_save.display_name.read(cx).text().trim().to_string();
                        let display_name = if raw_display.is_empty() {
                            model_id.clone()
                        } else {
                            raw_display
                        };

                        let parse_cost = |entity: &gpui::Entity<TextInput>| -> Result<String, ()> {
                            let txt = entity.read(cx).text().trim().trim_start_matches('$').to_string();
                            if txt.is_empty() {
                                return Ok("0".to_string());
                            }
                            let val = txt.parse::<f64>().map_err(|_| ())?;
                            if !val.is_finite() || val < 0.0 {
                                return Err(());
                            }
                            Ok(aitoolplus_core::usage::format_models_dev_price(val))
                        };

                        let (Ok(in_c), Ok(out_c), Ok(cr_c), Ok(cw_c)) = (
                            parse_cost(&state_for_save.input_cost),
                            parse_cost(&state_for_save.output_cost),
                            parse_cost(&state_for_save.cache_read_cost),
                            parse_cost(&state_for_save.cache_write_cost),
                        ) else {
                            let msg = ws
                                .i18n
                                .raw("单价必须是非负有效数字", "Unit prices must be valid non-negative numbers")
                                .to_string();
                            ws.ui.toast(msg, true);
                            cx.notify();
                            return;
                        };

                        let info = aitoolplus_core::usage::ModelPricingInfo {
                            model_id: model_id.clone(),
                            display_name: display_name.clone(),
                            input_cost_per_million: in_c,
                            output_cost_per_million: out_c,
                            cache_read_cost_per_million: cr_c,
                            cache_creation_cost_per_million: cw_c,
                        };

                        if let Some(db) = ws.ensure_usage_db() {
                            match db.update_model_pricing(&info) {
                                Ok(()) => {
                                    ws.ui.usage_editing_pricing = None;
                                    let msg = ws
                                        .i18n
                                        .raw(
                                            &format!("已保存模型定价 \"{display_name}\" 并自动回填历史零成本记录"),
                                            &format!("Saved pricing for \"{display_name}\" and backfilled $0 historical records"),
                                        )
                                        .to_string();
                                    ws.ui.toast(msg, false);
                                    ws.refresh_usage_data(cx);
                                }
                                Err(e) => {
                                    ws.ui.toast(e, true);
                                }
                            }
                        }
                        cx.notify();
                    },
                )),
        );

    super::modal_scaffold_sized(
        &t,
        &title,
        px(480.0),
        None,
        body.into_any_element(),
        cx,
        |ws, _, _, cx| {
            ws.ui.usage_editing_pricing = None;
            cx.notify();
        },
    )
}

// ---------------------------------------------------------------------------
// 5. Session Sync Bottom Card
// ---------------------------------------------------------------------------

fn render_session_sync_card(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let is_syncing = ws.ui.usage_syncing;
    let auto_sync = ws.settings.usage_auto_scan_sessions;

    let sync_btn = button_with_icon_loading_l(
        "manual-session-sync-btn",
        crate::icons::REFRESH_SVG,
        i.t("usage.sync_now"),
        ButtonVariant::Primary,
        is_syncing,
        &t,
        cx,
        |ws, _, _, cx| {
            ws.trigger_session_sync(cx, true);
        },
    );

    let auto_sync_toggle = toggle(
        "auto-session-sync-toggle",
        auto_sync,
        &t,
        cx,
        |ws, _, _, cx| {
            ws.settings.usage_auto_scan_sessions = !ws.settings.usage_auto_scan_sessions;
            ws.persist_settings();
            let msg = if ws.settings.usage_auto_scan_sessions {
                ws.trigger_session_sync(cx, true);
                ws.i18n.t("usage.auto_scan_session_history_2").to_string()
            } else {
                ws.i18n.t("usage.auto_scan_session_history").to_string()
            };
            ws.ui.toast(msg, false);
            cx.notify();
        },
    );

    div()
        .p(px(16.0))
        .rounded(px(12.0))
        .bg(t.card_bg)
        .border_1()
        .border_color(t.card_border)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .p(px(8.0))
                        .rounded(px(8.0))
                        .bg(crate::rgba_const(0x0284c720))
                        .child(crate::icons::svg_icon(crate::icons::DATABASE_SVG, px(18.0), crate::rgba_const(0x0284c7ff))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.text_primary)
                                .child(i.t("usage.auto_scan_session_records")),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(t.text_muted)
                                .child(i.t("usage.periodically_scan_local_sessio")),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(auto_sync_toggle)
                .child(sync_btn),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn format_tokens_number(val: u64) -> String {
    let s = val.to_string();
    let mut result = String::new();
    let mut count = 0;
    for c in s.chars().rev() {
        if count > 0 && count % 3 == 0 {
            result.push(',');
        }
        result.push(c);
        count += 1;
    }
    result.chars().rev().collect()
}

fn format_tokens_short(val: u64, is_zh: bool) -> String {
    if is_zh {
        if val >= 100_000_000 {
            format!("{:.2} 亿", val as f64 / 100_000_000.0)
        } else if val >= 10_000 {
            format!("{:.1} 万", val as f64 / 10_000.0)
        } else {
            format_tokens_number(val)
        }
    } else {
        if val >= 1_000_000_000 {
            format!("{:.2}B", val as f64 / 1_000_000_000.0)
        } else if val >= 1_000_000 {
            format!("{:.2}M", val as f64 / 1_000_000.0)
        } else if val >= 1_000 {
            format!("{:.1}K", val as f64 / 1_000.0)
        } else {
            format_tokens_number(val)
        }
    }
}

fn format_timestamp(ts: i64) -> String {
    use chrono::{Local, TimeZone};
    if let Some(dt) = Local.timestamp_opt(ts, 0).single() {
        dt.format("%m-%d %H:%M").to_string()
    } else {
        "--".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aitoolplus_core::usage::DailyStats;

    #[test]
    fn test_get_metric_stat_value() {
        let stat = DailyStats {
            date: "2026-10-10".into(),
            request_count: 42,
            total_cost: "1.234560".into(),
            total_tokens: 1000,
            total_input_tokens: 300,
            total_output_tokens: 200,
            total_cache_creation_tokens: 100,
            total_cache_read_tokens: 400,
        };

        assert_eq!(
            get_metric_stat_value(&stat, UsageChartMetric::Tokens),
            1000.0
        );
        assert_eq!(
            get_metric_stat_value(&stat, UsageChartMetric::Requests),
            42.0
        );
        assert_eq!(
            get_metric_stat_value(&stat, UsageChartMetric::Cost),
            1.23456
        );
    }

    #[test]
    fn test_format_y_tick_label() {
        assert_eq!(format_y_tick_label(0.0, UsageChartMetric::Tokens, true), "0");
        assert_eq!(format_y_tick_label(0.0, UsageChartMetric::Cost, true), "$0");
        assert_eq!(format_y_tick_label(50_000.0, UsageChartMetric::Tokens, true), "5万");
        assert_eq!(format_y_tick_label(50_000.0, UsageChartMetric::Tokens, false), "50.0K");
        assert_eq!(format_y_tick_label(20_000.0, UsageChartMetric::Requests, true), "2.0万");
        assert_eq!(format_y_tick_label(250.0, UsageChartMetric::Requests, false), "250");
        assert_eq!(format_y_tick_label(2.5, UsageChartMetric::Cost, true), "$2.5");
    }

    #[test]
    fn test_format_metric_value() {
        assert_eq!(
            format_metric_value(1234567.0, UsageChartMetric::Tokens, true),
            "1,234,567 Tokens"
        );
        assert_eq!(
            format_metric_value(42.0, UsageChartMetric::Requests, true),
            "42 次"
        );
        assert_eq!(
            format_metric_value(42.0, UsageChartMetric::Requests, false),
            "42 reqs"
        );
        assert_eq!(
            format_metric_value(0.1234, UsageChartMetric::Cost, true),
            "$0.1234"
        );
    }

    #[test]
    fn test_calculate_nice_ceiling() {
        assert_eq!(calculate_nice_ceiling(0.0), 4.0);
        assert_eq!(calculate_nice_ceiling(950.0), 1000.0);
        assert_eq!(calculate_nice_ceiling(15.0), 16.0);
        assert_eq!(calculate_nice_ceiling(185.0), 200.0);
    }

    #[test]
    fn test_x_axis_tick_spacing_never_overlaps() {
        for &est_plot_w in &[320.0f32, 500.0, 830.0] {
            for &bucket_count in &[1usize, 7, 8, 18, 24, 26, 27, 30, 31, 180, 329] {
                for &(is_hourly, spans_multiple_days, spans_multiple_years, min_gap) in &[
                    (false, true, false, 56.0f32),
                    (false, true, true, 70.0f32),
                    (true, false, false, 56.0f32),
                    (true, true, false, 70.0f32),
                ] {
                    if is_hourly && bucket_count > 24 {
                        continue;
                    }
                    let ticks = compute_x_tick_indices(
                        bucket_count,
                        is_hourly,
                        spans_multiple_days,
                        spans_multiple_years,
                        est_plot_w,
                    );
                    assert!(!ticks.is_empty(), "ticks empty for bucket_count={bucket_count}");
                    assert!(ticks.len() <= 8, "too many ticks: {} for bucket_count={bucket_count}", ticks.len());
                    for pair in ticks.windows(2) {
                        assert!(pair[0] < pair[1], "ticks not strictly increasing: {ticks:?}");
                        let dist_px = (pair[1] - pair[0]) as f32 / bucket_count as f32 * est_plot_w;
                        assert!(
                            dist_px >= min_gap,
                            "overlap risk ({dist_px:.1}px < {min_gap}px) for w={est_plot_w}, n={bucket_count}, hourly={is_hourly}, multi_day={spans_multiple_days}, multi_yr={spans_multiple_years}: ticks={ticks:?}"
                        );
                    }
                }
            }
        }

        assert_eq!(format_x_tick_date("2026-09-01..2026-09-07", false, true, false), "09/01");
        assert_eq!(format_x_tick_date("2025-12-29..2026-01-04", false, true, true), "25/12/29");
        assert_eq!(format_x_tick_date("2026-12-15T09:00:00", true, false, false), "09:00");
        assert_eq!(format_tooltip_date("2026-09-01..2026-09-07", false), "2026/09/01 - 09/07");
        assert_eq!(format_tooltip_date("2025-12-29..2026-01-04", false), "2025/12/29 - 2026/01/04");
    }
}
