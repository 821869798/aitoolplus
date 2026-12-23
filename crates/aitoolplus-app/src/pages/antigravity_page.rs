//! Antigravity multi-account quota monitor achieving 1:1 GPUI parity:
//! - Top tabs (`USER_SVG` Accounts & Quota / `HISTORY_SVG` Sessions) in 1120px container
//! - Toolbar with Add/Refresh All, count pill, Mask Email Apple toggle, Auto-Refresh & CLI Lock active chips,
//!   Tier filter pills with boxed search-filtered counts (**Pro BEFORE Plus**, **ZERO Hydrogen**), and 260px search
//! - Account Card:
//!   - Row 1: grip + `#rank`, email (3-char masking, dimmed when disabled — card itself NOT dimmed),
//!     solid tier badges, capability badges (ZERO Hydrogen), APP/IDE/CLI client badges, disabled red-dot pill, filtered label chip
//!   - Row 2 Col 1: Gemini 5h+Weekly, Claude/GPT 5h+Weekly, optional Gemini 4 flagship weekly row,
//!     weekly-constrained red alert bar, 403 error strip w/ click-to-copy + appeal link, empty-quota hint
//!   - Row 2 Col 2: 92px left-bordered Last Used column (`YYYY/MM/DD` + `HH:MM`)
//!   - Row 2 Col 3: 6 bordered 25×25 icon buttons (`INFO`, `FINGERPRINT`, `TAG`, `REFRESH`, `DOWNLOAD`, `COPY`)
//!     + 3 distinct color-coded client pills (`APP`, `IDE`, `CLI`) + `TOGGLE_LEFT`/`TOGGLE_RIGHT` + `TRASH`
//! - Modals: Add Account (3 tabs: OAuth / Refresh Token / Import), Details (680px), Device Fingerprint, Edit Label
//! - Sessions tab: filter, search, refresh, clean old, framed `sidebar` viewport, rich cards

use aitoolplus_core::antigravity::{
    self, AntigravityAccount, AntigravitySessionMeta, DeviceProfile,
};
use nsh_base::{button, theme};
use nsh_core::prelude::*;

use crate::store::{
    AntigravityAddDraft, AntigravityAddTab, AntigravityPageTab, AntigravitySessionFilter,
    AntigravityTierFilter, AppStore, ConfirmAction, ConfirmModal,
};
use crate::ui::{self, BadgeTone, ButtonSize, ButtonVariant, icons, theme as ut};

pub fn render_antigravity_page(app: AppStore) -> View {
    view().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
        scroll().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(
            view()
                .w_full()
                .items_center()
                .child(
                    view()
                        .w_full()
                        .max_w(px(1120.0))
                        .min_w(px(0.0))
                        .px(px(20.0))
                        .pt(px(14.0))
                        .pb(px(28.0))
                        .gap(px(10.0))
                        .child(header_tabs(app))
                        .child(dynamic(move || {
                            let tab = app.ag_tab.get();
                            untracked(|| match tab {
                                AntigravityPageTab::Accounts => accounts_section(app),
                                AntigravityPageTab::Plugins => {
                                    crate::pages::plugins_page::embedded_antigravity_plugins(app)
                                }
                                AntigravityPageTab::Sessions => sessions_section(app),
                            })
                        })),
                ),
        ),
    )
}

fn header_tabs(app: AppStore) -> impl IntoElement {
    let tab_items = vec![
        (
            AntigravityPageTab::Accounts,
            Some(icons::USER_SVG),
            app.raw("账号与配额", "Accounts & Quota"),
            false,
        ),
        (
            AntigravityPageTab::Plugins,
            Some(icons::PUZZLE_SVG),
            app.raw("插件", "Plugins"),
            false,
        ),
        (
            AntigravityPageTab::Sessions,
            Some(icons::HISTORY_SVG),
            app.raw("会话管理", "Sessions"),
            false,
        ),
    ];
    ui::segmented_tabs_icons(
        "ag-page",
        tab_items,
        move || app.ag_tab.get(),
        move |tab| {
            app.ag_tab.set(tab);
            if tab == AntigravityPageTab::Sessions
                && app.ag_sessions.with_untracked(|s| s.is_empty())
            {
                app.load_antigravity_sessions();
            }
        },
    )
}

fn matches_search(acc: &AntigravityAccount, search: &str) -> bool {
    if search.is_empty() {
        return true;
    }
    let label = acc.custom_label.as_deref().unwrap_or("").to_lowercase();
    let name = acc.name.as_deref().unwrap_or("").to_lowercase();
    acc.email.to_lowercase().contains(search) || label.contains(search) || name.contains(search)
}

fn accounts_section(app: AppStore) -> View {
    view()
        .w_full()
        .min_w(px(0.0))
        .gap(px(8.0))
        .child(accounts_toolbar(app))
        .child(dynamic(move || {
            let store_opt = app.ag_store.get();
            let search = app.ag_search.get().trim().to_lowercase();
            let tier_filter = app.ag_tier_filter.get();
            let mask_email = app.with_settings(|s| s.antigravity_mask_email);
            let refreshing = app.ag_refreshing_ids.get();
            let loading = app.ag_loading.get();

            if loading && store_opt.is_none() {
                return untracked(|| {
                    ui::empty_state_loading(
                        move || app.raw("正在加载账号…", "Loading accounts…"),
                        move || app.raw("读取本地 Antigravity 配置中", "Reading local Antigravity store"),
                    )
                });
            }

            let Some(store) = store_opt else {
                return untracked(|| {
                    ui::empty_state(
                        icons::GEMINI_SVG,
                        move || app.raw("暂无 Antigravity 账号", "No Antigravity accounts"),
                        move || {
                            app.raw(
                                "点击「添加账号」通过 OAuth 授权、Refresh Token 或从数据库导入",
                                "Click Add Account to sign in via OAuth, paste Refresh Tokens, or import from local DB",
                            )
                        },
                    )
                });
            };

            if store.accounts.is_empty() {
                return untracked(|| {
                    ui::empty_state(
                        icons::GEMINI_SVG,
                        move || app.raw("暂无 Antigravity 账号", "No Antigravity accounts"),
                        move || {
                            app.raw(
                                "点击「添加账号」通过 OAuth 授权、Refresh Token 或从数据库导入",
                                "Click Add Account to sign in via OAuth, paste Refresh Tokens, or import from local DB",
                            )
                        },
                    )
                });
            }

            let filtered: Vec<(usize, AntigravityAccount)> = store
                .accounts
                .iter()
                .enumerate()
                .filter(|(_, acc)| matches_search(acc, &search) && matches_tier_filter(acc, tier_filter))
                .map(|(i, a)| (i, a.clone()))
                .collect();

            if filtered.is_empty() {
                return untracked(|| {
                    ui::empty_state(
                        icons::SEARCH_SVG,
                        move || app.raw("没有匹配的账号", "No matching accounts"),
                        move || {
                            app.raw(
                                "请调整搜索关键词或套餐筛选条件",
                                "Try adjusting your search or tier filter",
                            )
                        },
                    )
                });
            }

            let can_drag =
                search.is_empty() && tier_filter == AntigravityTierFilter::All && filtered.len() > 1;
            let active_agy = store.current_agy_account_id.clone();
            let active_ide = store.current_ide_account_id.clone();
            let active_classic = store.current_classic_account_id.clone();

            untracked(|| {
                let mut cards: Vec<View> = Vec::with_capacity(filtered.len());
                for (_, acc) in filtered {
                    let is_agy = active_agy.as_deref() == Some(acc.id.as_str());
                    let is_ide = active_ide.as_deref() == Some(acc.id.as_str());
                    let is_classic = active_classic.as_deref() == Some(acc.id.as_str());
                    let is_busy = refreshing.contains(&acc.id);
                    cards.push(account_card(
                        app,
                        acc,
                        mask_email,
                        is_agy,
                        is_ide,
                        is_classic,
                        is_busy,
                    ));
                }
                ui::drag_reorder_list(cards, 7.0, 102.0, can_drag, move |from, to| {
                    app.reorder_antigravity_account(from, to);
                })
            })
        }))
}

fn accounts_toolbar(app: AppStore) -> View {
    // IMPORTANT: Pro MUST appear before Plus. ZERO Hydrogen badges anywhere.
    let auto_on = move || app.with_settings(|s| s.antigravity_auto_refresh);
    let lock_on = move || app.with_settings(|s| s.antigravity_lock_cli);

    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        // Left cluster
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    ui::app_button_icon(
                        icons::PLUS_SVG,
                        move || app.raw("添加账号", "Add Account"),
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                        move || app.ag_add_dialog.set(Some(AntigravityAddDraft::default())),
                    )
                    .test_id("ag-add"),
                )
                .child(
                    ui::app_button_icon_loading(
                        icons::REFRESH_SVG,
                        move || {
                            if app.ag_refreshing_all.get() {
                                app.raw("刷新中…", "Refreshing…")
                            } else {
                                app.raw("刷新全部配额", "Refresh All")
                            }
                        },
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                        move || app.ag_refreshing_all.get(),
                        move || app.refresh_all_antigravity(),
                    )
                    .test_id("ag-refresh-all"),
                )
                .child(ui::badge(
                    move || {
                        let n = app
                            .ag_store
                            .with(|st| st.as_ref().map(|s| s.accounts.len()).unwrap_or(0));
                        app.raw(&format!("共 {n} 个账号"), &format!("{n} accounts"))
                    },
                    BadgeTone::Neutral,
                ))
                .child(
                    view()
                        .h(px(28.0))
                        .pl(px(9.0))
                        .pr(px(5.0))
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(move || theme().border)
                        .bg(move || theme().card)
                        .child(
                            text(move || app.raw("隐藏邮箱", "Mask"))
                                .text_size(px(11.5))
                                .text_color(move || theme().secondary),
                        )
                        .child(ui::app_switch_sm(
                            move || app.with_settings(|s| s.antigravity_mask_email),
                            "Mask email",
                            move |v| app.update_settings(|s| s.antigravity_mask_email = v),
                        )),
                )
                .child(
                    button()
                        .selected(auto_on)
                        .on_press(move || {
                            app.update_settings(|s| {
                                s.antigravity_auto_refresh = !s.antigravity_auto_refresh
                            });
                        })
                        .h(px(28.0))
                        .px(px(9.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(5.0))
                        .rounded(px(8.0))
                        .cursor(Cursor::Pointer)
                        .transition()
                        .duration(150.0)
                        .ease_out()
                        .bg(move || {
                            if auto_on() {
                                ut::success_subtle()
                            } else {
                                theme().card
                            }
                        })
                        .border_1()
                        .border_color(move || {
                            if auto_on() {
                                ut::success()
                            } else {
                                theme().border
                            }
                        })
                        .hover(move |s| {
                            s.bg(move || {
                                if auto_on() {
                                    ut::success_subtle()
                                } else {
                                    ut::btn_secondary_hover()
                                }
                            })
                        })
                        .active(move |s| {
                            s.bg(move || {
                                if auto_on() {
                                    ut::success_subtle()
                                } else {
                                    ut::btn_secondary_active()
                                }
                            })
                            .scale(0.97)
                        })
                        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                        .child(view().size(px(6.0)).rounded_full().bg(move || {
                            if auto_on() {
                                ut::success()
                            } else {
                                theme().muted_foreground
                            }
                        }))
                        .child(
                            text(move || {
                                let (on, mins) = app.with_settings(|s| {
                                    (
                                        s.antigravity_auto_refresh,
                                        s.antigravity_refresh_interval_minutes.max(1),
                                    )
                                });
                                if on {
                                    app.raw(&format!("自动刷新: {mins} 分钟"), &format!("Auto: {mins}m"))
                                } else {
                                    app.raw("自动刷新: 关", "Auto: Off")
                                }
                            })
                            .text_size(px(11.5))
                            .line_height(ui::safe_line_height(11.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || {
                                if auto_on() {
                                    ut::success()
                                } else {
                                    theme().secondary
                                }
                            }),
                        ),
                )
                .child(
                    button()
                        .selected(lock_on)
                        .on_press(move || app.toggle_antigravity_cli_lock())
                        .h(px(28.0))
                        .px(px(9.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(5.0))
                        .rounded(px(8.0))
                        .cursor(Cursor::Pointer)
                        .transition()
                        .duration(150.0)
                        .ease_out()
                        .bg(move || {
                            if lock_on() {
                                ut::ag_cli_subtle()
                            } else {
                                theme().card
                            }
                        })
                        .border_1()
                        .border_color(move || {
                            if lock_on() {
                                ut::ag_cli()
                            } else {
                                theme().border
                            }
                        })
                        .hover(move |s| {
                            s.bg(move || {
                                if lock_on() {
                                    ut::ag_cli_subtle()
                                } else {
                                    ut::btn_secondary_hover()
                                }
                            })
                        })
                        .active(move |s| {
                            s.bg(move || {
                                if lock_on() {
                                    ut::ag_cli_subtle()
                                } else {
                                    ut::btn_secondary_active()
                                }
                            })
                            .scale(0.97)
                        })
                        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                        .child(view().size(px(6.0)).rounded_full().bg(move || {
                            if lock_on() {
                                ut::ag_cli()
                            } else {
                                theme().muted_foreground
                            }
                        }))
                        .child(
                            text(move || {
                                if lock_on() {
                                    app.raw("CLI 锁定: 开", "CLI Lock: ON")
                                } else {
                                    app.raw("CLI 锁定: 关", "CLI Lock: OFF")
                                }
                            })
                            .text_size(px(11.5))
                            .line_height(ui::safe_line_height(11.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || {
                                if lock_on() {
                                    ut::ag_cli()
                                } else {
                                    theme().secondary
                                }
                            }),
                        ),
                ),
        )
        // Right cluster: Tier filter pills with boxed search-filtered counts + 260px Search
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(tier_filter_bar(app))
                .child(
                    ui::app_search_input(
                        Some("ag-search"),
                        32.0,
                        move || app.ag_search.get(),
                        move || app.raw("搜索账号（邮箱、备注）…", "Search accounts (email, label)…").to_string(),
                        move |v| app.ag_search.set(v.to_owned()),
                        move || app.ag_search.set(String::new()),
                        None,
                    )
                    .w(px(260.0)),
                ),
        )
}

fn tier_filter_bar(app: AppStore) -> impl IntoElement {
    // STRICT ORDER: 全部 | PRO | PLUS | ULTRA | FREE
    let items: [(AntigravityTierFilter, &'static str); 5] = [
        (AntigravityTierFilter::All, "All"),
        (AntigravityTierFilter::Pro, "PRO"),
        (AntigravityTierFilter::Plus, "PLUS"),
        (AntigravityTierFilter::Ultra, "ULTRA"),
        (AntigravityTierFilter::Free, "FREE"),
    ];

    let mut bar = view()
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(ut::tab_bar)
        .border_1()
        .border_color(move || theme().border);

    for (idx, (val, label)) in items.into_iter().enumerate() {
        let is_on = move || app.ag_tier_filter.get() == val;
        let count_fn = move || {
            let search = app.ag_search.get().trim().to_lowercase();
            app.ag_store.with(|st| {
                st.as_ref()
                    .map(|s| {
                        s.accounts
                            .iter()
                            .filter(|a| matches_search(a, &search) && matches_tier_filter(a, val))
                            .count()
                    })
                    .unwrap_or(0)
            })
        };
        bar = bar.child(
            button()
                .test_id(&format!("ag-tier-tab-{idx}"))
                .selected(is_on)
                .on_press(move || app.ag_tier_filter.set(val))
                .h(px(25.0))
                .px(px(8.0))
                .flex_row()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .gap(px(5.0))
                .rounded(px(6.0))
                .cursor(Cursor::Pointer)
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
                .style_when(is_on(), |s| s.shadow_xs())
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
                    .scale(0.97)
                })
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(
                    text(if val == AntigravityTierFilter::All {
                        app.raw("全部", "All")
                    } else {
                        SharedString::from(label)
                    })
                    .text_size(px(11.0))
                    .line_height(ui::safe_line_height(11.0))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(move || {
                        if is_on() {
                            theme().foreground
                        } else {
                            theme().secondary
                        }
                    }),
                )
                .child(
                    view()
                        .h(px(17.0))
                        .min_w(px(18.0))
                        .px(px(4.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .bg(ut::row_hover)
                        .child(
                            text(move || format!("{}", count_fn()))
                                .text_size(px(10.0))
                                .line_height(ui::safe_line_height(10.0))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(move || {
                                    if is_on() {
                                        theme().foreground
                                    } else {
                                        theme().muted_foreground
                                    }
                                }),
                        ),
                ),
        );
    }
    bar
}

fn solid_tier_badge(tier: &str) -> View {
    let up = tier.to_uppercase();
    let (icon_svg, label, bg, fg): (&'static str, &'static str, fn() -> nsh_core::element::AdaptiveColor, fn() -> nsh_core::element::AdaptiveColor) =
        if up.contains("ULTRA") {
            (icons::STAR_FILL_SVG, "ULTRA", ut::ag_ultra, || theme().primary_foreground)
        } else if up.contains("ENTERPRISE") {
            (icons::BUILDING_SVG, "ENTERPRISE", ut::ag_enterprise, || theme().primary_foreground)
        } else if up.contains("PRO") {
            (icons::DIAMOND_FILL_SVG, "PRO", ut::ag_pro, || theme().primary_foreground)
        } else if up.contains("PLUS") {
            (icons::SPARKLES_SVG, "PLUS", ut::ag_plus, ut::ag_plus_fg)
        } else {
            (icons::CIRCLE_DOT_SVG, "FREE", ut::row_hover, || theme().secondary)
        };
    view()
        .h(px(20.0))
        .px(px(7.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(4.0))
        .rounded(px(5.0))
        .bg(bg)
        .child(icons::icon(icon_svg, 10.5, fg))
        .child(
            text(label)
                .text_size(px(10.0))
                .line_height(ui::safe_line_height(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg)
                .number_of_lines(1),
        )
}

fn capability_badges(acc: &AntigravityAccount) -> Vec<View> {
    let caps = acc.model_capabilities();
    let mut out = Vec::new();
    // Explicitly guard: NEVER display Hydrogen badge!
    if let Some(ref lbl) = caps.flagship_label {
        if !lbl.trim().is_empty() && !lbl.to_lowercase().contains("hydrogen") {
            out.push(
                view()
                    .h(px(20.0))
                    .px(px(6.0))
                    .flex_row()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.0))
                    .bg(ut::ag_ultra_subtle)
                    .child(
                        text(lbl.clone())
                            .text_size(px(10.0))
                            .line_height(ui::safe_line_height(10.0))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(ut::ag_ultra)
                            .number_of_lines(1),
                    ),
            );
        }
    }
    if caps.has_claude_55 || caps.has_claude_46 {
        let lbl = if caps.has_claude_55 {
            "Claude 5.5"
        } else {
            "Claude 4.6"
        };
        out.push(
            view()
                .h(px(20.0))
                .px(px(6.0))
                .flex_row()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(5.0))
                .bg(ut::warning_subtle)
                .child(
                    text(lbl)
                        .text_size(px(10.0))
                        .line_height(ui::safe_line_height(10.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(ut::warning)
                        .number_of_lines(1),
                ),
        );
    }
    out
}

fn active_client_badge(
    label: &'static str,
    bg: fn() -> nsh_core::element::AdaptiveColor,
    fg: fn() -> nsh_core::element::AdaptiveColor,
) -> View {
    view()
        .h(px(20.0))
        .px(px(6.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(4.0))
        .rounded(px(5.0))
        .bg(bg)
        .child(view().size(px(5.0)).rounded_full().bg(fg))
        .child(
            text(label)
                .text_size(px(10.0))
                .line_height(ui::safe_line_height(10.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(fg)
                .number_of_lines(1),
        )
}

fn is_noise_label(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.is_empty()
        || trimmed.contains("Antigravity Manager")
        || trimmed.contains("Manager")
        || trimmed.contains("已从")
        || trimmed.contains("迁移")
        || trimmed.contains("导入")
}

fn extract_appeal_url(raw: &str) -> Option<String> {
    raw.split_whitespace()
        .find(|tok| tok.starts_with("https://") || tok.starts_with("http://"))
        .map(|u| u.trim_end_matches(&[',', '.', ')', ']', '"', '\''][..]).to_owned())
}

fn icon_box_btn(
    icon_markup: &'static str,
    tooltip: SharedString,
    danger: bool,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    let fg = move || {
        if danger {
            theme().destructive
        } else {
            theme().secondary
        }
    };
    button()
        .accessibility_label(tooltip.clone())
        .tooltip(ui::app_tooltip(tooltip))
        .on_press(on_press)
        .size(px(25.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .cursor(Cursor::Pointer)
        .transition()
        .duration(150.0)
        .ease_out()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .hover(move |s| {
            if danger {
                s.bg(ut::danger_subtle)
                    .border_color(move || theme().destructive)
            } else {
                s.bg(ut::btn_secondary_hover)
                    .border_color(ut::card_border_hover)
            }
        })
        .active(move |s| {
            if danger {
                s.bg(ut::danger_active)
                    .border_color(move || theme().destructive)
                    .scale(0.95)
            } else {
                s.bg(ut::btn_secondary_active)
                    .border_color(ut::card_border_hover)
                    .scale(0.95)
            }
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(icons::icon(icon_markup, 13.0, fg))
}

fn icon_box_btn_loading(
    icon_markup: &'static str,
    a11y_label: &'static str,
    tip: impl IntoReactive<SharedString>,
    danger: bool,
    loading: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    let fg = move || {
        if danger {
            theme().destructive
        } else {
            theme().secondary
        }
    };
    button()
        .accessibility_label(a11y_label)
        .tooltip(ui::app_tooltip(tip))
        .disabled(loading)
        .on_press(on_press)
        .size(px(25.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .cursor(Cursor::Pointer)
        .transition()
        .duration(150.0)
        .ease_out()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .hover(move |s| {
            if danger {
                s.bg(ut::danger_subtle)
                    .border_color(move || theme().destructive)
            } else {
                s.bg(ut::btn_secondary_hover)
                    .border_color(ut::card_border_hover)
            }
        })
        .active(move |s| {
            if danger {
                s.bg(ut::danger_active)
                    .border_color(move || theme().destructive)
                    .scale(0.95)
            } else {
                s.bg(ut::btn_secondary_active)
                    .border_color(ut::card_border_hover)
                    .scale(0.95)
            }
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.45))
        .child(dynamic(move || {
            if loading() {
                icons::spinner(13.0, fg).into_element()
            } else {
                icons::icon(icon_markup, 13.0, fg).into_element()
            }
        }))
}

#[allow(clippy::too_many_arguments)]
fn account_card(
    app: AppStore,
    acc: AntigravityAccount,
    mask_email: bool,
    is_agy: bool,
    is_ide: bool,
    is_classic: bool,
    is_busy: bool,
) -> View {
    let id = acc.id.clone();
    let display_email = if mask_email {
        mask_email_str(&acc.email)
    } else {
        acc.email.clone()
    };
    let tier = acc.get_effective_tier().to_uppercase();
    let is_free = tier.contains("FREE") || tier.is_empty();
    let is_forbidden = acc.quota.as_ref().is_some_and(|q| q.is_forbidden);
    let last_used_dt = chrono::DateTime::from_timestamp(acc.last_used, 0)
        .map(|dt| dt.with_timezone(&chrono::Local));
    let last_date = last_used_dt
        .map(|d| d.format("%Y/%m/%d").to_string())
        .unwrap_or_else(|| "—".into());
    let last_time = last_used_dt
        .map(|d| d.format("%H:%M").to_string())
        .unwrap_or_default();

    let (pct_5h, reset_5h, pct_wk, reset_wk) = extract_both_windows(&acc);
    let is_weekly_exhausted = acc
        .quota
        .as_ref()
        .and_then(|q| q.window_weekly)
        .is_some_and(|f| (f * 100.0).round() as i32 <= 0);
    let cap_badges = capability_badges(&acc);
    let show_label = acc
        .custom_label
        .as_deref()
        .filter(|s| !is_noise_label(s))
        .map(str::to_owned);

    let id_app = id.clone();
    let id_ide = id.clone();
    let id_cli = id.clone();
    let id_ref = id.clone();
    let id_lbl = id.clone();
    let id_dis = id.clone();
    let cur_lbl = acc.custom_label.clone().unwrap_or_default();
    let id_del = id.clone();
    let email_del = display_email.clone();
    let tok_copy = acc.refresh_token.clone();
    let acc_details = acc.clone();
    let acc_device = acc.clone();
    let acc_export = acc.clone();
    let is_disabled = acc.disabled;
    let is_any_active = is_agy || is_ide || is_classic;

    let mut row1_left = view()
        .flex_1()
        .min_w(px(200.0))
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .child(
            text(display_email)
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || {
                    if is_disabled {
                        theme().muted_foreground
                    } else {
                        theme().foreground
                    }
                })
                .number_of_lines(1),
        )
        .child(solid_tier_badge(&tier));

    for cb in cap_badges {
        row1_left = row1_left.child(cb);
    }

    row1_left = row1_left
        .child(is_classic.then(|| active_client_badge("APP", ut::ag_app_subtle, ut::ag_app)))
        .child(is_ide.then(|| active_client_badge("IDE", ut::ag_ide_subtle, ut::ag_ide)))
        .child(is_agy.then(|| active_client_badge("CLI", ut::ag_cli_subtle, ut::ag_cli)))
        .child(is_disabled.then(|| {
            ui::status_dot_badge(
                move || app.raw("已禁用", "Disabled"),
                || theme().destructive,
            )
        }))
        .child(show_label.map(|lbl| {
            view()
                .h(px(20.0))
                .px(px(7.0))
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .rounded(px(5.0))
                .bg(ut::warning_subtle)
                .child(icons::icon(icons::TAG_SVG, 10.5, ut::warning))
                .child(
                    text(lbl)
                        .text_size(px(10.5))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(ut::warning)
                        .number_of_lines(1),
                )
        }));

    // Row 2 Col 1: Quotas
    let quota_col = if is_forbidden {
        let raw_reason = acc
            .quota
            .as_ref()
            .and_then(|q| q.forbidden_reason.clone())
            .unwrap_or_else(|| "API 403 Forbidden".into());
        let appeal_url = extract_appeal_url(&raw_reason);
        let reason_copy = raw_reason.clone();
        view()
            .w_full()
            .px(px(9.0))
            .py(px(5.5))
            .rounded(px(7.0))
            .bg(ut::danger_subtle)
            .border_1()
            .border_color(move || theme().border)
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                button()
                    .tooltip(ui::app_tooltip(move || app.raw("点击复制错误详情", "Click to copy error details")))
                    .on_press(move || {
                        let txt = reason_copy.clone();
                        app.spawn_app(async move {
                            let _ = nsh_core::prelude::set_clipboard_text(txt).await;
                        });
                        app.show_toast(app.raw("已复制错误详情", "Copied error details"), false);
                    })
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(4.0))
                    .cursor(Cursor::Pointer)
                    .transition()
                    .duration(150.0)
                    .ease_out()
                    .hover(|s| s.opacity(0.82))
                    .active(|s| s.scale(0.99))
                    .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().destructive))
                    .child(icons::icon(icons::ALERT_SVG, 13.0, || theme().destructive))
                    .child(
                        text(raw_reason)
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(11.0))
                            .text_color(move || theme().destructive)
                            .number_of_lines(1),
                    ),
            )
            .child(appeal_url.map(|url| {
                ui::app_button_icon(
                    icons::EXTERNAL_LINK_SVG,
                    move || app.raw("前往申诉", "Appeal"),
                    ButtonVariant::Danger,
                    ButtonSize::Sm,
                    move || {
                        let _ = nsh_core::prelude::open_url(&url);
                    },
                )
            }))
    } else if acc.quota.is_none() {
        view()
            .w_full()
            .px(px(9.0))
            .py(px(6.0))
            .rounded(px(7.0))
            .bg(move || theme().sidebar)
            .border_1()
            .border_color(move || theme().border)
            .child(
                text(move || app.raw("暂无配额数据，请点击刷新", "No quota data yet — click refresh"))
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground),
            )
    } else {
        let mut stack = view().w_full().gap(px(4.0));
        if is_weekly_exhausted {
            stack = stack.child(
                view()
                    .w_full()
                    .h(px(22.0))
                    .px(px(8.0))
                    .rounded(px(6.0))
                    .bg(ut::danger_subtle)
                    .border_1()
                    .border_color(move || theme().border)
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .child(icons::icon(icons::ALERT_SVG, 12.0, || theme().destructive))
                            .child(
                                text(move || app.raw("周配额已耗尽，窗口受限", "Weekly pool exhausted — rate limited"))
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(move || theme().destructive),
                            ),
                    )
                    .child(ui::badge(
                        move || app.raw("周配额 0%", "Weekly 0%"),
                        BadgeTone::Danger,
                    )),
            );
        }

        let is_zh = crate::i18n::is_zh(app.language());
        let lbl_5h = if is_zh { "5小时配额" } else { "5h Quota" };
        let lbl_wk = if is_zh { "周配额池" } else { "Weekly Pool" };
        let wk_suffix = if is_zh { "周配额" } else { "Weekly" };
        let refreshing_txt = if is_zh { "刷新中…" } else { "Refreshing…" };
        let families = extract_family_quotas(&acc);
        if families.is_empty() {
            stack = stack.child(
                view()
                    .w_full()
                    .flex_row()
                    .gap(px(8.0))
                    .child((!is_free).then(|| {
                        view().flex_1().min_w(px(0.0)).child(tinted_quota_bar(
                            None,
                            lbl_5h,
                            pct_5h,
                            &format_reset_countdown(&reset_5h, is_zh),
                            is_busy,
                            refreshing_txt,
                            false,
                        ))
                    }))
                    .child(view().flex_1().min_w(px(0.0)).child(tinted_quota_bar(
                        None,
                        lbl_wk,
                        pct_wk,
                        &format_reset_countdown(&reset_wk, is_zh),
                        is_busy,
                        refreshing_txt,
                        false,
                    ))),
            );
        } else {
            for (icon_svg, fam_name, f_pct5, f_r5, f_pctw, f_rw) in families {
                stack = stack.child(
                    view()
                        .w_full()
                        .flex_row()
                        .gap(px(8.0))
                        .child((!is_free).then(|| {
                            view().flex_1().min_w(px(0.0)).child(tinted_quota_bar(
                                Some(icon_svg),
                                &format!("{fam_name} · 5h"),
                                f_pct5,
                                &format_reset_countdown(&f_r5, is_zh),
                                is_busy,
                                refreshing_txt,
                                false,
                            ))
                        }))
                        .child(view().flex_1().min_w(px(0.0)).child(tinted_quota_bar(
                            Some(icon_svg),
                            &format!("{fam_name} · {wk_suffix}"),
                            f_pctw,
                            &format_reset_countdown(&f_rw, is_zh),
                            is_busy,
                            refreshing_txt,
                            false,
                        ))),
                );
            }
        }

        // Optional dedicated Gemini 4 flagship weekly row (ZERO Hydrogen)
        if let Some((fg_label, fg_pct, fg_rst)) = extract_flagship_weekly(&acc) {
            stack = stack.child(tinted_quota_bar(
                Some(icons::SPARKLES_SVG),
                &format!("{fg_label} · {wk_suffix}"),
                fg_pct,
                &format_reset_countdown(&fg_rst, is_zh),
                is_busy,
                refreshing_txt,
                true,
            ));
        }

        stack
    };

    view()
        .test_id(&format!("ag-card-{id}"))
        .w_full()
        .px(px(11.0))
        .py(px(9.0))
        .gap(px(7.0))
        .rounded(px(9.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || {
            if is_any_active {
                ut::accent_border()
            } else {
                theme().border
            }
        })
        .shadow_xs()
        // Row 1
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(row1_left),
        )
        // Row 2: 3-column body
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(10.0))
                .child(view().flex_1().min_w(px(300.0)).child(quota_col))
                // Col 2: 92px left-bordered Last Used
                .child(
                    view()
                        .w(px(92.0))
                        .flex_shrink_0()
                        .pl(px(10.0))
                        .border_l_1()
                        .border_color(move || theme().border)
                        .gap(px(2.0))
                        .child(
                            text(move || app.raw("最后使用", "Last Used"))
                                .text_size(px(10.0))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            text(last_date)
                                .text_size(px(11.0))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(move || theme().secondary),
                        )
                        .child(
                            text(last_time)
                                .text_size(px(10.5))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                // Col 3: 2-row actions
                .child(
                    view()
                        .flex_shrink_0()
                        .gap(px(4.0))
                        .items_end()
                        // Row 1: 6 bordered 25x25 icon buttons
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    icon_box_btn(
                                        icons::INFO_SVG,
                                        app.raw("账号详情", "Account details"),
                                        false,
                                        move || app.ag_details_account.set(Some(acc_details.clone())),
                                    )
                                    .test_id(&format!("ag-details-btn-{id}")),
                                )
                                .child(icon_box_btn(
                                    icons::FINGERPRINT_SVG,
                                    app.raw("设备指纹", "Device profile"),
                                    false,
                                    move || {
                                        let profile = acc_device
                                            .device_profile
                                            .clone()
                                            .unwrap_or_else(DeviceProfile::generate_random);
                                        app.ag_device_modal.set(Some((acc_device.clone(), profile)));
                                    },
                                ))
                                .child(icon_box_btn(
                                    icons::TAG_SVG,
                                    app.raw("编辑备注", "Edit label"),
                                    false,
                                    move || app.ag_label_modal.set(Some((id_lbl.clone(), cur_lbl.clone()))),
                                ))
                                .child(
                                    icon_box_btn_loading(
                                        icons::REFRESH_SVG,
                                        "Refresh quota",
                                        move || app.raw("刷新配额", "Refresh quota"),
                                        false,
                                        move || is_busy,
                                        move || app.refresh_antigravity_account(id_ref.clone()),
                                    ),
                                )
                                .child(icon_box_btn(
                                    icons::DOWNLOAD_SVG,
                                    app.raw("导出账号 JSON", "Export account JSON"),
                                    false,
                                    move || app.export_antigravity_account_json(acc_export.clone()),
                                ))
                                .child(icon_box_btn(
                                    icons::COPY_SVG,
                                    app.raw("复制 Refresh Token", "Copy refresh token"),
                                    false,
                                    move || {
                                        let t = tok_copy.clone();
                                        app.spawn_app(async move {
                                            let _ = nsh_core::prelude::set_clipboard_text(t).await;
                                        });
                                        app.show_toast(app.raw("已复制 Token", "Copied token"), false);
                                    },
                                )),
                        )
                        // Row 2: APP / IDE / CLI color-coded pills + Enable/Disable + Trash
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(client_switch_pill(
                                    icons::ARROW_RIGHT_LEFT_SVG,
                                    "APP",
                                    is_classic,
                                    ut::ag_app,
                                    ut::ag_app_subtle,
                                    move || app.switch_antigravity_target(id_app.clone(), "classic"),
                                ))
                                .child(client_switch_pill(
                                    icons::CODE_SVG,
                                    "IDE",
                                    is_ide,
                                    ut::ag_ide,
                                    ut::ag_ide_subtle,
                                    move || app.switch_antigravity_target(id_ide.clone(), "ide"),
                                ))
                                .child(client_switch_pill(
                                    icons::TERMINAL_SVG,
                                    "CLI",
                                    is_agy,
                                    ut::ag_cli,
                                    ut::ag_cli_subtle,
                                    move || app.switch_antigravity_target(id_cli.clone(), "agy"),
                                ))
                                .child(icon_box_btn(
                                    if is_disabled {
                                        icons::TOGGLE_LEFT_SVG
                                    } else {
                                        icons::TOGGLE_RIGHT_SVG
                                    },
                                    if is_disabled {
                                        app.raw("启用账号", "Enable account")
                                    } else {
                                        app.raw("禁用账号", "Disable account")
                                    },
                                    false,
                                    move || app.toggle_antigravity_account_disabled(id_dis.clone()),
                                ))
                                .child(icon_box_btn(
                                    icons::TRASH_SVG,
                                    app.raw("删除账号", "Delete account"),
                                    true,
                                    move || {
                                        app.confirm_modal.set(Some(ConfirmModal {
                                            title: app.raw("删除账号", "Delete Account"),
                                            message: app.raw(
                                                &format!("确定要删除账号「{email_del}」吗？"),
                                                &format!("Delete account \"{email_del}\"?"),
                                            ),
                                            action: ConfirmAction::DeleteAntigravityAccount(id_del.clone()),
                                        }));
                                    },
                                )),
                        ),
                ),
        )
}

fn tinted_quota_bar(
    leading_icon: Option<&'static str>,
    label: &str,
    pct_val: i32,
    reset: &str,
    busy: bool,
    refreshing_label: &str,
    flagship: bool,
) -> View {
    let clamped = pct_val.clamp(0, 100);
    let fill_color = move || {
        if flagship {
            ut::ag_ultra_subtle()
        } else if clamped >= 50 {
            ut::success_subtle()
        } else if clamped >= 20 {
            ut::warning_subtle()
        } else {
            ut::danger_subtle()
        }
    };
    let text_color = move || {
        if flagship {
            ut::ag_ultra()
        } else if clamped >= 50 {
            ut::success()
        } else if clamped >= 20 {
            ut::warning()
        } else {
            theme().destructive
        }
    };
    let icon_color = text_color;

    view()
        .w_full()
        .h(px(22.0))
        .rounded(px(5.0))
        .bg(move || theme().sidebar)
        .border_1()
        .border_color(move || theme().border)
        .overflow_hidden()
        .relative()
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .bottom(px(0.0))
                .left(px(0.0))
                .w(relative(clamped as f32 / 100.0))
                .bg(fill_color),
        )
        .child(
            view()
                .w_full()
                .h_full()
                .px(px(7.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .child(leading_icon.map(|ic| icons::icon(ic, 11.5, icon_color)))
                        .child(
                            text(if busy { refreshing_label.to_owned() } else { label.to_owned() })
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(11.0))
                                .line_height(ui::safe_line_height(11.0))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(move || theme().foreground)
                                .number_of_lines(1),
                        ),
                )
                .child(
                    (!reset.is_empty()).then(|| {
                        view()
                            .flex_row()
                            .flex_shrink_0()
                            .items_center()
                            .gap(px(3.0))
                            .child(icons::icon(icons::CLOCK_SVG, 10.0, text_color))
                            .child(
                                text(reset.to_owned())
                                    .text_size(px(10.5))
                                    .line_height(ui::safe_line_height(10.5))
                                    .text_color(text_color)
                                    .number_of_lines(1),
                            )
                    }),
                )
                .child(
                    text(format!("{clamped}%"))
                        .flex_shrink_0()
                        .text_size(px(11.0))
                        .line_height(ui::safe_line_height(11.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(text_color),
                ),
        )
}

fn client_switch_pill(
    icon_markup: &'static str,
    label: &'static str,
    active: bool,
    accent: fn() -> nsh_core::element::AdaptiveColor,
    subtle: fn() -> nsh_core::element::AdaptiveColor,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .selected(move || active)
        .on_press(on_press)
        .h(px(25.0))
        .px(px(7.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(3.0))
        .rounded(px(6.0))
        .cursor(Cursor::Pointer)
        .transition()
        .duration(150.0)
        .ease_out()
        .bg(move || if active { subtle() } else { theme().card })
        .border_1()
        .border_color(move || if active { accent() } else { theme().border })
        .hover(move |s| {
            s.bg(move || {
                if active {
                    subtle()
                } else {
                    ut::btn_secondary_hover()
                }
            })
        })
        .active(|s| s.scale(0.95))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(icons::icon(icon_markup, 10.5, move || {
            if active {
                accent()
            } else {
                theme().secondary
            }
        }))
        .child(
            text(label)
                .text_size(px(10.5))
                .line_height(ui::safe_line_height(10.5))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || {
                    if active {
                        accent()
                    } else {
                        theme().foreground
                    }
                }),
        )
}

// ---------------------------------------------------------------------------
// Sessions Tab
// ---------------------------------------------------------------------------

fn sessions_section(app: AppStore) -> View {
    let filter_items = vec![
        (AntigravitySessionFilter::All, None, app.raw("全部", "All"), false),
        (
            AntigravitySessionFilter::Cli,
            Some(icons::TERMINAL_SVG),
            app.raw("终端 CLI", "Terminal CLI"),
            false,
        ),
        (
            AntigravitySessionFilter::App,
            Some(icons::CODE_SVG),
            app.raw("桌面应用 App", "Desktop App"),
            false,
        ),
    ];

    let total_sig = computed(move || app.ag_sessions.with(|v| v.len()));

    view()
        .w_full()
        .min_w(px(0.0))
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
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(ui::segmented_tabs_icons(
                            "ag-sess-filter",
                            filter_items,
                            move || app.ag_session_filter.get(),
                            move |f| app.ag_session_filter.set(f),
                        ))
                        .child(
                            ui::app_search_input(
                                None,
                                32.0,
                                move || app.ag_session_search.get(),
                                move || app.raw("搜索会话标题或目录…", "Search sessions…").to_string(),
                                move |v| app.ag_session_search.set(v.to_owned()),
                                move || app.ag_session_search.set(String::new()),
                                None,
                            )
                            .w(px(280.0)),
                        )
                        .child(ui::app_button_icon_loading(
                            icons::REFRESH_SVG,
                            move || {
                                if app.ag_sessions_loading.get() {
                                    app.raw("刷新中…", "Refreshing…")
                                } else {
                                    app.raw("刷新", "Refresh")
                                }
                            },
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || app.ag_sessions_loading.get(),
                            move || app.load_antigravity_sessions(),
                        ))
                        .child(ui::app_button_icon(
                            icons::TRASH_SVG,
                            move || app.raw("清理旧会话", "Clean Old"),
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            move || {
                                let cutoff = chrono::Utc::now().timestamp_millis() - 30 * 86_400 * 1000;
                                let stale: Vec<aitoolplus_core::session::SessionMeta> = app
                                    .ag_sessions
                                    .get_untracked()
                                    .into_iter()
                                    .filter(|s| s.last_active_at.is_some_and(|t| t > 0 && t < cutoff))
                                    .map(Into::into)
                                    .collect();
                                if stale.is_empty() {
                                    app.show_toast(
                                        app.raw("暂无超过 30 天的旧会话", "No sessions older than 30 days"),
                                        false,
                                    );
                                    return;
                                }
                                let count = stale.len();
                                app.confirm_modal.set(Some(ConfirmModal {
                                    title: app.raw("清理旧会话", "Clean Old Sessions"),
                                    message: app.raw(
                                        &format!("确定清理超过 30 天的 {count} 个旧会话吗？"),
                                        &format!("Delete {count} sessions older than 30 days?"),
                                    ),
                                    action: ConfirmAction::CleanupAntigravitySessions(stale),
                                }));
                            },
                        )),
                )
                .child(ui::badge(
                    move || {
                        let n = total_sig.get();
                        app.raw(&format!("总计: {n}"), &format!("Total: {n}"))
                    },
                    BadgeTone::Neutral,
                )),
        )
        .child(dynamic(move || {
            let loading = app.ag_sessions_loading.get();
            let filter = app.ag_session_filter.get();
            let q = app.ag_session_search.get().trim().to_lowercase();
            let filtered: Vec<AntigravitySessionMeta> = app
                .ag_sessions
                .get()
                .into_iter()
                .filter(|s| {
                    let match_src = match filter {
                        AntigravitySessionFilter::All => true,
                        AntigravitySessionFilter::Cli => s.source == "cli",
                        AntigravitySessionFilter::App => s.source == "app",
                    };
                    if !match_src {
                        return false;
                    }
                    if q.is_empty() {
                        return true;
                    }
                    s.title.to_lowercase().contains(&q)
                        || s.preview.to_lowercase().contains(&q)
                        || s.session_id.to_lowercase().contains(&q)
                        || s.project_dir.as_deref().unwrap_or("").to_lowercase().contains(&q)
                })
                .collect();

            if loading && filtered.is_empty() {
                return untracked(|| {
                    ui::empty_state_loading(
                        move || app.raw("正在扫描会话…", "Scanning sessions…"),
                        move || app.raw("读取 CLI 与 App 会话目录中", "Scanning CLI and App session dirs"),
                    )
                });
            }
            if filtered.is_empty() {
                return untracked(|| {
                    ui::empty_state(
                        icons::FILE_TEXT_SVG,
                        move || app.raw("暂无 Antigravity 会话", "No Antigravity sessions"),
                        move || app.raw("未找到符合筛选条件的会话记录", "No matching session records found"),
                    )
                });
            }
            let count = filtered.len();
            let list_data = std::rc::Rc::new(filtered);
            let list_data_k = std::rc::Rc::clone(&list_data);

            untracked(|| {
                view()
                    .w_full()
                    .p(px(12.0))
                    .rounded(px(12.0))
                    .bg(move || theme().sidebar)
                    .border_1()
                    .border_color(move || theme().border)
                    .child(
                        list(count, move |at| {
                            let Some(s) = list_data.get(at.index()).cloned() else {
                                return view();
                            };
                            let meta_for_open: aitoolplus_core::session::SessionMeta = s.clone().into();
                            let meta_for_del = meta_for_open.clone();
                            let is_cli = s.source == "cli";
                            let title = if s.title.trim().is_empty() {
                                s.session_id.clone()
                            } else {
                                s.title.clone()
                            };
                            let short_hash: String = s.session_id.chars().take(8).collect();
                            let date_str = s
                                .last_active_at
                                .and_then(chrono::DateTime::from_timestamp_millis)
                                .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string())
                                .unwrap_or_else(|| "—".into());
                            let dir_str = s.project_dir.clone().unwrap_or_default();
                            let resume_cmd = meta_for_open.resume_command.clone();

                            view().w_full().pb(px(8.0)).child(
                                ui::interactive_card()
                                    .on_press(move || app.open_session_detail(None, meta_for_open.clone()))
                                    .w_full()
                                    .p(px(12.0))
                                    .rounded(px(10.0))
                                    .bg(move || theme().card)
                                    .border_1()
                                    .border_color(move || theme().border)
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.0))
                                    .child(
                                        view()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .gap(px(5.0))
                                            .child(
                                                view()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .child(ui::badge(
                                                        if is_cli { "CLI" } else { "App" },
                                                        if is_cli { BadgeTone::Accent } else { BadgeTone::Neutral },
                                                    ))
                                                    .child(
                                                        text(title.clone())
                                                            .flex_1()
                                                            .min_w(px(0.0))
                                                            .text_size(px(13.0))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(move || theme().foreground)
                                                            .number_of_lines(1),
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
                                                            .gap(px(4.0))
                                                            .child(icons::icon(icons::CLOCK_SVG, 11.0, || theme().muted_foreground))
                                                            .child(
                                                                text(date_str)
                                                                    .text_size(px(11.0))
                                                                    .text_color(move || theme().muted_foreground),
                                                            ),
                                                    )
                                                    .child(
                                                        text(format!("#{short_hash}"))
                                                            .text_size(px(11.0))
                                                            .text_color(move || theme().muted_foreground),
                                                    )
                                                    .child((!dir_str.is_empty()).then(|| {
                                                        view()
                                                            .flex_row()
                                                            .items_center()
                                                            .gap(px(4.0))
                                                            .child(icons::icon(icons::FOLDER_SVG, 11.0, || theme().muted_foreground))
                                                            .child(
                                                                text(dir_str)
                                                                    .text_size(px(11.0))
                                                                    .text_color(move || theme().secondary)
                                                                    .number_of_lines(1),
                                                            )
                                                    })),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .flex_row()
                                            .flex_shrink_0()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(resume_cmd.map(|cmd| {
                                                ui::app_button_icon(
                                                    icons::TERMINAL_SVG,
                                                    move || app.raw("恢复命令", "Resume"),
                                                    ButtonVariant::Secondary,
                                                    ButtonSize::Sm,
                                                    move || {
                                                        let c = cmd.clone();
                                                        app.spawn_app(async move {
                                                            let _ = nsh_core::prelude::set_clipboard_text(c).await;
                                                        });
                                                        app.show_toast(
                                                            app.raw("已复制恢复命令", "Resume command copied"),
                                                            false,
                                                        );
                                                    },
                                                )
                                            }))
                                            .child(ui::app_button_icon(
                                                icons::TRASH_SVG,
                                                move || app.raw("删除", "Delete"),
                                                ButtonVariant::Danger,
                                                ButtonSize::Sm,
                                                move || {
                                                    app.confirm_modal.set(Some(ConfirmModal {
                                                        title: app.raw("删除会话", "Delete Session"),
                                                        message: app.raw(
                                                            &format!("确定删除会话「{title}」吗？"),
                                                            &format!("Delete session \"{title}\"?"),
                                                        ),
                                                        action: ConfirmAction::DeleteSession(meta_for_del.clone()),
                                                    }));
                                                },
                                            )),
                                    ),
                            )
                        })
                        .key_at(move |i| {
                            list_data_k
                                .get(i)
                                .map(|s| format!("{}:{}", s.source, s.session_id))
                        })
                        .estimated_item_size(px(80.0))
                        .viewport(nsh_core::ListViewport::Parent)
                        .w_full(),
                    )
            })
        }))
}

// ---------------------------------------------------------------------------
// Modals Overlay
// ---------------------------------------------------------------------------

pub fn antigravity_modals_overlay(app: AppStore) -> View {
    view()
        .child(add_account_modal(app))
        .child(details_modal(app))
        .child(device_modal(app))
        .child(label_modal(app))
}

fn add_account_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.ag_add_dialog.with(Option::is_some),
        move || {
            let tab_sig = computed(move || {
                app.ag_add_dialog
                    .with(|d| d.as_ref().map(|x| x.tab).unwrap_or_default())
            });

            let subbar = ui::segmented_tabs_full(
                "ag-add",
                vec![
                    (AntigravityAddTab::OAuth, app.raw("OAuth 授权", "OAuth")),
                    (AntigravityAddTab::Token, SharedString::from("Refresh Token")),
                    (AntigravityAddTab::Import, app.raw("从数据库导入", "Import DB")),
                ],
                move || tab_sig.get(),
                move |tab| {
                    if tab != AntigravityAddTab::OAuth {
                        app.cancel_antigravity_oauth();
                    }
                    app.ag_add_dialog.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.tab = tab;
                            x.error = None;
                        }
                    });
                },
            );

            let close_all = move || {
                app.cancel_antigravity_oauth();
                app.ag_add_dialog.set(None);
            };

            let footer = view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(ui::app_button(
                    move || app.raw("取消", "Cancel"),
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    close_all,
                ))
                .child(when(
                    move || tab_sig.get() == AntigravityAddTab::Token,
                    move || {
                        ui::app_button_loading(
                            move || {
                                if app.ag_add_dialog.with(|d| d.as_ref().is_some_and(|x| x.busy)) {
                                    app.raw("添加中…", "Adding…")
                                } else {
                                    app.raw("添加", "Add")
                                }
                            },
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || app.ag_add_dialog.with(|d| d.as_ref().is_some_and(|x| x.busy)),
                            move || app.add_antigravity_by_token(),
                        )
                    },
                ));

            ui::modal_dialog_with_subbar(
                "ag-add-dialog",
                move || app.raw("添加 Antigravity 账号", "Add Antigravity Account"),
                520.0,
                400.0,
                close_all,
                subbar,
                dynamic(move || {
                    let tab = tab_sig.get();
                    untracked(|| match tab {
                        AntigravityAddTab::OAuth => add_oauth_tab(app),
                        AntigravityAddTab::Token => add_token_tab(app),
                        AntigravityAddTab::Import => add_import_tab(app),
                    })
                }),
                footer,
            )
        },
    )
}

fn add_oauth_tab(app: AppStore) -> View {
    let url_sig = computed(move || {
        app.ag_add_dialog
            .with(|d| d.as_ref().and_then(|x| x.oauth_url.clone()))
    });
    let status_sig = computed(move || {
        app.ag_add_dialog
            .with(|d| d.as_ref().and_then(|x| x.oauth_status.clone()))
    });
    let err_sig = computed(move || {
        app.ag_add_dialog
            .with(|d| d.as_ref().and_then(|x| x.error.clone()))
    });

    view()
        .w_full()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(move || theme().sidebar)
                .border_1()
                .border_color(move || theme().border)
                .gap(px(10.0))
                .child(
                    text(move || {
                        app.raw(
                            "通过本地回调端口启动 Google OAuth 授权，在浏览器完成登录后会自动添加账号。",
                            "Starts a local loopback callback for Google OAuth. Once signed in, the account is added automatically.",
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().secondary),
                )
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(8.0))
                        .child(ui::app_button_icon(
                            icons::EXTERNAL_LINK_SVG,
                            move || app.raw("打开浏览器授权", "Authorize in Browser"),
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            move || app.start_antigravity_oauth(),
                        ))
                        .child(when(
                            move || url_sig.get().is_some(),
                            move || {
                                ui::app_button_icon(
                                    icons::COPY_SVG,
                                    move || app.raw("复制授权链接", "Copy URL"),
                                    ButtonVariant::Secondary,
                                    ButtonSize::Md,
                                    move || {
                                        if let Some(u) = url_sig.get() {
                                            app.spawn_app(async move {
                                                let _ = nsh_core::prelude::set_clipboard_text(u).await;
                                            });
                                            app.show_toast(app.raw("已复制授权链接", "Auth URL copied"), false);
                                        }
                                    },
                                )
                            },
                        )),
                )
                .child(when(
                    move || status_sig.get().is_some(),
                    move || {
                        text(move || status_sig.get().unwrap_or_default())
                            .text_size(px(11.5))
                            .text_color(ut::success)
                    },
                )),
        )
        .child(ui::field_group(
            move || app.raw("手动粘贴回调链接或授权码（备用）", "Paste Callback URL or Auth Code (Fallback)"),
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    ui::app_input(
                        move || {
                            app.ag_add_dialog
                                .with(|d| d.as_ref().map(|x| x.oauth_manual_input.clone()).unwrap_or_default())
                        },
                        "http://127.0.0.1:.../callback?code=...",
                        move |v| {
                            app.ag_add_dialog.update(|d| {
                                if let Some(x) = d.as_mut() {
                                    x.oauth_manual_input = v.to_owned();
                                }
                            });
                        },
                    )
                    .on_submit(move |_: &str| app.submit_antigravity_oauth_manual())
                    .flex_1()
                    .min_w(px(0.0)),
                )
                .child(ui::app_button(
                    move || app.raw("提交", "Submit"),
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || app.submit_antigravity_oauth_manual(),
                )),
        ))
        .child(when(
            move || err_sig.get().is_some(),
            move || {
                text(move || err_sig.get().unwrap_or_default())
                    .text_size(px(11.5))
                    .text_color(move || theme().destructive)
            },
        ))
}

fn add_token_tab(app: AppStore) -> View {
    view()
        .w_full()
        .gap(px(12.0))
        .child(ui::field_group(
            move || app.raw("Refresh Token（支持粘贴多个批量导入）", "Refresh Token(s) (batch supported)"),
            ui::app_textarea(
                move || {
                    app.ag_add_dialog
                        .with(|d| d.as_ref().map(|x| x.refresh_token.clone()).unwrap_or_default())
                },
                "1//0g...",
                110.0,
                move |v| {
                    app.ag_add_dialog.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.refresh_token = v.to_owned();
                        }
                    });
                },
            )
            .test_id("ag-token-input"),
        ))
        .child(ui::field_group(
            move || app.raw("备注名称（单个添加时生效，可选）", "Custom Label (Optional, single token)"),
            ui::app_input(
                move || {
                    app.ag_add_dialog
                        .with(|d| d.as_ref().map(|x| x.label.clone()).unwrap_or_default())
                },
                move || app.raw("例如：主力 Pro 账号", "e.g. Primary Pro").to_string(),
                move |v| {
                    app.ag_add_dialog.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.label = v.to_owned();
                        }
                    });
                },
            ),
        ))
        .child(when(
            move || app.ag_add_dialog.with(|d| d.as_ref().is_some_and(|x| x.error.is_some())),
            move || {
                text(move || {
                    app.ag_add_dialog
                        .with(|d| d.as_ref().and_then(|x| x.error.clone()).unwrap_or_default())
                })
                .text_size(px(12.0))
                .text_color(move || theme().destructive)
            },
        ))
}

fn import_row(
    app: AppStore,
    title: SharedString,
    desc: SharedString,
    btn_label: SharedString,
    action_key: &'static str,
    on_press: impl Fn() + 'static,
) -> View {
    view()
        .w_full()
        .p(px(12.0))
        .rounded(px(8.0))
        .bg(move || theme().sidebar)
        .border_1()
        .border_color(move || theme().border)
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(3.0))
                .child(
                    text(title)
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    text(desc)
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            ui::app_button_loading(
                move || {
                    if app.ag_import_busy.get() == Some(action_key) {
                        app.raw("导入中…", "Importing…")
                    } else {
                        btn_label.clone()
                    }
                },
                ButtonVariant::Secondary,
                ButtonSize::Sm,
                move || app.ag_import_busy.get() == Some(action_key),
                on_press,
            )
            .disabled(move || app.ag_import_busy.with(Option::is_some)),
        )
}

fn add_import_tab(app: AppStore) -> View {
    view()
        .w_full()
        .gap(px(10.0))
        .child(import_row(
            app,
            app.raw("Antigravity Manager", "Antigravity Manager"),
            app.raw("从 ~/.antigravity_tools 迁移已保存账号", "Import accounts from ~/.antigravity_tools"),
            app.raw("导入 Manager", "Import Manager"),
            "manager",
            move || app.import_antigravity_manager(),
        ))
        .child(import_row(
            app,
            app.raw("扫描全部本地来源", "Scan All Local Sources"),
            app.raw("自动扫描 IDE 数据库、系统钥匙串及 CLI 目录", "Scan IDE DBs, OS keyring, and CLI directories"),
            app.raw("一键扫描", "Scan Local"),
            "local",
            move || app.import_antigravity_all_local(),
        ))
        .child(import_row(
            app,
            app.raw("V1 旧版备份", "V1 Legacy Backup"),
            app.raw("从 ~/.antigravity-agent 或 ~/.antigravity 恢复账号", "Restore accounts from legacy backup directory"),
            app.raw("导入旧版", "Import V1"),
            "v1",
            move || app.import_antigravity_v1_backup(),
        ))
}

fn details_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.ag_details_account.with(Option::is_some),
        move || {
            let acc_opt = app.ag_details_account.get_untracked();
            let mask_email = app.with_settings(|s| s.antigravity_mask_email);
            let store_snap = app.ag_store.get_untracked();
            let title = acc_opt
                .as_ref()
                .map(|a| {
                    if mask_email {
                        mask_email_str(&a.email)
                    } else {
                        a.email.clone()
                    }
                })
                .unwrap_or_default();

            let body = if let Some(acc) = acc_opt {
                let is_agy = store_snap
                    .as_ref()
                    .is_some_and(|s| s.current_agy_account_id.as_deref() == Some(acc.id.as_str()));
                let is_ide = store_snap
                    .as_ref()
                    .is_some_and(|s| s.current_ide_account_id.as_deref() == Some(acc.id.as_str()));
                let is_classic = store_snap
                    .as_ref()
                    .is_some_and(|s| s.current_classic_account_id.as_deref() == Some(acc.id.as_str()));

                let is_zh = crate::i18n::is_zh(app.language());
                let refreshing_txt = if is_zh { "刷新中…" } else { "Refreshing…" };
                let mut header = view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .child(solid_tier_badge(acc.get_effective_tier()));
                for cb in capability_badges(&acc) {
                    header = header.child(cb);
                }
                header = header
                    .child(is_classic.then(|| active_client_badge("APP", ut::ag_app_subtle, ut::ag_app)))
                    .child(is_ide.then(|| active_client_badge("IDE", ut::ag_ide_subtle, ut::ag_ide)))
                    .child(is_agy.then(|| active_client_badge("CLI", ut::ag_cli_subtle, ut::ag_cli)))
                    .child(acc.project_id.map(|p| {
                        ui::badge(
                            app.raw(&format!("项目: {p}"), &format!("Project: {p}")),
                            BadgeTone::Neutral,
                        )
                    }));

                let mut col = view().w_full().gap(px(12.0)).child(header);
                if let Some(q) = acc.quota {
                    if q.is_forbidden {
                        let raw_reason = q
                            .forbidden_reason
                            .clone()
                            .unwrap_or_else(|| "API 403 Forbidden".into());
                        let appeal_url = extract_appeal_url(&raw_reason);
                        col = col.child(
                            view()
                                .w_full()
                                .p(px(10.0))
                                .rounded(px(8.0))
                                .bg(ut::danger_subtle)
                                .border_1()
                                .border_color(move || theme().border)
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
                                            text(move || app.raw("配额接口受限 (HTTP 403 Forbidden)", "Quota API Forbidden (HTTP 403)"))
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::NORMAL)
                                                .text_color(move || theme().destructive),
                                        )
                                        .child(
                                            text(raw_reason)
                                                .text_size(px(11.0))
                                                .text_color(move || theme().destructive),
                                        ),
                                )
                                .child(appeal_url.map(|url| {
                                    ui::app_button_icon(
                                        icons::EXTERNAL_LINK_SVG,
                                        move || app.raw("前往申诉", "Appeal"),
                                        ButtonVariant::Danger,
                                        ButtonSize::Sm,
                                        move || {
                                            let _ = nsh_core::prelude::open_url(&url);
                                        },
                                    )
                                })),
                        );
                    }

                    if !q.models.is_empty() {
                        let cards: Vec<View> = q
                            .models
                            .into_iter()
                            .map(|m| {
                                let p = m.percentage.clamp(0, 100);
                                let cd = format_reset_countdown(&m.reset_time, is_zh);
                                view()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .p(px(10.0))
                                    .gap(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(move || theme().card)
                                    .border_1()
                                    .border_color(move || theme().border)
                                    .child(
                                        view()
                                            .w_full()
                                            .min_w(px(0.0))
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(6.0))
                                            .child(
                                                view()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(5.0))
                                                    .child(
                                                        text(m.display_name.unwrap_or(m.name))
                                                            .flex_1()
                                                            .min_w(px(0.0))
                                                            .text_size(px(12.0))
                                                            .font_weight(FontWeight::NORMAL)
                                                            .text_color(move || theme().foreground)
                                                            .number_of_lines(1),
                                                    )
                                                    .child(m.supports_thinking.then(|| {
                                                        ui::badge(move || app.raw("思考模型", "Thinking"), BadgeTone::Accent)
                                                    })),
                                            )
                                            .child(
                                                text(format!("{p}%"))
                                                    .flex_shrink_0()
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(move || {
                                                        if p >= 50 {
                                                            ut::success()
                                                        } else if p >= 20 {
                                                            ut::warning()
                                                        } else {
                                                            theme().destructive
                                                        }
                                                    }),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .w_full()
                                            .h(px(5.0))
                                            .rounded(px(2.5))
                                            .bg(ut::row_hover)
                                            .overflow_hidden()
                                            .child(
                                                view()
                                                    .h(px(5.0))
                                                    .w(relative(p as f32 / 100.0))
                                                    .bg(move || {
                                                        if p >= 50 {
                                                            ut::success()
                                                        } else if p >= 20 {
                                                            ut::warning()
                                                        } else {
                                                            theme().destructive
                                                        }
                                                    }),
                                            ),
                                    )
                                    .child(
                                        text(if cd.is_empty() {
                                            app.raw("重置：—", "Reset: —").to_string()
                                        } else {
                                            app.raw(&format!("重置：{cd}"), &format!("Reset: {cd}")).to_string()
                                        })
                                        .text_size(px(10.5))
                                        .text_color(move || theme().muted_foreground)
                                        .number_of_lines(1),
                                    )
                            })
                            .collect();
                        if cards.len() == 1 {
                            if let Some(only) = cards.into_iter().next() {
                                col = col.child(only);
                            }
                        } else {
                            col = col.child(ui::grid_2col(cards));
                        }
                    }

                    if !q.disabled_models.is_empty() {
                        let mut chips = view().w_full().flex_row().flex_wrap().gap(px(5.0));
                        for dm in q.disabled_models {
                            chips = chips.child(ui::badge(dm, BadgeTone::Danger));
                        }
                        col = col.child(
                            view()
                                .w_full()
                                .p(px(10.0))
                                .gap(px(6.0))
                                .rounded(px(8.0))
                                .bg(move || theme().sidebar)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(
                                    text(move || app.raw("已禁用模型", "Disabled Models"))
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(move || theme().foreground),
                                )
                                .child(chips),
                        );
                    }

                    if !q.quota_groups.is_empty() {
                        let mut groups = view().w_full().gap(px(6.0));
                        for g in q.quota_groups {
                            if g.display_name.to_lowercase().contains("hydrogen") {
                                continue;
                            }
                            let gp = (g.remaining_fraction * 100.0).round() as i32;
                            let mut disp = g.display_name.clone();
                            if is_zh {
                                disp = disp
                                    .replace("Weekly", "周配额")
                                    .replace("weekly", "周配额")
                                    .replace("5h", "5小时");
                            }
                            let win_norm = g.window.trim().to_lowercase();
                            let group_label = if win_norm.is_empty()
                                || g.display_name.to_lowercase().contains(&win_norm)
                            {
                                disp
                            } else {
                                let win_disp = match win_norm.as_str() {
                                    "weekly" if is_zh => "周配额",
                                    "5h" if is_zh => "5小时",
                                    _ => g.window.as_str(),
                                };
                                format!("{disp} ({win_disp})")
                            };
                            groups = groups.child(tinted_quota_bar(
                                None,
                                &group_label,
                                gp,
                                &format_reset_countdown(&g.reset_time, is_zh),
                                false,
                                refreshing_txt,
                                g.display_name.to_lowercase().contains("neon")
                                    || g.display_name.to_lowercase().contains("argon"),
                            ));
                        }
                        col = col.child(
                            view()
                                .w_full()
                                .p(px(10.0))
                                .gap(px(6.0))
                                .rounded(px(8.0))
                                .bg(move || theme().sidebar)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(
                                    text(move || app.raw("配额窗口分组", "Quota Group Windows"))
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(move || theme().foreground),
                                )
                                .child(groups),
                        );
                    }
                }
                col
            } else {
                view()
            };

            ui::modal_dialog(
                "ag-details-dialog",
                title,
                680.0,
                560.0,
                move || app.ag_details_account.set(None),
                body,
                ui::app_button(
                    move || app.raw("关闭", "Close"),
                    ButtonVariant::Secondary,
                    ButtonSize::Md,
                    move || app.ag_details_account.set(None),
                ),
            )
        },
    )
}

fn device_field_row(
    app: AppStore,
    label: &'static str,
    get_val: impl Fn() -> String + Copy + 'static,
) -> View {
    view()
        .w_full()
        .gap(px(4.0))
        .child(
            text(label)
                .text_size(px(11.5))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || theme().secondary),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(32.0))
                        .px(px(10.0))
                        .flex_row()
                        .items_center()
                        .rounded(px(7.0))
                        .bg(move || theme().sidebar)
                        .border_1()
                        .border_color(move || theme().border)
                        .child(
                            text(get_val)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(11.5))
                                .text_color(move || theme().foreground)
                                .number_of_lines(1),
                        ),
                )
                .child(icon_box_btn(icons::COPY_SVG, app.raw("复制字段", "Copy field"), false, move || {
                    let v = get_val();
                    app.spawn_app(async move {
                        let _ = nsh_core::prelude::set_clipboard_text(v).await;
                    });
                    app.show_toast(app.raw("已复制", "Copied"), false);
                })),
        )
}

fn device_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.ag_device_modal.with(Option::is_some),
        move || {
            let email = app
                .ag_device_modal
                .with_untracked(|d| d.as_ref().map(|(a, _)| a.email.clone()).unwrap_or_default());
            let title = app.raw(&format!("设备指纹 - {email}"), &format!("Device Fingerprint - {email}"));

            let fields = view()
                .w_full()
                .gap(px(10.0))
                .child(device_field_row(app, "machine_id", move || {
                    app.ag_device_modal
                        .with(|d| d.as_ref().map(|(_, p)| p.machine_id.clone()).unwrap_or_default())
                }))
                .child(device_field_row(app, "mac_machine_id", move || {
                    app.ag_device_modal
                        .with(|d| d.as_ref().map(|(_, p)| p.mac_machine_id.clone()).unwrap_or_default())
                }))
                .child(device_field_row(app, "dev_device_id", move || {
                    app.ag_device_modal
                        .with(|d| d.as_ref().map(|(_, p)| p.dev_device_id.clone()).unwrap_or_default())
                }))
                .child(device_field_row(app, "sqm_id", move || {
                    app.ag_device_modal
                        .with(|d| d.as_ref().map(|(_, p)| p.sqm_id.clone()).unwrap_or_default())
                }));

            ui::modal_dialog(
                "ag-device-dialog",
                title,
                540.0,
                460.0,
                move || app.ag_device_modal.set(None),
                fields,
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(ui::app_button_icon(
                                icons::WAND_SVG,
                                move || app.raw("随机生成", "Generate New"),
                                ButtonVariant::Secondary,
                                ButtonSize::Md,
                                move || {
                                    app.ag_device_modal.update(|d| {
                                        if let Some((_, p)) = d.as_mut() {
                                            *p = DeviceProfile::generate_random();
                                        }
                                    });
                                },
                            ))
                            .child(ui::app_button_icon(
                                icons::COPY_SVG,
                                move || app.raw("复制全部", "Copy All"),
                                ButtonVariant::Secondary,
                                ButtonSize::Md,
                                move || {
                                    let txt = app.ag_device_modal.with_untracked(|d| {
                                        d.as_ref()
                                            .map(|(_, p)| serde_json::to_string_pretty(p).unwrap_or_default())
                                            .unwrap_or_default()
                                    });
                                    app.spawn_app(async move {
                                        let _ = nsh_core::prelude::set_clipboard_text(txt).await;
                                    });
                                    app.show_toast(app.raw("已复制全部指纹 JSON", "Copied profile JSON"), false);
                                },
                            )),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(ui::app_button(
                                move || app.raw("取消", "Cancel"),
                                ButtonVariant::Secondary,
                                ButtonSize::Md,
                                move || app.ag_device_modal.set(None),
                            ))
                            .child(ui::app_button(
                                move || app.raw("保存并绑定", "Save & Bind"),
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                                move || {
                                    let Some((acc, profile)) = app.ag_device_modal.get_untracked() else {
                                        return;
                                    };
                                    app.ag_device_modal.set(None);
                                    let paths = app.paths();
                                    let store_sig = app.ag_store;
                                    app.spawn_app(async move {
                                        let res = blocking(move || {
                                            let mut st = antigravity::load_store(&paths.app_data);
                                            let _ = antigravity::update_account_device_profile(
                                                &paths.app_data,
                                                &mut st,
                                                &acc.id,
                                                profile,
                                            );
                                            st
                                        })
                                        .await;
                                        if let Ok(st) = res {
                                            store_sig.set(Some(st));
                                            app.show_toast(app.raw("设备指纹已保存", "Device profile saved"), false);
                                        }
                                    });
                                },
                            )),
                    ),
            )
        },
    )
}

fn label_modal(app: AppStore) -> impl IntoElement {
    when(
        move || app.ag_label_modal.with(Option::is_some),
        move || {
            ui::modal_dialog(
                "ag-label-dialog",
                move || app.raw("编辑备注", "Edit Label"),
                440.0,
                280.0,
                move || app.ag_label_modal.set(None),
                view()
                    .w_full()
                    .gap(px(10.0))
                    .child(
                        text(move || {
                            app.raw(
                                "为当前账号设置简短易识别的备注标签，留空则清除。",
                                "Assign a short label to identify this account. Leave blank to clear.",
                            )
                        })
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                    )
                    .child(ui::field_group(
                        move || app.raw("账号备注", "Account Label"),
                        ui::app_input(
                            move || app.ag_label_modal.with(|l| l.as_ref().map(|(_, s)| s.clone()).unwrap_or_default()),
                            move || app.raw("留空清除备注", "Leave blank to clear").to_string(),
                            move |v| app.ag_label_modal.update(|l| { if let Some((_, s)) = l.as_mut() { *s = v.to_owned(); } }),
                        )
                        .on_submit(move |_: &str| app.save_antigravity_label()),
                    )),
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(ui::app_button(
                        move || app.raw("清除备注", "Clear Label"),
                        ButtonVariant::Danger,
                        ButtonSize::Md,
                        move || {
                            app.ag_label_modal.update(|l| {
                                if let Some((_, s)) = l.as_mut() {
                                    s.clear();
                                }
                            });
                            app.save_antigravity_label();
                        },
                    ))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(ui::app_button(
                                move || app.raw("取消", "Cancel"),
                                ButtonVariant::Secondary,
                                ButtonSize::Md,
                                move || app.ag_label_modal.set(None),
                            ))
                            .child(ui::app_button(
                                move || app.raw("保存", "Save"),
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                                move || app.save_antigravity_label(),
                            )),
                    ),
            )
        },
    )
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn matches_tier_filter(acc: &AntigravityAccount, filter: AntigravityTierFilter) -> bool {
    let tier = acc.get_effective_tier().to_uppercase();
    match filter {
        AntigravityTierFilter::All => true,
        AntigravityTierFilter::Pro => tier.contains("PRO") || tier.contains("ENTERPRISE"),
        AntigravityTierFilter::Plus => tier.contains("PLUS"),
        AntigravityTierFilter::Ultra => tier.contains("ULTRA"),
        AntigravityTierFilter::Free => tier.contains("FREE") || tier.is_empty(),
    }
}

fn extract_family_quotas(
    acc: &AntigravityAccount,
) -> Vec<(&'static str, &'static str, i32, String, i32, String)> {
    let Some(ref q) = acc.quota else {
        return Vec::new();
    };
    let w_group = q.quota_groups.iter().find(|g| {
        let d = g.display_name.to_lowercase();
        g.window == "weekly" && !d.contains("neon") && !d.contains("argon") && !d.contains("hydrogen")
    });
    let w_pct = q
        .window_weekly
        .map(|f| (f * 100.0).round() as i32)
        .or_else(|| w_group.map(|g| (g.remaining_fraction * 100.0).round() as i32));
    let w_rst = w_group
        .map(|g| g.reset_time.clone())
        .unwrap_or_default();

    let g5_group = q.quota_groups.iter().find(|g| {
        let d = g.display_name.to_lowercase();
        g.window == "5h" && (d.contains("gemini") || d.contains("shared"))
    });

    let mut rows = Vec::new();
    let gemini_models: Vec<_> = q
        .models
        .iter()
        .filter(|m| {
            let n = m.name.to_lowercase();
            n.contains("gemini")
                && !n.contains("hydrogen")
                && !n.contains("neon")
                && !n.contains("argon")
        })
        .collect();
    if let Some(min_g) = gemini_models.iter().min_by_key(|m| m.percentage) {
        let p5 = g5_group
            .map(|g| (g.remaining_fraction * 100.0).round() as i32)
            .unwrap_or(min_g.percentage);
        let r5 = g5_group
            .map(|g| g.reset_time.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| min_g.reset_time.clone());
        rows.push((
            icons::GEMINI_SVG,
            "Gemini",
            p5,
            r5,
            w_pct.unwrap_or(min_g.percentage),
            w_rst.clone(),
        ));
    } else if let Some(g5) = g5_group {
        let p5 = (g5.remaining_fraction * 100.0).round() as i32;
        rows.push((
            icons::GEMINI_SVG,
            "Gemini",
            p5,
            g5.reset_time.clone(),
            w_pct.unwrap_or(p5),
            w_rst.clone(),
        ));
    }
    let claude_gpt: Vec<_> = q
        .models
        .iter()
        .filter(|m| {
            let n = m.name.to_lowercase();
            n.contains("claude") || n.contains("gpt") || n.contains("sonnet") || n.contains("opus")
        })
        .collect();
    if let Some(min_c) = claude_gpt.iter().min_by_key(|m| m.percentage) {
        rows.push((
            icons::CLAUDE_SVG,
            "Claude / GPT",
            min_c.percentage,
            min_c.reset_time.clone(),
            w_pct.unwrap_or(min_c.percentage),
            w_rst,
        ));
    }
    rows
}

fn extract_flagship_weekly(acc: &AntigravityAccount) -> Option<(String, i32, String)> {
    let caps = acc.model_capabilities();
    let label = caps.flagship_label?;
    if label.to_lowercase().contains("hydrogen") {
        return None;
    }
    let q = acc.quota.as_ref()?;
    let g = q.quota_groups.iter().find(|grp| {
        let d = grp.display_name.to_lowercase();
        grp.window == "weekly" && (d.contains("neon") || d.contains("argon") || d.contains("flagship"))
    })?;
    Some((
        label,
        (g.remaining_fraction * 100.0).round() as i32,
        g.reset_time.clone(),
    ))
}

fn format_reset_countdown(raw: &str, is_zh: bool) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        let secs = (dt.timestamp() - chrono::Utc::now().timestamp()).max(0);
        if secs == 0 {
            return if is_zh { "已就绪".into() } else { "Ready".into() };
        }
        let days = secs / 86_400;
        let hours = (secs % 86_400) / 3600;
        let mins = (secs % 3600) / 60;
        if days > 0 {
            return format!("{days}d {hours}h");
        }
        if hours > 0 {
            return format!("{hours}h {mins}m");
        }
        return format!("{mins}m");
    }
    trimmed.to_owned()
}

fn extract_both_windows(acc: &AntigravityAccount) -> (i32, String, i32, String) {
    let Some(ref q) = acc.quota else {
        return (0, String::new(), 0, String::new());
    };
    let p5 = q
        .window_5h
        .map(|f| (f * 100.0).round() as i32)
        .or_else(|| q.models.iter().map(|m| m.percentage).min())
        .unwrap_or(0);
    let r5 = q
        .quota_groups
        .iter()
        .find(|g| g.window == "5h")
        .map(|g| g.reset_time.clone())
        .or_else(|| q.models.first().map(|m| m.reset_time.clone()))
        .unwrap_or_default();
    let pw = q
        .window_weekly
        .map(|f| (f * 100.0).round() as i32)
        .unwrap_or(p5);
    let rw = q
        .quota_groups
        .iter()
        .find(|g| g.window == "weekly")
        .map(|g| g.reset_time.clone())
        .unwrap_or_default();
    (p5, r5, pw, rw)
}

fn mask_email_str(email: &str) -> String {
    let Some((local, domain)) = email.split_once('@') else {
        return "***".into();
    };
    let chars: Vec<char> = local.chars().collect();
    if chars.len() <= 3 {
        format!("{}***@{domain}", chars.iter().take(1).collect::<String>())
    } else {
        format!("{}***@{domain}", chars.iter().take(3).collect::<String>())
    }
}
