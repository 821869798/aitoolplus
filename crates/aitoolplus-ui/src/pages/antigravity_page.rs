//! Antigravity account management page: list, add, refresh quotas, switch active credentials.
//!
//! STRICT CONSTRAINT: Zero reverse proxy, zero proxy server, zero proxy pool.
//! Pure client-side account management, quota inspection, and credential switching.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use aitoolplus_core::antigravity::{
    ActiveClientsStatus, AntigravityAccount, AntigravitySessionMeta, AntigravityStore, DeviceProfile,
    OAuthServerSession, build_account_from_refresh_token, count_running_agy_processes,
    detect_active_clients_status, enforce_locked_cli_keyring, exchange_auth_code,
    extract_gemini4_codename, extract_group_g4_codename_with_known, extract_oauth_code,
    extract_tokens_from_text, fetch_project_and_tier_with_raw, fetch_quota, fetch_user_info,
    import_all_local_accounts, import_from_custom_db_path, import_from_v1_backup, load_store,
    open_browser, save_store, scan_antigravity_sessions, switch_account_target,
    sync_store_active_flags, toggle_account_disabled, update_account_device_profile,
    update_account_label,
};
use aitoolplus_core::session::SessionMeta;
use aitoolplus_core::session_search::{self, ContentHit};
use gpui::{Context, IntoElement, SharedString, div, prelude::*, px};
use chrono::{DateTime, NaiveDateTime, Utc};

use crate::components::{
    ButtonVariant, Tooltip, button_l, button_with_icon_l, button_with_icon_loading_l, empty_state_svg,
    error_action_link_button, error_banner, error_strip, error_strip_action,
    icon_button_svg, input_container, parse_generic_error, textarea_container, toggle,
};
use crate::icons::{
    ALERT_SVG, ARROW_RIGHT_LEFT_SVG, CHECK_SVG, CODE_SVG, COPY_SVG, DATABASE_SVG,
    DOWNLOAD_SVG, FINGERPRINT_SVG, GEMINI_SVG, GLOBE_SVG, HISTORY_SVG, INFO_SVG, PLUS_SVG,
    REFRESH_SVG, TAG_SVG, TERMINAL_SVG, TOGGLE_LEFT_SVG, TOGGLE_RIGHT_SVG, TRASH_SVG,
    USER_SVG, WAND_SVG, X_SVG, svg_icon,
};
use crate::text_area::TextArea;
use crate::text_input::TextInput;
use crate::theme::Theme;
use crate::workspace::Workspace;

use super::{
    AntigravityPageTab, AntigravitySessionFilter,
    AntigravityTierFilter, ConfirmAction, ConfirmState, modal_scaffold, modal_scaffold_custom,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AntigravityDialogTab {
    #[default]
    OAuth,
    Token,
    Import,
}

#[derive(Clone)]
pub struct AntigravityDialogState {
    pub active_tab: AntigravityDialogTab,
    pub oauth_url: Option<String>,
    pub redirect_uri: Option<String>,
    pub oauth_url_copied: bool,
    pub manual_code: gpui::Entity<TextInput>,
    pub refresh_token: gpui::Entity<TextArea>,
    pub custom_label: gpui::Entity<TextInput>,
    pub auth_status: Option<String>,
    pub is_authorizing: bool,
    pub error_message: Option<String>,
    pub session: Option<std::sync::Arc<OAuthServerSession>>,
}

fn display_email(email: &str, mask: bool) -> String {
    if mask {
        mask_email(email)
    } else {
        email.to_string()
    }
}

/// Mask an email for privacy (e.g. "unifangg@gmail.com" -> "uni***@gmail.com").
pub fn mask_email(email: &str) -> String {
    if let Some((user, domain)) = email.split_once('@') {
        let visible_len = if user.len() <= 3 { 1 } else { 3 };
        format!("{}***@{}", &user[..visible_len], domain)
    } else if email.len() > 3 {
        format!("{}***", &email[..3])
    } else {
        "***".to_string()
    }
}

/// Render the main Antigravity page.
pub fn render_antigravity_page(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    if let Some(ref open_meta) = ws.ui.antigravity_open_session.clone() {
        let session_meta: aitoolplus_core::session::SessionMeta = open_meta.clone().into();
        return crate::pages::session_detail::render_session_detail(
            aitoolplus_core::tools::ToolId::GeminiCli,
            &session_meta,
            ws,
            cx,
        );
    }

    let t = ws.theme.clone();
    let i = ws.i18n;

    let tab_selector = crate::components::segmented_pill_selector(
        "ag-page-tab",
        vec![
            (
                AntigravityPageTab::Accounts,
                Some(USER_SVG),
                i.t("antigravity.accounts_quota"),
            ),
            (
                AntigravityPageTab::Sessions,
                Some(HISTORY_SVG),
                i.t("antigravity.sessions"),
            ),
        ],
        ws.ui.antigravity_tab,
        &t,
        cx,
        |ws, tab, _, cx| {
            ws.ui.antigravity_tab = tab;
            cx.notify();
        },
    );

    let content = match ws.ui.antigravity_tab {
        AntigravityPageTab::Accounts => render_accounts_tab(ws, cx),
        AntigravityPageTab::Sessions => render_antigravity_sessions_tab(ws, cx),
    };

    div()
        .flex()
        .flex_col()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .flex_shrink_0()
                .child(tab_selector),
        )
        .child(
            div()
                .w_full()
                .flex_1()
                .h_full()
                .min_h(px(0.0))
                .child(content),
        )
        .into_any_element()
}

fn account_matches_tier(acc: &AntigravityAccount, filter: AntigravityTierFilter) -> bool {
    match filter {
        AntigravityTierFilter::All => true,
        AntigravityTierFilter::Pro => {
            let t = acc.get_effective_tier();
            t.eq_ignore_ascii_case("pro") || t.eq_ignore_ascii_case("enterprise")
        }
        AntigravityTierFilter::Plus => acc.get_effective_tier().eq_ignore_ascii_case("plus"),
        AntigravityTierFilter::Ultra => acc.get_effective_tier().eq_ignore_ascii_case("ultra"),
        AntigravityTierFilter::Free => {
            let t = acc.get_effective_tier();
            !t.eq_ignore_ascii_case("pro")
                && !t.eq_ignore_ascii_case("enterprise")
                && !t.eq_ignore_ascii_case("plus")
                && !t.eq_ignore_ascii_case("ultra")
        }
    }
}

pub fn render_accounts_tab(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    // Lazily load store from disk if not loaded yet, and sync active client flags (APP / IDE / CLI)
    if ws.ui.antigravity_store.is_none() {
        let mut store = load_store(&ws.paths.app_data);
        sync_store_active_flags(&ws.paths.home, &mut store);
        ws.ui.antigravity_store = Some(store);
    }

    let store = ws.ui.antigravity_store.clone().unwrap_or_default();
    let active_clients = detect_active_clients_status(&ws.paths.home, &store);
    let accounts = &store.accounts;

    // CC-Switch & Antigravity-Manager Parity: Auto-refresh on page entry if due
    if ws.settings.antigravity_auto_refresh
        && !ws.ui.antigravity_refreshing_all
        && !accounts.is_empty()
        && aitoolplus_core::antigravity::is_auto_refresh_due(
            ws.settings.last_antigravity_refresh_time.as_deref(),
            ws.settings.antigravity_refresh_interval_minutes,
        )
    {
        ws.ui.antigravity_refreshing_all = true;
        let accounts_to_refresh = accounts.clone();
        let app_data = ws.paths.app_data.clone();
        let home_dir = ws.paths.home.clone();
        let weak = cx.entity().downgrade();
        cx.spawn(async move |_this, cx| {
            let updated_accounts = cx.background_spawn(async move {
                let mut s = aitoolplus_core::antigravity::AntigravityStore {
                    accounts: accounts_to_refresh,
                    ..Default::default()
                };
                aitoolplus_core::antigravity::refresh_all_quotas(&mut s);
                s.accounts
            }).await;

            let _ = weak.update(cx, |ws: &mut Workspace, cx| {
                ws.ui.antigravity_refreshing_all = false;
                if let Some(s) = &mut ws.ui.antigravity_store {
                    s.accounts = updated_accounts;
                    sync_store_active_flags(&home_dir, s);
                    let _ = save_store(&app_data, s);
                }
                ws.settings.last_antigravity_refresh_time = Some(chrono::Utc::now().to_rfc3339());
                (ws.callbacks.save_settings)(&ws.settings);
                cx.notify();
            });
        }).detach();
    }

    let add_label = i.t("antigravity.add_account_2");
    let refresh_all_label = i.t("antigravity.refresh_all_quotas");
    let cur_tier_filter = ws.ui.antigravity_tier_filter;

    let query = ws.ui.antigravity_search.read(cx).text().trim().to_lowercase();
    let searched_accounts: Vec<(usize, &AntigravityAccount)> = accounts
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            if query.is_empty() {
                return true;
            }
            a.email.to_lowercase().contains(&query)
                || a.name.as_deref().unwrap_or("").to_lowercase().contains(&query)
                || a.custom_label.as_deref().unwrap_or("").to_lowercase().contains(&query)
        })
        .collect();

    let count_all = searched_accounts.len();
    let count_pro = searched_accounts.iter().filter(|(_, a)| account_matches_tier(a, AntigravityTierFilter::Pro)).count();
    let count_plus = searched_accounts.iter().filter(|(_, a)| account_matches_tier(a, AntigravityTierFilter::Plus)).count();
    let count_ultra = searched_accounts.iter().filter(|(_, a)| account_matches_tier(a, AntigravityTierFilter::Ultra)).count();
    let count_free = searched_accounts.iter().filter(|(_, a)| account_matches_tier(a, AntigravityTierFilter::Free)).count();

    let filtered_accounts: Vec<(usize, &AntigravityAccount)> = searched_accounts
        .into_iter()
        .filter(|(_, a)| account_matches_tier(a, cur_tier_filter))
        .collect();

    let mut section = div()
        .flex()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .flex_wrap()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .flex_wrap()
                        .child(button_with_icon_l(
                            "ag-add-btn",
                            PLUS_SVG,
                            add_label,
                            ButtonVariant::Primary,
                            &t,
                            cx,
                            |ws, _, window, cx| {
                                open_add_account_dialog(ws, window, cx);
                            },
                        ))
                        .child(button_with_icon_loading_l(
                            "ag-refresh-all-btn",
                            REFRESH_SVG,
                            refresh_all_label,
                            ButtonVariant::Secondary,
                            ws.ui.antigravity_refreshing_all,
                            &t,
                            cx,
                            |ws, _, _, cx| {
                                refresh_all_quotas_action(ws, cx);
                            },
                        ))
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .bg(t.sidebar_bg)
                                .text_size(px(12.0))
                                .text_color(t.text_secondary)
                                .child(format!("共 {} 个账号", accounts.len())),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.text_secondary)
                                        .child(i.t("antigravity.mask_emails")),
                                )
                                .child(toggle(
                                    "ag-mask-email",
                                    ws.settings.antigravity_mask_email,
                                    &t,
                                    cx,
                                    |ws, _, _, cx| {
                                        ws.settings.antigravity_mask_email =
                                            !ws.settings.antigravity_mask_email;
                                        (ws.callbacks.save_settings)(&ws.settings);
                                        cx.notify();
                                    },
                                )),
                        )
                        .child({
                            let auto_on = ws.settings.antigravity_auto_refresh;
                            let interval = ws.settings.antigravity_refresh_interval_minutes;
                            let chip_theme = t.clone();
                            div()
                                .id("ag-auto-refresh-chip")
                                .cursor_pointer()
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(8.0))
                                .bg(if auto_on { chip_theme.tab_active_bg } else { chip_theme.sidebar_bg })
                                .border_1()
                                .border_color(if auto_on { chip_theme.card_border_hover } else { chip_theme.card_border })
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .text_size(px(12.0))
                                .text_color(if auto_on { chip_theme.text_primary } else { chip_theme.text_muted })
                                .child(
                                    div()
                                        .w(px(6.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(if auto_on { chip_theme.success } else { chip_theme.text_muted }),
                                )
                                .child(if auto_on {
                                    format!("自动刷新: {}m", interval)
                                } else {
                                    i.t("antigravity.auto_refresh_off").to_string()
                                })
                                .on_click(cx.listener(move |ws, _, _, cx| {
                                    ws.settings.antigravity_auto_refresh = !ws.settings.antigravity_auto_refresh;
                                    (ws.callbacks.save_settings)(&ws.settings);
                                    let msg = if ws.settings.antigravity_auto_refresh {
                                        ws.i18n.raw(
                                            &format!("后台自动刷新已开启，每 {} 分钟自动更新配额", ws.settings.antigravity_refresh_interval_minutes),
                                            &format!("Auto refresh enabled (every {}m)", ws.settings.antigravity_refresh_interval_minutes),
                                        )
                                    } else {
                                        ws.i18n.t("antigravity.auto_refresh_disabled")
                                    };
                                    ws.ui.toast(msg.to_string(), false);
                                    cx.notify();
                                }))
                        })
                        .child({
                            let lock_on = ws.settings.antigravity_lock_cli;
                            let locked_email_display = ws
                                .settings
                                .antigravity_locked_cli_account_id
                                .as_deref()
                                .and_then(|id| accounts.iter().find(|a| a.id == id))
                                .map(|a| display_email(&a.email, ws.settings.antigravity_mask_email));
                            let lock_tip: SharedString = if lock_on {
                                if let Some(target_label) = locked_email_display.as_deref() {
                                    i.raw(
                                        &format!(
                                            "CLI 锁定已开启（锁定账号：{}）。每 10 秒及回到前台时巡检系统凭据，发现旧 agy 会话回写其他账号时自动无感恢复（不杀进程、不发网络请求）。点击某张卡片的 [CLI] 按钮可切换锁定目标。",
                                            target_label
                                        ),
                                        &format!(
                                            "CLI lock enabled ({}). Guards OS Keyring against overwrite by older agy sessions every 10s & on focus without killing processes or making network calls.",
                                            target_label
                                        ),
                                    )
                                    .into()
                                } else {
                                    i.raw(
                                        "CLI 锁定已开启（待选定账号）。点击任意账号卡片的 [CLI] 按钮后将自动锁定该账号，防止后台旧 agy 会话刷新 Token 时覆盖串号（不杀进程、零网络请求）。",
                                        "CLI lock enabled (standby). Click [CLI] on any account card to lock that account against background overwrite by older agy sessions.",
                                    )
                                    .into()
                                }
                            } else {
                                i.raw(
                                    "CLI 锁定已关闭。开启后将保护当前 CLI 账号不被后台旧 agy 会话刷新 Token 时覆盖串号（不杀旧进程、零网络请求）。",
                                    "CLI lock disabled. Enable to prevent background older agy sessions from overwriting the active CLI keyring account.",
                                )
                                .into()
                            };
                            let chip_theme = t.clone();
                            div()
                                .id("ag-cli-lock-chip")
                                .cursor_pointer()
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(8.0))
                                .bg(if lock_on { chip_theme.tab_active_bg } else { chip_theme.sidebar_bg })
                                .border_1()
                                .border_color(if lock_on { chip_theme.card_border_hover } else { chip_theme.card_border })
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .text_size(px(12.0))
                                .text_color(if lock_on { chip_theme.text_primary } else { chip_theme.text_muted })
                                .tooltip(move |_window, cx| cx.new(|_| Tooltip::with_max_width(lock_tip.clone(), px(340.0))).into())
                                .child(
                                    div()
                                        .w(px(6.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(if lock_on { chip_theme.success } else { chip_theme.text_muted }),
                                )
                                .child(if lock_on {
                                    i.raw("CLI 锁定: 开", "CLI Lock: ON")
                                } else {
                                    i.raw("CLI 锁定: 关", "CLI Lock: OFF")
                                })
                                .on_click(cx.listener(move |ws, _, _, cx| {
                                    if ws.settings.antigravity_lock_cli {
                                        ws.settings.antigravity_lock_cli = false;
                                        (ws.callbacks.save_settings)(&ws.settings);
                                        ws.ui.toast(
                                            ws.i18n
                                                .raw(
                                                    "CLI 账号锁定已关闭",
                                                    "CLI account lock disabled",
                                                )
                                                .to_string(),
                                            false,
                                        );
                                        cx.notify();
                                        return;
                                    }

                                    let Some(ref store) = ws.ui.antigravity_store else {
                                        return;
                                    };
                                    let active = detect_active_clients_status(&ws.paths.home, store);
                                    let candidate_id = ws
                                        .settings
                                        .antigravity_locked_cli_account_id
                                        .as_deref()
                                        .filter(|id| {
                                            store
                                                .get_account(id)
                                                .map(|a| !a.disabled)
                                                .unwrap_or(false)
                                        })
                                        .map(str::to_string)
                                        .or_else(|| {
                                            active.agy_account_id.clone().filter(|id| {
                                                store
                                                    .get_account(id)
                                                    .map(|a| !a.disabled)
                                                    .unwrap_or(false)
                                            })
                                        })
                                        .or_else(|| {
                                            store.current_agy_account_id.clone().filter(|id| {
                                                store
                                                    .get_account(id)
                                                    .map(|a| !a.disabled)
                                                    .unwrap_or(false)
                                            })
                                        });

                                    let Some(target_id) = candidate_id else {
                                        ws.settings.antigravity_lock_cli = true;
                                        (ws.callbacks.save_settings)(&ws.settings);
                                        ws.ui.toast(
                                            ws.i18n
                                                .raw(
                                                    "已开启 CLI 锁定，点击任意账号卡片的【CLI】按钮后立即生效",
                                                    "CLI lock enabled. Click [CLI] on any account card to apply immediately",
                                                )
                                                .to_string(),
                                            false,
                                        );
                                        cx.notify();
                                        return;
                                    };

                                    let target_email = store
                                        .get_account(&target_id)
                                        .map(|a| a.email.clone())
                                        .unwrap_or_default();
                                    ws.settings.antigravity_lock_cli = true;
                                    ws.settings.antigravity_locked_cli_account_id =
                                        Some(target_id.clone());
                                    (ws.callbacks.save_settings)(&ws.settings);

                                    let home_dir = ws.paths.home.clone();
                                    let app_data = ws.paths.app_data.clone();
                                    let mut store_bg = store.clone();
                                    let weak = cx.entity().downgrade();
                                    cx.spawn(async move |_this, cx| {
                                        let updated_store = cx
                                            .background_spawn(async move {
                                                let restored = enforce_locked_cli_keyring(
                                                    &home_dir,
                                                    &store_bg,
                                                    &target_id,
                                                )
                                                .unwrap_or(false);
                                                if restored {
                                                    sync_store_active_flags(
                                                        &home_dir,
                                                        &mut store_bg,
                                                    );
                                                    let _ = save_store(&app_data, &store_bg);
                                                    Some(store_bg)
                                                } else {
                                                    None
                                                }
                                            })
                                            .await;
                                        if let Some(s) = updated_store {
                                            let _ = weak.update(cx, |ws: &mut Workspace, cx| {
                                                ws.ui.antigravity_store = Some(s);
                                                cx.notify();
                                            });
                                        }
                                    })
                                    .detach();

                                    ws.ui.toast(
                                        ws.i18n
                                            .raw(
                                                &format!(
                                                    "已开启 CLI 锁定：{}（后台旧 agy 回写将被自动恢复）",
                                                    target_email
                                                ),
                                                &format!(
                                                    "CLI lock enabled for {} (older agy write-backs will be auto-restored)",
                                                    target_email
                                                ),
                                            )
                                            .to_string(),
                                        false,
                                    );
                                    cx.notify();
                                }))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .flex_wrap()
                        // Account tier filter (全部 | PRO | ULTRA | FREE)
                        .child({
                            let cur_tier = cur_tier_filter;
                            let make_pill = |id_str: &'static str, label: SharedString, count: usize, filter_val: AntigravityTierFilter| {
                                let is_active = cur_tier == filter_val;
                                div()
                                    .id(id_str)
                                    .px(px(8.0))
                                    .py(px(3.5))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_size(px(11.5))
                                    .font_weight(if is_active { gpui::FontWeight::BOLD } else { gpui::FontWeight::NORMAL })
                                    .text_color(if is_active { t.accent } else { t.text_secondary })
                                    .when(is_active, |s| s.bg(t.card_bg).shadow_xs())
                                    .child(label)
                                    .child(
                                        div()
                                            .px(px(4.5))
                                            .py(px(0.5))
                                            .rounded(px(4.0))
                                            .text_size(px(10.0))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .bg(if is_active { t.accent_subtle } else { t.card_border })
                                            .text_color(if is_active { t.accent } else { t.text_muted })
                                            .child(count.to_string()),
                                    )
                                    .on_click(cx.listener(move |ws, _, _, cx| {
                                        ws.ui.antigravity_tier_filter = filter_val;
                                        cx.notify();
                                    }))
                            };

                            div()
                                .flex()
                                .items_center()
                                .p(px(2.0))
                                .rounded(px(7.0))
                                .bg(t.input_bg)
                                .border_1()
                                .border_color(t.card_border)
                                .child(make_pill(
                                    "toggle-tier-all",
                                    SharedString::from(i.t("antigravity.all")),
                                    count_all,
                                    AntigravityTierFilter::All,
                                ))
                                .child(make_pill(
                                    "toggle-tier-pro",
                                    SharedString::from("PRO"),
                                    count_pro,
                                    AntigravityTierFilter::Pro,
                                ))
                                .child(make_pill(
                                    "toggle-tier-plus",
                                    SharedString::from("PLUS"),
                                    count_plus,
                                    AntigravityTierFilter::Plus,
                                ))
                                .child(make_pill(
                                    "toggle-tier-ultra",
                                    SharedString::from("ULTRA"),
                                    count_ultra,
                                    AntigravityTierFilter::Ultra,
                                ))
                                .child(make_pill(
                                    "toggle-tier-free",
                                    SharedString::from("FREE"),
                                    count_free,
                                    AntigravityTierFilter::Free,
                                ))
                        })
                        // Search bar
                        .child(
                            div()
                                .w(px(260.0))
                                .child(input_container(&t, ws.ui.antigravity_search.clone())),
                        ),
                ),
        );

    if filtered_accounts.is_empty() {
        let is_filtered = !query.is_empty() || cur_tier_filter != AntigravityTierFilter::All;
        section = section.child(empty_state_svg(
            &t,
            GEMINI_SVG,
            if !is_filtered {
                i.t("antigravity.no_antigravity_accounts_yet")
            } else {
                i.t("antigravity.no_matching_accounts_found")
            },
            if !is_filtered {
                i.t("antigravity.click_add_account_or")
            } else {
                i.t("antigravity.try_switching_filter_tier")
            },
        ));
    } else {
        let mut list = div().flex().flex_col().gap(px(12.0));
        let total = accounts.len();
        for &(index, acc) in &filtered_accounts {
            if let Some(crate::pages::DragReorderState::AntigravityAccount { from_index, hover_index: Some(h_idx) }) = ws.ui.drag_reorder {
                if h_idx == index && from_index > index {
                    list = list.child(crate::pages::render_drop_indicator_line(&t));
                }
            }
            list = list.child(render_account_card(acc, index, &active_clients, ws, cx));
            if let Some(crate::pages::DragReorderState::AntigravityAccount { from_index, hover_index: Some(h_idx) }) = ws.ui.drag_reorder {
                if h_idx == index && from_index < index {
                    list = list.child(crate::pages::render_drop_indicator_line(&t));
                }
            }
        }
        if let Some(crate::pages::DragReorderState::AntigravityAccount { hover_index: Some(h_idx), .. }) = ws.ui.drag_reorder {
            if h_idx >= total {
                list = list.child(crate::pages::render_drop_indicator_line(&t));
            }
        }
        if matches!(ws.ui.drag_reorder, Some(crate::pages::DragReorderState::AntigravityAccount { .. })) {
            list = list.child(
                div()
                    .h(px(28.0))
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.0))
                    .border_1()
                    .border_dashed()
                    .border_color(t.accent.opacity(0.3))
                    .bg(t.accent.opacity(0.04))
                    .text_xs()
                    .text_color(t.accent)
                    .child("移至末尾")
                    .on_mouse_move(cx.listener(move |ws, _, _, cx| {
                        if let Some(crate::pages::DragReorderState::AntigravityAccount { from_index, hover_index }) = ws.ui.drag_reorder {
                            if hover_index != Some(total) {
                                ws.ui.drag_reorder = Some(crate::pages::DragReorderState::AntigravityAccount {
                                    from_index,
                                    hover_index: Some(total),
                                });
                                cx.notify();
                            }
                        }
                    }))
                    .on_mouse_up(gpui::MouseButton::Left, cx.listener(move |ws, _, _, cx| {
                        if let Some(crate::pages::DragReorderState::AntigravityAccount { from_index, .. }) = ws.ui.drag_reorder.take() {
                            ws.reorder_antigravity_account(from_index, total, cx);
                            cx.notify();
                        }
                    }))
            );
        }
        section = section.child(list);
    }

    section.into_any_element()
}

pub fn schedule_antigravity_session_search(
    ws: &mut Workspace,
    raw_query: String,
    immediate: bool,
    cx: &mut Context<Workspace>,
) {
    let query = raw_query.trim().to_string();
    ws.ui.antigravity_session_search_seq = ws.ui.antigravity_session_search_seq.wrapping_add(1);
    let seq = ws.ui.antigravity_session_search_seq;

    if query.is_empty() {
        if !ws.ui.antigravity_session_content_hits.is_empty()
            || !ws.ui.antigravity_session_content_query.is_empty()
        {
            ws.ui.antigravity_session_content_hits.clear();
            ws.ui.antigravity_session_content_query.clear();
        }
        ws.ui
            .antigravity_session_scroll_handle
            .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
        cx.notify();
        return;
    }

    let paths = ws.paths.clone();
    let scope = vec!["antigravity:app".to_string(), "antigravity:cli".to_string()];
    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        if !immediate {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
        }
        let still_current = weak
            .update(cx, |workspace, _| workspace.ui.antigravity_session_search_seq == seq)
            .unwrap_or(false);
        if !still_current {
            return;
        }
        let query_bg = query.clone();
        let hits = cx
            .background_spawn(async move {
                session_search::search_sessions_content(
                    &paths,
                    Some(&scope),
                    &query_bg,
                    session_search::DEFAULT_SEARCH_LIMIT,
                )
                .unwrap_or_default()
            })
            .await;

        let _ = weak.update(cx, |workspace, cx| {
            if workspace.ui.antigravity_session_search_seq != seq {
                return;
            }
            workspace.ui.antigravity_session_content_hits = hits
                .into_iter()
                .map(|h| (h.source_path.clone(), h))
                .collect();
            workspace.ui.antigravity_session_content_query = query.to_lowercase();
            workspace
                .ui
                .antigravity_session_scroll_handle
                .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
            cx.notify();
        });
    })
    .detach();
}

fn start_antigravity_session_index_sync(
    sessions: Vec<AntigravitySessionMeta>,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) {
    if sessions.is_empty() {
        ws.ui.antigravity_session_indexing = None;
        return;
    }
    let metas: Vec<SessionMeta> = sessions.into_iter().map(Into::into).collect();
    let total = metas.len();
    ws.ui.antigravity_session_indexing = Some((0, total));
    let paths = ws.paths.clone();
    let scope = vec!["antigravity:app".to_string(), "antigravity:cli".to_string()];
    let (tx, rx) = async_channel::unbounded::<(usize, usize)>();
    let weak = cx.entity().downgrade();

    cx.spawn(async move |_this, cx| {
        let sync_task = cx.background_spawn(async move {
            let _ = session_search::sync_sessions_with_progress(
                &paths,
                &scope,
                &metas,
                |processed, total| {
                    let _ = tx.try_send((processed, total));
                },
            );
        });
        while let Ok((processed, total)) = rx.recv().await {
            let keep = weak
                .update(cx, |workspace, cx| {
                    workspace.ui.antigravity_session_indexing = Some((processed, total));
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !keep {
                break;
            }
        }
        sync_task.await;
        let _ = weak.update(cx, |workspace, cx| {
            workspace.ui.antigravity_session_indexing = None;
            let cur_query = workspace
                .ui
                .antigravity_session_search
                .read(cx)
                .text()
                .to_string();
            if !cur_query.trim().is_empty() {
                schedule_antigravity_session_search(workspace, cur_query, true, cx);
            } else {
                cx.notify();
            }
        });
    })
    .detach();
}

fn load_antigravity_sessions(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    if ws.ui.antigravity_sessions_loading {
        return;
    }
    ws.ui.antigravity_sessions_loading = true;
    ws.ui.antigravity_sessions = Some(Vec::new());
    let cur_query = ws.ui.antigravity_session_search.read(cx).text().to_string();
    if !cur_query.trim().is_empty() {
        schedule_antigravity_session_search(ws, cur_query, true, cx);
    }
    let home = ws.paths.home.clone();
    let weak = cx.entity().downgrade();
    cx.spawn(async move |_this, cx| {
        let sessions = cx
            .background_spawn(async move { scan_antigravity_sessions(&home, usize::MAX) })
            .await;
        let _ = weak.update(cx, |workspace, cx| {
            workspace.ui.antigravity_sessions = Some(sessions.clone());
            workspace.ui.antigravity_sessions_loading = false;
            start_antigravity_session_index_sync(sessions, workspace, cx);
            cx.notify();
        });
    })
    .detach();
}

pub fn render_antigravity_sessions_tab(ws: &mut Workspace, cx: &mut Context<Workspace>) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    if ws.ui.antigravity_sessions.is_none() && !ws.ui.antigravity_sessions_loading {
        load_antigravity_sessions(ws, cx);
    }

    let sessions = ws.ui.antigravity_sessions.clone().unwrap_or_default();
    let filter = ws.ui.antigravity_session_filter;
    let query = ws.ui.antigravity_session_search.read(cx).text().trim().to_lowercase();
    let hits_ready = !query.is_empty() && ws.ui.antigravity_session_content_query == query;

    let filtered: Vec<AntigravitySessionMeta> = sessions
        .into_iter()
        .filter(|s| {
            let match_filter = match filter {
                AntigravitySessionFilter::All => true,
                AntigravitySessionFilter::Cli => s.source == "cli",
                AntigravitySessionFilter::App => s.source == "app",
            };
            if !match_filter {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            s.title.to_lowercase().contains(&query)
                || s.session_id.to_lowercase().contains(&query)
                || s.preview.to_lowercase().contains(&query)
                || s.project_dir.as_deref().unwrap_or("").to_lowercase().contains(&query)
                || (hits_ready
                    && ws
                        .ui
                        .antigravity_session_content_hits
                        .contains_key(&s.source_path))
        })
        .collect();

    let total_count = filtered.len();

    // Toolbar
    let filter_selector = crate::components::segmented_pill_selector(
        "ag-sess-filter",
        vec![
            (
                AntigravitySessionFilter::All,
                None,
                i.t("antigravity.all"),
            ),
            (
                AntigravitySessionFilter::Cli,
                Some(TERMINAL_SVG),
                i.t("antigravity.terminal_cli"),
            ),
            (
                AntigravitySessionFilter::App,
                Some(CODE_SVG),
                i.t("antigravity.desktop_app"),
            ),
        ],
        filter,
        &t,
        cx,
        |ws, f, _, cx| {
            ws.ui.antigravity_session_filter = f;
            cx.notify();
        },
    );

    let search_input = ws.ui.antigravity_session_search.clone();

    let refresh_btn = button_with_icon_l(
        "ag-sess-refresh-btn",
        REFRESH_SVG,
        i.t("antigravity.refresh"),
        ButtonVariant::Secondary,
        &t,
        cx,
        |ws, _, _, cx| {
            ws.ui.antigravity_sessions = None;
            ws.ui.antigravity_sessions_loading = false;
            load_antigravity_sessions(ws, cx);
            ws.ui.toast(ws.i18n.t("antigravity.refreshed_session_list").to_string(), false);
            cx.notify();
        },
    );

    let cleanup_btn = button_with_icon_l(
        "ag-sess-cleanup-btn",
        crate::icons::TRASH_SVG,
        i.t("tool_sessions.cleanup_old_sessions"),
        ButtonVariant::Secondary,
        &t,
        cx,
        |ws, _, _, cx| {
            ws.ui.session_cleanup_dialog = Some(crate::pages::SessionCleanupDialogState {
                target: crate::pages::SessionCleanupTarget::Antigravity,
                period: crate::pages::SessionCleanupPeriod::Days90,
                deleting: false,
            });
            cx.notify();
        },
    );

    let indexing_pill = ws.ui.antigravity_session_indexing.and_then(|(processed, total)| {
        (total > 0).then(|| {
            let label = i
                .raw(
                    &format!("索引正文 {processed}/{total}…"),
                    &format!("Indexing {processed}/{total}…"),
                )
                .to_string();
            div()
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .bg(t.tab_bar_bg)
                .text_size(px(11.5))
                .text_color(t.text_muted)
                .child(label)
        })
    });

    let toolbar = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .flex_wrap()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .flex_wrap()
                .child(filter_selector)
                .child(div().w(px(280.0)).child(input_container(&t, search_input)))
                .children(indexing_pill)
                .child(refresh_btn)
                .child(cleanup_btn)
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(t.text_muted)
                .child(format!("{}: {}", i.t("antigravity.total"), total_count))
        );

    let body = if ws.ui.antigravity_sessions_loading && filtered.is_empty() {
        empty_state_svg(
            &t,
            HISTORY_SVG,
            i.t("antigravity.loading_sessions"),
            i.t("antigravity.scanning_antigravity_sessions"),
        )
    } else if filtered.is_empty() {
        empty_state_svg(
            &t,
            HISTORY_SVG,
            i.t("antigravity.no_antigravity_sessions_found"),
            if query.is_empty() {
                i.t("antigravity.conversations_started_in_agy")
            } else {
                i.t("antigravity.no_matching_sessions_found")
            },
        )
    } else {
        let items = Arc::new(filtered.into_iter().map(Into::into).collect::<Vec<_>>());
        let hits_arc: Arc<HashMap<String, ContentHit>> = if hits_ready {
            Arc::new(ws.ui.antigravity_session_content_hits.clone())
        } else {
            Arc::new(HashMap::new())
        };
        crate::pages::tool_page::session_list_viewport(
            "antigravity-sessions-vlist",
            "antigravity-sessions-scrollbar",
            items,
            hits_arc,
            !query.is_empty(),
            aitoolplus_core::tools::ToolId::GeminiCli,
            ws.ui.antigravity_session_scroll_handle.clone(),
            cx.entity(),
            &t,
            &i,
        )
    };

    div()
        .flex()
        .flex_col()
        .w_full()
        .h_full()
        .min_h(px(0.0))
        .gap(px(12.0))
        .child(toolbar)
        .child(body)
        .into_any_element()
}

/// 5-Hour rolling quota item with weekly exhaustion constraint awareness.
#[derive(Clone, Debug)]
pub struct CoreQuotaItem {
    pub percentage: i32,
    pub reset_time: String,
    pub is_weekly_constrained: bool,
    pub weekly_reset_time: String,
}

/// 7-Day weekly quota item.
#[derive(Clone, Debug)]
pub struct WeeklyQuotaItem {
    pub percentage: i32,
    pub reset_time: String,
}

/// Dedicated Gemini 4+ flagship weekly quota item (e.g. `Gemini 4 Neon` or `Gemini 4 Argon`),
/// only present when upstream `retrieveUserQuotaSummary` returns a dedicated G4 bucket.
#[derive(Clone, Debug)]
pub struct FlagshipQuotaItem {
    pub label: String,
    pub percentage: i32,
    pub reset_time: String,
}

/// Combined 5h + weekly quota for a model family (Gemini or Claude/GPT).
#[derive(Clone, Debug, Default)]
pub struct ModelFamilyQuota {
    pub five_hour: Option<CoreQuotaItem>,
    pub weekly: Option<WeeklyQuotaItem>,
}

fn capitalize_g4_label(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Extract dual quotas (5-hour and 7-day weekly) for both Gemini and Claude/GPT model families,
/// plus a dedicated Gemini 4+ flagship weekly quota item ONLY when a dedicated G4 bucket exists
/// in `quota.quota_groups` (matching Antigravity-Manager v5.0.4).
pub fn extract_account_quotas(
    account: &AntigravityAccount,
) -> (ModelFamilyQuota, ModelFamilyQuota, Option<FlagshipQuotaItem>) {
    let quota = match &account.quota {
        Some(q) => q,
        None => return (ModelFamilyQuota::default(), ModelFamilyQuota::default(), None),
    };

    let has_explicit_5h_bucket = quota.window_5h.is_some()
        || quota.quota_groups.iter().any(|g| {
            let win = g.window.to_lowercase();
            let bid = g.bucket_id.as_deref().unwrap_or("").to_lowercase();
            win.contains("5h") || bid.contains("5h") || win.contains("hour") || bid.contains("hour")
        });
    let explicit_tier_str = quota
        .subscription_tier
        .as_deref()
        .or(account.tier.as_deref())
        .unwrap_or("")
        .to_lowercase();
    let is_free_tier = explicit_tier_str.contains("free")
        || (explicit_tier_str.is_empty() && !has_explicit_5h_bucket);
    let now = Utc::now();

    let mut known_g4_codenames: Vec<String> = Vec::new();
    for m in &quota.models {
        if let Some(code) = extract_gemini4_codename(&m.name) {
            if !known_g4_codenames.iter().any(|c| c == &code) {
                known_g4_codenames.push(code);
            }
        }
    }

    let dedicated_g4_group = quota.quota_groups.iter().find_map(|g| {
        let d = g.display_name.to_lowercase();
        let bid = g.bucket_id.as_deref().unwrap_or("").to_lowercase();
        extract_group_g4_codename_with_known(&d, &bid, &known_g4_codenames).map(|code| (g, code))
    });
    let dedicated_g4_code = dedicated_g4_group.as_ref().map(|(_, c)| c.clone());

    let find_model_reset_time = |keyword: &str| -> String {
        quota
            .models
            .iter()
            .find(|m| {
                let n = m.name.to_lowercase();
                !n.contains("-disabled")
                    && !n.ends_with("_disabled")
                    && n.contains(keyword)
                    && !m.reset_time.trim().is_empty()
            })
            .map(|m| m.reset_time.clone())
            .unwrap_or_default()
    };

    let is_future_reset = |reset_time: &str| -> bool {
        if let Some(dt) = parse_flexible_date(reset_time) {
            dt > now
        } else {
            !reset_time.trim().is_empty()
        }
    };

    let has_active_3p_models = quota.models.iter().any(|m| {
        let n = m.name.trim().to_lowercase();
        !n.contains("-disabled")
            && !n.ends_with("_disabled")
            && (n.starts_with("claude") || n.starts_with("gpt"))
    });

    let inspect_family = |is_third_party: bool| -> ModelFamilyQuota {
        // [3P ZERO DEFENSE] If the account returned active models and has zero Claude/GPT models,
        // suppress the 3P quota bar even if upstream/cached quota_groups contained a 3p bucket.
        if is_third_party && !quota.models.is_empty() && !has_active_3p_models {
            return ModelFamilyQuota::default();
        }

        let matching_groups: Vec<_> = quota
            .quota_groups
            .iter()
            .filter(|g| {
                let d = g.display_name.to_lowercase();
                let bid = g.bucket_id.as_deref().unwrap_or("").to_lowercase();
                if extract_group_g4_codename_with_known(&d, &bid, &known_g4_codenames).is_some() {
                    return false;
                }
                let is_3p =
                    d.contains("claude") || d.contains("gpt") || d.contains("3p") || bid.contains("3p");
                if is_third_party {
                    is_3p
                } else {
                    !is_3p && (d.contains("gemini") || (!d.contains("claude") && !d.contains("gpt")))
                }
            })
            .collect();

        // Fallback models for this family, split into 5H vs Weekly windows
        // (0 < reset_time - now <= 6 hours -> 5h; > 6 hours -> weekly).
        let matched_models: Vec<_> = quota
            .models
            .iter()
            .filter(|m| {
                let n = m.name.trim().to_lowercase();
                if n.contains("-disabled") || n.ends_with("_disabled") || n.contains("-sonar") {
                    return false;
                }
                if let (Some(ded_code), Some(m_code)) =
                    (dedicated_g4_code.as_deref(), extract_gemini4_codename(&n))
                {
                    if m_code == ded_code {
                        return false;
                    }
                }
                if is_third_party {
                    n.starts_with("claude") || n.starts_with("gpt")
                } else {
                    n.contains("gemini") && !n.contains("image") && !n.contains("imagen")
                }
            })
            .collect();

        let six_hours_secs = 6 * 3600;
        let five_hour_models: Vec<_> = matched_models
            .iter()
            .copied()
            .filter(|m| {
                parse_flexible_date(&m.reset_time).map_or(false, |dt| {
                    let diff = (dt - now).num_seconds();
                    diff > 0 && diff <= six_hours_secs
                })
            })
            .collect();
        let weekly_models: Vec<_> = matched_models
            .iter()
            .copied()
            .filter(|m| {
                parse_flexible_date(&m.reset_time).map_or(false, |dt| {
                    let diff = (dt - now).num_seconds();
                    diff > six_hours_secs
                })
            })
            .collect();

        let mut fallback_5h = five_hour_models.iter().copied().min_by_key(|m| m.percentage);
        let mut fallback_weekly = weekly_models.iter().copied().min_by_key(|m| m.percentage);

        if fallback_5h.is_none() && fallback_weekly.is_none() && !matched_models.is_empty() {
            let min_model = matched_models.iter().copied().min_by_key(|m| m.percentage);
            if is_free_tier {
                fallback_weekly = min_model;
            } else {
                fallback_5h = min_model;
            }
        }

        // 1. Weekly bucket: /week|7d/
        let weekly_bucket = matching_groups
            .iter()
            .filter(|g| {
                let win = g.window.to_lowercase();
                let bid = g.bucket_id.as_deref().unwrap_or("").to_lowercase();
                win.contains("week") || bid.contains("week") || win.contains("7d") || bid.contains("7d")
            })
            .max_by(|a, b| a.reset_time.cmp(&b.reset_time));

        let weekly_item = weekly_bucket
            .map(|g| {
                let mut rt = g.reset_time.clone();
                if rt.trim().is_empty() {
                    rt = find_model_reset_time(if is_third_party { "claude" } else { "gemini" });
                }
                WeeklyQuotaItem {
                    percentage: (g.remaining_fraction * 100.0).round() as i32,
                    reset_time: rt,
                }
            })
            .or_else(|| {
                if !is_third_party {
                    quota.window_weekly.map(|w| WeeklyQuotaItem {
                        percentage: (w * 100.0).round() as i32,
                        reset_time: find_model_reset_time("gemini"),
                    })
                } else {
                    None
                }
            })
            .or_else(|| {
                fallback_weekly.map(|m| WeeklyQuotaItem {
                    percentage: m.percentage,
                    reset_time: m.reset_time.clone(),
                })
            });

        let is_weekly_exhausted = if let Some(ref w_bucket) = weekly_bucket {
            w_bucket.remaining_fraction <= 0.001 && is_future_reset(&w_bucket.reset_time)
        } else if !is_third_party && quota.window_weekly.map_or(false, |w| w <= 0.001) {
            true
        } else {
            weekly_item
                .as_ref()
                .map_or(false, |w| w.percentage <= 0 && is_future_reset(&w.reset_time))
        };

        let weekly_reset_time = weekly_bucket
            .map(|b| b.reset_time.clone())
            .unwrap_or_else(|| {
                weekly_item
                    .as_ref()
                    .map(|w| w.reset_time.clone())
                    .unwrap_or_default()
            });

        // 2. 5-Hour bucket: /5h|hour/ (never for FREE tier)
        let five_hour_bucket = if is_free_tier {
            None
        } else {
            matching_groups
                .iter()
                .filter(|g| {
                    let win = g.window.to_lowercase();
                    let bid = g.bucket_id.as_deref().unwrap_or("").to_lowercase();
                    win.contains("5h") || bid.contains("5h") || win.contains("hour") || bid.contains("hour")
                })
                .min_by(|a, b| {
                    a.remaining_fraction
                        .partial_cmp(&b.remaining_fraction)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        };

        let five_hour_item = if is_free_tier {
            None
        } else if let Some(b) = five_hour_bucket {
            let mut rt = b.reset_time.clone();
            if rt.trim().is_empty() {
                rt = find_model_reset_time(if is_third_party { "claude" } else { "gemini" });
            }
            let raw_pct = (b.remaining_fraction * 100.0).round() as i32;
            let final_pct = if is_weekly_exhausted { 0 } else { raw_pct };
            Some(CoreQuotaItem {
                percentage: final_pct,
                reset_time: if is_weekly_exhausted && !weekly_reset_time.is_empty() {
                    weekly_reset_time.clone()
                } else {
                    rt
                },
                is_weekly_constrained: is_weekly_exhausted,
                weekly_reset_time: weekly_reset_time.clone(),
            })
        } else if !is_third_party && quota.window_5h.is_some() {
            let raw_pct = (quota.window_5h.unwrap() * 100.0).round() as i32;
            let final_pct = if is_weekly_exhausted { 0 } else { raw_pct };
            Some(CoreQuotaItem {
                percentage: final_pct,
                reset_time: if is_weekly_exhausted && !weekly_reset_time.is_empty() {
                    weekly_reset_time.clone()
                } else {
                    find_model_reset_time("gemini")
                },
                is_weekly_constrained: is_weekly_exhausted,
                weekly_reset_time: weekly_reset_time.clone(),
            })
        } else {
            fallback_5h.map(|m| {
                let raw_pct = m.percentage;
                let final_pct = if is_weekly_exhausted { 0 } else { raw_pct };
                CoreQuotaItem {
                    percentage: final_pct,
                    reset_time: if is_weekly_exhausted && !weekly_reset_time.is_empty() {
                        weekly_reset_time.clone()
                    } else {
                        m.reset_time.clone()
                    },
                    is_weekly_constrained: is_weekly_exhausted,
                    weekly_reset_time: weekly_reset_time.clone(),
                }
            })
        };

        ModelFamilyQuota {
            five_hour: five_hour_item,
            weekly: weekly_item,
        }
    };

    let gemini = inspect_family(false);
    let claude = inspect_family(true);

    // 3. Dedicated Gemini 4+ flagship weekly quota (only when `quota_groups` actually contains one;
    //    never synthesized from `quota.models` so accounts where Argon moved into `Gemini Models` stay 2-row).
    let default_weekly_reset = gemini
        .weekly
        .as_ref()
        .map(|w| w.reset_time.clone())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            claude
                .weekly
                .as_ref()
                .map(|w| w.reset_time.clone())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_default();

    let flagship_weekly = dedicated_g4_group.map(|(g, code)| {
        let rt = if g.reset_time.trim().is_empty() {
            default_weekly_reset
        } else {
            g.reset_time.clone()
        };
        FlagshipQuotaItem {
            label: format!("Gemini 4 {}", capitalize_g4_label(&code)),
            percentage: (g.remaining_fraction * 100.0).round() as i32,
            reset_time: rt,
        }
    });

    (gemini, claude, flagship_weekly)
}

/// Extract dual quotas (5-hour and 7-day weekly) for both Gemini and Claude/GPT model families.
pub fn extract_family_quotas(account: &AntigravityAccount) -> (ModelFamilyQuota, ModelFamilyQuota) {
    let (gemini, claude, _) = extract_account_quotas(account);
    (gemini, claude)
}

/// Parse flexible date strings (RFC3339, standard date formats, Unix timestamps).
pub fn parse_flexible_date(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }

    // 1. Try RFC3339 / ISO-8601 (e.g. 2026-09-20T14:23:38Z)
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc));
    }

    // 2. Try pure integer Unix timestamp (seconds or milliseconds)
    if let Ok(ts) = s.parse::<i64>() {
        let secs = if ts > 10_000_000_000 { ts / 1000 } else { ts };
        return DateTime::from_timestamp(secs, 0);
    }

    // 3. Try common date-time strings
    let naive_formats = [
        "%m/%d/%Y %H:%M:%S",
        "%m/%d/%Y %I:%M:%S %p",
        "%Y-%m-%d %H:%M:%S",
        "%Y/%m/%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%SZ",
        "%d/%m/%Y %H:%M:%S",
    ];
    for fmt in naive_formats {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(s, fmt) {
            return Some(ndt.and_utc());
        }
    }

    None
}

/// Format reset time into remaining duration (e.g. "3h 24m", "2d 5h", "已重置").
pub fn format_time_remaining(reset_time: &str) -> (String, &'static str) {
    let target_date = match parse_flexible_date(reset_time) {
        Some(dt) => dt,
        None => return ("—".to_string(), "neutral"),
    };

    let now = Utc::now();
    let diff = target_date.signed_duration_since(now);
    let total_secs = diff.num_seconds();
    if total_secs <= 0 {
        return ("已重置".to_string(), "success");
    }

    let diff_hrs = diff.num_hours();
    let diff_mins = diff.num_minutes() % 60;
    if diff_hrs >= 24 {
        let days = diff_hrs / 24;
        let rem_hrs = diff_hrs % 24;
        (format!("{}d {}h", days, rem_hrs), "neutral")
    } else {
        let color = if diff_hrs < 1 {
            "success"
        } else if diff_hrs < 6 {
            "warning"
        } else {
            "neutral"
        };
        (format!("{}h {}m", diff_hrs, diff_mins), color)
    }
}

/// Render the 5-hour quota bar for a model family.
/// If weekly quota is 0% (is_weekly_constrained), renders a deepened red border, red wash,
/// AlertTriangle warning icon, and "周配额 0%" status pill matching Antigravity-Manager parity.
fn render_five_hour_quota_bar(
    title: &'static str,
    icon_svg: &'static [u8],
    item: Option<&CoreQuotaItem>,
    t: &Theme,
    i: &crate::i18n::I18n,
) -> gpui::AnyElement {
    if let Some(item) = item {
        if item.is_weekly_constrained {
            let (weekly_countdown, _) = format_time_remaining(&item.weekly_reset_time);
            let weekly_reset_tip = if !item.weekly_reset_time.is_empty() {
                format!("，{}后重置", weekly_countdown)
            } else {
                String::new()
            };
            let tooltip_text = format!("{} (0%){}", i.t("antigravity.weekly_quota_exhausted"), weekly_reset_tip);

            return div()
                .id(SharedString::from(format!("ag-constrained-{}", title)))
                .relative()
                .h(px(25.0))
                .w_full()
                .flex()
                .items_center()
                .px(px(7.0))
                .rounded(px(6.0))
                .bg(crate::rgba_const(0xf43f5e18))
                .border_1()
                .border_color(crate::rgba_const(0xf43f5eff))
                .overflow_hidden()
                .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(tooltip_text.clone())).into())
                .child(
                    div()
                        .relative()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(4.0))
                        .text_size(px(10.5))
                        .font_family("Consolas, monospace")
                        // Left: Warning Alert + Model Icon + Title 5h
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(3.5))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(t.danger)
                                .child(gpui::svg().data(ALERT_SVG).size(px(11.0)).text_color(t.danger))
                                .child(gpui::svg().data(icon_svg).size(px(11.0)).text_color(t.danger))
                                .child(format!("{} 5h", title)),
                        )
                        // Middle: Weekly countdown in red
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.5))
                                .text_size(px(10.0))
                                .text_color(t.danger)
                                .child(gpui::svg().data(crate::icons::CLOCK_SVG).size(px(9.5)).text_color(t.danger))
                                .child(weekly_countdown),
                        )
                        // Right: Badge "周配额 0%" + "0%"
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .px(px(4.0))
                                        .py(px(0.5))
                                        .rounded(px(3.0))
                                        .bg(crate::rgba_const(0xf43f5e33))
                                        .text_size(px(9.0))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.danger)
                                        .child(i.t("antigravity.weekly_0")),
                                )
                                .child(
                                    div()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.danger)
                                        .child("0%"),
                                ),
                        ),
                )
                .into_any_element();
        }

        // Normal 5-hour quota
        let pct = item.percentage.clamp(0, 100);
        let (countdown, time_kind) = format_time_remaining(&item.reset_time);
        let bar_color = if pct >= 50 {
            t.success
        } else if pct >= 20 {
            t.warning
        } else {
            t.danger
        };
        let time_color = match time_kind {
            "success" => t.success,
            "warning" => t.warning,
            _ => t.text_muted,
        };

        div()
            .relative()
            .h(px(25.0))
            .w_full()
            .flex()
            .items_center()
            .px(px(7.0))
            .rounded(px(6.0))
            .bg(t.input_bg)
            .border_1()
            .border_color(t.card_border)
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(gpui::relative(pct as f32 / 100.0))
                    .bg(bar_color)
                    .opacity(0.18),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .text_size(px(10.5))
                    .font_family("Consolas, monospace")
                    // Left: Model Icon + Title 5h
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(gpui::svg().data(icon_svg).size(px(11.5)).text_color(t.accent))
                            .child(format!("{} 5h", title)),
                    )
                    // Middle: Clock + Countdown
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.5))
                            .text_size(px(10.0))
                            .text_color(time_color)
                            .child(gpui::svg().data(crate::icons::CLOCK_SVG).size(px(9.5)).text_color(time_color))
                            .child(countdown),
                    )
                    // Right: Percentage
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(bar_color)
                            .child(format!("{}%", pct)),
                    ),
            )
            .into_any_element()
    } else {
        render_quota_bar_placeholder(format!("{} 5h", title), icon_svg, t)
    }
}

/// Render the 7-day weekly quota bar for a model family.
fn render_weekly_quota_bar(
    title: &'static str,
    icon_svg: &'static [u8],
    item: Option<&WeeklyQuotaItem>,
    t: &Theme,
    i: &crate::i18n::I18n,
) -> gpui::AnyElement {
    if let Some(item) = item {
        let pct = item.percentage.clamp(0, 100);
        let (countdown, time_kind) = format_time_remaining(&item.reset_time);
        let bar_color = if pct >= 50 {
            t.success
        } else if pct >= 20 {
            t.warning
        } else {
            t.danger
        };
        let time_color = match time_kind {
            "success" => t.success,
            "warning" => t.warning,
            _ => t.text_muted,
        };

        div()
            .relative()
            .h(px(25.0))
            .w_full()
            .flex()
            .items_center()
            .px(px(7.0))
            .rounded(px(6.0))
            .bg(t.input_bg)
            .border_1()
            .border_color(if pct == 0 { t.danger.opacity(0.4) } else { t.card_border })
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(gpui::relative(pct as f32 / 100.0))
                    .bg(bar_color)
                    .opacity(0.18),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .text_size(px(10.5))
                    .font_family("Consolas, monospace")
                    // Left: Model Icon + Title 周配额
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(t.text_secondary)
                            .child(gpui::svg().data(icon_svg).size(px(11.0)).text_color(t.text_muted))
                            .child(i.raw(&format!("{} 周配额", title), &format!("{} Weekly", title))),
                    )
                    // Middle: Clock + Countdown
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.5))
                            .text_size(px(10.0))
                            .text_color(time_color)
                            .child(gpui::svg().data(crate::icons::CLOCK_SVG).size(px(9.5)).text_color(time_color))
                            .child(countdown),
                    )
                    // Right: Percentage
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(bar_color)
                            .child(format!("{}%", pct)),
                    ),
            )
            .into_any_element()
    } else {
        render_quota_bar_placeholder(i.raw(&format!("{} 周配额", title), &format!("{} Weekly", title)).to_string(), icon_svg, t)
    }
}

/// Subtle placeholder bar when a quota bucket is not applicable or unconfigured.
fn render_quota_bar_placeholder(
    label: impl Into<SharedString>,
    icon_svg: &'static [u8],
    t: &Theme,
) -> gpui::AnyElement {
    div()
        .relative()
        .h(px(25.0))
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .px(px(7.0))
        .rounded(px(6.0))
        .bg(t.input_bg.opacity(0.45))
        .border_1()
        .border_color(t.card_border.opacity(0.6))
        .text_size(px(10.5))
        .font_family("Consolas, monospace")
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_color(t.text_muted)
                .child(gpui::svg().data(icon_svg).size(px(11.0)).text_color(t.text_muted))
                .child(label.into()),
        )
        .child(
            div()
                .text_color(t.text_muted)
                .child("—"),
        )
        .into_any_element()
}

/// Render a horizontal row combining 5-hour rolling quota and 7-day weekly quota for a model family (`一行一类`).
/// - Renders the 5H bar on the left when `family.five_hour` is present (and `!is_free_tier`).
/// - Renders the Weekly bar on the right when `family.weekly` is present.
/// - Renders a single placeholder bar only when both `five_hour` and `weekly` are absent.
fn render_model_quota_column(
    title: &'static str,
    icon_svg: &'static [u8],
    family: &ModelFamilyQuota,
    is_free_tier: bool,
    theme: &Theme,
    i18n: &crate::i18n::I18n,
) -> gpui::AnyElement {
    let t = theme;
    let i = i18n;
    let show_5h = !is_free_tier && family.five_hour.is_some();
    let show_weekly = family.weekly.is_some();

    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(6.0))
        .when(show_5h, |s| {
            s.child(
                div()
                    .flex_1()
                    .min_w(px(140.0))
                    .child(render_five_hour_quota_bar(
                        title,
                        icon_svg,
                        family.five_hour.as_ref(),
                        t,
                        i,
                    )),
            )
        })
        .when(show_weekly, |s| {
            s.child(
                div()
                    .flex_1()
                    .min_w(px(140.0))
                    .child(render_weekly_quota_bar(
                        title,
                        icon_svg,
                        family.weekly.as_ref(),
                        t,
                        i,
                    )),
            )
        })
        .when(!show_5h && !show_weekly, |s| {
            s.child(
                div()
                    .flex_1()
                    .min_w(px(140.0))
                    .child(render_quota_bar_placeholder(title, icon_svg, t)),
            )
        })
        .into_any_element()
}

/// Render the "最后使用" (Last Used) column matching Antigravity-Manager's AccountTable / AccountRow:
/// two stacked monospace lines (Date `YYYY/MM/DD` on top, Time `HH:MM` below) with a subtle header label.
fn render_last_used_column(
    last_used: i64,
    t: &Theme,
    i: &crate::i18n::I18n,
) -> gpui::AnyElement {
    let (date_str, time_str) = DateTime::from_timestamp(last_used, 0)
        .map(|dt| {
            let local = dt.with_timezone(&chrono::Local);
            (
                local.format("%Y/%m/%d").to_string(),
                local.format("%H:%M").to_string(),
            )
        })
        .unwrap_or_else(|| ("—".to_string(), String::new()));

    div()
        .flex_shrink_0()
        .w(px(92.0))
        .pl(px(10.0))
        .pr(px(4.0))
        .border_l_1()
        .border_color(t.card_border.opacity(0.6))
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(1.5))
        .child(
            div()
                .text_size(px(10.0))
                .text_color(t.text_muted)
                .child(i.raw("最后使用", "Last Used")),
        )
        .child(
            div()
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::MEDIUM)
                .font_family("Consolas, monospace")
                .text_color(t.text_secondary)
                .child(date_str),
        )
        .when(!time_str.is_empty(), |s| {
            s.child(
                div()
                    .text_size(px(10.0))
                    .font_family("Consolas, monospace")
                    .text_color(t.text_muted)
                    .child(time_str),
            )
        })
        .into_any_element()
}

/// Render a dedicated Gemini 4+ flagship 7-day weekly quota bar (e.g. `Gemini 4 Neon` / `Gemini 4 Argon`).
fn render_flagship_weekly_quota_bar(
    item: &FlagshipQuotaItem,
    t: &Theme,
    i: &crate::i18n::I18n,
) -> gpui::AnyElement {
    let pct = item.percentage.clamp(0, 100);
    let (countdown, time_kind) = format_time_remaining(&item.reset_time);
    let bar_color = if pct >= 50 {
        t.success
    } else if pct >= 20 {
        t.warning
    } else {
        t.danger
    };
    let time_color = match time_kind {
        "success" => t.success,
        "warning" => t.warning,
        _ => t.text_muted,
    };

    div()
        .relative()
        .h(px(25.0))
        .w_full()
        .flex()
        .items_center()
        .px(px(7.0))
        .rounded(px(6.0))
        .bg(t.input_bg)
        .border_1()
        .border_color(if pct == 0 {
            t.danger.opacity(0.4)
        } else {
            t.card_border
        })
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(gpui::relative(pct as f32 / 100.0))
                .bg(bar_color)
                .opacity(0.18),
        )
        .child(
            div()
                .relative()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .text_size(px(10.5))
                .font_family("Consolas, monospace")
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.text_primary)
                        .child(
                            gpui::svg()
                                .data(crate::icons::GEMINI_SVG)
                                .size(px(11.5))
                                .text_color(gpui::rgb(0x8b5cf6)),
                        )
                        .child(i.raw(
                            &format!("{} 周配额", item.label),
                            &format!("{} Weekly", item.label),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.5))
                        .text_size(px(10.0))
                        .text_color(time_color)
                        .child(
                            gpui::svg()
                                .data(crate::icons::CLOCK_SVG)
                                .size(px(9.5))
                                .text_color(time_color),
                        )
                        .child(countdown),
                )
                .child(
                    div()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(bar_color)
                        .child(format!("{}%", pct)),
                ),
        )
        .into_any_element()
}

/// Render an active client badge (`APP`, `IDE`, or `CLI`) matching Antigravity-Manager v4.9.8.
fn render_client_active_badge(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    fg_hex: u32,
    bg_rgba: u32,
    border_rgba: u32,
    tooltip_str: impl Into<SharedString>,
) -> gpui::AnyElement {
    let tip: SharedString = tooltip_str.into();
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(6.5))
        .py(px(1.5))
        .rounded(px(5.0))
        .bg(crate::rgba_const(bg_rgba))
        .border_1()
        .border_color(crate::rgba_const(border_rgba))
        .text_size(px(10.0))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(gpui::rgb(fg_hex))
        .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(tip.clone())).into())
        .child(
            div()
                .size(px(5.0))
                .rounded_full()
                .bg(gpui::rgb(fg_hex)),
        )
        .child(label)
        .into_any_element()
}

/// Render a compact labeled switch button (`APP`, `IDE`, `CLI`) that highlights when active.
fn render_client_switch_btn<F>(
    id: impl Into<gpui::ElementId>,
    svg_data: &'static [u8],
    label: &'static str,
    tooltip: impl Into<SharedString>,
    is_target_active: bool,
    active_fg_hex: u32,
    active_bg_rgba: u32,
    active_border_rgba: u32,
    t: &Theme,
    cx: &mut Context<Workspace>,
    on_click: F,
) -> gpui::AnyElement
where
    F: Fn(&mut Workspace, &gpui::ClickEvent, &mut gpui::Window, &mut Context<Workspace>) + 'static,
{
    let tc = t.clone();
    let tooltip_str: SharedString = tooltip.into();
    let fg = if is_target_active {
        gpui::rgb(active_fg_hex)
    } else {
        t.text_secondary
    };
    let bg = if is_target_active {
        crate::rgba_const(active_bg_rgba)
    } else {
        t.input_bg.opacity(0.6)
    };
    let border = if is_target_active {
        crate::rgba_const(active_border_rgba)
    } else {
        t.card_border
    };

    div()
        .id(id.into())
        .cursor_pointer()
        .h(px(25.0))
        .px(px(6.0))
        .rounded(px(5.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(3.5))
        .text_size(px(10.5))
        .font_weight(if is_target_active {
            gpui::FontWeight::BOLD
        } else {
            gpui::FontWeight::MEDIUM
        })
        .text_color(fg)
        .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(tooltip_str.clone())).into())
        .hover(move |h| {
            if is_target_active {
                h.opacity(0.9)
            } else {
                h.bg(tc.card_hover)
                    .border_color(tc.card_border)
                    .text_color(tc.text_primary)
            }
        })
        .active(move |a| a.opacity(0.8))
        .child(gpui::svg().data(svg_data).size(px(11.5)).text_color(fg))
        .child(label)
        .on_click(cx.listener(move |ws, ev, window, cx| {
            on_click(ws, ev, window, cx);
        }))
        .into_any_element()
}

/// Compact action icon button for the third column of the account card.
fn render_action_icon_btn<F>(
    id: impl Into<gpui::ElementId>,
    svg_data: &'static [u8],
    tooltip: impl Into<SharedString>,
    danger: bool,
    t: &Theme,
    cx: &mut Context<Workspace>,
    on_click: F,
) -> gpui::AnyElement
where
    F: Fn(&mut Workspace, &gpui::ClickEvent, &mut gpui::Window, &mut Context<Workspace>) + 'static,
{
    render_action_icon_btn_loading(id, svg_data, tooltip, danger, false, t, cx, on_click)
}

fn render_action_icon_btn_loading<F>(
    id: impl Into<gpui::ElementId>,
    svg_data: &'static [u8],
    tooltip: impl Into<SharedString>,
    danger: bool,
    loading: bool,
    t: &Theme,
    cx: &mut Context<Workspace>,
    on_click: F,
) -> gpui::AnyElement
where
    F: Fn(&mut Workspace, &gpui::ClickEvent, &mut gpui::Window, &mut Context<Workspace>) + 'static,
{
    let tc_danger = t.clone();
    let tc_normal = t.clone();
    let tooltip_str: SharedString = tooltip.into();
    let spin_id = SharedString::from(format!("{tooltip_str}-spin"));
    let fg = if danger { t.danger } else { t.text_secondary };
    div()
        .id(id.into())
        .cursor_pointer()
        .size(px(25.0))
        .rounded(px(5.0))
        .bg(t.input_bg.opacity(0.6))
        .border_1()
        .border_color(t.card_border)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .text_color(fg)
        .tooltip(move |_window, cx| cx.new(|_| Tooltip::new(tooltip_str.clone())).into())
        .when(danger, move |this| {
            this.hover(move |h| h.bg(tc_danger.danger_subtle).border_color(tc_danger.danger).text_color(tc_danger.danger))
                .active(|a| a.opacity(0.8))
        })
        .when(!danger, move |this| {
            this.hover(move |h| h.bg(tc_normal.card_hover).border_color(tc_normal.card_border).text_color(tc_normal.text_primary))
                .active(move |a| a.bg(tc_normal.row_hover))
        })
        .when(!loading, |this| {
            this.child(
                gpui::svg()
                    .data(svg_data)
                    .size(px(13.5))
                    .text_color(fg),
            )
        })
        .when(loading, |this| {
            this.child(crate::components::spinner(spin_id, fg))
        })
        .when(!loading, |this| {
            this.on_click(cx.listener(move |ws, ev, window, cx| {
                on_click(ws, ev, window, cx);
            }))
        })
        .into_any_element()
}

/// Render a distinctive subscription tier badge (`PRO`, `AI PLUS`, `ULTRA`, `ENTERPRISE`, or `FREE`).
pub fn render_tier_badge(theme: &Theme, tier_str: &str) -> gpui::AnyElement {
    let t = theme;
    match tier_str {
        "PRO" => div()
            .flex()
            .items_center()
            .gap(px(3.0))
            .px(px(6.5))
            .py(px(1.5))
            .rounded(px(4.0))
            .bg(gpui::rgb(0x10b981))
            .text_size(px(10.5))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(gpui::rgb(0xffffff))
            .shadow_xs()
            .child("◆ PRO")
            .into_any_element(),
        "PLUS" => div()
            .flex()
            .items_center()
            .gap(px(3.0))
            .px(px(6.5))
            .py(px(1.5))
            .rounded(px(4.0))
            .bg(gpui::rgb(0xfacc15))
            .border_1()
            .border_color(gpui::rgb(0xeab308))
            .text_size(px(10.5))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(gpui::rgb(0x422006))
            .shadow_xs()
            .child("◈ PLUS")
            .into_any_element(),
        "ULTRA" => div()
            .flex()
            .items_center()
            .gap(px(3.0))
            .px(px(6.5))
            .py(px(1.5))
            .rounded(px(4.0))
            .bg(gpui::rgb(0x8b5cf6))
            .text_size(px(10.5))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(gpui::rgb(0xffffff))
            .shadow_xs()
            .child("★ ULTRA")
            .into_any_element(),
        "ENTERPRISE" => div()
            .flex()
            .items_center()
            .gap(px(3.0))
            .px(px(6.5))
            .py(px(1.5))
            .rounded(px(4.0))
            .bg(gpui::rgb(0x6366f1))
            .text_size(px(10.5))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(gpui::rgb(0xffffff))
            .shadow_xs()
            .child("🏢 ENTERPRISE")
            .into_any_element(),
        _ => div()
            .flex()
            .items_center()
            .gap(px(3.0))
            .px(px(6.0))
            .py(px(1.5))
            .rounded(px(4.0))
            .bg(t.tab_bar_bg)
            .border_1()
            .border_color(t.card_border)
            .text_size(px(10.5))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(t.text_muted)
            .child("○ FREE")
            .into_any_element(),
    }
}

fn render_tier_badge_with_tooltip(
    theme: &Theme,
    tier_str: &str,
    tooltip_id: String,
    i: &crate::i18n::I18n,
) -> gpui::AnyElement {
    let badge = render_tier_badge(theme, tier_str);
    if tier_str == "PLUS" {
        let tip: SharedString = i
            .raw(
                "Plus 账号（低等 Pro）：上游返回 Pro，但未开放 Argon / Neon 模型，已归类为 Plus",
                "Plus account (lower-tier Pro): no active Argon or Neon model access",
            )
            .into();
        div()
            .id(SharedString::from(tooltip_id))
            .tooltip(move |_window, cx| cx.new(|_| Tooltip::with_max_width(tip.clone(), px(320.0))).into())
            .child(badge)
            .into_any_element()
    } else {
        badge
    }
}

/// Render compact model capability badges (Neon/Argon, Claude 5.5 or Claude 4.6)
/// matching Antigravity-Manager v5.0.4 AccountCard.
fn render_model_capability_badges(account: &AntigravityAccount) -> Vec<gpui::AnyElement> {
    let caps = account.model_capabilities();
    let mut badges = Vec::new();
    let make_cap = |label: SharedString, fg_hex: u32, bg_rgba: u32, border_rgba: u32| -> gpui::AnyElement {
        div()
            .flex()
            .items_center()
            .px(px(5.5))
            .py(px(1.5))
            .rounded(px(4.0))
            .bg(crate::rgba_const(bg_rgba))
            .border_1()
            .border_color(crate::rgba_const(border_rgba))
            .text_size(px(9.5))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(gpui::rgb(fg_hex))
            .child(label)
            .into_any_element()
    };

    if caps.has_flagship {
        let label: SharedString = caps
            .flagship_label
            .unwrap_or_else(|| "Neon".to_string())
            .into();
        badges.push(make_cap(label, 0x8b5cf6, 0x8b5cf61f, 0x8b5cf652));
    }
    if caps.has_claude_55 {
        badges.push(make_cap(
            SharedString::from("Claude 5.5"),
            0xd97706,
            0xf59e0b1f,
            0xf59e0b52,
        ));
    } else if caps.has_claude_46 {
        badges.push(make_cap(
            SharedString::from("Claude 4.6"),
            0xb45309,
            0xf59e0b14,
            0xf59e0b38,
        ));
    }
    badges
}

/// Render an individual account card with credentials, tier, multi-client active badges (`APP` / `IDE` / `CLI`),
/// quota meters (`Gemini`, `Claude / GPT`, `Gemini 4 Argon`), and action buttons.
fn render_account_card(
    account: &AntigravityAccount,
    index: usize,
    active_clients: &ActiveClientsStatus,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let acc_id = account.id.clone();
    let email = account.email.clone();
    let is_classic_active = active_clients.is_classic(&acc_id);
    let is_ide_active = active_clients.is_ide(&acc_id);
    let is_agy_active = active_clients.is_agy(&acc_id);
    let is_active = is_classic_active || is_ide_active || is_agy_active;
    let is_disabled = account.disabled;

    let rank_num = index + 1;
    let is_this_being_dragged = matches!(
        ws.ui.drag_reorder,
        Some(crate::pages::DragReorderState::AntigravityAccount { from_index, .. }) if from_index == index
    );

    let drag_handle = div()
        .id(SharedString::from(format!("ag-drag-handle-{}", acc_id)))
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(6.0))
        .py(px(2.5))
        .rounded(px(5.0))
        .bg(if is_this_being_dragged {
            t.accent_subtle
        } else {
            t.row_hover
        })
        .border_1()
        .border_color(if is_this_being_dragged { t.accent.opacity(0.4) } else { t.card_border })
        .cursor_grab()
        .hover(|s| s.bg(t.row_selected).border_color(t.card_border_hover))
        .active(|s| s.cursor_grabbing())
        .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |ws, _, _, cx| {
            ws.ui.drag_reorder = Some(crate::pages::DragReorderState::AntigravityAccount {
                from_index: index,
                hover_index: Some(index),
            });
            cx.notify();
        }))
        .tooltip(move |_win, cx| {
            cx.new(|_| Tooltip::new(format!("第 {} 顺位 · 拖拽调整顺序", rank_num))).into()
        })
        .child(
            gpui::svg()
                .data(crate::icons::GRIP_VERTICAL_SVG)
                .size(px(12.0))
                .text_color(if is_this_being_dragged { t.accent } else { t.text_muted }),
        )
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(if is_this_being_dragged { t.accent } else { t.text_secondary })
                .child(format!("#{}", rank_num)),
        );

    // 1. Header row: Drag Handle + Email + Tier Badge + Multi-client Active Badges (APP / IDE / CLI) + Project ID
    let header_row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .flex_wrap()
                .child(drag_handle)
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(if is_disabled {
                            t.text_muted
                        } else {
                            t.text_primary
                        })
                        .child(display_email(&account.email, ws.settings.antigravity_mask_email)),
                )
                .child(render_tier_badge_with_tooltip(
                    &t,
                    account.get_effective_tier(),
                    format!("ag-tier-plus-{}", acc_id),
                    &i,
                ))
                .children(render_model_capability_badges(account))
                .when(is_classic_active, |s| {
                    s.child(render_client_active_badge(
                        format!("ag-badge-app-{}", acc_id),
                        "APP",
                        0x3b82f6,
                        0x3b82f61f,
                        0x3b82f659,
                        i.raw(
                            "当前 Antigravity APP (Classic) 正在使用此账号",
                            "Currently active in Antigravity APP (Classic)",
                        ),
                    ))
                })
                .when(is_ide_active, |s| {
                    s.child(render_client_active_badge(
                        format!("ag-badge-ide-{}", acc_id),
                        "IDE",
                        0x0ea5e9,
                        0x0ea5e91f,
                        0x0ea5e959,
                        i.raw(
                            "当前 Antigravity IDE 正在使用此账号",
                            "Currently active in Antigravity IDE",
                        ),
                    ))
                })
                .when(is_agy_active, |s| {
                    s.child(render_client_active_badge(
                        format!("ag-badge-cli-{}", acc_id),
                        "CLI",
                        0x10b981,
                        0x10b9811f,
                        0x10b98159,
                        i.raw(
                            "当前 Antigravity CLI (agy) 系统凭据实际生效的账号（新开终端将使用此账号）",
                            "Currently active in Antigravity CLI (agy) system credential store",
                        ),
                    ))
                })
                .when(is_disabled, |s| {
                    let disabled_reason = account.disabled_reason.clone();
                    let d_acc_id = acc_id.clone();
                    let mut badge = div()
                        .id(SharedString::from(format!("ag-disabled-badge-{}", d_acc_id)))
                        .flex()
                        .items_center()
                        .gap(px(4.5))
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(10.0))
                        .bg(t.danger_subtle)
                        .border_1()
                        .border_color(t.danger.opacity(0.35))
                        .text_size(px(11.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.danger)
                        .child(
                            div()
                                .size(px(5.5))
                                .rounded_full()
                                .bg(t.danger),
                        )
                        .child(i.t("antigravity.disabled"));

                    if let Some(reason) = disabled_reason {
                        badge = badge.tooltip(move |_window, cx| {
                            cx.new(|_| Tooltip::with_max_width(format!("禁用原因: {reason}"), px(320.0))).into()
                        });
                    }

                    s.child(badge)
                })
                .when_some(account.custom_label.as_ref(), |s, label| {
                    let trimmed = label.trim();
                    if trimmed.is_empty()
                        || trimmed.contains("Antigravity Manager")
                        || trimmed.contains("Manager")
                        || trimmed.contains("已从")
                        || trimmed.contains("迁移")
                        || trimmed.contains("导入")
                    {
                        return s;
                    }
                    s.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .px(px(5.0))
                            .py(px(1.5))
                            .rounded(px(4.0))
                            .bg(t.warning_subtle)
                            .text_size(px(10.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(t.warning)
                            .child(gpui::svg().data(TAG_SVG).size(px(9.5)).text_color(t.warning))
                            .child(trimmed.to_string()),
                    )
                }),
        );

    // 2. Below header row: Quota meters (left) + Actions (right)
    let account_for_details = account.clone();
    let account_for_device = account.clone();
    let account_id_for_label = acc_id.clone();
    let current_label = account.custom_label.clone();
    let r_token = account.refresh_token.clone();
    let account_for_export = account.clone();
    let del_id = acc_id.clone();
    let del_email = email.clone();

    let actions_column = div()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .items_end()
        .gap(px(4.0))
        // Row 1: Details, Device Fingerprint, Edit Label, Refresh Quota, Export, Copy Refresh Token, Toggle, Delete
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(render_action_icon_btn(
                    format!("details-{}", acc_id),
                    INFO_SVG,
                    i.t("antigravity.details"),
                    false,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        ws.ui.antigravity_details_account = Some(account_for_details.clone());
                        cx.notify();
                    },
                ))
                .child(render_action_icon_btn(
                    format!("device-{}", acc_id),
                    FINGERPRINT_SVG,
                    i.t("antigravity.device_fingerprint"),
                    false,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        let prof = account_for_device
                            .device_profile
                            .clone()
                            .unwrap_or_else(DeviceProfile::generate_random);
                        ws.ui.antigravity_device_account =
                            Some((account_for_device.clone(), prof));
                        cx.notify();
                    },
                ))
                .child(render_action_icon_btn(
                    format!("tag-{}", acc_id),
                    TAG_SVG,
                    i.t("antigravity.edit_label"),
                    false,
                    &t,
                    cx,
                    move |ws, _, window, cx| {
                        let initial = current_label.clone().unwrap_or_default();
                        let input = cx.new(|cx| {
                            let mut inp = TextInput::new("输入自定义备注/标签…", cx);
                            inp.set_text_silent(initial, cx);
                            inp
                        });
                        input.update(cx, |inp, cx| {
                            inp.focus_handle.focus(window, cx);
                            inp.start_blink(cx);
                        });
                        ws.ui.antigravity_editing_label =
                            Some((account_id_for_label.clone(), input));
                        cx.notify();
                    },
                ))
                .child({
                    let ref_id = acc_id.clone();
                    render_action_icon_btn_loading(
                        format!("refresh-{}", ref_id),
                        REFRESH_SVG,
                        i.t("antigravity.refresh_quota"),
                        false,
                        ws.ui.antigravity_refreshing_all
                            || ws.ui.antigravity_refreshing_ids.contains(&ref_id),
                        &t,
                        cx,
                        move |ws, _, _, cx| {
                            refresh_account_quota_action(&ref_id, ws, cx);
                        },
                    )
                })
                .child(render_action_icon_btn(
                    format!("export-{}", acc_id),
                    DOWNLOAD_SVG,
                    i.t("antigravity.export_credentials"),
                    false,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        export_account_action(&account_for_export, ws, cx);
                    },
                ))
                .child({
                    let token_clone = r_token.clone();
                    render_action_icon_btn(
                        format!("copy-{}", acc_id),
                        COPY_SVG,
                        i.t("antigravity.copy_refresh_token"),
                        false,
                        &t,
                        cx,
                        move |ws, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                token_clone.clone(),
                            ));
                            let msg = ws.i18n.t("antigravity.refresh_token_copied_to").to_string();
                            ws.ui.toast(msg, false);
                            cx.notify();
                        },
                    )
                }),
        )
        // Row 2: Client Switch Buttons (APP | IDE | CLI) + Enable/Disable + Delete
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.5))
                .child({
                    let switch_id = acc_id.clone();
                    render_client_switch_btn(
                        format!("switch-app-{}", switch_id),
                        ARROW_RIGHT_LEFT_SVG,
                        "APP",
                        i.t("antigravity.switch_to_antigravity_app"),
                        is_classic_active,
                        0x3b82f6,
                        0x3b82f624,
                        0x3b82f666,
                        &t,
                        cx,
                        move |ws, _, _, cx| {
                            switch_account_target_action(&switch_id, Some("classic"), ws, cx);
                        },
                    )
                })
                .child({
                    let switch_id = acc_id.clone();
                    render_client_switch_btn(
                        format!("switch-ide-{}", switch_id),
                        CODE_SVG,
                        "IDE",
                        i.t("antigravity.switch_to_antigravity_ide"),
                        is_ide_active,
                        0x0ea5e9,
                        0x0ea5e924,
                        0x0ea5e966,
                        &t,
                        cx,
                        move |ws, _, _, cx| {
                            switch_account_target_action(&switch_id, Some("ide"), ws, cx);
                        },
                    )
                })
                .child({
                    let switch_id = acc_id.clone();
                    render_client_switch_btn(
                        format!("switch-cli-{}", switch_id),
                        TERMINAL_SVG,
                        "CLI",
                        i.t("antigravity.switch_to_cli_agy"),
                        is_agy_active,
                        0x10b981,
                        0x10b98124,
                        0x10b98166,
                        &t,
                        cx,
                        move |ws, _, _, cx| {
                            switch_account_target_action(&switch_id, Some("agy"), ws, cx);
                        },
                    )
                })
                .child({
                    let tog_id = acc_id.clone();
                    render_action_icon_btn(
                        format!("toggle-{}", tog_id),
                        if is_disabled {
                            TOGGLE_LEFT_SVG
                        } else {
                            TOGGLE_RIGHT_SVG
                        },
                        if is_disabled {
                            i.t("antigravity.enable_account")
                        } else {
                            i.t("antigravity.disable_account")
                        },
                        false,
                        &t,
                        cx,
                        move |ws, _, _, cx| {
                            toggle_disabled_action(&tog_id, ws, cx);
                        },
                    )
                })
                .child(render_action_icon_btn(
                    format!("delete-{}", del_id),
                    TRASH_SVG,
                    i.t("antigravity.delete_account"),
                    true,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        delete_account_action(&del_id, &del_email, ws, cx);
                    },
                )),
        );

    let last_used_col = render_last_used_column(account.last_used, &t, &i);
    let quota = account.quota.as_ref();
    let lower_row = if let Some(q) = quota {
        if q.is_forbidden {
            let raw_reason = q.forbidden_reason.as_deref().unwrap_or("API 403 Forbidden");
            let parsed = parse_generic_error(raw_reason);
            let appeal_btn = parsed.action_url.as_ref().map(|url| {
                error_action_link_button(
                    format!("ag-appeal-btn-{}", account.id),
                    "前往申诉 ↗",
                    url.clone(),
                    &t,
                    cx,
                )
            });
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(error_strip_action(
                            format!("ag-quota-err-{}", account.id),
                            i.t("antigravity.quota_403"),
                            raw_reason,
                            &t,
                            cx,
                            appeal_btn,
                            |ws: &mut Workspace, _raw, cx| {
                                ws.ui.toast("已复制错误详情到剪贴板".to_string(), false);
                                cx.notify();
                            },
                        )),
                )
                .child(last_used_col)
                .child(actions_column)
        } else {
            let is_free_tier = account.get_tier().eq_ignore_ascii_case("FREE");
            let (gemini_data, claude_data, flagship_weekly) = extract_account_quotas(account);
            let col1_gemini = render_model_quota_column(
                "Gemini",
                crate::icons::GEMINI_SVG,
                &gemini_data,
                is_free_tier,
                &t,
                &i,
            );
            let col2_claude = render_model_quota_column(
                "Claude / GPT",
                crate::icons::CLAUDE_SVG,
                &claude_data,
                is_free_tier,
                &t,
                &i,
            );

            let quotas_container = div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(col1_gemini)
                .child(col2_claude)
                .when_some(flagship_weekly.as_ref(), |s, flagship_item| {
                    s.child(render_flagship_weekly_quota_bar(flagship_item, &t, &i))
                });

            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(quotas_container)
                .child(last_used_col)
                .child(actions_column)
        }
    } else {
        let uninit_view = div()
            .flex_1()
            .h(px(54.0))
            .flex()
            .items_center()
            .px(px(10.0))
            .rounded(px(6.0))
            .bg(t.sidebar_bg)
            .text_size(px(11.0))
            .text_color(t.text_muted)
            .child(i.t("antigravity.no_quota_data_yet"));

        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(uninit_view)
            .child(last_used_col)
            .child(actions_column)
    };

    div()
        .id(SharedString::from(format!("account-card-{}", account.id)))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(if is_this_being_dragged { t.card_bg.opacity(0.55) } else { t.card_bg })
        .border_1()
        .border_color(if is_this_being_dragged || is_active { t.accent } else { t.card_border })
        .shadow_xs()
        .when(is_this_being_dragged, |el| el.opacity(0.65))
        .on_mouse_move(cx.listener(move |ws, _, _, cx| {
            if let Some(crate::pages::DragReorderState::AntigravityAccount { from_index, hover_index }) = ws.ui.drag_reorder {
                if hover_index != Some(index) {
                    ws.ui.drag_reorder = Some(crate::pages::DragReorderState::AntigravityAccount {
                        from_index,
                        hover_index: Some(index),
                    });
                    cx.notify();
                }
            }
        }))
        .on_mouse_up(gpui::MouseButton::Left, cx.listener(move |ws, _, _, cx| {
            if let Some(crate::pages::DragReorderState::AntigravityAccount { from_index, hover_index }) = ws.ui.drag_reorder.take() {
                let to = hover_index.unwrap_or(index);
                if from_index != to {
                    ws.reorder_antigravity_account(from_index, to, cx);
                }
                cx.notify();
            }
        }))
        .child(header_row)
        .child(lower_row)
        .into_any_element()
}

/// Render the Account Details Dialog (displaying all specific models, thinking budgets, and quota groups).
pub fn render_account_details_dialog(
    account: &AntigravityAccount,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let store = ws.ui.antigravity_store.clone().unwrap_or_default();
    let active_clients = detect_active_clients_status(&ws.paths.home, &store);
    let is_classic_active = active_clients.is_classic(&account.id);
    let is_ide_active = active_clients.is_ide(&account.id);
    let is_agy_active = active_clients.is_agy(&account.id);

    let header_info = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .p(px(12.0))
        .rounded(px(8.0))
        .bg(t.input_bg)
        .border_1()
        .border_color(t.card_border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .flex_wrap()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(t.text_primary)
                        .child(display_email(&account.email, ws.settings.antigravity_mask_email)),
                )
                .child(render_tier_badge_with_tooltip(
                    &t,
                    account.get_effective_tier(),
                    format!("modal-tier-plus-{}", account.id),
                    &i,
                ))
                .children(render_model_capability_badges(account))
                .when(is_classic_active, |s| {
                    s.child(render_client_active_badge(
                        "modal-badge-app",
                        "APP",
                        0x3b82f6,
                        0x3b82f61f,
                        0x3b82f659,
                        "Antigravity APP (Classic)",
                    ))
                })
                .when(is_ide_active, |s| {
                    s.child(render_client_active_badge(
                        "modal-badge-ide",
                        "IDE",
                        0x0ea5e9,
                        0x0ea5e91f,
                        0x0ea5e959,
                        "Antigravity IDE",
                    ))
                })
                .when(is_agy_active, |s| {
                    s.child(render_client_active_badge(
                        "modal-badge-cli",
                        "CLI",
                        0x10b981,
                        0x10b9811f,
                        0x10b98159,
                        "Antigravity CLI (agy)",
                    ))
                })
                .when_some(account.project_id.as_ref(), |s, pid| {
                    s.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.text_muted)
                            .child(format!("项目: {}", pid)),
                    )
                }),
        );

    let quota = account.quota.as_ref();
    let models = quota.map(|q| &q.models[..]).unwrap_or(&[]);
    let disabled_models = quota.map(|q| &q.disabled_models[..]).unwrap_or(&[]);
    let display_groups: Vec<aitoolplus_core::antigravity::QuotaGroupInfo> = quota
        .map(|q| q.quota_groups.clone())
        .unwrap_or_default();

    let mut models_grid = div()
        .flex()
        .flex_col()
        .gap(px(8.0));

    if let Some(q) = quota {
        if q.is_forbidden {
            let raw_reason = q.forbidden_reason.as_deref().unwrap_or("API 403 Forbidden");
            let parsed = parse_generic_error(raw_reason);
            let appeal_btn = parsed.action_url.as_ref().map(|url| {
                let u = url.clone();
                button_l(
                    "ag-modal-appeal",
                    "前往官方申诉 ↗",
                    ButtonVariant::Danger,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        cx.open_url(&u);
                        ws.ui.toast("已在浏览器中打开官方申诉表单".to_string(), false);
                        cx.notify();
                    },
                )
            });

            models_grid = models_grid.child(error_banner(
                "ag-modal-err",
                "配额接口受限 (HTTP 403 Forbidden)",
                raw_reason,
                &t,
                cx,
                appeal_btn,
            ));
        }
    }

    if models.is_empty() {
        if quota.map(|q| !q.is_forbidden).unwrap_or(true) {
            models_grid = models_grid.child(
                div()
                    .p(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.5))
                    .text_color(t.text_muted)
                    .child(i.t("antigravity.no_detailed_model_quotas")),
            );
        }
    } else {
        let mut grid = div().flex().flex_wrap().gap(px(8.0));
        for m in models {
            let pct = m.percentage.clamp(0, 100);
            let bar_color = if pct > 50 {
                t.success
            } else if pct > 20 {
                t.warning
            } else {
                t.danger
            };
            let name = m.display_name.as_deref().unwrap_or(&m.name);
            let (reset_countdown, _) = format_time_remaining(&m.reset_time);

            grid = grid.child(
                div()
                    .w(px(260.0))
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(t.card_bg)
                    .border_1()
                    .border_color(t.card_border)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .child(name.to_string()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(bar_color)
                                    .child(format!("{}%", pct)),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(5.0))
                            .rounded(px(2.5))
                            .bg(t.card_border)
                            .overflow_hidden()
                            .child(
                                div()
                                    .w(gpui::relative(pct as f32 / 100.0))
                                    .h_full()
                                    .bg(bar_color)
                                    .rounded(px(2.5)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(10.5))
                            .text_color(t.text_muted)
                            .child(if reset_countdown.is_empty() {
                                div()
                            } else {
                                div().child(reset_countdown)
                            })
                            .when(m.supports_thinking, |s| {
                                s.child(
                                    div()
                                        .px(px(4.0))
                                        .py(px(1.0))
                                        .rounded(px(3.0))
                                        .bg(t.accent_subtle)
                                        .text_color(t.accent)
                                        .child("Thinking"),
                                )
                            }),
                    ),
            );
        }
        models_grid = models_grid.child(grid);
    }

    // Quota groups summary
    let mut groups_view = div().flex().flex_col().gap(px(8.0));
    if !display_groups.is_empty() {
        let mut grp_row = div().flex().items_center().gap(px(10.0)).flex_wrap();
        for g in &display_groups {
            let pct = (g.remaining_fraction * 100.0).round() as i32;
            let bar_color = if pct > 50 { t.success } else if pct > 20 { t.warning } else { t.danger };
            let (reset_cd, _) = format_time_remaining(&g.reset_time);
            grp_row = grp_row.child(
                div()
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .bg(t.input_bg)
                    .border_1()
                    .border_color(t.card_border)
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(t.text_secondary)
                            .child(format!("{} ({})", g.display_name, g.window)),
                    )
                    .when(!reset_cd.is_empty() && reset_cd != "—", |s| {
                        s.child(
                            div()
                                .text_size(px(10.5))
                                .text_color(t.text_muted)
                                .child(reset_cd),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(bar_color)
                            .child(format!("{}%", pct)),
                    ),
            );
        }
        groups_view = groups_view.child(grp_row);
    }

    let body = div()
        .id("account-details-scroll")
        .flex()
        .flex_col()
        .gap(px(14.0))
        .max_h(px(520.0))
        .overflow_y_scroll()
        .child(header_info)
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(t.text_secondary)
                .child(i.t("antigravity.all_model_detailed_quotas")),
        )
        .child(models_grid)
        .when(!disabled_models.is_empty(), |s| {
            let joined = disabled_models.join(", ");
            s.child(
                div()
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .bg(t.input_bg.opacity(0.6))
                    .border_1()
                    .border_color(t.card_border)
                    .text_size(px(11.0))
                    .text_color(t.text_muted)
                    .child(format!(
                        "{}: {}",
                        i.raw("未开放模型", "Disabled models"),
                        joined
                    )),
            )
        })
        .when(!display_groups.is_empty(), |s| {
            s.child(
                div()
                    .text_size(px(12.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(t.text_secondary)
                    .child(i.t("antigravity.quota_group_windows")),
            ).child(groups_view)
        })
        .child(
            div()
                .flex()
                .justify_end()
                .pt(px(10.0))
                .border_t_1()
                .border_color(t.card_border)
                .child(button_l(
                    "close-details-btn",
                    i.t("antigravity.close"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        ws.ui.antigravity_details_account = None;
                        cx.notify();
                    },
                )),
        );

    modal_scaffold_custom(
        &t,
        &format!("{} - {}", i.t("antigravity.account_details"), account.email),
        px(680.0),
        body.into_any_element(),
        cx,
        |ws, _, _, cx| {
            ws.ui.antigravity_details_account = None;
            cx.notify();
        },
    )
}

/// Render the Device Fingerprint Dialog.
pub fn render_device_fingerprint_dialog(
    account: &AntigravityAccount,
    profile: DeviceProfile,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let profile_for_copy = profile.clone();
    let profile_for_save = profile.clone();
    let account_id_for_save = account.id.clone();
    let account_for_regenerate = account.clone();

    let render_field = |name: &'static str, val: &str| -> gpui::AnyElement {
        let v_copy = val.to_string();
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(t.text_secondary)
                    .child(name),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(t.input_bg)
                    .border_1()
                    .border_color(t.card_border)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(px(12.0))
                            .font_family("Consolas, monospace")
                            .text_color(t.text_primary)
                            .child(val.to_string()),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("copy-{}", name)))
                            .cursor_pointer()
                            .p(px(2.0))
                            .hover(|h| h.opacity(0.8))
                            .child(gpui::svg().data(COPY_SVG).size(px(12.0)).text_color(t.text_muted))
                            .on_click(cx.listener(move |ws, _, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(v_copy.clone()));
                                ws.ui.toast(format!("已复制 {}", name), false);
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element()
    };

    let body = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(12.5))
                .text_color(t.text_secondary)
                .child(i.t("antigravity.device_fingerprints_isolate_ac")),
        )
        .child(render_field("Machine ID", &profile.machine_id))
        .child(render_field("Mac Machine ID", &profile.mac_machine_id))
        .child(render_field("Dev Device ID", &profile.dev_device_id))
        .child(render_field("SQM ID", &profile.sqm_id))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pt(px(12.0))
                .border_t_1()
                .border_color(t.card_border)
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(button_with_icon_l(
                            "btn-regen-fp",
                            WAND_SVG,
                            i.t("antigravity.generate_new"),
                            ButtonVariant::Secondary,
                            &t,
                            cx,
                            move |ws, _, _, cx| {
                                let new_prof = DeviceProfile::generate_random();
                                ws.ui.antigravity_device_account = Some((account_for_regenerate.clone(), new_prof));
                                ws.ui.toast(ws.i18n.t("antigravity.new_fingerprint_generated_clic").to_string(), false);
                                cx.notify();
                            },
                        ))
                        .child(button_with_icon_l(
                            "btn-copy-all-fp",
                            COPY_SVG,
                            i.t("antigravity.copy_all"),
                            ButtonVariant::Ghost,
                            &t,
                            cx,
                            move |ws, _, _, cx| {
                                if let Ok(json) = serde_json::to_string_pretty(&profile_for_copy) {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(json));
                                    ws.ui.toast(ws.i18n.t("antigravity.copied_device_profile_to").to_string(), false);
                                    cx.notify();
                                }
                            },
                        )),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(button_l(
                            "btn-close-fp",
                            i.t("antigravity.cancel"),
                            ButtonVariant::Secondary,
                            &t,
                            cx,
                            |ws, _, _, cx| {
                                ws.ui.antigravity_device_account = None;
                                cx.notify();
                            },
                        ))
                        .child(button_l(
                            "btn-save-fp",
                            i.t("antigravity.save_bind"),
                            ButtonVariant::Primary,
                            &t,
                            cx,
                            move |ws, _, _, cx| {
                                let app_data = ws.paths.app_data.clone();
                                if let Some(mut store) = ws.ui.antigravity_store.clone() {
                                    let _ = update_account_device_profile(&app_data, &mut store, &account_id_for_save, profile_for_save.clone());
                                    ws.ui.antigravity_store = Some(store);
                                    ws.ui.toast(ws.i18n.t("antigravity.device_fingerprint_bound_and").to_string(), false);
                                }
                                ws.ui.antigravity_device_account = None;
                                cx.notify();
                            },
                        )),
                ),
        );

    modal_scaffold(
        &t,
        &format!("{} - {}", i.t("antigravity.device_fingerprint"), account.email),
        body.into_any_element(),
        cx,
        |ws, _, _, cx| {
            ws.ui.antigravity_device_account = None;
            cx.notify();
        },
    )
}

/// Render the Custom Label Edit Dialog.
pub fn render_label_edit_dialog(
    account_id: &str,
    input: gpui::Entity<TextInput>,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;
    let acc_id_save = account_id.to_string();
    let acc_id_clear = account_id.to_string();
    let input_for_save = input.clone();

    let body = div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .text_size(px(12.5))
                .text_color(t.text_secondary)
                .child(i.t("antigravity.set_a_custom_label")),
        )
        .child(input_container(&t, input))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pt(px(10.0))
                .border_t_1()
                .border_color(t.card_border)
                .child(button_l(
                    "btn-clear-label",
                    i.t("antigravity.clear_label"),
                    ButtonVariant::Danger,
                    &t,
                    cx,
                    move |ws, _, _, cx| {
                        let app_data = ws.paths.app_data.clone();
                        if let Some(mut store) = ws.ui.antigravity_store.clone() {
                            let _ = update_account_label(&app_data, &mut store, &acc_id_clear, None);
                            ws.ui.antigravity_store = Some(store);
                            ws.ui.toast(ws.i18n.t("antigravity.label_cleared").to_string(), false);
                        }
                        ws.ui.antigravity_editing_label = None;
                        cx.notify();
                    },
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(button_l(
                            "btn-cancel-label",
                            i.t("antigravity.cancel"),
                            ButtonVariant::Secondary,
                            &t,
                            cx,
                            |ws, _, _, cx| {
                                ws.ui.antigravity_editing_label = None;
                                cx.notify();
                            },
                        ))
                        .child(button_l(
                            "btn-save-label",
                            i.t("antigravity.save"),
                            ButtonVariant::Primary,
                            &t,
                            cx,
                            move |ws, _, _, cx| {
                                let text = input_for_save.read(cx).text().trim().to_string();
                                let app_data = ws.paths.app_data.clone();
                                if let Some(mut store) = ws.ui.antigravity_store.clone() {
                                    let val = if text.is_empty() { None } else { Some(text) };
                                    let _ = update_account_label(&app_data, &mut store, &acc_id_save, val);
                                    ws.ui.antigravity_store = Some(store);
                                    ws.ui.toast(ws.i18n.t("antigravity.label_saved").to_string(), false);
                                }
                                ws.ui.antigravity_editing_label = None;
                                cx.notify();
                            },
                        )),
                ),
        );

    modal_scaffold(
        &t,
        &i.t("antigravity.edit_custom_label"),
        body.into_any_element(),
        cx,
        |ws, _, _, cx| {
            ws.ui.antigravity_editing_label = None;
            cx.notify();
        },
    )
}

// ---------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------

/// Open Add Account modal dialog.
pub fn open_add_account_dialog(
    ws: &mut Workspace,
    _window: &mut gpui::Window,
    cx: &mut Context<Workspace>,
) {
    let manual_code = cx.new(|cx| TextInput::new("粘贴回调链接或 Code…", cx));
    let refresh_token = cx.new(|cx| {
        let mut ta = TextArea::new(
            "在此处粘贴您的 Refresh Token 或凭证 JSON (支持批量)\n\n支持格式:\n1. 单个 Token (1//...)\n2. RT JSON 凭证文件内容 (含 refresh_token 字段)\n3. JSON 数组 (含 refresh_token 字段)\n4. 任意包含 Token 的文本 (自动提取)",
            cx,
        );
        ta.set_syntax_mode(crate::text_area::SyntaxMode::Json, cx);
        ta.set_max_lines(12, cx);
        ta
    });
    let custom_label = cx.new(|cx| TextInput::new("自定义备注（可选）…", cx));

    let mut state = AntigravityDialogState {
        active_tab: AntigravityDialogTab::OAuth,
        oauth_url: None,
        redirect_uri: None,
        oauth_url_copied: false,
        manual_code,
        refresh_token: refresh_token.clone(),
        custom_label,
        auth_status: None,
        is_authorizing: false,
        error_message: None,
        session: None,
    };

    // Pre-generate OAuth URL when dialog opens on OAuth tab (matching Antigravity-Manager prepare_oauth_url)
    match OAuthServerSession::start() {
        Ok(s) => {
            state.oauth_url = Some(s.auth_url.clone());
            state.redirect_uri = Some(s.redirect_uri.clone());
            let session_arc = std::sync::Arc::new(s);
            state.session = Some(session_arc.clone());
            start_oauth_listener_background(session_arc, ws, cx);
        }
        Err(e) => {
            tracing::warn!("Failed to pre-generate OAuth URL: {}", e);
        }
    }

    ws.ui.antigravity_dialog = Some(state);
    cx.notify();
}

/// Render the Add Account modal dialog.
pub fn render_add_account_dialog(
    state: &AntigravityDialogState,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> gpui::AnyElement {
    let t = ws.theme.clone();
    let i = ws.i18n;

    let tab_oauth = i.t("antigravity.oauth_auth");
    let tab_token = i.t("antigravity.refresh_token");
    let tab_import = i.t("antigravity.import_from_db");

    let is_oauth = state.active_tab == AntigravityDialogTab::OAuth;
    let is_token = state.active_tab == AntigravityDialogTab::Token;
    let is_import = state.active_tab == AntigravityDialogTab::Import;

    let active_tab_border = if t.is_dark {
        t.card_border_hover
    } else {
        t.card_border
    };

    let tab_bar = div()
        .grid()
        .grid_cols(3)
        .gap(px(3.0))
        .p(px(3.0))
        .rounded(px(9.0))
        .bg(t.tab_bar_bg)
        .border_1()
        .border_color(t.sidebar_border)
        .mb(px(12.0))
        .child(
            div()
                .id("ag-tab-oauth")
                .cursor_pointer()
                .py(px(6.0))
                .px(px(10.0))
                .rounded(px(7.0))
                .text_size(px(12.5))
                .font_weight(if is_oauth { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::MEDIUM })
                .text_center()
                .when(is_oauth, |s| {
                    s.bg(t.tab_active_bg)
                        .border_1()
                        .border_color(active_tab_border)
                        .text_color(t.text_primary)
                        .shadow_xs()
                })
                .when(!is_oauth, |s| {
                    s.border_1()
                        .border_color(gpui::transparent_black())
                        .text_color(t.text_secondary)
                        .hover(|h| h.text_color(t.text_primary).bg(t.row_hover))
                })
                .on_click(cx.listener(|ws, _, _, cx| {
                    if let Some(d) = &mut ws.ui.antigravity_dialog {
                        d.active_tab = AntigravityDialogTab::OAuth;
                        d.error_message = None;
                        // If no active session, start one
                        if d.session.is_none() || d.session.as_ref().map(|s| s.is_cancelled()).unwrap_or(false) {
                            if let Ok(s) = OAuthServerSession::start() {
                                d.oauth_url = Some(s.auth_url.clone());
                                d.redirect_uri = Some(s.redirect_uri.clone());
                                let session_arc = std::sync::Arc::new(s);
                                d.session = Some(session_arc.clone());
                                start_oauth_listener_background(session_arc, ws, cx);
                            }
                        }
                        cx.notify();
                    }
                }))
                .child(tab_oauth),
        )
        .child(
            div()
                .id("ag-tab-token")
                .cursor_pointer()
                .py(px(6.0))
                .px(px(10.0))
                .rounded(px(7.0))
                .text_size(px(12.5))
                .font_weight(if is_token { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::MEDIUM })
                .text_center()
                .when(is_token, |s| {
                    s.bg(t.tab_active_bg)
                        .border_1()
                        .border_color(active_tab_border)
                        .text_color(t.text_primary)
                        .shadow_xs()
                })
                .when(!is_token, |s| {
                    s.border_1()
                        .border_color(gpui::transparent_black())
                        .text_color(t.text_secondary)
                        .hover(|h| h.text_color(t.text_primary).bg(t.row_hover))
                })
                .on_click(cx.listener(|ws, _, _, cx| {
                    if let Some(d) = &mut ws.ui.antigravity_dialog {
                        d.active_tab = AntigravityDialogTab::Token;
                        d.error_message = None;
                        if let Some(s) = &d.session {
                            s.cancel();
                        }
                        cx.notify();
                    }
                }))
                .child(tab_token),
        )
        .child(
            div()
                .id("ag-tab-import")
                .cursor_pointer()
                .py(px(6.0))
                .px(px(10.0))
                .rounded(px(7.0))
                .text_size(px(12.5))
                .font_weight(if is_import { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::MEDIUM })
                .text_center()
                .when(is_import, |s| {
                    s.bg(t.tab_active_bg)
                        .border_1()
                        .border_color(active_tab_border)
                        .text_color(t.text_primary)
                        .shadow_xs()
                })
                .when(!is_import, |s| {
                    s.border_1()
                        .border_color(gpui::transparent_black())
                        .text_color(t.text_secondary)
                        .hover(|h| h.text_color(t.text_primary).bg(t.row_hover))
                })
                .on_click(cx.listener(|ws, _, _, cx| {
                    if let Some(d) = &mut ws.ui.antigravity_dialog {
                        d.active_tab = AntigravityDialogTab::Import;
                        d.error_message = None;
                        if let Some(s) = &d.session {
                            s.cancel();
                        }
                        cx.notify();
                    }
                }))
                .child(tab_import),
        );

    // Status alert message
    let status_strip = if let Some(ref status) = state.auth_status {
        Some(
            div()
                .p(px(10.0))
                .rounded(px(8.0))
                .bg(t.row_hover)
                .border_1()
                .border_color(t.card_border)
                .text_size(px(12.0))
                .text_color(t.text_secondary)
                .child(status.clone())
        )
    } else {
        None
    };

    // Error strip
    let error_strip = if let Some(ref err) = state.error_message {
        let dismiss_btn = icon_button_svg(
            "btn-dismiss-dlg-err",
            X_SVG,
            i.t("antigravity.close"),
            false,
            &t,
            cx,
            |ws, _, _, cx| {
                if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
                    d.error_message = None;
                }
                cx.notify();
            },
        );
        Some(error_strip(
            "ag-dlg-error-msg",
            i.t("antigravity.failed"),
            err,
            &t,
            cx,
            Some(dismiss_btn),
        ))
    } else {
        None
    };

    let content = match state.active_tab {
        AntigravityDialogTab::OAuth => {
            // Tab 1: OAuth 授权
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .py(px(2.0))
                // Soft rounded circle Globe header (matching AddAccountDialog.tsx)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .text_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(56.0))
                                .h(px(56.0))
                                .rounded_full()
                                .bg(t.accent_subtle)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(svg_icon(GLOBE_SVG, px(28.0), t.accent)),
                        )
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
                                        .child(i.t("antigravity.recommended_method")),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.text_secondary)
                                        .child(i.t("antigravity.will_open_default_browser")),
                                ),
                        ),
                )
                // Action Button: "开始 OAuth 授权"
                .child(
                    button_with_icon_loading_l(
                        "ag-btn-start-oauth",
                        GLOBE_SVG,
                        i.t("antigravity.start_oauth_login"),
                        ButtonVariant::Primary,
                        state.is_authorizing,
                        &t,
                        cx,
                        |ws, _, _, cx| {
                            start_browser_oauth_action(ws, cx);
                        },
                    )
                )
                // Pre-generated OAuth link dashed box (matching AddAccountDialog.tsx)
                .when_some(state.oauth_url.as_ref(), |s, url| {
                    let url_copy = url.clone();
                    let is_copied = state.oauth_url_copied;
                    s.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.text_secondary)
                                    .child(i.t("antigravity.authorization_link")),
                            )
                            .child(
                                div()
                                    .id("ag-card-auth-url")
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(t.input_bg)
                                    .border_1()
                                    .border_color(t.card_border)
                                    .on_click(cx.listener({
                                        let url_copy = url_copy.clone();
                                        move |ws, _, _, cx| {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(url_copy.clone()));
                                            if let Some(d) = &mut ws.ui.antigravity_dialog {
                                                d.oauth_url_copied = true;
                                            }
                                            ws.ui.toast(ws.i18n.t("antigravity.copied_link").to_string(), false);
                                            cx.notify();
                                        }
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .flex_1()
                                            .overflow_hidden()
                                            .child(svg_icon(
                                                if is_copied { CHECK_SVG } else { COPY_SVG },
                                                px(12.0),
                                                if is_copied { gpui::rgb(0x10b981) } else { t.text_muted },
                                            ))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .font_family("Consolas, monospace")
                                                    .text_color(t.text_muted)
                                                    .line_clamp(1)
                                                    .child(url.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(if is_copied { gpui::rgb(0x10b981) } else { t.accent })
                                            .child(if is_copied {
                                                i.t("antigravity.copied")
                                            } else {
                                                i.t("antigravity.copy_link")
                                            }),
                                    ),
                            )
                            .child(
                                button_with_icon_l(
                                    "ag-btn-finish-oauth",
                                    CHECK_SVG,
                                    i.t("antigravity.i_have_authorized_continue"),
                                    ButtonVariant::Secondary,
                                    &t,
                                    cx,
                                    |ws, _, _, cx| {
                                        complete_oauth_flow_action(ws, cx);
                                    },
                                )
                            ),
                    )
                })
                // Manual code entry
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .pt(px(10.0))
                        .border_t_1()
                        .border_color(t.card_border)
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(t.text_muted)
                                .child(i.t("antigravity.browser_did_not_redirect")),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .child(input_container(&t, state.manual_code.clone())),
                                )
                                .child(
                                    button_l(
                                        "ag-btn-manual-code-submit",
                                        i.t("antigravity.submit"),
                                        ButtonVariant::Primary,
                                        &t,
                                        cx,
                                        |ws, _, _, cx| {
                                            submit_manual_code_action(ws, cx);
                                        },
                                    )
                                ),
                        ),
                )
        }
        AntigravityDialogTab::Token => {
            // Tab 2: Token / JSON (Multi-line input with syntax highlighting & live JSON syntax validation)
            let raw_text = state.refresh_token.read(cx).text().trim().to_string();
            let json_err_banner = if raw_text.starts_with('{') || raw_text.starts_with('[') {
                match serde_json::from_str::<serde_json::Value>(&raw_text) {
                    Err(err) => {
                        state.refresh_token.update(cx, |ed, _| {
                            ed.error_location = Some((err.line(), err.column()));
                        });
                        Some(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .p(px(6.0))
                                .rounded(px(6.0))
                                .bg(crate::rgba_const(0xef44441a))
                                .border_1()
                                .border_color(crate::rgba_const(0xef44444d))
                                .child(crate::icons::svg_icon(
                                    ALERT_SVG,
                                    px(13.0),
                                    crate::rgba_const(0xef4444ff),
                                ))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(crate::rgba_const(0xef4444ff))
                                        .child(i.raw(
                                            &format!("JSON 语法错误 (第 {} 行，第 {} 列): {}", err.line(), err.column(), err),
                                            &format!("JSON syntax error (line {}, col {}): {}", err.line(), err.column(), err),
                                        )),
                                ),
                        )
                    }
                    Ok(_) => {
                        state.refresh_token.update(cx, |ed, _| {
                            ed.error_location = None;
                        });
                        None
                    }
                }
            } else {
                state.refresh_token.update(cx, |ed, _| {
                    ed.error_location = None;
                });
                None
            };

            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .bg(t.card_bg)
                        .border_1()
                        .border_color(t.card_border)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(t.text_primary)
                                        .child(i.t("antigravity.refresh_token")),
                                ),
                        )
                        .child(textarea_container(&t, state.refresh_token.clone()))
                        .when_some(json_err_banner, |s, b| s.child(b))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(t.text_muted)
                                .child(i.t("antigravity.hint_supports_pasting_multiple")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(t.text_secondary)
                                .child(i.t("antigravity.custom_label_optional")),
                        )
                        .child(input_container(&t, state.custom_label.clone())),
                )
        }
        AntigravityDialogTab::Import => {
            // Tab 3: 从数据库导入
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                // Scheme A: 自动扫描本地已登录账号
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(svg_icon(DATABASE_SVG, px(16.0), t.accent))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.text_primary)
                                        .child(i.t("antigravity.scheme_a_auto_scan")),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(t.text_secondary)
                                .child(i.t("antigravity.automatically_scans_system_key")),
                        )
                        .child(
                            button_with_icon_l(
                                "ag-btn-scan-local-db",
                                CHECK_SVG,
                                i.t("antigravity.import_all_local_logged"),
                                ButtonVariant::Primary,
                                &t,
                                cx,
                                |ws, _, _, cx| {
                                    import_all_local_accounts_action(ws, cx);
                                },
                            )
                        )
                        .child(
                            button_with_icon_l(
                                "ag-btn-custom-db",
                                DATABASE_SVG,
                                i.t("antigravity.import_custom_db_state"),
                                ButtonVariant::Secondary,
                                &t,
                                cx,
                                |ws, _, _, cx| {
                                    import_custom_db_picker_action(ws, cx);
                                },
                            )
                        ),
                )
                // Divider
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(div().flex_1().h(px(1.0)).bg(t.card_border))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(t.text_muted)
                                .child(i.t("antigravity.or")),
                        )
                        .child(div().flex_1().h(px(1.0)).bg(t.card_border)),
                )
                // Scheme B: 从旧版数据文件导入
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(svg_icon(HISTORY_SVG, px(16.0), t.accent))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.text_primary)
                                        .child(i.t("antigravity.scheme_b_import_from")),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(t.text_secondary)
                                .child(i.t("antigravity.scans_antigravity_agent_direct")),
                        )
                        .child(
                            button_with_icon_l(
                                "ag-btn-import-v1",
                                HISTORY_SVG,
                                i.t("antigravity.import_from_legacy_backup"),
                                ButtonVariant::Secondary,
                                &t,
                                cx,
                                |ws, _, _, cx| {
                                    import_v1_backup_action(ws, cx);
                                },
                            )
                        ),
                )
        }
    };

    let body = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(tab_bar)
        .when_some(status_strip, |s, st| s.child(st))
        .when_some(error_strip, |s, er| s.child(er))
        .child(content)
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .mt(px(8.0))
                .child(button_l(
                    "ag-dlg-cancel",
                    i.t("antigravity.cancel"),
                    ButtonVariant::Secondary,
                    &t,
                    cx,
                    |ws, _, _, cx| {
                        if let Some(d) = &ws.ui.antigravity_dialog {
                            if let Some(s) = &d.session {
                                s.cancel();
                            }
                        }
                        ws.ui.antigravity_dialog = None;
                        cx.notify();
                    },
                ))
                .when(is_token, |s| {
                    s.child(button_with_icon_loading_l(
                        "ag-dlg-submit-token-batch",
                        CHECK_SVG,
                        i.t("antigravity.confirm_add"),
                        ButtonVariant::Primary,
                        state.is_authorizing,
                        &t,
                        cx,
                        |ws, _, _, cx| {
                            submit_batch_refresh_token_action(ws, cx);
                        },
                    ))
                }),
        );

    modal_scaffold_custom(
        &t,
        &i.t("antigravity.add_account"),
        px(520.0),
        body.into_any_element(),
        cx,
        |ws, _, _, cx| {
            if let Some(d) = &ws.ui.antigravity_dialog {
                if let Some(s) = &d.session {
                    s.cancel();
                }
            }
            ws.ui.antigravity_dialog = None;
            cx.notify();
        },
    )
}

/// Start Google OAuth authorization in default browser.
fn start_browser_oauth_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let state = match ws.ui.antigravity_dialog.as_mut() {
        Some(s) => s,
        None => return,
    };
    if state.is_authorizing {
        return;
    }
    state.is_authorizing = true;
    state.auth_status = Some(ws.i18n.t("antigravity.opened_browser_for_authorizati").to_string());
    state.error_message = None;

    if let Some(ref url) = state.oauth_url {
        open_browser(url);
    } else {
        match OAuthServerSession::start() {
            Ok(s) => {
                let url = s.auth_url.clone();
                state.oauth_url = Some(url.clone());
                state.redirect_uri = Some(s.redirect_uri.clone());
                let session_arc = std::sync::Arc::new(s);
                state.session = Some(session_arc.clone());
                open_browser(&url);
                start_oauth_listener_background(session_arc, ws, cx);
            }
            Err(e) => {
                state.is_authorizing = false;
                state.error_message = Some(format!("启动本地监听失败: {}", e));
            }
        }
    }
    cx.notify();
}

/// User clicked "I have authorized, continue"
fn complete_oauth_flow_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
        d.is_authorizing = true;
        d.auth_status = Some(ws.i18n.t("antigravity.waiting_for_oauth_callback").to_string());
    }
    cx.notify();
}

/// Listen for OAuth loopback callback in background
fn start_oauth_listener_background(
    session: std::sync::Arc<OAuthServerSession>,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) {
    let weak = cx.entity().downgrade();
    let app_data = ws.paths.app_data.clone();
    let session_redirect_uri = session.redirect_uri.clone();

    cx.spawn(async move |_this, cx| {
        let exchange_result = cx.background_spawn(async move {
            let code = session.wait_for_code(Duration::from_secs(300))?;
            let (access_token, refresh_token, expires_in, has_aicode) = exchange_auth_code(&code, &session_redirect_uri)?;
            let expiry_timestamp = Utc::now().timestamp() + expires_in;

            let user_info = fetch_user_info(&access_token)?;
            let (project_id, tier, raw_tier) = fetch_project_and_tier_with_raw(&access_token);
            let mut quota = fetch_quota(&access_token, project_id.as_deref(), None).ok();
            if let Some(q) = &mut quota {
                if let Some(t) = &tier {
                    q.subscription_tier = Some(t.clone());
                }
                if let Some(rt) = raw_tier {
                    q.raw_tier = Some(rt);
                }
            }

            let mut account = AntigravityAccount::new(
                uuid::Uuid::new_v4().to_string(),
                user_info.email,
                access_token,
                refresh_token,
                expiry_timestamp,
            );
            account.name = user_info.name;
            account.picture = user_info.picture;
            account.project_id = project_id;
            account.tier = tier;
            account.quota = quota;
            account.ensure_subscription_tier();

            Ok::<(AntigravityAccount, bool), String>((account, has_aicode))
        }).await;

        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            match exchange_result {
                Ok((account, has_aicode)) => {
                    let email = account.email.clone();
                    let mut store = ws.ui.antigravity_store.clone().unwrap_or_default();
                    if let Some(pos) = store.accounts.iter().position(|a| a.email == email) {
                        store.accounts[pos] = account;
                    } else {
                        store.accounts.push(account);
                    }
                    let _ = save_store(&app_data, &store);
                    ws.ui.antigravity_store = Some(store);
                    ws.ui.antigravity_dialog = None;

                    let msg = if !has_aicode {
                        ws.i18n.raw(
                            &format!("已添加账号：{}（⚠ 提示：Google 授权时未勾选 AI Code 权限，可能导致 CLI 提示权限不足，建议在卡片上重新授权并勾选全选）", email),
                            &format!("Account added: {} (⚠ Warning: AI Code scope was not granted during Google consent)", email),
                        ).to_string()
                    } else {
                        ws.i18n.raw(
                            &format!("已成功添加账号：{}（点击卡片上的【CLI】或【IDE】按钮即可切换激活）", email),
                            &format!("Account added: {} (Click [CLI] or [IDE] on the card to activate)", email),
                        ).to_string()
                    };
                    ws.ui.toast(msg, !has_aicode);
                }
                Err(e) => {
                    if e != "OAuth authorization cancelled." {
                        if let Some(d) = &mut ws.ui.antigravity_dialog {
                            d.is_authorizing = false;
                            d.error_message = Some(format!("授权失败: {}", e));
                            d.auth_status = None;
                        }
                    }
                }
            }
            cx.notify();
        });
    }).detach();
}

/// Submit manual OAuth authorization code or callback URL.
fn submit_manual_code_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let state = match &ws.ui.antigravity_dialog {
        Some(s) => s,
        None => return,
    };
    let raw_input = state.manual_code.read(cx).text().trim().to_string();
    if raw_input.is_empty() {
        if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
            d.error_message = Some(ws.i18n.t("antigravity.please_enter_the_callback").to_string());
        }
        cx.notify();
        return;
    }

    let code = extract_oauth_code(&raw_input);
    let redirect_uri = state.redirect_uri.clone().unwrap_or_else(|| "http://localhost:0/oauth-callback".to_string());
    let app_data = ws.paths.app_data.clone();
    let weak = cx.entity().downgrade();

    if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
        d.auth_status = Some(ws.i18n.t("antigravity.validating_code_and_fetching").to_string());
        d.error_message = None;
    }
    cx.notify();

    cx.spawn(async move |_this, cx| {
        let exchange_result = cx.background_spawn(async move {
            let (access_token, refresh_token, expires_in, has_aicode) = exchange_auth_code(&code, &redirect_uri)?;
            let expiry_timestamp = Utc::now().timestamp() + expires_in;

            let user_info = fetch_user_info(&access_token)?;
            let (project_id, tier, raw_tier) = fetch_project_and_tier_with_raw(&access_token);
            let mut quota = fetch_quota(&access_token, project_id.as_deref(), None).ok();
            if let Some(q) = &mut quota {
                if let Some(t) = &tier {
                    q.subscription_tier = Some(t.clone());
                }
                if let Some(rt) = raw_tier {
                    q.raw_tier = Some(rt);
                }
            }

            let mut account = AntigravityAccount::new(
                uuid::Uuid::new_v4().to_string(),
                user_info.email,
                access_token,
                refresh_token,
                expiry_timestamp,
            );
            account.name = user_info.name;
            account.picture = user_info.picture;
            account.project_id = project_id;
            account.tier = tier;
            account.quota = quota;
            account.ensure_subscription_tier();

            Ok::<(AntigravityAccount, bool), String>((account, has_aicode))
        }).await;

        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            match exchange_result {
                Ok((account, has_aicode)) => {
                    let email = account.email.clone();
                    let mut store = ws.ui.antigravity_store.clone().unwrap_or_default();
                    if let Some(pos) = store.accounts.iter().position(|a| a.email == email) {
                        store.accounts[pos] = account;
                    } else {
                        store.accounts.push(account);
                    }
                    let _ = save_store(&app_data, &store);
                    ws.ui.antigravity_store = Some(store);
                    ws.ui.antigravity_dialog = None;

                    let msg = if !has_aicode {
                        ws.i18n.raw(
                            &format!("已添加账号：{}（⚠ 提示：Google 授权时未勾选 AI Code 权限，可能导致 CLI 提示权限不足，建议在卡片上重新授权并勾选全选）", email),
                            &format!("Account added: {} (⚠ Warning: AI Code scope was not granted during Google consent)", email),
                        ).to_string()
                    } else {
                        ws.i18n.raw(
                            &format!("已成功添加账号：{}（点击卡片上的【CLI】或【IDE】按钮即可切换激活）", email),
                            &format!("Account added: {} (Click [CLI] or [IDE] on the card to activate)", email),
                        ).to_string()
                    };
                    ws.ui.toast(msg, !has_aicode);
                }
                Err(e) => {
                    if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
                        d.error_message = Some(format!("手动提交失败: {}", e));
                        d.auth_status = None;
                    }
                }
            }
            cx.notify();
        });
    }).detach();
}

/// Submit batch refresh tokens (Tab 2)
fn submit_batch_refresh_token_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let state = match ws.ui.antigravity_dialog.as_ref() {
        Some(s) => s,
        None => return,
    };
    if state.is_authorizing {
        return;
    }
    let raw_input = state.refresh_token.read(cx).text().trim().to_string();
    let custom_label = state.custom_label.read(cx).text().trim().to_string();
    let label_opt = if custom_label.is_empty() { None } else { Some(custom_label) };

    let tokens = extract_tokens_from_text(&raw_input);
    if tokens.is_empty() {
        if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
            d.error_message = Some(ws.i18n.t("antigravity.please_provide_a_valid").to_string());
        }
        cx.notify();
        return;
    }

    if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
        d.is_authorizing = true;
        d.auth_status = Some(ws.i18n.raw(
            &format!("正在导入第 1/{} 个账户…", tokens.len()),
            &format!("Importing 1/{} accounts…", tokens.len()),
        ).to_string());
        d.error_message = None;
    }
    cx.notify();

    let weak = cx.entity().downgrade();
    let app_data = ws.paths.app_data.clone();

    cx.spawn(async move |_this, cx| {
        let total = tokens.len();
        let (success_count, fail_count, imported_accounts) = cx
            .background_spawn(async move {
                let mut success_count = 0;
                let mut fail_count = 0;
                let mut imported_accounts = Vec::new();
                for token in tokens {
                    match build_account_from_refresh_token(&token, None, label_opt.clone()) {
                        Ok(acc) => {
                            success_count += 1;
                            imported_accounts.push(acc);
                        }
                        Err(e) => {
                            tracing::warn!("Failed to import token: {}", e);
                            fail_count += 1;
                        }
                    }
                }
                (success_count, fail_count, imported_accounts)
            })
            .await;

        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            if !imported_accounts.is_empty() {
                let mut store = ws.ui.antigravity_store.clone().unwrap_or_default();
                for acc in imported_accounts {
                    if let Some(pos) = store.accounts.iter().position(|a| a.email == acc.email) {
                        store.accounts[pos] = acc;
                    } else {
                        store.accounts.push(acc);
                    }
                }
                let _ = save_store(&app_data, &store);
                ws.ui.antigravity_store = Some(store);
            }

            if success_count == total {
                ws.ui.antigravity_dialog = None;
                let msg = ws.i18n.raw(
                    &format!("成功导入 {} 个账户", success_count),
                    &format!("Successfully imported {} accounts", success_count),
                ).to_string();
                ws.ui.toast(msg, false);
            } else if success_count > 0 {
                if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
                    d.is_authorizing = false;
                    d.auth_status = Some(ws.i18n.raw(
                        &format!("导入完成: {} 个成功, {} 个失败", success_count, fail_count),
                        &format!("Import finished: {} succeeded, {} failed", success_count, fail_count),
                    ).to_string());
                }
            } else {
                if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
                    d.is_authorizing = false;
                    d.auth_status = None;
                    d.error_message = Some(ws.i18n.t("antigravity.import_failed_token_could").to_string());
                }
            }
            cx.notify();
        });
    }).detach();
}

/// One-click scan all local accounts from candidate DBs (state.vscdb), keyring, and legacy files
fn import_all_local_accounts_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
        d.is_authorizing = true;
        d.auth_status = Some(ws.i18n.t("antigravity.scanning_local_accounts").to_string());
        d.error_message = None;
    }
    cx.notify();

    let weak = cx.entity().downgrade();
    let home_dir = ws.paths.home.clone();
    let app_data = ws.paths.app_data.clone();

    cx.spawn(async move |_this, cx| {
        let result = cx.background_spawn(async move {
            import_all_local_accounts(&home_dir)
        }).await;

        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            match result {
                Ok(accounts) => {
                    let count = accounts.len();
                    let mut store = ws.ui.antigravity_store.clone().unwrap_or_default();
                    for acc in accounts {
                        if let Some(pos) = store.accounts.iter().position(|a| a.email == acc.email) {
                            store.accounts[pos] = acc;
                        } else {
                            store.accounts.push(acc);
                        }
                    }
                    sync_store_active_flags(&ws.paths.home, &mut store);
                    let _ = save_store(&app_data, &store);
                    ws.ui.antigravity_store = Some(store);
                    ws.ui.antigravity_dialog = None;

                    let msg = ws.i18n.raw(
                        &format!("成功导入 {} 个账户", count),
                        &format!("Successfully imported {} accounts", count),
                    ).to_string();
                    ws.ui.toast(msg, false);
                }
                Err(e) => {
                    if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
                        d.is_authorizing = false;
                        d.auth_status = None;
                        d.error_message = Some(e);
                    }
                }
            }
            cx.notify();
        });
    }).detach();
}

/// Open file picker for custom state.vscdb and import
fn import_custom_db_picker_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let weak = cx.entity().downgrade();
    let app_data = ws.paths.app_data.clone();

    cx.spawn(async move |_this, cx| {
        let picked = cx.background_spawn(async move {
            rfd::FileDialog::new()
                .set_title("选择 Antigravity state.vscdb 数据库文件")
                .add_filter("VSCode DB (*.vscdb)", &["vscdb"])
                .add_filter("所有文件 (*.*)", &["*"])
                .pick_file()
        }).await;

        let Some(path) = picked else { return };

        let result = cx.background_spawn(async move {
            import_from_custom_db_path(&path)
        }).await;

        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            match result {
                Ok(acc) => {
                    let email = acc.email.clone();
                    let mut store = ws.ui.antigravity_store.clone().unwrap_or_default();
                    if let Some(pos) = store.accounts.iter().position(|a| a.email == email) {
                        store.accounts[pos] = acc;
                    } else {
                        store.accounts.push(acc);
                    }
                    let _ = save_store(&app_data, &store);
                    ws.ui.antigravity_store = Some(store);
                    ws.ui.antigravity_dialog = None;

                    let msg = ws.i18n.raw(
                        &format!("成功导入账户：{}", email),
                        &format!("Successfully imported: {}", email),
                    ).to_string();
                    ws.ui.toast(msg, false);
                }
                Err(e) => {
                    if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
                        d.error_message = Some(format!("导入自定义数据库失败: {}", e));
                    }
                }
            }
            cx.notify();
        });
    }).detach();
}

/// Import accounts from V1 / legacy backup (~/.antigravity-agent)
fn import_v1_backup_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
        d.is_authorizing = true;
        d.auth_status = Some(ws.i18n.t("antigravity.scanning_legacy_backup_data").to_string());
        d.error_message = None;
    }
    cx.notify();

    let weak = cx.entity().downgrade();
    let home_dir = ws.paths.home.clone();
    let app_data = ws.paths.app_data.clone();

    cx.spawn(async move |_this, cx| {
        let result = cx.background_spawn(async move {
            import_from_v1_backup(&home_dir)
        }).await;

        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            match result {
                Ok(accounts) => {
                    let count = accounts.len();
                    let mut store = ws.ui.antigravity_store.clone().unwrap_or_default();
                    for acc in accounts {
                        if let Some(pos) = store.accounts.iter().position(|a| a.email == acc.email) {
                            store.accounts[pos] = acc;
                        } else {
                            store.accounts.push(acc);
                        }
                    }
                    sync_store_active_flags(&ws.paths.home, &mut store);
                    let _ = save_store(&app_data, &store);
                    ws.ui.antigravity_store = Some(store);
                    ws.ui.antigravity_dialog = None;

                    let msg = ws.i18n.raw(
                        &format!("成功导入 {} 个账户", count),
                        &format!("Successfully imported {} accounts", count),
                    ).to_string();
                    ws.ui.toast(msg, false);
                }
                Err(e) => {
                    if let Some(d) = ws.ui.antigravity_dialog.as_mut() {
                        d.is_authorizing = false;
                        d.auth_status = None;
                        d.error_message = Some(e);
                    }
                }
            }
            cx.notify();
        });
    }).detach();
}

/// Import all accounts from Antigravity Manager (~/.antigravity_tools).
pub(super) fn import_from_manager_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    if ws.ui.antigravity_manager_importing {
        return;
    }
    let home = ws.paths.home.clone();
    let app_data = ws.paths.app_data.clone();
    let weak = cx.entity().downgrade();

    ws.ui.antigravity_manager_importing = true;
    ws.ui.toast(
        ws.i18n.t("antigravity.importing_accounts_from_antigr"),
        false,
    );
    cx.notify();

    cx.spawn(async move |_this, cx| {
        let result = cx.background_spawn(async move {
            aitoolplus_core::antigravity::import_from_antigravity_manager(&home)
        }).await;

        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            ws.ui.antigravity_manager_importing = false;
            match result {
                Ok(imported) => {
                    let count = imported.len();
                    let mut store = ws.ui.antigravity_store.clone().unwrap_or_default();
                    for acc in imported {
                        if let Some(pos) = store.accounts.iter().position(|a| a.email == acc.email) {
                            store.accounts[pos] = acc;
                        } else {
                            store.accounts.push(acc);
                        }
                    }
                    sync_store_active_flags(&ws.paths.home, &mut store);
                    let _ = save_store(&app_data, &store);
                    ws.ui.antigravity_store = Some(store);

                    let msg = ws.i18n.raw(
                        &format!("成功从 Antigravity Manager 导入 {} 个账号！", count),
                        &format!("Successfully imported {} accounts from Antigravity Manager!", count),
                    ).to_string();
                    ws.ui.toast(msg, false);
                }
                Err(e) => {
                    let msg = format!("从 Antigravity Manager 导入失败: {}", e);
                    ws.ui.toast(msg, true);
                }
            }
            cx.notify();
        });
    }).detach();
}

/// Refresh quota for a single account.
fn refresh_account_quota_action(account_id: &str, ws: &mut Workspace, cx: &mut Context<Workspace>) {
    if ws.ui.antigravity_refreshing_all || ws.ui.antigravity_refreshing_ids.contains(account_id) {
        return;
    }
    let account_id = account_id.to_string();
    let app_data = ws.paths.app_data.clone();
    let weak = cx.entity().downgrade();

    let account = match ws.ui.antigravity_store.as_ref().and_then(|s| s.get_account(&account_id)) {
        Some(a) => a.clone(),
        None => return,
    };

    ws.ui.antigravity_refreshing_ids.insert(account_id.clone());
    cx.notify();

    ws.ui.toast(
        ws.i18n.raw(&format!("正在刷新 {} 的用量…", account.email), &format!("Refreshing quota for {}…", account.email)),
        false,
    );
    cx.notify();

    cx.spawn(async move |_this, cx| {
        let result = cx.background_spawn(async move {
            let mut acc = account;
            aitoolplus_core::antigravity::ensure_fresh_token(&mut acc)?;
            // Always query loadCodeAssist for authoritative project_id & subscription tier
            let (project_id, tier, raw_tier) = fetch_project_and_tier_with_raw(&acc.access_token);
            if project_id.is_some() {
                acc.project_id = project_id;
            }
            if tier.is_some() {
                acc.tier = tier.clone();
            }
            let mut quota = fetch_quota(&acc.access_token, acc.project_id.as_deref(), acc.quota.as_ref())?;
            if let Some(ref t) = acc.tier {
                quota.subscription_tier = Some(t.clone());
            }
            if raw_tier.is_some() {
                quota.raw_tier = raw_tier;
            }
            acc.quota = Some(quota);
            acc.ensure_subscription_tier();
            Ok::<AntigravityAccount, String>(acc)
        }).await;

        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            ws.ui.antigravity_refreshing_ids.remove(&account_id);
            match result {
                Ok(acc) => {
                    let mut store = ws.ui.antigravity_store.clone().unwrap_or_default();
                    if let Some(pos) = store.accounts.iter().position(|a| a.id == account_id) {
                        store.accounts[pos] = acc;
                        sync_store_active_flags(&ws.paths.home, &mut store);
                        let _ = save_store(&app_data, &store);
                        ws.ui.antigravity_store = Some(store);
                    }
                    let msg = ws.i18n.t("antigravity.quota_refreshed").to_string();
                    ws.ui.toast(msg, false);
                }
                Err(e) => {
                    let msg = format!("刷新配额失败: {}", e);
                    ws.ui.toast(msg, true);
                }
            }
            cx.notify();
        });
    }).detach();
}

/// Refresh quotas for all accounts in parallel.
fn refresh_all_quotas_action(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let store = match ws.ui.antigravity_store.clone() {
        Some(s) => s,
        None => return,
    };

    if store.accounts.is_empty() || ws.ui.antigravity_refreshing_all {
        return;
    }

    ws.ui.antigravity_refreshing_all = true;
    cx.notify();

    let accounts_to_refresh = store.accounts.clone();
    let app_data = ws.paths.app_data.clone();
    let home_dir = ws.paths.home.clone();
    let weak = cx.entity().downgrade();

    ws.ui.toast(
        ws.i18n.t("antigravity.refreshing_all_account_quotas"),
        false,
    );
    cx.notify();

    cx.spawn(async move |_this, cx| {
        let updated_accounts = cx.background_spawn(async move {
            let mut s = aitoolplus_core::antigravity::AntigravityStore {
                accounts: accounts_to_refresh,
                ..Default::default()
            };
            aitoolplus_core::antigravity::refresh_all_quotas(&mut s);
            s.accounts
        }).await;

        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            ws.ui.antigravity_refreshing_all = false;
            if let Some(s) = &mut ws.ui.antigravity_store {
                s.accounts = updated_accounts;
                sync_store_active_flags(&home_dir, s);
                let _ = save_store(&app_data, s);
            }
            ws.settings.last_antigravity_refresh_time = Some(chrono::Utc::now().to_rfc3339());
            (ws.callbacks.save_settings)(&ws.settings);
            let msg = ws.i18n.t("antigravity.all_account_quotas_refreshed").to_string();
            ws.ui.toast(msg, false);
            cx.notify();
        });
    }).detach();
}

/// Switch active account with optional target (classic, IDE, CLI).
fn switch_account_target_action(
    account_id: &str,
    target: Option<&str>,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) {
    let home = ws.paths.home.clone();
    let app_data = ws.paths.app_data.clone();
    let mut store = match ws.ui.antigravity_store.clone() {
        Some(s) => s,
        None => return,
    };

    let account_email = store.get_account(account_id).map(|a| a.email.clone()).unwrap_or_default();
    let weak = cx.entity().downgrade();
    let account_id_str = account_id.to_string();
    let target_owned = target.map(String::from);

    let target_name = match target {
        Some("ide") => "IDE",
        Some("agy") => "CLI (agy)",
        _ => "App",
    };
    let target_name_en = match target {
        Some("ide") => "IDE",
        Some("agy") => "CLI (agy)",
        _ => "App",
    };

    ws.ui.toast(
        ws.i18n.raw(
            &format!("正在切换账号到 {}：{}…", target_name, account_email),
            &format!("Switching account to {} for: {}…", target_name_en, account_email),
        ),
        false,
    );
    cx.notify();

    cx.spawn(async move |_this, cx| {
        let account_id_ui = account_id_str.clone();
        let is_agy_target = matches!(target_owned.as_deref(), Some("agy" | "cli"));
        let result = cx.background_spawn(async move {
            switch_account_target(&home, &app_data, &mut store, &account_id_str, target_owned.as_deref())?;
            // agy, Classic 2.0+, and IDE 2.6.0+ all share the `gemini:antigravity` Keyring entry,
            // so any running `agy` CLI process may overwrite Keyring when its token refreshes.
            let running_agy_count = count_running_agy_processes();
            Ok::<(AntigravityStore, String, usize), String>((store, account_email, running_agy_count))
        }).await;

        let _ = weak.update(cx, |ws: &mut Workspace, cx| {
            match result {
                Ok((new_store, email, running_agy_count)) => {
                    ws.ui.antigravity_store = Some(new_store);
                    if is_agy_target && ws.settings.antigravity_lock_cli {
                        ws.settings.antigravity_locked_cli_account_id = Some(account_id_ui.clone());
                        (ws.callbacks.save_settings)(&ws.settings);
                    }
                    let lock_active = is_agy_target && ws.settings.antigravity_lock_cli;
                    let msg = if running_agy_count > 0 && lock_active {
                        ws.i18n.raw(
                            &format!(
                                "已切换 {} 活动账号并更新锁定为：{}（检测到 {} 个运行中的 agy 会话，CLI 锁定将自动拦截旧会话回写）",
                                target_name, email, running_agy_count
                            ),
                            &format!(
                                "Switched {} account & CLI lock to: {} ({} running agy sessions detected; CLI lock will auto-restore drift)",
                                target_name_en, email, running_agy_count
                            ),
                        ).to_string()
                    } else if running_agy_count > 0 {
                        ws.i18n.raw(
                            &format!(
                                "已切换 {} 活动账号为：{}（注意：检测到 {} 个运行中的 agy 终端会话，旧会话刷新 Token 时可能会把旧账号写回系统凭据）",
                                target_name, email, running_agy_count
                            ),
                            &format!(
                                "Switched {} active account to: {} (Note: {} running agy sessions may still use and write back their previous credentials)",
                                target_name_en, email, running_agy_count
                            ),
                        ).to_string()
                    } else {
                        ws.i18n.raw(
                            &format!("已成功切换 {} 活动账号为：{}", target_name, email),
                            &format!("Switched {} active account to: {}", target_name_en, email),
                        ).to_string()
                    };
                    ws.ui.toast(msg, false);
                }
                Err(e) => {
                    let msg = format!("切换账号失败: {}", e);
                    ws.ui.toast(msg, true);
                }
            }
            cx.notify();
        });
    }).detach();
}

/// Switch active account (defaults to classic).
#[allow(dead_code)]
fn switch_account_action(account_id: &str, ws: &mut Workspace, cx: &mut Context<Workspace>) {
    switch_account_target_action(account_id, None, ws, cx);
}

/// Toggle account disabled state.
fn toggle_disabled_action(account_id: &str, ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let app_data = ws.paths.app_data.clone();
    let mut store = match ws.ui.antigravity_store.clone() {
        Some(s) => s,
        None => return,
    };

    match toggle_account_disabled(&app_data, &mut store, account_id) {
        Ok(disabled) => {
            if disabled
                && ws.settings.antigravity_locked_cli_account_id.as_deref() == Some(account_id)
            {
                ws.settings.antigravity_locked_cli_account_id = None;
                (ws.callbacks.save_settings)(&ws.settings);
            }
            let msg = if disabled {
                ws.i18n.t("antigravity.account_disabled").to_string()
            } else {
                ws.i18n.t("antigravity.account_enabled").to_string()
            };
            ws.ui.antigravity_store = Some(store);
            ws.ui.toast(msg, false);
        }
        Err(e) => {
            let msg = format!("操作失败: {}", e);
            ws.ui.toast(msg, true);
        }
    }
    cx.notify();
}

/// Export account credentials as JSON to clipboard.
fn export_account_action(account: &AntigravityAccount, ws: &mut Workspace, cx: &mut Context<Workspace>) {
    match serde_json::to_string_pretty(account) {
        Ok(json) => {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(json));
            let msg = ws.i18n.raw(
                &format!("已将账号 {} 凭据复制到剪贴板（JSON）", account.email),
                &format!("Copied credentials for {} to clipboard (JSON)", account.email),
            ).to_string();
            ws.ui.toast(msg, false);
        }
        Err(e) => {
            let msg = format!("导出账号凭据失败: {}", e);
            ws.ui.toast(msg, true);
        }
    }
    cx.notify();
}

/// Delete an account.
fn delete_account_action(
    account_id: &str,
    email: &str,
    ws: &mut Workspace,
    cx: &mut Context<Workspace>,
) {
    let i = ws.i18n;
    let title = i.t("antigravity.delete_antigravity_account").to_string();
    let message = i.raw(
        &format!("确定要删除账号「{}」吗？此操作不会影响您的 Google 账号本身。", email),
        &format!("Are you sure you want to delete '{}'? This will not affect your Google account.", email),
    ).to_string();

    ws.ui.confirm = Some(ConfirmState {
        title,
        message,
        action: ConfirmAction::DeleteAntigravityAccount {
            id: account_id.to_string(),
        },
    });
    cx.notify();
}

#[cfg(test)]
mod tests {
    use super::*;
    use aitoolplus_core::antigravity::{AntigravityAccount, AntigravityQuota, QuotaGroupInfo};

    #[test]
    fn test_extract_family_quotas_normal() {
        let mut account = AntigravityAccount::new(
            "acc-1".into(),
            "normal@example.com".into(),
            "access".into(),
            "refresh".into(),
            Utc::now().timestamp() + 3600,
        );
        let mut quota = AntigravityQuota::default();
        quota.quota_groups = vec![
            QuotaGroupInfo {
                display_name: "Gemini Models".into(),
                window: "5h".into(),
                remaining_fraction: 1.0,
                reset_time: "2026-09-22T14:45:12Z".into(),
                bucket_id: Some("gemini-5h".into()),
            },
            QuotaGroupInfo {
                display_name: "Gemini Models".into(),
                window: "weekly".into(),
                remaining_fraction: 0.85,
                reset_time: "2026-09-28T14:45:12Z".into(),
                bucket_id: Some("gemini-weekly".into()),
            },
            QuotaGroupInfo {
                display_name: "Claude and GPT models".into(),
                window: "5h".into(),
                remaining_fraction: 0.50,
                reset_time: "2026-09-22T14:45:12Z".into(),
                bucket_id: Some("3p-5h".into()),
            },
            QuotaGroupInfo {
                display_name: "Claude and GPT models".into(),
                window: "weekly".into(),
                remaining_fraction: 0.90,
                reset_time: "2026-09-28T14:45:12Z".into(),
                bucket_id: Some("3p-weekly".into()),
            },
        ];
        account.quota = Some(quota);

        let (gemini, claude) = extract_family_quotas(&account);

        let g_5h = gemini.five_hour.unwrap();
        assert_eq!(g_5h.percentage, 100);
        assert!(!g_5h.is_weekly_constrained);

        let g_w = gemini.weekly.unwrap();
        assert_eq!(g_w.percentage, 85);

        let c_5h = claude.five_hour.unwrap();
        assert_eq!(c_5h.percentage, 50);
        assert!(!c_5h.is_weekly_constrained);

        let c_w = claude.weekly.unwrap();
        assert_eq!(c_w.percentage, 90);
    }

    #[test]
    fn test_extract_family_quotas_weekly_constrained() {
        let mut account = AntigravityAccount::new(
            "acc-2".into(),
            "constrained@example.com".into(),
            "access".into(),
            "refresh".into(),
            Utc::now().timestamp() + 3600,
        );
        let future_reset = (Utc::now() + chrono::Duration::days(3)).to_rfc3339();
        let mut quota = AntigravityQuota::default();
        quota.quota_groups = vec![
            QuotaGroupInfo {
                display_name: "Gemini Models".into(),
                window: "5h".into(),
                remaining_fraction: 1.0, // 5-hour rolling bucket is 100%
                reset_time: "2026-09-22T14:45:12Z".into(),
                bucket_id: Some("gemini-5h".into()),
            },
            QuotaGroupInfo {
                display_name: "Gemini Models".into(),
                window: "weekly".into(),
                remaining_fraction: 0.0, // Weekly bucket is 0.0% (exhausted)
                reset_time: future_reset.clone(),
                bucket_id: Some("gemini-weekly".into()),
            },
        ];
        account.quota = Some(quota);

        let (gemini, _claude) = extract_family_quotas(&account);

        let g_5h = gemini.five_hour.unwrap();
        // Constraint: when weekly is 0%, 5h is forced to 0% and marked is_weekly_constrained
        assert!(g_5h.is_weekly_constrained);
        assert_eq!(g_5h.percentage, 0);
        assert_eq!(g_5h.weekly_reset_time, future_reset);
        assert_eq!(g_5h.reset_time, future_reset);

        let g_w = gemini.weekly.unwrap();
        assert_eq!(g_w.percentage, 0);
    }

    #[test]
    fn test_mask_email_privacy() {
        assert_eq!(mask_email("unifangg@gmail.com"), "uni***@gmail.com");
        assert_eq!(mask_email("ggvoking@gmail.com"), "ggv***@gmail.com");
        assert_eq!(mask_email("a@b.com"), "a***@b.com");
        assert_eq!(mask_email("ab@c.org"), "a***@c.org");
        assert_eq!(mask_email("invalid"), "inv***");
    }

    #[test]
    fn test_extract_account_quotas_with_argon_and_free_tier() {
        // 1. PRO account with explicit Gemini 4 Argon weekly bucket
        let mut pro_acc = AntigravityAccount::new(
            "acc-pro".into(),
            "pro@example.com".into(),
            "access".into(),
            "refresh".into(),
            Utc::now().timestamp() + 3600,
        );
        pro_acc.tier = Some("PRO".into());
        let mut pro_quota = AntigravityQuota::default();
        pro_quota.quota_groups = vec![
            QuotaGroupInfo {
                display_name: "Gemini Models".into(),
                window: "5h".into(),
                remaining_fraction: 0.90,
                reset_time: "2026-10-24T12:00:00Z".into(),
                bucket_id: Some("gemini-5h".into()),
            },
            QuotaGroupInfo {
                display_name: "Gemini Models".into(),
                window: "weekly".into(),
                remaining_fraction: 0.80,
                reset_time: "2026-10-30T12:00:00Z".into(),
                bucket_id: Some("gemini-weekly".into()),
            },
            QuotaGroupInfo {
                display_name: "Gemini 4 Argon".into(),
                window: "weekly".into(),
                remaining_fraction: 0.65,
                reset_time: "2026-10-30T12:00:00Z".into(),
                bucket_id: Some("argon-weekly".into()),
            },
        ];
        pro_acc.quota = Some(pro_quota);

        let (gemini, _claude, flagship) = extract_account_quotas(&pro_acc);
        assert_eq!(gemini.five_hour.unwrap().percentage, 90);
        assert_eq!(gemini.weekly.unwrap().percentage, 80);
        let flagship_item = flagship.expect("Dedicated Argon weekly quota should be extracted");
        assert_eq!(flagship_item.label, "Gemini 4 Argon");
        assert_eq!(flagship_item.percentage, 65);
        assert_eq!(flagship_item.reset_time, "2026-10-30T12:00:00Z");

        // 1b. Dedicated Gemini 4 Neon bucket produces "Gemini 4 Neon"
        let mut neon_acc = pro_acc.clone();
        if let Some(ref mut q) = neon_acc.quota {
            q.quota_groups[2] = QuotaGroupInfo {
                display_name: "Gemini 4 Neon".into(),
                window: "weekly".into(),
                remaining_fraction: 0.72,
                reset_time: "2026-10-30T12:00:00Z".into(),
                bucket_id: Some("neon-weekly".into()),
            };
        }
        let (_g_n, _c_n, neon_flagship) = extract_account_quotas(&neon_acc);
        let neon_item = neon_flagship.expect("Dedicated Neon weekly quota should be extracted");
        assert_eq!(neon_item.label, "Gemini 4 Neon");
        assert_eq!(neon_item.percentage, 72);

        // 2. FREE account: only weekly quota should be populated (no 5h window, no dedicated G4 bar)
        let mut free_acc = AntigravityAccount::new(
            "acc-free".into(),
            "free@example.com".into(),
            "access".into(),
            "refresh".into(),
            Utc::now().timestamp() + 3600,
        );
        free_acc.tier = Some("FREE".into());
        let mut free_quota = AntigravityQuota::default();
        free_quota.models.push(aitoolplus_core::antigravity::ModelQuotaInfo {
            name: "gemini-3-flash".into(),
            display_name: Some("Gemini 3 Flash".into()),
            percentage: 75,
            reset_time: "2026-10-30T00:00:00Z".into(),
            supports_thinking: false,
            recommended: true,
        });
        free_acc.quota = Some(free_quota);

        let (free_gemini, _free_claude, free_flagship) = extract_account_quotas(&free_acc);
        assert!(free_gemini.five_hour.is_none());
        assert_eq!(free_gemini.weekly.unwrap().percentage, 75);
        assert!(free_flagship.is_none());

        // 3. PRO account with gemini-4-argon-high in models and ONLY general Gemini + 3P groups
        //    must return flagship == None (Argon merged into general Gemini pool).
        let mut pro_merged_acc = AntigravityAccount::new(
            "acc-pro-merged".into(),
            "pro-merged@example.com".into(),
            "access".into(),
            "refresh".into(),
            Utc::now().timestamp() + 3600,
        );
        pro_merged_acc.tier = Some("PRO".into());
        let mut pro_merged_quota = AntigravityQuota::default();
        pro_merged_quota.models.push(aitoolplus_core::antigravity::ModelQuotaInfo {
            name: "gemini-4-argon-high".into(),
            display_name: Some("Gemini 4 Argon (High)".into()),
            percentage: 90,
            reset_time: "2026-10-24T12:00:00Z".into(),
            supports_thinking: true,
            recommended: true,
        });
        pro_merged_quota.quota_groups = vec![
            QuotaGroupInfo {
                display_name: "Gemini Models".into(),
                window: "5h".into(),
                remaining_fraction: 1.0,
                reset_time: "2026-10-24T12:00:00Z".into(),
                bucket_id: Some("gemini-5h".into()),
            },
            QuotaGroupInfo {
                display_name: "Gemini Models".into(),
                window: "weekly".into(),
                remaining_fraction: 0.90,
                reset_time: "2026-10-30T12:00:00Z".into(),
                bucket_id: Some("gemini-weekly".into()),
            },
        ];
        pro_merged_acc.quota = Some(pro_merged_quota);

        let (_g, _c, merged_flagship) = extract_account_quotas(&pro_merged_acc);
        assert!(
            merged_flagship.is_none(),
            "Argon merged into general Gemini pool must not synthesize a dedicated 3rd quota bar"
        );
    }

    #[test]
    fn test_3p_zero_defense_and_tier_filter_plus_vs_pro() {
        let mk_model = |name: &str| aitoolplus_core::antigravity::ModelQuotaInfo {
            name: name.into(),
            display_name: None,
            percentage: 100,
            reset_time: String::new(),
            supports_thinking: true,
            recommended: true,
        };

        // 3P zero defense: Gemini-only models should not render Claude/GPT quota even with a stale 3p group
        let mut gemini_only = AntigravityAccount::new(
            "acc-g-only".into(),
            "g-only@example.com".into(),
            "at".into(),
            "rt".into(),
            Utc::now().timestamp() + 3600,
        );
        gemini_only.tier = Some("PRO".into());
        let mut g_quota = AntigravityQuota::default();
        g_quota.models = vec![mk_model("gemini-4-neon-high")];
        g_quota.quota_groups = vec![
            QuotaGroupInfo {
                display_name: "Gemini Models".into(),
                window: "5h".into(),
                remaining_fraction: 0.8,
                reset_time: String::new(),
                bucket_id: Some("gemini-5h".into()),
            },
            QuotaGroupInfo {
                display_name: "Claude and GPT models".into(),
                window: "5h".into(),
                remaining_fraction: 0.9,
                reset_time: String::new(),
                bucket_id: Some("3p-5h".into()),
            },
        ];
        gemini_only.quota = Some(g_quota);
        let (gem, cla, _) = extract_account_quotas(&gemini_only);
        assert!(gem.five_hour.is_some());
        assert!(cla.five_hour.is_none());
        assert!(cla.weekly.is_none());

        // Tier filter: Pro vs Plus vs Ultra vs Free
        let mut full_pro = gemini_only.clone();
        full_pro.quota.as_mut().unwrap().models.push(mk_model("claude-opus-5-5-high"));

        let mut ai_plus = AntigravityAccount::new(
            "acc-plus".into(),
            "plus@example.com".into(),
            "at".into(),
            "rt".into(),
            Utc::now().timestamp() + 3600,
        );
        ai_plus.tier = Some("PRO".into());
        ai_plus.quota = Some(AntigravityQuota {
            models: vec![
                mk_model("gemini-3.8-flash-high"),
                mk_model("claude-sonnet-4-6"),
                mk_model("gpt-oss-120b-medium"),
            ],
            ..Default::default()
        });

        assert!(account_matches_tier(&full_pro, AntigravityTierFilter::Pro));
        assert!(!account_matches_tier(&full_pro, AntigravityTierFilter::Plus));
        assert!(!account_matches_tier(&ai_plus, AntigravityTierFilter::Pro));
        assert!(account_matches_tier(&ai_plus, AntigravityTierFilter::Plus));
        assert!(!account_matches_tier(&ai_plus, AntigravityTierFilter::Free));
    }
}

