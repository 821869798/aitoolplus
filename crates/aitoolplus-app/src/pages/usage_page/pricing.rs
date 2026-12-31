//! Model pricing tab mirroring `cc-switch` v4:
//! - `ModelsDevAutoSyncPanel`: source switcher (`models.dev` ↔ `modelinfo.dev`), auto-sync toggle,
//!   "Select Sync Models" modal trigger, "Sync Now", "Backfill", and last sync timestamp
//! - Compact single-row `BillingDefaultsRow` opening `billing_defaults_modal`
//! - Extra Unpriced Used Models amber banner with quick-add chips
//! - Rules table toolbar: word-boundary prefix search (+ Enter opens first match or Add dialog),
//!   "Import from catalog" button, "Add pricing" button, unified `$X.XX` formatting
//! - Interactive `catalog_picker_modal` and `pricing_sync_models_modal` (both virtualized)

use std::collections::{BTreeSet, HashSet};

use aitoolplus_core::usage::{
    self, AppPricingConfig, MODELINFO_KEY_PREFIX, ModelPricingInfo, ModelsDevEntry,
};
use nsh_base::{SelectItem, button, theme};
use nsh_core::prelude::*;

use crate::store::{AppStore, ConfirmAction, ConfirmModal};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

use super::app_meta;
use super::format::format_price_cell;

fn is_key_for_source(key: &str, source: &str) -> bool {
    let is_mi = key.starts_with(MODELINFO_KEY_PREFIX);
    if source == "modelinfo.dev" {
        is_mi
    } else {
        !is_mi
    }
}

fn source_label(source: &str) -> &'static str {
    if source == "modelinfo.dev" {
        "modelinfo.dev"
    } else {
        "models.dev"
    }
}

/// Word-boundary prefix matcher matching cc-switch's `filterPricingByPrefix`.
/// Splits candidate text on `-`, `_`, `/`, ` `, `.`, `:` and requires every query token
/// to match as a token prefix (with substring fallback when the query itself contains separators).
pub fn filter_pricing_by_prefix(items: &[ModelPricingInfo], query: &str) -> Vec<ModelPricingInfo> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return items.to_vec();
    }
    let q_tokens: Vec<&str> = q.split_whitespace().filter(|t| !t.is_empty()).collect();
    if q_tokens.is_empty() {
        return items.to_vec();
    }
    let has_sep = |s: &str| {
        s.contains('-') || s.contains('_') || s.contains('/') || s.contains('.') || s.contains(':')
    };
    let split_words = |s: &str| -> Vec<String> {
        s.to_ascii_lowercase()
            .split(|c: char| matches!(c, '-' | '_' | '/' | ' ' | '.' | ':'))
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };

    let mut ranked: Vec<(u8, ModelPricingInfo)> = Vec::new();
    for item in items {
        let id_l = item.model_id.to_ascii_lowercase();
        let dn_l = item.display_name.to_ascii_lowercase();
        let mut words = split_words(&id_l);
        words.extend(split_words(&dn_l));

        let all_match = q_tokens.iter().all(|qt| {
            if has_sep(qt) {
                id_l.contains(qt) || dn_l.contains(qt)
            } else {
                words.iter().any(|w| w.starts_with(qt)) || id_l.contains(qt) || dn_l.contains(qt)
            }
        });
        if !all_match {
            continue;
        }
        let rank = if id_l == q {
            0u8
        } else if id_l.starts_with(&q) {
            1
        } else if dn_l.starts_with(&q) {
            2
        } else if q_tokens
            .iter()
            .all(|qt| words.iter().any(|w| w.starts_with(qt)))
        {
            3
        } else {
            4
        };
        ranked.push((rank, item.clone()));
    }
    ranked.sort_by_key(|(r, _)| *r);
    ranked.into_iter().map(|(_, m)| m).collect()
}

fn empty_pricing_draft(raw_query: &str) -> ModelPricingInfo {
    let norm = usage::normalize_models_dev_model_id(raw_query);
    ModelPricingInfo {
        model_id: norm.clone(),
        display_name: norm,
        input_cost_per_million: "0".into(),
        output_cost_per_million: "0".into(),
        cache_read_cost_per_million: "0".into(),
        cache_creation_cost_per_million: "0".into(),
    }
}

pub fn pricing_tab(app: AppStore) -> View {
    let sync_card = auto_sync_card(app);
    let billing_bar = billing_defaults_summary_bar(app);

    let unpriced_banner = dynamic(move || {
        let missing = app.usage_unpriced_models.get();
        if missing.is_empty() {
            return view();
        }
        let total = missing.len();
        untracked(|| {
            let mut chips = view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0));
            for mid in missing.into_iter().take(12) {
                let m_norm = usage::normalize_models_dev_model_id(&mid);
                let label = format!("+ {mid}");
                chips = chips.child(
                    button()
                        .on_press(move || {
                            app.usage_pricing_dialog
                                .set(Some(empty_pricing_draft(&m_norm)));
                        })
                        .h(px(24.0))
                        .px(px(8.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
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
                                &format!("检测到 {total} 个已使用但未匹配定价的模型（点击可配置单价并回填历史成本）："),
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

    let list_items = signal_with(Vec::<ModelPricingInfo>::new(), SignalEquals::Never);
    let is_empty_sig = signal(true);
    let matched_count_sig = signal(0usize);
    let total_count_sig = signal(0usize);
    effect(move || {
        let q = app.usage_pricing_search.get();
        let all = app.usage_pricing.get();
        let total = all.len();
        let filtered = filter_pricing_by_prefix(&all, &q);
        let matched = filtered.len();
        let empty = filtered.is_empty();
        list_items.set(filtered);
        if total_count_sig.get_untracked() != total {
            total_count_sig.set(total);
        }
        if matched_count_sig.get_untracked() != matched {
            matched_count_sig.set(matched);
        }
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
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || {
                                let q = app.usage_pricing_search.get();
                                let matched = matched_count_sig.get();
                                let total = total_count_sig.get();
                                if q.trim().is_empty() {
                                    app.raw(
                                        &format!("模型定价 ({total})"),
                                        &format!("Model Pricing ({total})"),
                                    )
                                } else {
                                    app.raw(
                                        &format!("模型定价 ({matched} / {total})"),
                                        &format!("Model Pricing ({matched} / {total})"),
                                    )
                                }
                            })
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                        )
                        .child(
                            text("USD / 1M tokens")
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            ui::app_search_input_submit(
                                Some("usage-pricing-search"),
                                32.0,
                                move || app.usage_pricing_search.get(),
                                move || app.raw("搜索模型", "Search models").to_string(),
                                move |v| app.usage_pricing_search.set(v.to_owned()),
                                move || app.usage_pricing_search.set(String::new()),
                                move |_: &str| {
                                    if let Some(first) = list_items.with_untracked(|v| v.first().cloned()) {
                                        app.usage_pricing_dialog.set(Some(first));
                                    } else {
                                        let q = app.usage_pricing_search.get_untracked().trim().to_owned();
                                        if !q.is_empty() {
                                            app.usage_pricing_dialog.set(Some(empty_pricing_draft(&q)));
                                        }
                                    }
                                },
                                None,
                            )
                            .w(px(220.0)),
                        )
                        .child(
                            ui::app_button_icon(
                                icons::DOWNLOAD_SVG,
                                move || {
                                    let src = source_label(&app.usage_pricing_source.get());
                                    app.raw(
                                        &format!("从 {src} 导入"),
                                        &format!("Import from {src}"),
                                    )
                                },
                                ButtonVariant::Secondary,
                                ButtonSize::Md,
                                move || {
                                    app.usage_pricing_picker_open.set(true);
                                    app.load_pricing_catalog(false);
                                },
                            )
                            .test_id("usage-pricing-import-btn"),
                        )
                        .child(
                            ui::app_button_icon(
                                icons::PLUS_SVG,
                                move || app.raw("新增定价", "Add Pricing"),
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                                move || {
                                    let q = app.usage_pricing_search.get_untracked().trim().to_owned();
                                    app.usage_pricing_dialog.set(Some(empty_pricing_draft(&q)));
                                },
                            )
                            .test_id("usage-pricing-add-btn"),
                        ),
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
                            move || {
                                app.raw(
                                    "可从在线目录导入，或点击下方按钮新增自定义单价",
                                    "Import from online catalog or add a custom rule below",
                                )
                            },
                        ))
                        .child((!query_raw.is_empty()).then(|| {
                            let qr = query_raw.clone();
                            ui::app_button_icon(
                                icons::PLUS_SVG,
                                app.raw(
                                    &format!("为“{query_raw}”添加定价"),
                                    &format!("Add pricing for \"{query_raw}\""),
                                ),
                                ButtonVariant::Primary,
                                ButtonSize::Sm,
                                move || {
                                    app.usage_pricing_dialog
                                        .set(Some(empty_pricing_draft(&qr)));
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
                                                    .font_family(ui::mono_font_family())
                                                    .text_size(px(11.0))
                                                    .text_color(move || theme().muted_foreground)
                                                    .number_of_lines(1),
                                            ),
                                        None,
                                        false,
                                    ))
                                    .child(ui::table_td(
                                        text(format_price_cell(&item.input_cost_per_million))
                                            .font_family(ui::mono_font_family())
                                            .text_size(px(12.0))
                                            .text_color(move || theme().secondary),
                                        Some(92.0),
                                        true,
                                    ))
                                    .child(ui::table_td(
                                        text(format_price_cell(&item.output_cost_per_million))
                                            .font_family(ui::mono_font_family())
                                            .text_size(px(12.0))
                                            .text_color(move || theme().secondary),
                                        Some(92.0),
                                        true,
                                    ))
                                    .child(ui::table_td(
                                        text(format_price_cell(&item.cache_read_cost_per_million))
                                            .font_family(ui::mono_font_family())
                                            .text_size(px(12.0))
                                            .text_color(move || theme().secondary),
                                        Some(84.0),
                                        true,
                                    ))
                                    .child(ui::table_td(
                                        text(format_price_cell(&item.cache_creation_cost_per_million))
                                            .font_family(ui::mono_font_family())
                                            .text_size(px(12.0))
                                            .text_color(move || theme().secondary),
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
                                                move || {
                                                    app.usage_pricing_dialog
                                                        .set(Some(edit_item.clone()))
                                                },
                                            ))
                                            .child(ui::app_icon_button(
                                                icons::TRASH_SVG,
                                                "Delete pricing",
                                                true,
                                                move || {
                                                    app.confirm_modal.set(Some(ConfirmModal {
                                                        title: app.raw(
                                                            "删除模型定价",
                                                            "Delete Pricing",
                                                        ),
                                                        message: app.raw(
                                                            &format!("确定删除“{del_id}”的定价？"),
                                                            &format!("Delete pricing for \"{del_id}\"?"),
                                                        ),
                                                        action: ConfirmAction::DeletePricing(
                                                            del_id.clone(),
                                                        ),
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
        .child(billing_bar)
        .child(unpriced_banner)
        .child(rules_card)
}

fn auto_sync_card(app: AppStore) -> View {
    ui::card().p(px(14.0)).child(
        view()
            .w_full()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                view()
                    .gap(px(3.0))
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                text(move || app.raw("在线价格库同步", "Online Pricing Sync"))
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                            )
                            .child(ui::segmented_tabs(
                                "usage-pricing-source",
                                vec![
                                    ("models.dev", SharedString::from("models.dev")),
                                    ("modelinfo.dev", SharedString::from("modelinfo.dev")),
                                ],
                                move || {
                                    if app.usage_pricing_source.with(|s| s == "modelinfo.dev") {
                                        "modelinfo.dev"
                                    } else {
                                        "models.dev"
                                    }
                                },
                                move |next_src| {
                                    app.update_settings(|s| {
                                        s.usage_pricing_source = next_src.to_string();
                                    });
                                    if app.usage_pricing_picker_open.get_untracked()
                                        || app.usage_pricing_sync_picker_open.get_untracked()
                                    {
                                        app.load_pricing_catalog(false);
                                    }
                                },
                            )),
                    )
                    .child(
                        text(move || {
                            let ts = app.with_settings(|s| s.usage_models_dev_last_sync_at);
                            let src = source_label(&app.usage_pricing_source.get());
                            if ts <= 0 {
                                app.raw(
                                    &format!("当前源：{src} · 尚未执行在线同步"),
                                    &format!("Source: {src} · Not synced yet"),
                                )
                            } else {
                                let dt = chrono::DateTime::from_timestamp(ts, 0)
                                    .map(|d| {
                                        d.with_timezone(&chrono::Local)
                                            .format("%m-%d %H:%M")
                                            .to_string()
                                    })
                                    .unwrap_or_else(|| "—".into());
                                app.raw(
                                    &format!("当前源：{src} · 上次同步：{dt}"),
                                    &format!("Source: {src} · Last synced: {dt}"),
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
                    .gap(px(8.0))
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
                                "Auto sync pricing catalog",
                                move |v| {
                                    app.update_settings(|s| s.usage_models_dev_auto_sync = v);
                                    if v {
                                        app.sync_models_dev_pricing();
                                    }
                                },
                            )),
                    )
                    .child(
                        ui::app_button_icon(
                            icons::SLIDERS_SVG,
                            move || {
                                let src = app.usage_pricing_source.get();
                                let cnt = app.usage_pricing_selected_models.with(|list| {
                                    list.iter().filter(|k| is_key_for_source(k, &src)).count()
                                });
                                if cnt > 0 {
                                    app.raw(
                                        &format!("选择模型 ({cnt})"),
                                        &format!("Models ({cnt})"),
                                    )
                                } else {
                                    app.raw("选择同步模型", "Select Models")
                                }
                            },
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || {
                                app.usage_pricing_sync_picker_open.set(true);
                                app.load_pricing_catalog(false);
                            },
                        )
                        .test_id("usage-pricing-sync-select-btn"),
                    )
                    .child(
                        ui::app_button_icon_loading(
                            icons::REFRESH_SVG,
                            move || {
                                if app.usage_models_dev_syncing.get() {
                                    app.raw("同步中…", "Syncing…")
                                } else {
                                    app.raw("立即同步", "Sync Now")
                                }
                            },
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || app.usage_models_dev_syncing.get(),
                            move || app.sync_models_dev_pricing(),
                        )
                        .test_id("usage-pricing-sync-now-btn"),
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
                        ButtonSize::Md,
                        move || app.usage_backfilling.get(),
                        move || app.backfill_usage_costs(),
                    )),
            ),
    )
}

fn billing_defaults_summary_bar(app: AppStore) -> View {
    ui::card()
        .test_id("usage-billing-defaults-bar")
        .px(px(14.0))
        .py(px(10.0))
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
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || app.raw("全局计费默认配置", "Billing Defaults"))
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || {
                                let loaded = app.usage_app_pricing.get();
                                let mut parts = Vec::new();
                                for cfg in &loaded {
                                    let mult_val = cfg
                                        .cost_multiplier
                                        .trim()
                                        .parse::<f64>()
                                        .unwrap_or(1.0);
                                    let is_req = cfg.pricing_model_source == "request";
                                    if (mult_val - 1.0).abs() > 1e-6 || is_req {
                                        let (lbl, _) = app_meta(&cfg.app_type);
                                        let src_s = if is_req {
                                            app.raw("请求模型", "req").to_string()
                                        } else {
                                            app.raw("响应优先", "resp").to_string()
                                        };
                                        parts.push(format!("{lbl} {mult_val}x ({src_s})"));
                                    }
                                }
                                if parts.is_empty() {
                                    app.raw(
                                        "全部应用默认 1.0x · 响应模型优先",
                                        "All apps default 1.0x · Response model first",
                                    )
                                } else {
                                    SharedString::from(parts.join(" · "))
                                }
                            })
                            .text_size(px(11.5))
                            .text_color(move || theme().muted_foreground)
                            .number_of_lines(1),
                        ),
                )
                .child(
                    ui::app_button_icon(
                        icons::PENCIL_SVG,
                        move || app.raw("修改", "Edit"),
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        move || app.usage_billing_defaults_open.set(true),
                    )
                    .test_id("usage-billing-defaults-edit"),
                ),
        )
}

pub fn billing_defaults_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.usage_billing_defaults_open.get(),
        move || {
            let visible_keys =
                app.with_settings(|s| usage::usage_app_types_for_visible_tools(&s.visible_tools));
            let loaded = app.usage_app_pricing.get_untracked();
            let initial_draft: Vec<AppPricingConfig> = visible_keys
                .iter()
                .map(|app_type| {
                    loaded
                        .iter()
                        .find(|c| c.app_type == *app_type)
                        .cloned()
                        .unwrap_or(AppPricingConfig {
                            app_type: app_type.clone(),
                            cost_multiplier: "1.0".into(),
                            pricing_model_source: "response".into(),
                        })
                })
                .collect();
            let draft = signal_with(initial_draft, SignalEquals::Never);

            let header = view()
                .w_full()
                .px(px(10.0))
                .py(px(8.0))
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(ui::table_th(app.raw("应用", "Application"), Some(165.0), false))
                .child(ui::table_th(app.raw("倍率", "Multiplier"), Some(96.0), false))
                .child(ui::table_th(app.raw("计价模型来源", "Model Source"), None, false));

            let rows: Vec<View> = visible_keys
                .into_iter()
                .enumerate()
                .map(|(idx, app_type)| {
                    let (label, svg) = app_meta(&app_type);
                    let is_resp = move || {
                        draft.with(|v| v.get(idx).is_none_or(|c| c.pricing_model_source != "request"))
                    };
                    view()
                        .w_full()
                        .px(px(10.0))
                        .py(px(8.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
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
                            Some(165.0),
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
                                            draft.update(|v| {
                                                if let Some(c) = v.get_mut(idx) {
                                                    c.cost_multiplier = val.to_owned();
                                                }
                                            });
                                        },
                                    )
                                    .on_submit(move |_: &str| {
                                        app.save_app_pricing_configs(draft.get_untracked());
                                        app.usage_billing_defaults_open.set(false);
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
                            Some(96.0),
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
                                            draft.update(|v| {
                                                if let Some(c) = v.get_mut(idx) {
                                                    c.pricing_model_source = "request".into();
                                                }
                                            });
                                        },
                                    )
                                    .h(px(28.0)),
                                ),
                            None,
                            false,
                        ))
                })
                .collect();

            let body = view()
                .w_full()
                .gap(px(10.0))
                .child(
                    text(move || {
                        app.raw(
                            "当供应商未开启独立计费时，按各应用的默认倍率与计价模型来源结算",
                            "Applied when a provider has no custom billing override",
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground),
                )
                .child(ui::table_card(header, rows));

            ui::modal_dialog(
                "usage-billing-defaults-dialog",
                move || app.raw("全局计费默认配置", "Global Billing Defaults"),
                600.0,
                560.0,
                move || app.usage_billing_defaults_open.set(false),
                body,
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("取消", "Cancel"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.usage_billing_defaults_open.set(false),
                    ))
                    .child(
                        ui::app_button(
                            move || app.raw("保存", "Save"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || {
                                app.save_app_pricing_configs(draft.get_untracked());
                                app.usage_billing_defaults_open.set(false);
                            },
                        )
                        .test_id("usage-billing-defaults-save"),
                    ),
            )
        },
    )
}

pub fn pricing_dialog(app: AppStore) -> impl IntoElement {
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
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(move || theme().sidebar)
                        .border_1()
                        .border_color(move || theme().border)
                        .child(
                            text(move || {
                                let src = source_label(&app.usage_pricing_source.get());
                                app.raw(
                                    &format!("从在线目录 {src} 填充单价"),
                                    &format!("Populate prices from {src}"),
                                )
                            })
                            .text_size(px(11.5))
                            .text_color(move || theme().secondary),
                        )
                        .child(
                            ui::app_button_icon(
                                icons::DOWNLOAD_SVG,
                                move || {
                                    let src = source_label(&app.usage_pricing_source.get());
                                    app.raw(
                                        &format!("从 {src} 导入"),
                                        &format!("Import from {src}"),
                                    )
                                },
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                                move || {
                                    app.usage_pricing_picker_open.set(true);
                                    app.load_pricing_catalog(false);
                                },
                            )
                            .test_id("usage-pricing-dialog-import-btn"),
                        ),
                )
                .child(
                    view()
                        .gap(px(4.0))
                        .child(ui::field_group(
                            move || app.raw("模型 ID（已规范化）", "Model ID (Normalized)"),
                            ui::app_input(
                                move || {
                                    app.usage_pricing_dialog.with(|d| {
                                        d.as_ref().map(|x| x.model_id.clone()).unwrap_or_default()
                                    })
                                },
                                "claude-sonnet-4-5",
                                move |v| {
                                    app.usage_pricing_dialog.update(|d| {
                                        if let Some(x) = d.as_mut() {
                                            x.model_id = v.to_owned();
                                        }
                                    })
                                },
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
                        move || {
                            app.usage_pricing_dialog.with(|d| {
                                d.as_ref()
                                    .map(|x| x.display_name.clone())
                                    .unwrap_or_default()
                            })
                        },
                        "Claude Sonnet 4.5",
                        move |v| {
                            app.usage_pricing_dialog.update(|d| {
                                if let Some(x) = d.as_mut() {
                                    x.display_name = v.to_owned();
                                }
                            })
                        },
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
                                move || {
                                    app.usage_pricing_dialog.with(|d| {
                                        d.as_ref()
                                            .map(|x| x.input_cost_per_million.clone())
                                            .unwrap_or_default()
                                    })
                                },
                                "3.0",
                                move |v| {
                                    app.usage_pricing_dialog.update(|d| {
                                        if let Some(x) = d.as_mut() {
                                            x.input_cost_per_million = v.to_owned();
                                        }
                                    })
                                },
                            )
                            .on_submit(move |_: &str| app.save_model_pricing()),
                        )))
                        .child(view().flex_1().min_w(px(0.0)).child(ui::field_group(
                            move || app.raw("输出 $/1M", "Output $/1M"),
                            ui::app_input(
                                move || {
                                    app.usage_pricing_dialog.with(|d| {
                                        d.as_ref()
                                            .map(|x| x.output_cost_per_million.clone())
                                            .unwrap_or_default()
                                    })
                                },
                                "15.0",
                                move |v| {
                                    app.usage_pricing_dialog.update(|d| {
                                        if let Some(x) = d.as_mut() {
                                            x.output_cost_per_million = v.to_owned();
                                        }
                                    })
                                },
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
                                move || {
                                    app.usage_pricing_dialog.with(|d| {
                                        d.as_ref()
                                            .map(|x| x.cache_read_cost_per_million.clone())
                                            .unwrap_or_default()
                                    })
                                },
                                "0.3",
                                move |v| {
                                    app.usage_pricing_dialog.update(|d| {
                                        if let Some(x) = d.as_mut() {
                                            x.cache_read_cost_per_million = v.to_owned();
                                        }
                                    })
                                },
                            )
                            .on_submit(move |_: &str| app.save_model_pricing()),
                        )))
                        .child(view().flex_1().min_w(px(0.0)).child(ui::field_group(
                            move || app.raw("缓存写入 $/1M", "Cache Write $/1M"),
                            ui::app_input(
                                move || {
                                    app.usage_pricing_dialog.with(|d| {
                                        d.as_ref()
                                            .map(|x| x.cache_creation_cost_per_million.clone())
                                            .unwrap_or_default()
                                    })
                                },
                                "3.75",
                                move |v| {
                                    app.usage_pricing_dialog.update(|d| {
                                        if let Some(x) = d.as_mut() {
                                            x.cache_creation_cost_per_million = v.to_owned();
                                        }
                                    })
                                },
                            )
                            .on_submit(move |_: &str| app.save_model_pricing()),
                        ))),
                );

            ui::modal_dialog(
                "usage-pricing-dialog",
                title,
                520.0,
                540.0,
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

pub fn catalog_picker_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.usage_pricing_picker_open.get(),
        move || {
            let search = signal(String::new());
            let vendor = signal(Option::<String>::None);
            let filtered = signal_with(Vec::<ModelsDevEntry>::new(), SignalEquals::Never);

            effect(move || {
                let q = search.get().trim().to_ascii_lowercase();
                let vf = vendor.get();
                let entries = app.usage_pricing_catalog.get();
                let out: Vec<ModelsDevEntry> = entries
                    .into_iter()
                    .filter(|e| {
                        vf.as_deref()
                            .is_none_or(|v| v == "__all__" || e.provider_id == v)
                            && (q.is_empty()
                                || e.raw_model_id.to_ascii_lowercase().contains(&q)
                                || e.normalized_id.to_ascii_lowercase().contains(&q)
                                || e.display_name.to_ascii_lowercase().contains(&q)
                                || e.provider_name.to_ascii_lowercase().contains(&q))
                    })
                    .collect();
                filtered.set(out);
            });

            let toolbar = view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    ui::app_search_input(
                        Some("usage-catalog-search"),
                        30.0,
                        move || search.get(),
                        move || app.raw("搜索模型名称、ID 或厂商", "Search model, ID, or vendor").to_string(),
                        move |v| search.set(v.to_owned()),
                        move || search.set(String::new()),
                        None,
                    )
                    .flex_1()
                    .min_w(px(0.0)),
                )
                .child(view().w(px(150.0)).child(ui::app_combobox(
                    move || {
                        let mut seen = BTreeSet::new();
                        let mut opts = vec![SelectItem::new("__all__", app.raw("全部厂商", "All Vendors"))];
                        app.usage_pricing_catalog.with(|list| {
                            for e in list {
                                if seen.insert(e.provider_id.clone()) {
                                    opts.push(SelectItem::new(
                                        e.provider_id.clone(),
                                        e.provider_name.clone(),
                                    ));
                                }
                            }
                        });
                        opts
                    },
                    move || vendor.get().map(SharedString::from),
                    move || Some(app.raw("全部厂商", "All Vendors")),
                    move || app.raw("无匹配厂商", "No vendors"),
                    "Vendor filter",
                    move |next| {
                        vendor.set(
                            next.map(|s| s.to_string())
                                .filter(|s| !s.is_empty() && s != "__all__"),
                        );
                    },
                )))
                .child(ui::app_button_icon_loading(
                    icons::REFRESH_SVG,
                    move || app.raw("刷新", "Refresh"),
                    ButtonVariant::Secondary,
                    ButtonSize::Sm,
                    move || app.usage_pricing_catalog_loading.get(),
                    move || app.load_pricing_catalog(true),
                ));

            let content = dynamic(move || {
                if app.usage_pricing_catalog_loading.get() {
                    return untracked(|| {
                        view()
                            .w_full()
                            .h(px(340.0))
                            .items_center()
                            .justify_center()
                            .gap(px(8.0))
                            .child(icons::spinner(18.0, || theme().primary))
                            .child(
                                text(move || app.raw("正在拉取在线价格目录…", "Loading pricing catalog…"))
                                    .text_size(px(12.0))
                                    .text_color(move || theme().muted_foreground),
                            )
                    });
                }
                let len = filtered.with(Vec::len);
                if len == 0 {
                    return untracked(|| {
                        view()
                            .w_full()
                            .h(px(340.0))
                            .items_center()
                            .justify_center()
                            .child(ui::empty_state(
                                icons::SEARCH_SVG,
                                move || app.raw("没有找到匹配的模型", "No matching models"),
                                move || app.raw("请尝试调整搜索词或点击刷新重试", "Try another query or refresh"),
                            ))
                    });
                }
                untracked(|| {
                    view().w_full().child(
                        nsh_core::prelude::list(
                            move || filtered.with(Vec::len),
                            move |at| {
                                dynamic(move || {
                                    let Some(entry) = filtered.with(|v| v.get(at.index()).cloned()) else {
                                        return view();
                                    };
                                    let idx = at.index();
                                    untracked(|| {
                                        let picked = entry.pricing.clone();
                                        let title_txt = if entry.display_name.trim().is_empty() {
                                            entry.raw_model_id.clone()
                                        } else {
                                            entry.display_name.clone()
                                        };
                                        let sub = format!("{} · {}", entry.provider_name, entry.raw_model_id);
                                        let prices = format!(
                                            "IN {} · OUT {} · CR {} · CW {}",
                                            format_price_cell(&entry.pricing.input_cost_per_million),
                                            format_price_cell(&entry.pricing.output_cost_per_million),
                                            format_price_cell(&entry.pricing.cache_read_cost_per_million),
                                            format_price_cell(&entry.pricing.cache_creation_cost_per_million),
                                        );
                                        view().w_full().child(
                                            button()
                                                .on_press(move || {
                                                    app.usage_pricing_dialog.set(Some(picked.clone()));
                                                    app.usage_pricing_picker_open.set(false);
                                                })
                                                .w_full()
                                                .h(px(54.0))
                                                .px(px(12.0))
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(10.0))
                                                .style_when(move || idx > 0, |s| {
                                                    s.border_t_1().border_color(move || theme().border)
                                                })
                                                .hover(|s| s.bg(ut::row_hover))
                                                .child(
                                                    view()
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .gap(px(2.0))
                                                        .child(
                                                            text(title_txt)
                                                                .text_size(px(12.5))
                                                                .font_weight(FontWeight::NORMAL)
                                                                .text_color(move || theme().foreground)
                                                                .number_of_lines(1),
                                                        )
                                                        .child(
                                                            text(sub)
                                                                .text_size(px(10.5))
                                                                .text_color(move || theme().muted_foreground)
                                                                .number_of_lines(1),
                                                        ),
                                                )
                                                .child(
                                                    text(prices)
                                                        .flex_shrink_0()
                                                        .text_size(px(11.0))
                                                        .text_color(move || theme().secondary)
                                                        .number_of_lines(1),
                                                ),
                                        )
                                    })
                                })
                            },
                        )
                        .key_at(move |i| filtered.with(|v| v.get(i).map(|e| e.key.clone())))
                        .estimated_item_size(px(54.0))
                        .h(px(340.0))
                        .w_full(),
                    )
                })
            });

            let body = view()
                .w_full()
                .gap(px(10.0))
                .child(toolbar)
                .child(
                    view()
                        .w_full()
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(move || theme().border)
                        .overflow_hidden()
                        .child(content),
                );

            ui::modal_dialog(
                "usage-catalog-picker-dialog",
                move || {
                    let src = source_label(&app.usage_pricing_source.get());
                    app.raw(
                        &format!("从 {src} 选择模型价格"),
                        &format!("Import Model Price from {src}"),
                    )
                },
                680.0,
                520.0,
                move || app.usage_pricing_picker_open.set(false),
                body,
                ui::app_button(
                    move || app.raw("关闭", "Close"),
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || app.usage_pricing_picker_open.set(false),
                ),
            )
        },
    )
}

pub fn pricing_sync_models_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.usage_pricing_sync_picker_open.get(),
        move || {
            let search = signal(String::new());
            let vendor = signal(Option::<String>::None);
            let filtered = signal_with(Vec::<ModelsDevEntry>::new(), SignalEquals::Never);

            effect(move || {
                let q = search.get().trim().to_ascii_lowercase();
                let vf = vendor.get();
                let entries = app.usage_pricing_catalog.get();
                let out: Vec<ModelsDevEntry> = entries
                    .into_iter()
                    .filter(|e| {
                        vf.as_deref()
                            .is_none_or(|v| v == "__all__" || e.provider_id == v)
                            && (q.is_empty()
                                || e.raw_model_id.to_ascii_lowercase().contains(&q)
                                || e.normalized_id.to_ascii_lowercase().contains(&q)
                                || e.display_name.to_ascii_lowercase().contains(&q)
                                || e.provider_name.to_ascii_lowercase().contains(&q))
                    })
                    .collect();
                filtered.set(out);
            });

            let toolbar = view()
                .w_full()
                .gap(px(8.0))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(move || theme().sidebar)
                        .border_1()
                        .border_color(move || theme().border)
                        .child(
                            view()
                                .gap(px(2.0))
                                .child(
                                    text(move || app.raw("自动包含主流常用模型", "Include Common Models"))
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(move || theme().foreground),
                                )
                                .child(
                                    text(move || {
                                        app.raw(
                                            "各价格源的勾选列表独立记忆，切换源互不覆盖",
                                            "Selections are stored independently per catalog source",
                                        )
                                    })
                                    .text_size(px(11.0))
                                    .text_color(move || theme().muted_foreground),
                                ),
                        )
                        .child(ui::app_switch(
                            move || app.usage_pricing_include_common.get(),
                            "Include common models",
                            move |v| app.update_settings(|s| s.usage_pricing_include_common = v),
                        )),
                )
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            ui::app_search_input(
                                Some("usage-sync-models-search"),
                                30.0,
                                move || search.get(),
                                move || app.raw("搜索要同步的模型…", "Search models to sync…").to_string(),
                                move |v| search.set(v.to_owned()),
                                move || search.set(String::new()),
                                None,
                            )
                            .flex_1()
                            .min_w(px(0.0)),
                        )
                        .child(view().w(px(150.0)).child(ui::app_combobox(
                            move || {
                                let mut seen = BTreeSet::new();
                                let mut opts = vec![SelectItem::new("__all__", app.raw("全部厂商", "All Vendors"))];
                                app.usage_pricing_catalog.with(|list| {
                                    for e in list {
                                        if seen.insert(e.provider_id.clone()) {
                                            opts.push(SelectItem::new(
                                                e.provider_id.clone(),
                                                e.provider_name.clone(),
                                            ));
                                        }
                                    }
                                });
                                opts
                            },
                            move || vendor.get().map(SharedString::from),
                            move || Some(app.raw("全部厂商", "All Vendors")),
                            move || app.raw("无匹配厂商", "No vendors"),
                            "Vendor filter",
                            move |next| {
                                vendor.set(
                                    next.map(|s| s.to_string())
                                        .filter(|s| !s.is_empty() && s != "__all__"),
                                );
                            },
                        )))
                        .child(ui::app_button_icon_loading(
                            icons::REFRESH_SVG,
                            move || app.raw("刷新", "Refresh"),
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            move || app.usage_pricing_catalog_loading.get(),
                            move || app.load_pricing_catalog(true),
                        )),
                );

            let content = dynamic(move || {
                if app.usage_pricing_catalog_loading.get() {
                    return untracked(|| {
                        view()
                            .w_full()
                            .h(px(300.0))
                            .items_center()
                            .justify_center()
                            .gap(px(8.0))
                            .child(icons::spinner(18.0, || theme().primary))
                            .child(
                                text(move || app.raw("正在拉取在线价格目录…", "Loading pricing catalog…"))
                                    .text_size(px(12.0))
                                    .text_color(move || theme().muted_foreground),
                            )
                    });
                }
                if filtered.with(Vec::is_empty) {
                    return untracked(|| {
                        view()
                            .w_full()
                            .h(px(300.0))
                            .items_center()
                            .justify_center()
                            .child(ui::empty_state(
                                icons::SEARCH_SVG,
                                move || app.raw("暂无匹配模型", "No matching models"),
                                move || app.raw("请尝试调整搜索词或点击刷新", "Adjust query or refresh"),
                            ))
                    });
                }
                untracked(|| {
                    view().w_full().child(
                        nsh_core::prelude::list(
                            move || filtered.with(Vec::len),
                            move |at| {
                                dynamic(move || {
                                    let Some(entry) = filtered.with(|v| v.get(at.index()).cloned()) else {
                                        return view();
                                    };
                                    let idx = at.index();
                                    let key_check = entry.key.clone();
                                    let key_toggle = entry.key.clone();
                                    let is_sel_memo = computed(move || {
                                        app.usage_pricing_selected_models
                                            .with(|v| v.iter().any(|k| k == &key_check))
                                    });
                                    let is_sel = move || is_sel_memo.get();
                                    untracked(|| {
                                        let title_txt = if entry.display_name.trim().is_empty() {
                                            entry.raw_model_id.clone()
                                        } else {
                                            entry.display_name.clone()
                                        };
                                        let sub = format!("{} · {}", entry.provider_name, entry.raw_model_id);
                                        view().w_full().child(
                                            button()
                                                .on_press(move || {
                                                    let k = key_toggle.clone();
                                                    app.update_settings(|s| {
                                                        let mut set: HashSet<String> = s
                                                            .usage_pricing_selected_models
                                                            .iter()
                                                            .cloned()
                                                            .collect();
                                                        if !set.insert(k.clone()) {
                                                            set.remove(&k);
                                                        }
                                                        let mut sorted: Vec<String> =
                                                            set.into_iter().collect();
                                                        sorted.sort();
                                                        s.usage_pricing_selected_models = sorted;
                                                    });
                                                })
                                                .w_full()
                                                .h(px(48.0))
                                                .px(px(12.0))
                                                .flex_row()
                                                .items_center()
                                                .gap(px(10.0))
                                                .style_when(move || idx > 0, |s| {
                                                    s.border_t_1().border_color(move || theme().border)
                                                })
                                                .hover(|s| s.bg(ut::row_hover))
                                                .child(
                                                    view()
                                                        .size(px(16.0))
                                                        .flex_shrink_0()
                                                        .items_center()
                                                        .justify_center()
                                                        .rounded(px(4.0))
                                                        .border_1()
                                                        .border_color(move || {
                                                            if is_sel() {
                                                                theme().primary
                                                            } else {
                                                                theme().border
                                                            }
                                                        })
                                                        .bg(move || {
                                                            if is_sel() {
                                                                theme().primary
                                                            } else {
                                                                nsh_core::element::AdaptiveColor::TRANSPARENT
                                                            }
                                                        })
                                                        .child(when(is_sel, move || {
                                                            icons::icon(icons::CHECK_SVG, 11.0, || {
                                                                theme().primary_foreground
                                                            })
                                                        })),
                                                )
                                                .child(
                                                    view()
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .gap(px(1.0))
                                                        .child(
                                                            text(title_txt)
                                                                .text_size(px(12.0))
                                                                .font_weight(FontWeight::NORMAL)
                                                                .text_color(move || theme().foreground)
                                                                .number_of_lines(1),
                                                        )
                                                        .child(
                                                            text(sub)
                                                                .text_size(px(10.5))
                                                                .text_color(move || theme().muted_foreground)
                                                                .number_of_lines(1),
                                                        ),
                                                )
                                                .child(ui::badge(
                                                    format!(
                                                        "{} / {}",
                                                        format_price_cell(&entry.pricing.input_cost_per_million),
                                                        format_price_cell(&entry.pricing.output_cost_per_million),
                                                    ),
                                                    BadgeTone::Neutral,
                                                )),
                                        )
                                    })
                                })
                            },
                        )
                        .key_at(move |i| filtered.with(|v| v.get(i).map(|e| e.key.clone())))
                        .estimated_item_size(px(48.0))
                        .h(px(300.0))
                        .w_full(),
                    )
                })
            });

            let body = view()
                .w_full()
                .gap(px(10.0))
                .child(toolbar)
                .child(
                    view()
                        .w_full()
                        .rounded(px(10.0))
                        .border_1()
                        .border_color(move || theme().border)
                        .overflow_hidden()
                        .child(content),
                );

            ui::modal_dialog(
                "usage-sync-models-dialog",
                move || {
                    let src = source_label(&app.usage_pricing_source.get());
                    app.raw(
                        &format!("选择 {src} 自动同步模型"),
                        &format!("Select {src} Auto-Sync Models"),
                    )
                },
                640.0,
                560.0,
                move || app.usage_pricing_sync_picker_open.set(false),
                body,
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(ui::app_button(
                        move || app.raw("完成", "Done"),
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.usage_pricing_sync_picker_open.set(false),
                    ))
                    .child(ui::app_button_icon_loading(
                        icons::REFRESH_SVG,
                        move || app.raw("立即同步", "Sync Now"),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || app.usage_models_dev_syncing.get(),
                        move || {
                            app.usage_pricing_sync_picker_open.set(false);
                            app.sync_models_dev_pricing();
                        },
                    )),
            )
        },
    )
}
