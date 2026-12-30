//! Domain & async operations extending `AppStore` for Phase 2 & 3 pages.
//! All disk, SQLite, and network work runs inside `blocking(...)`.

use std::path::PathBuf;
use std::sync::Arc;

use aitoolplus_core::ToolId;
use aitoolplus_core::antigravity;
use aitoolplus_core::backup;
use aitoolplus_core::gateway::{
    self, GatewayCliKey, GatewayProxyMode, GatewayServer, GatewaySettings, RequestLogStore,
};
use aitoolplus_core::mcp::{self, McpServer, McpServerType};
use aitoolplus_core::opencode_addons::{self, AddonKind, AddonProfile};
use aitoolplus_core::session::{self, SessionMeta};
use aitoolplus_core::session_search;
use aitoolplus_core::skills::{self, StoreSkillItem};
use aitoolplus_core::usage::UsageDb;
use nsh_core::prelude::*;
use serde_json::Value;

use crate::store::{
    AppStore, BackupFileEntry, ConfirmAction, ConfirmModal, Page, UsageSubTab,
};

fn upsert_account(st: &mut antigravity::AntigravityStore, acc: antigravity::AntigravityAccount) {
    if let Some(existing) = st
        .accounts
        .iter_mut()
        .find(|e| e.id == acc.id || (!acc.email.is_empty() && e.email.eq_ignore_ascii_case(&acc.email)))
    {
        let keep_label = existing.custom_label.clone();
        let keep_device = existing.device_profile.clone();
        let keep_id = existing.id.clone();
        *existing = acc;
        existing.id = keep_id;
        if existing.custom_label.is_none() {
            existing.custom_label = keep_label;
        }
        if existing.device_profile.is_none() {
            existing.device_profile = keep_device;
        }
    } else {
        st.accounts.push(acc);
    }
}

fn complete_oauth_exchange(
    app_data: &std::path::Path,
    code: &str,
    redirect_uri: &str,
) -> Result<antigravity::AntigravityStore, String> {
    let (access_token, refresh_token, expiry, _is_new) =
        antigravity::exchange_auth_code(code, redirect_uri)?;
    let user = antigravity::fetch_user_info(&access_token)?;
    let (project_id, tier, raw_tier) = antigravity::fetch_project_and_tier_with_raw(&access_token);
    let id = uuid::Uuid::new_v4().to_string();
    let mut acc = antigravity::AntigravityAccount::new(
        id,
        user.email,
        access_token,
        refresh_token,
        expiry,
    );
    acc.name = user.name;
    acc.project_id = project_id.clone();
    if let Ok(mut q) = antigravity::fetch_quota(&acc.access_token, project_id.as_deref(), None) {
        if q.subscription_tier.is_none() {
            q.subscription_tier = tier;
        }
        if q.raw_tier.is_none() {
            q.raw_tier = raw_tier;
        }
        acc.quota = Some(q);
    }
    acc.ensure_subscription_tier();
    let mut st = antigravity::load_store(app_data);
    upsert_account(&mut st, acc);
    antigravity::save_store(app_data, &st)?;
    Ok(st)
}

impl AppStore {
    // -----------------------------------------------------------------------
    // Phase 2A: Antigravity
    // -----------------------------------------------------------------------

    pub fn load_antigravity(&self) {
        if self.ag_loading.get_untracked() {
            return;
        }
        self.ag_loading.set(true);
        let paths = self.paths();
        let store_sig = self.ag_store;
        let loaded_sig = self.ag_loaded;
        let loading_sig = self.ag_loading;
        self.spawn_app(async move {
            let res = blocking(move || {
                let mut st = antigravity::load_store(&paths.app_data);
                antigravity::sync_store_active_flags(&paths.home, &mut st);
                st
            })
            .await;
            if let Ok(st) = res {
                store_sig.set(Some(st));
                loaded_sig.set(true);
            }
            loading_sig.set(false);
        });
    }

    pub fn load_antigravity_sessions(&self) {
        self.load_sessions(crate::store::SessionScope::Antigravity);
    }

    pub fn refresh_antigravity_account(&self, id: String) {
        if self.ag_refreshing_ids.with_untracked(|s| s.contains(&id)) {
            return;
        }
        let Some(acc) = self.ag_store.with_untracked(|st| {
            st.as_ref().and_then(|s| s.get_account(&id).cloned())
        }) else {
            return;
        };
        self.ag_refreshing_ids.update(|s| {
            s.insert(id.clone());
        });
        let paths = self.paths();
        let store_sig = self.ag_store;
        let ids_sig = self.ag_refreshing_ids;
        let app = *self;
        self.spawn_app(async move {
            let id_for_task = id.clone();
            let res = blocking(move || -> Result<antigravity::AntigravityAccount, String> {
                let mut updated = acc;
                if updated.is_token_expiring() {
                    let (tok, exp) = antigravity::refresh_access_token(&updated.refresh_token)?;
                    updated.access_token = tok;
                    updated.expiry_timestamp = exp;
                }
                let q = antigravity::fetch_quota(
                    &updated.access_token,
                    updated.project_id.as_deref(),
                    updated.quota.as_ref(),
                )?;
                updated.quota = Some(q);
                updated.ensure_subscription_tier();
                let mut st = antigravity::load_store(&paths.app_data);
                if let Some(target) = st.get_account_mut(&id_for_task) {
                    *target = updated.clone();
                }
                let _ = antigravity::save_store(&paths.app_data, &st);
                Ok(updated)
            })
            .await;
            ids_sig.update(|s| {
                s.remove(&id);
            });
            match res {
                Ok(Ok(updated)) => {
                    store_sig.update(|st| {
                        if let Some(s) = st.as_mut()
                            && let Some(target) = s.get_account_mut(&id)
                        {
                            *target = updated;
                        }
                    });
                    app.show_toast(app.raw("配额已刷新", "Quota refreshed"), false);
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn catch_up_antigravity_if_due(&self) {
        if !self.ag_loaded.get_untracked() {
            self.load_antigravity();
            return;
        }
        let (auto_refresh, last_rfc, interval_mins) = self.with_settings(|s| {
            (
                s.antigravity_auto_refresh,
                s.last_antigravity_refresh_time.clone(),
                s.antigravity_refresh_interval_minutes.max(1),
            )
        });
        if auto_refresh
            && !self.ag_refreshing_all.get_untracked()
            && antigravity::is_auto_refresh_due(last_rfc.as_deref(), interval_mins)
        {
            self.refresh_all_antigravity();
        }
    }

    pub fn refresh_all_antigravity(&self) {
        if self.ag_refreshing_all.get_untracked() {
            return;
        }
        let has_accounts = self.ag_store.with_untracked(|st| {
            st.as_ref().is_some_and(|s| !s.accounts.is_empty())
        });
        if !has_accounts {
            return;
        }
        self.ag_refreshing_all.set(true);
        let paths = self.paths();
        let store_sig = self.ag_store;
        let busy_sig = self.ag_refreshing_all;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || -> (antigravity::AntigravityStore, usize, usize) {
                let mut st = antigravity::load_store(&paths.app_data);
                let total = st.accounts.iter().filter(|a| !a.disabled).count();
                let ok = antigravity::refresh_all_quotas(&mut st);
                antigravity::sync_store_active_flags(&paths.home, &mut st);
                let _ = antigravity::save_store(&paths.app_data, &st);
                let fail = total.saturating_sub(ok);
                (st, ok, fail)
            })
            .await;
            busy_sig.set(false);
            if let Ok((st, ok, fail)) = res {
                store_sig.set(Some(st));
                app.update_settings(|s| {
                    s.last_antigravity_refresh_time = Some(chrono::Utc::now().to_rfc3339());
                });
                app.show_toast(
                    app.raw(
                        &format!("配额刷新完成：{ok} 成功 / {fail} 失败"),
                        &format!("Refreshed: {ok} ok / {fail} failed"),
                    ),
                    fail > 0 && ok == 0,
                );
            }
        });
    }

    pub fn switch_antigravity_target(&self, id: String, target: &'static str) {
        let paths = self.paths();
        let store_sig = self.ag_store;
        let app = *self;
        let lock_cli = self.with_settings(|s| s.antigravity_lock_cli);
        self.spawn_app(async move {
            let id_copy = id.clone();
            let res = blocking(move || -> Result<antigravity::AntigravityStore, String> {
                let mut st = antigravity::load_store(&paths.app_data);
                antigravity::switch_account_target(
                    &paths.home,
                    &paths.app_data,
                    &mut st,
                    &id_copy,
                    Some(target),
                )?;
                antigravity::sync_store_active_flags(&paths.home, &mut st);
                let _ = antigravity::save_store(&paths.app_data, &st);
                Ok(st)
            })
            .await;
            match res {
                Ok(Ok(st)) => {
                    store_sig.set(Some(st));
                    if target == "agy" && lock_cli {
                        app.update_settings(|s| s.antigravity_locked_cli_account_id = Some(id));
                    }
                    let label = match target {
                        "agy" => "CLI",
                        "ide" => "IDE",
                        _ => "App",
                    };
                    app.show_toast(
                        app.raw(&format!("已切换 {label} 账号"), &format!("Switched {label} account")),
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn start_antigravity_oauth(&self) {
        self.cancel_antigravity_oauth();
        let sess = match antigravity::OAuthServerSession::start() {
            Ok(s) => Arc::new(s),
            Err(e) => {
                self.ag_add_dialog.update(|d| {
                    if let Some(x) = d.as_mut() {
                        x.error = Some(e);
                        x.busy = false;
                    }
                });
                return;
            }
        };
        let auth_url = sess.auth_url.clone();
        let redirect_uri = sess.redirect_uri.clone();
        self.ag_oauth_session.replace(Some(sess.clone()));
        self.ag_add_dialog.update(|d| {
            if let Some(x) = d.as_mut() {
                x.oauth_url = Some(auth_url.clone());
                x.oauth_copied = false;
                x.oauth_status = Some(
                    self.raw("正在等待浏览器回调授权…", "Waiting for browser authorization…")
                        .to_string(),
                );
                x.busy = true;
                x.error = None;
            }
        });
        let _ = nsh_core::prelude::open_url(&auth_url);

        let paths = self.paths();
        let store_sig = self.ag_store;
        let dlg_sig = self.ag_add_dialog;
        let oauth_slot = self.ag_oauth_session;
        let app = *self;
        self.spawn_app(async move {
            let sess_wait = sess.clone();
            let res = blocking(move || -> Result<antigravity::AntigravityStore, String> {
                let code = sess_wait.wait_for_code(std::time::Duration::from_secs(180))?;
                complete_oauth_exchange(&paths.app_data, &code, &redirect_uri)
            })
            .await;

            // Ignore if session was cancelled or replaced by manual submit
            if sess.is_cancelled() {
                return;
            }
            oauth_slot.replace(None);
            match res {
                Ok(Ok(st)) => {
                    store_sig.set(Some(st));
                    dlg_sig.set(None);
                    app.show_toast(app.raw("OAuth 授权成功，账号已添加", "OAuth account added"), false);
                }
                Ok(Err(e)) => {
                    dlg_sig.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.busy = false;
                            x.oauth_status = None;
                            x.error = Some(e);
                        }
                    });
                }
                Err(e) => {
                    dlg_sig.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.busy = false;
                            x.oauth_status = None;
                            x.error = Some(format!("{e}"));
                        }
                    });
                }
            }
        });
    }

    pub fn submit_antigravity_oauth_manual(&self) {
        let Some(draft) = self.ag_add_dialog.get_untracked() else {
            return;
        };
        let raw_input = draft.oauth_manual_input.trim().to_owned();
        if raw_input.is_empty() {
            self.ag_add_dialog.update(|d| {
                if let Some(x) = d.as_mut() {
                    x.error = Some(
                        self.raw("请粘贴授权回调链接或授权码", "Paste callback URL or auth code")
                            .to_string(),
                    );
                }
            });
            return;
        }
        let code = antigravity::extract_oauth_code(&raw_input);
        let Some(sess) = self.ag_oauth_session.replace(None) else {
            self.ag_add_dialog.update(|d| {
                if let Some(x) = d.as_mut() {
                    x.error = Some(
                        self.raw("请先点击「打开浏览器授权」启动回调会话", "Start OAuth first")
                            .to_string(),
                    );
                }
            });
            return;
        };
        let redirect_uri = sess.redirect_uri.clone();
        sess.cancel();

        self.ag_add_dialog.update(|d| {
            if let Some(x) = d.as_mut() {
                x.busy = true;
                x.error = None;
                x.oauth_status = Some(self.raw("正在交换授权令牌…", "Exchanging auth code…").to_string());
            }
        });
        let paths = self.paths();
        let store_sig = self.ag_store;
        let dlg_sig = self.ag_add_dialog;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || complete_oauth_exchange(&paths.app_data, &code, &redirect_uri)).await;
            match res {
                Ok(Ok(st)) => {
                    store_sig.set(Some(st));
                    dlg_sig.set(None);
                    app.show_toast(app.raw("OAuth 授权成功，账号已添加", "OAuth account added"), false);
                }
                Ok(Err(e)) => {
                    dlg_sig.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.busy = false;
                            x.oauth_status = None;
                            x.error = Some(e);
                        }
                    });
                }
                Err(e) => {
                    dlg_sig.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.busy = false;
                            x.oauth_status = None;
                            x.error = Some(format!("{e}"));
                        }
                    });
                }
            }
        });
    }

    pub fn cancel_antigravity_oauth(&self) {
        if let Some(sess) = self.ag_oauth_session.replace(None) {
            sess.cancel();
        }
        self.ag_add_dialog.update(|d| {
            if let Some(x) = d.as_mut() {
                x.busy = false;
                x.oauth_status = None;
                x.oauth_url = None;
                x.oauth_copied = false;
            }
        });
    }

    pub fn add_antigravity_by_token(&self) {
        let Some(draft) = self.ag_add_dialog.get_untracked() else {
            return;
        };
        let raw_text = draft.refresh_token.trim().to_owned();
        if raw_text.is_empty() {
            self.ag_add_dialog.update(|d| {
                if let Some(x) = d.as_mut() {
                    x.error = Some(
                        self.raw("请输入至少一个 Refresh Token", "Refresh token is required")
                            .to_string(),
                    );
                }
            });
            return;
        }
        let tokens = antigravity::extract_tokens_from_text(&raw_text);
        let tokens = if tokens.is_empty() {
            vec![raw_text]
        } else {
            tokens
        };
        self.ag_add_dialog.update(|d| {
            if let Some(x) = d.as_mut() {
                x.busy = true;
                x.error = None;
            }
        });
        let paths = self.paths();
        let store_sig = self.ag_store;
        let dlg_sig = self.ag_add_dialog;
        let app = *self;
        let label = draft.label.trim().to_owned();
        let single_label = if tokens.len() == 1 && !label.is_empty() {
            Some(label)
        } else {
            None
        };
        self.spawn_app(async move {
            let res = blocking(move || -> Result<(antigravity::AntigravityStore, usize, usize), String> {
                let mut st = antigravity::load_store(&paths.app_data);
                let mut ok = 0usize;
                let mut fail = 0usize;
                let mut last_err = String::new();
                for tok in tokens {
                    match antigravity::build_account_from_refresh_token(&tok, None, single_label.clone()) {
                        Ok(acc) => {
                            upsert_account(&mut st, acc);
                            ok += 1;
                        }
                        Err(e) => {
                            fail += 1;
                            last_err = e;
                        }
                    }
                }
                if ok == 0 {
                    return Err(if last_err.is_empty() {
                        "Failed to add account".into()
                    } else {
                        last_err
                    });
                }
                antigravity::save_store(&paths.app_data, &st)?;
                Ok((st, ok, fail))
            })
            .await;
            match res {
                Ok(Ok((st, ok, fail))) => {
                    store_sig.set(Some(st));
                    dlg_sig.set(None);
                    app.show_toast(
                        if fail > 0 {
                            app.raw(
                                &format!("已添加 {ok} 个账号，{fail} 个失败"),
                                &format!("Added {ok} account(s), {fail} failed"),
                            )
                        } else {
                            app.raw(
                                &format!("已添加 {ok} 个账号"),
                                &format!("Added {ok} account(s)"),
                            )
                        },
                        false,
                    );
                }
                Ok(Err(e)) => {
                    dlg_sig.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.busy = false;
                            x.error = Some(e);
                        }
                    });
                }
                Err(e) => {
                    dlg_sig.update(|d| {
                        if let Some(x) = d.as_mut() {
                            x.busy = false;
                            x.error = Some(format!("{e}"));
                        }
                    });
                }
            }
        });
    }

    pub fn import_antigravity_manager(&self) {
        if self.ag_import_busy.with_untracked(Option::is_some) {
            return;
        }
        self.ag_import_busy.set(Some("manager"));
        let busy_sig = self.ag_import_busy;
        let paths = self.paths();
        let store_sig = self.ag_store;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || -> Result<(antigravity::AntigravityStore, usize), String> {
                let imported = antigravity::import_from_antigravity_manager(&paths.home)?;
                let mut st = antigravity::load_store(&paths.app_data);
                let mut added = 0usize;
                for acc in imported {
                    if !st.accounts.iter().any(|e| e.email == acc.email) {
                        st.accounts.push(acc);
                        added += 1;
                    }
                }
                antigravity::save_store(&paths.app_data, &st)?;
                Ok((st, added))
            })
            .await;
            busy_sig.set(None);
            match res {
                Ok(Ok((st, count))) => {
                    store_sig.set(Some(st));
                    app.ag_add_dialog.set(None);
                    app.show_toast(
                        app.raw(&format!("已导入 {count} 个账号"), &format!("Imported {count} account(s)")),
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn import_antigravity_all_local(&self) {
        if self.ag_import_busy.with_untracked(Option::is_some) {
            return;
        }
        self.ag_import_busy.set(Some("local"));
        let busy_sig = self.ag_import_busy;
        let paths = self.paths();
        let store_sig = self.ag_store;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || -> Result<(antigravity::AntigravityStore, usize), String> {
                let imported = antigravity::import_all_local_accounts(&paths.home)?;
                let mut st = antigravity::load_store(&paths.app_data);
                let mut added = 0usize;
                for acc in imported {
                    if !st.accounts.iter().any(|e| e.email == acc.email) {
                        st.accounts.push(acc);
                        added += 1;
                    }
                }
                antigravity::save_store(&paths.app_data, &st)?;
                Ok((st, added))
            })
            .await;
            busy_sig.set(None);
            match res {
                Ok(Ok((st, count))) => {
                    store_sig.set(Some(st));
                    app.ag_add_dialog.set(None);
                    app.show_toast(
                        app.raw(
                            &format!("已从本地扫描导入 {count} 个账号"),
                            &format!("Imported {count} local account(s)"),
                        ),
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn import_antigravity_v1_backup(&self) {
        if self.ag_import_busy.with_untracked(Option::is_some) {
            return;
        }
        self.ag_import_busy.set(Some("v1"));
        let busy_sig = self.ag_import_busy;
        let paths = self.paths();
        let store_sig = self.ag_store;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || -> Result<(antigravity::AntigravityStore, usize), String> {
                let imported = antigravity::import_from_v1_backup(&paths.home)?;
                let mut st = antigravity::load_store(&paths.app_data);
                let mut added = 0usize;
                for acc in imported {
                    if !st.accounts.iter().any(|e| e.email == acc.email) {
                        st.accounts.push(acc);
                        added += 1;
                    }
                }
                antigravity::save_store(&paths.app_data, &st)?;
                Ok((st, added))
            })
            .await;
            busy_sig.set(None);
            match res {
                Ok(Ok((st, count))) => {
                    store_sig.set(Some(st));
                    app.ag_add_dialog.set(None);
                    app.show_toast(
                        app.raw(
                            &format!("已从旧版备份导入 {count} 个账号"),
                            &format!("Imported {count} account(s) from V1 backup"),
                        ),
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn toggle_antigravity_account_disabled(&self, id: String) {
        let paths = self.paths();
        let store_sig = self.ag_store;
        let app = *self;
        let locked_id = self.with_settings(|s| s.antigravity_locked_cli_account_id.clone());
        self.spawn_app(async move {
            let id_copy = id.clone();
            let res = blocking(move || -> Result<(antigravity::AntigravityStore, bool), String> {
                let mut st = antigravity::load_store(&paths.app_data);
                let now_disabled = antigravity::toggle_account_disabled(&paths.app_data, &mut st, &id_copy)?;
                Ok((st, now_disabled))
            })
            .await;
            match res {
                Ok(Ok((st, now_disabled))) => {
                    store_sig.set(Some(st));
                    if now_disabled && locked_id.as_deref() == Some(id.as_str()) {
                        app.update_settings(|s| {
                            s.antigravity_lock_cli = false;
                            s.antigravity_locked_cli_account_id = None;
                        });
                    }
                    app.show_toast(
                        if now_disabled {
                            app.raw("账号已禁用", "Account disabled")
                        } else {
                            app.raw("账号已启用", "Account enabled")
                        },
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn toggle_antigravity_cli_lock(&self) {
        let currently_locked = self.with_settings(|s| s.antigravity_lock_cli);
        if currently_locked {
            self.update_settings(|s| {
                s.antigravity_lock_cli = false;
                s.antigravity_locked_cli_account_id = None;
            });
            self.show_toast(self.raw("CLI 账号锁定已关闭", "CLI account lock disabled"), false);
            return;
        }
        let active_cli = self.ag_store.with_untracked(|st| {
            st.as_ref().and_then(|s| s.current_agy_account_id.clone())
        });
        let Some(target_id) = active_cli else {
            self.show_toast(
                self.raw("请先切换并激活一个 CLI 账号后再锁定", "Activate a CLI account first"),
                true,
            );
            return;
        };
        self.update_settings(|s| {
            s.antigravity_lock_cli = true;
            s.antigravity_locked_cli_account_id = Some(target_id.clone());
        });
        let paths = self.paths();
        let store_sig = self.ag_store;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || -> Result<antigravity::AntigravityStore, String> {
                let mut st = antigravity::load_store(&paths.app_data);
                let _ = antigravity::enforce_locked_cli_keyring(&paths.home, &st, &target_id)?;
                antigravity::sync_store_active_flags(&paths.home, &mut st);
                let _ = antigravity::save_store(&paths.app_data, &st);
                Ok(st)
            })
            .await;
            match res {
                Ok(Ok(st)) => {
                    store_sig.set(Some(st));
                    app.show_toast(app.raw("CLI 账号锁定已开启", "CLI account lock enabled"), false);
                }
                Ok(Err(e)) => {
                    app.update_settings(|s| {
                        s.antigravity_lock_cli = false;
                        s.antigravity_locked_cli_account_id = None;
                    });
                    app.show_toast(e, true);
                }
                Err(e) => {
                    app.update_settings(|s| {
                        s.antigravity_lock_cli = false;
                        s.antigravity_locked_cli_account_id = None;
                    });
                    app.show_toast(format!("{e}"), true);
                }
            }
        });
    }

    pub fn export_antigravity_account_json(&self, acc: antigravity::AntigravityAccount) {
        match serde_json::to_string_pretty(&acc) {
            Ok(json) => {
                self.spawn_app(async move {
                    let _ = nsh_core::prelude::set_clipboard_text(json).await;
                });
                self.show_toast(
                    self.raw("已复制账号 JSON 到剪贴板", "Account JSON copied to clipboard"),
                    false,
                );
            }
            Err(e) => self.show_toast(format!("{e}"), true),
        }
    }

    pub fn save_antigravity_label(&self) {
        let Some((id, label)) = self.ag_label_modal.get_untracked() else {
            return;
        };
        let paths = self.paths();
        let store_sig = self.ag_store;
        let app = *self;
        self.ag_label_modal.set(None);
        self.spawn_app(async move {
            let res = blocking(move || {
                let mut st = antigravity::load_store(&paths.app_data);
                if let Some(a) = st.get_account_mut(&id) {
                    let trimmed = label.trim();
                    a.custom_label = if trimmed.is_empty() { None } else { Some(trimmed.to_owned()) };
                }
                let _ = antigravity::save_store(&paths.app_data, &st);
                st
            })
            .await;
            if let Ok(st) = res {
                store_sig.set(Some(st));
                app.show_toast(app.raw("备注已更新", "Label updated"), false);
            }
        });
    }

    pub fn reorder_antigravity_account(&self, from_idx: usize, to_idx: usize) {
        if from_idx == to_idx {
            return;
        }
        let mut updated_store: Option<antigravity::AntigravityStore> = None;
        self.ag_store.update(|opt| {
            if let Some(st) = opt.as_mut()
                && from_idx < st.accounts.len()
                && to_idx < st.accounts.len()
            {
                let item = st.accounts.remove(from_idx);
                st.accounts.insert(to_idx, item);
                updated_store = Some(st.clone());
            }
        });
        let Some(st_to_save) = updated_store else {
            return;
        };
        let paths = self.paths();
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || antigravity::save_store(&paths.app_data, &st_to_save)).await;
            match res {
                Ok(Ok(())) => {
                    app.show_toast(app.raw("已调整账号顺序", "Account order updated"), false);
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn delete_antigravity_account(&self, id: &str) {
        let id = id.to_owned();
        let id_check = id.clone();
        let paths = self.paths();
        let store_sig = self.ag_store;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || -> Result<antigravity::AntigravityStore, String> {
                let mut st = antigravity::load_store(&paths.app_data);
                st.remove_account(&id);
                antigravity::save_store(&paths.app_data, &st)?;
                Ok(st)
            })
            .await;
            match res {
                Ok(Ok(st)) => {
                    store_sig.set(Some(st));
                    if app.with_settings(|s| {
                        s.antigravity_locked_cli_account_id.as_deref() == Some(id_check.as_str())
                    }) {
                        app.update_settings(|s| {
                            s.antigravity_lock_cli = false;
                            s.antigravity_locked_cli_account_id = None;
                        });
                    }
                    if app.ag_details_account.with_untracked(|a| a.as_ref().is_some_and(|x| x.id == id_check)) {
                        app.ag_details_account.set(None);
                    }
                    if app.ag_device_modal.with_untracked(|a| a.as_ref().is_some_and(|(x, _)| x.id == id_check)) {
                        app.ag_device_modal.set(None);
                    }
                    app.show_toast(app.raw("账号已删除", "Account removed"), false);
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    // -----------------------------------------------------------------------
    // Phase 2B: Usage Analytics
    // -----------------------------------------------------------------------

    pub(crate) fn cached_usage_db(&self) -> Option<UsageDb> {
        self.usage_db.with(|db| db.clone())
    }

    pub fn ensure_usage_background_worker(&self) {
        if self.usage_auto_refresh_task.with(|t| t.is_some()) {
            return;
        }
        let app = *self;
        let task = self.spawn_app(async move {
            // Startup session usage sync 3s after mount (matching GPUI workspace.rs):
            // - on Usage page: sync immediately
            // - off Usage page: catch up only if last sync is older than 1 hour
            if !app.usage_startup_sync_started.replace(true) {
                timer(std::time::Duration::from_secs(3)).await;
                if app.window_open().get_untracked()
                    && app.with_settings(|s| s.usage_auto_scan_sessions)
                {
                    if untracked(|| app.page()) == Page::Usage
                        || !app.usage_sidebar_today_items.with_untracked(Vec::is_empty)
                    {
                        app.sync_usage_sessions_inner(false);
                    } else {
                        let paths = app.paths();
                        let cached_db = app.cached_usage_db();
                        let db_store = app.usage_db;
                        let last_ts = blocking(move || -> Option<(UsageDb, Option<i64>)> {
                            let db = match cached_db {
                                Some(existing) => existing,
                                None => UsageDb::open(&paths).ok()?,
                            };
                            let ts = db.get_last_session_sync_at();
                            Some((db, ts))
                        })
                        .await
                        .ok()
                        .flatten();
                        if let Some((db, ts)) = last_ts {
                            db_store.replace(Some(db));
                            let now_secs = chrono::Local::now().timestamp();
                            if ts.is_none_or(|t| now_secs.saturating_sub(t) >= 3600) {
                                app.sync_usage_sessions_inner(false);
                            }
                        }
                    }
                }
            }

            // Wake every 10s so Auto: 10s / 30s / 60s work while visible on Usage,
            // and keep the sidebar "Today's Usage" card fresh on other foreground pages
            // while doing zero work when hidden in the tray.
            loop {
                timer(std::time::Duration::from_secs(10)).await;
                if !app.window_open().get_untracked() {
                    continue;
                }
                let interval = app.usage_refresh_interval_secs.get_untracked();
                if untracked(|| app.page()) == Page::Usage {
                    if interval == 0 {
                        continue;
                    }
                    let now = std::time::Instant::now();
                    let sync_due = app.with_settings(|s| s.usage_auto_scan_sessions)
                        && app
                            .usage_last_sync_at
                            .with(|t| t.is_none_or(|prev| now.duration_since(prev).as_secs() >= interval));
                    let refresh_due = app
                        .usage_last_refresh_at
                        .with(|t| t.is_none_or(|prev| now.duration_since(prev).as_secs() >= interval));
                    if sync_due {
                        app.sync_usage_sessions_inner(false);
                    } else if refresh_due && !app.usage_refreshing.get_untracked() {
                        app.refresh_usage();
                    }
                } else if !app.usage_sidebar_today_items.with_untracked(Vec::is_empty) {
                    let now = std::time::Instant::now();
                    let sync_due = app.with_settings(|s| s.usage_auto_scan_sessions)
                        && sidebar_today_sync_interval_secs(interval).is_some_and(|sync_iv| {
                            app.usage_last_sync_at.with(|t| {
                                t.is_none_or(|prev| now.duration_since(prev).as_secs() >= sync_iv)
                            })
                        });
                    let today_refresh_due = sidebar_today_gateway_refresh_interval_secs(
                        interval,
                        app.proxy_active.get_untracked(),
                    )
                    .is_some_and(|gw_iv| {
                        app.usage_today_last_refresh_at.with(|t| {
                            t.is_none_or(|prev| now.duration_since(prev).as_secs() >= gw_iv)
                        })
                    });
                    if sync_due {
                        app.sync_usage_sessions_inner(false);
                    } else if today_refresh_due {
                        app.refresh_today_usage_summary();
                    }
                }
            }
        });
        self.usage_auto_refresh_task.replace(Some(task));
    }

    pub fn catch_up_usage_if_due(&self, is_page_entry: bool) {
        self.ensure_usage_background_worker();
        let now = std::time::Instant::now();
        let interval = self.usage_refresh_interval_secs.get_untracked();
        let has_summary = self.usage_summary.with_untracked(Option::is_some);
        let load_failed = self.usage_load_failed.get_untracked();
        let refresh_due = !has_summary
            || load_failed
            || is_page_entry
            || (interval > 0
                && self
                    .usage_last_refresh_at
                    .with(|t| t.is_none_or(|prev| now.duration_since(prev).as_secs() >= interval)));
        if refresh_due {
            self.refresh_usage();
        }
        let auto_scan = self.with_settings(|s| s.usage_auto_scan_sessions);
        if auto_scan {
            let sync_due = if interval > 0 {
                self.usage_last_sync_at
                    .with(|t| t.is_none_or(|prev| now.duration_since(prev).as_secs() >= interval))
            } else {
                is_page_entry
                    && self
                        .usage_last_sync_at
                        .with(|t| t.is_none_or(|prev| now.duration_since(prev).as_secs() >= 60))
            };
            if sync_due {
                self.sync_usage_sessions_inner(false);
            }
        }
    }

    pub fn catch_up_today_usage_if_due(&self) {
        if self.usage_sidebar_today_items.with_untracked(Vec::is_empty)
            || untracked(|| self.page()) == Page::Usage
        {
            return;
        }
        self.refresh_today_usage_summary();
        if self.with_settings(|s| s.usage_auto_scan_sessions) {
            let now = std::time::Instant::now();
            let sync_due = self
                .usage_last_sync_at
                .with(|t| t.is_none_or(|prev| now.duration_since(prev).as_secs() >= 60));
            if sync_due {
                self.sync_usage_sessions_inner(false);
            }
        }
    }

    pub fn refresh_usage(&self) {
        if self.usage_refreshing.get_untracked() {
            self.usage_refresh_pending.replace(true);
            return;
        }
        self.usage_last_refresh_at.replace(Some(std::time::Instant::now()));
        self.usage_refreshing.set(true);
        self.usage_refresh_pending.replace(false);
        self.usage_load_failed.set(false);
        self.usage_load_error.set(None);
        let req_gen = self.usage_refresh_gen.with(|v| *v).wrapping_add(1);
        self.usage_refresh_gen.replace(req_gen);

        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let allowed_apps = self.with_settings(|s| {
            aitoolplus_core::usage::usage_app_types_for_visible_tools(&s.visible_tools)
        });
        let mut app_filter = self.usage_app_filter.get_untracked();
        if let Some(ref cur) = app_filter
            && !allowed_apps.iter().any(|a| a == cur)
        {
            app_filter = None;
            self.usage_app_filter.set(None);
        }
        let range_sel = self.usage_range.get_untracked();
        let is_all_range = range_sel.is_all();
        let (start_ts, end_ts) = range_sel.timestamps();
        let show_earlier = self.usage_heatmap_show_earlier.get_untracked();
        let prov_filter = self.usage_provider_filter.get_untracked();
        let model_filter = self.usage_model_filter.get_untracked();
        let status_filter = self.usage_status_filter.get_untracked();
        let page_num = self.usage_page_num.get_untracked();
        let subtab = self.usage_subtab.get_untracked();
        let load_pricing_tables =
            self.usage_pricing.with_untracked(Vec::is_empty) || subtab == UsageSubTab::Pricing;
        let load_unpriced = subtab == UsageSubTab::Pricing;

        let refreshing_sig = self.usage_refreshing;
        let loaded_sig = self.usage_loaded;
        let failed_sig = self.usage_load_failed;
        let err_sig = self.usage_load_error;
        let db_store = self.usage_db;
        let sum_sig = self.usage_summary;
        let trends_sig = self.usage_trends;
        let prov_sig = self.usage_provider_stats;
        let prov_opt_sig = self.usage_provider_options;
        let model_sig = self.usage_model_stats;
        let model_opt_sig = self.usage_model_options;
        let logs_sig = self.usage_logs;
        let pricing_sig = self.usage_pricing;
        let app_pricing_sig = self.usage_app_pricing;
        let unpriced_sig = self.usage_unpriced_models;
        let heatmap_sig = self.usage_heatmap_days;
        let first_date_sig = self.usage_first_date;
        let gen_store = self.usage_refresh_gen;
        let pending_store = self.usage_refresh_pending;
        let app = *self;

        self.spawn_app(async move {
            let res = blocking(move || -> Result<_, String> {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                let (stats, first_date, heatmap_days) = if is_all_range {
                    let (st, fd, hm) = db.get_all_dashboard_stats_scoped(
                        app_filter.as_deref(),
                        Some(&allowed_apps),
                        prov_filter.as_deref(),
                        model_filter.as_deref(),
                        status_filter,
                        page_num,
                        20,
                        show_earlier,
                    )?;
                    (st, Some(fd), Some(hm))
                } else {
                    let st = db.get_dashboard_stats_scoped(
                        start_ts,
                        end_ts,
                        app_filter.as_deref(),
                        Some(&allowed_apps),
                        prov_filter.as_deref(),
                        model_filter.as_deref(),
                        status_filter,
                        page_num,
                        20,
                    )?;
                    (st, None, None)
                };
                let pricing = if load_pricing_tables {
                    Some(db.get_model_pricing().unwrap_or_default())
                } else {
                    None
                };
                let app_pricing = if load_pricing_tables {
                    Some(db.get_app_pricing_configs().unwrap_or_default())
                } else {
                    None
                };
                let unpriced = if load_unpriced {
                    Some(db.get_unpriced_used_models().unwrap_or_default())
                } else {
                    None
                };
                Ok((db, stats, first_date, heatmap_days, pricing, app_pricing, unpriced))
            })
            .await;
            refreshing_sig.set(false);
            let latest_gen = gen_store.with(|v| *v);
            let mut succeeded = false;
            if req_gen == latest_gen {
                match res {
                    Ok(Ok((db, stats, first_date, heatmap_days, pricing, app_pricing, unpriced))) => {
                        db_store.replace(Some(db));
                        batch(|| {
                            sum_sig.set(Some(stats.summary));
                            trends_sig.set(stats.trends);
                            prov_sig.set(stats.providers);
                            prov_opt_sig.set(stats.provider_options);
                            model_sig.set(stats.models);
                            model_opt_sig.set(stats.model_options);
                            logs_sig.set(stats.logs);
                            if let Some(fd) = first_date {
                                first_date_sig.set(fd);
                            }
                            if let Some(hm) = heatmap_days {
                                heatmap_sig.set(hm);
                            }
                            if let Some(p) = pricing {
                                pricing_sig.set(p);
                            }
                            if let Some(ap) = app_pricing {
                                app_pricing_sig.set(ap);
                            }
                            if let Some(u) = unpriced {
                                unpriced_sig.set(u);
                            }
                            failed_sig.set(false);
                            err_sig.set(None);
                            loaded_sig.set(true);
                        });
                        succeeded = true;
                        if !app.usage_sidebar_today_items.with_untracked(Vec::is_empty) {
                            app.refresh_today_usage_summary();
                        }
                    }
                    Ok(Err(e)) => {
                        failed_sig.set(true);
                        err_sig.set(Some(e.clone()));
                        app.show_toast(
                            app.raw(
                                &format!("用量统计查询失败：{e}"),
                                &format!("Usage query failed: {e}"),
                            ),
                            true,
                        );
                    }
                    Err(e) => {
                        let msg = format!("{e}");
                        failed_sig.set(true);
                        err_sig.set(Some(msg.clone()));
                        app.show_toast(msg, true);
                    }
                }
            }
            if pending_store.replace(false) {
                app.refresh_usage();
            } else if succeeded {
                // 6-hour automatic models.dev sync check
                let (auto_sync, last_sync) = app.with_settings(|s| {
                    (s.usage_models_dev_auto_sync, s.usage_models_dev_last_sync_at)
                });
                let now = chrono::Utc::now().timestamp();
                if auto_sync
                    && !app.usage_models_dev_syncing.get_untracked()
                    && now.saturating_sub(last_sync) >= 6 * 3600
                {
                    app.sync_models_dev_pricing();
                }
            }
        });
    }

    pub fn sync_usage_sessions(&self) {
        self.sync_usage_sessions_inner(true);
    }

    /// Reload only the paginated request logs table without rebuilding Hero/Trends/Heatmap.
    pub fn refresh_usage_logs_only(&self) {
        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let allowed_apps = self.with_settings(|s| {
            aitoolplus_core::usage::usage_app_types_for_visible_tools(&s.visible_tools)
        });
        let app_filter = self
            .usage_app_filter
            .get_untracked()
            .filter(|cur| allowed_apps.iter().any(|a| a == cur));
        let range_sel = self.usage_range.get_untracked();
        let (start_date, end_date) = if range_sel.is_all() {
            (None, None)
        } else {
            range_sel.timestamps()
        };
        let filters = aitoolplus_core::usage::LogFilters {
            app_type: app_filter,
            allowed_apps: Some(allowed_apps),
            provider_name: self.usage_provider_filter.get_untracked(),
            model: self.usage_model_filter.get_untracked(),
            status_code: self.usage_status_filter.get_untracked(),
            start_date,
            end_date,
        };
        let page_num = self.usage_page_num.get_untracked();
        let expected_gen = self.usage_refresh_gen.with(|v| *v);
        let gen_store = self.usage_refresh_gen;
        let db_store = self.usage_db;
        let logs_sig = self.usage_logs;
        let app = *self;

        self.spawn_app(async move {
            let res = blocking(move || -> Result<_, String> {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                let logs = db.get_request_logs(&filters, page_num, 20)?;
                Ok((db, logs))
            })
            .await;
            if gen_store.with(|v| *v) != expected_gen {
                return;
            }
            match res {
                Ok(Ok((db, logs))) => {
                    db_store.replace(Some(db));
                    logs_sig.set(logs);
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    /// Reload only the pricing configuration subtab without rebuilding Hero/Trends/Heatmap.
    pub fn refresh_usage_pricing_only(&self) {
        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let expected_gen = self.usage_refresh_gen.with(|v| *v);
        let gen_store = self.usage_refresh_gen;
        let db_store = self.usage_db;
        let pricing_sig = self.usage_pricing;
        let app_pricing_sig = self.usage_app_pricing;
        let unpriced_sig = self.usage_unpriced_models;
        let app = *self;

        self.spawn_app(async move {
            let res = blocking(move || -> Result<_, String> {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                let pricing = db.get_model_pricing().unwrap_or_default();
                let app_pricing = db.get_app_pricing_configs().unwrap_or_default();
                let unpriced = db.get_unpriced_used_models().unwrap_or_default();
                Ok((db, pricing, app_pricing, unpriced))
            })
            .await;
            if gen_store.with(|v| *v) != expected_gen {
                return;
            }
            match res {
                Ok(Ok((db, pricing, app_pricing, unpriced))) => {
                    db_store.replace(Some(db));
                    batch(|| {
                        pricing_sig.set(pricing);
                        app_pricing_sig.set(app_pricing);
                        unpriced_sig.set(unpriced);
                    });
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn load_heatmap_selection_trends(
        &self,
        start: chrono::NaiveDate,
        end: chrono::NaiveDate,
    ) {
        let req_gen = self.usage_hm_drawer_gen.with(|v| *v).wrapping_add(1);
        self.usage_hm_drawer_gen.replace(req_gen);
        self.usage_heatmap_drawer_loading.set(true);
        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let allowed_apps = self.with_settings(|s| {
            aitoolplus_core::usage::usage_app_types_for_visible_tools(&s.visible_tools)
        });
        let app_filter = self.usage_app_filter.get_untracked();
        let prov_filter = self.usage_provider_filter.get_untracked();
        let model_filter = self.usage_model_filter.get_untracked();
        let trends_sig = self.usage_heatmap_drawer_trends;
        let loading_sig = self.usage_heatmap_drawer_loading;
        let gen_store = self.usage_hm_drawer_gen;
        self.spawn_app(async move {
            let res = blocking(move || -> Result<Vec<aitoolplus_core::usage::DailyStats>, String> {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                if start == end {
                    db.get_hourly_trends_for_day_scoped(
                        start,
                        app_filter.as_deref(),
                        Some(&allowed_apps),
                        prov_filter.as_deref(),
                        model_filter.as_deref(),
                    )
                } else {
                    db.get_heatmap_daily_trends_scoped(
                        start,
                        end,
                        app_filter.as_deref(),
                        Some(&allowed_apps),
                        prov_filter.as_deref(),
                        model_filter.as_deref(),
                    )
                }
            })
            .await;
            if req_gen == gen_store.with(|v| *v) {
                loading_sig.set(false);
                if let Ok(Ok(list)) = res {
                    trends_sig.set(list);
                } else {
                    trends_sig.set(Vec::new());
                }
            }
        });
    }

    pub fn rebuild_codex_usage(&self) {
        if self.usage_rebuilding_codex.get_untracked() {
            return;
        }
        self.usage_rebuilding_codex.set(true);
        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let db_store = self.usage_db;
        let busy_sig = self.usage_rebuilding_codex;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                let r = db.rebuild_codex_usage(&paths)?;
                Ok::<_, String>((db, r))
            })
            .await;
            busy_sig.set(false);
            match res {
                Ok(Ok((db, r))) => {
                    db_store.replace(Some(db));
                    app.usage_last_sync_epoch.set(Some(chrono::Local::now().timestamp()));
                    app.show_toast(
                        app.raw(
                            &format!("Codex 用量重建完成：扫描 {} 个文件，导入 {} 条记录", r.files_scanned, r.imported),
                            &format!("Codex usage rebuilt: {} files scanned, {} rows imported", r.files_scanned, r.imported),
                        ),
                        false,
                    );
                    app.refresh_usage();
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn refresh_exchange_rates(&self, force: bool) {
        if self.usage_rates_fetching.get_untracked() {
            return;
        }
        let (currency, source, fetched_at) = self.with_settings(|s| {
            (
                s.usage_currency.clone(),
                s.usage_rate_source.clone(),
                s.usage_rates_fetched_at,
            )
        });
        let now = chrono::Utc::now().timestamp();
        if !force && (source != "auto" || currency == "USD" || now.saturating_sub(fetched_at) < 86_400) {
            return;
        }
        self.usage_rates_fetching.set(true);
        let busy_sig = self.usage_rates_fetching;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(aitoolplus_core::usage::fetch_exchange_rates).await;
            busy_sig.set(false);
            match res {
                Ok(Ok((rates, _provider))) => {
                    app.update_settings(|s| {
                        s.usage_auto_rates = rates;
                        s.usage_rates_fetched_at = chrono::Utc::now().timestamp();
                    });
                    if force {
                        app.show_toast(
                            app.raw("已更新每日汇率", "Exchange rates updated"),
                            false,
                        );
                    }
                }
                Ok(Err(e)) => {
                    if force {
                        app.show_toast(e, true);
                    }
                }
                Err(e) => {
                    if force {
                        app.show_toast(format!("{e}"), true);
                    }
                }
            }
        });
    }

    pub(crate) fn sync_usage_sessions_inner(&self, notify_toast: bool) {
        if self.usage_syncing.get_untracked() {
            return;
        }
        self.usage_last_sync_at.replace(Some(std::time::Instant::now()));
        self.usage_syncing.set(true);
        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let db_store = self.usage_db;
        let warm_daily_cache = notify_toast || untracked(|| self.page()) == Page::Usage;
        let syncing_sig = self.usage_syncing;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                let r = db.sync_session_usage(&paths)?;
                // Only rebuild the full-table daily cache when on Usage (or manually triggered),
                // avoiding heavy scans over large usage.db during silent sidebar updates.
                if warm_daily_cache {
                    let _ = db.ensure_daily_cache_fresh();
                } else {
                    let _ = aitoolplus_core::usage::release_sqlite_memory();
                }
                Ok::<_, String>((db, r))
            })
            .await;
            syncing_sig.set(false);
            match res {
                Ok(Ok((db, r))) => {
                    db_store.replace(Some(db));
                    app.usage_last_sync_epoch.set(Some(chrono::Local::now().timestamp()));
                    let on_usage = untracked(|| app.page()) == Page::Usage;
                    let missing_summary = app.usage_summary.with_untracked(Option::is_none)
                        && !app.usage_refreshing.get_untracked();
                    if notify_toast || (on_usage && (r.imported > 0 || missing_summary)) {
                        app.refresh_usage();
                    } else if !app.usage_sidebar_today_items.with_untracked(Vec::is_empty) {
                        app.refresh_today_usage_summary();
                    }
                    if should_show_usage_sync_toast(notify_toast, on_usage, r.imported) {
                        app.show_toast(
                            app.raw(
                                &format!("会话用量同步完成：扫描 {} 个文件，新增 {} 条记录", r.files_scanned, r.imported),
                                &format!("Session usage synced: {} files scanned, {} new rows", r.files_scanned, r.imported),
                            ),
                            false,
                        );
                    }
                }
                Ok(Err(e)) => {
                    if notify_toast {
                        app.show_toast(e, true);
                    }
                }
                Err(e) => {
                    if notify_toast {
                        app.show_toast(format!("{e}"), true);
                    }
                }
            }
        });
    }

    pub fn refresh_today_usage_summary(&self) {
        self.usage_today_last_refresh_at
            .replace(Some(std::time::Instant::now()));
        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let db_store = self.usage_db;
        let allowed_apps = self.with_settings(|s| {
            aitoolplus_core::usage::usage_app_types_for_visible_tools(&s.visible_tools)
        });
        let today_sig = self.usage_today_summary;
        self.spawn_app(async move {
            let res = blocking(move || {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                let summary = db.get_today_usage_summary_scoped(Some(&allowed_apps))?;
                Ok::<_, String>((db, summary))
            })
            .await;
            if let Ok(Ok((db, summary))) = res {
                db_store.replace(Some(db));
                today_sig.set(Some(summary));
            }
        });
    }

    pub fn load_pricing_catalog(&self, force: bool) {
        if self.usage_pricing_catalog_loading.get_untracked() {
            return;
        }
        let source = self.usage_pricing_source.get_untracked();
        if !force
            && self
                .usage_pricing_catalog_source_loaded
                .with_untracked(|s| s.as_deref() == Some(source.as_str()))
            && !self.usage_pricing_catalog.with_untracked(Vec::is_empty)
        {
            return;
        }
        self.usage_pricing_catalog_loading.set(true);
        let loading_sig = self.usage_pricing_catalog_loading;
        let catalog_sig = self.usage_pricing_catalog;
        let loaded_sig = self.usage_pricing_catalog_source_loaded;
        let app = *self;
        let src_clone = source.clone();
        self.spawn_app(async move {
            let res = blocking(move || aitoolplus_core::usage::fetch_pricing_catalog(&src_clone)).await;
            loading_sig.set(false);
            match res {
                Ok(Ok(entries)) => {
                    catalog_sig.set(entries);
                    loaded_sig.set(Some(source));
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn sync_models_dev_pricing(&self) {
        if self.usage_models_dev_syncing.get_untracked() {
            return;
        }
        self.usage_models_dev_syncing.set(true);
        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let db_store = self.usage_db;
        let syncing_sig = self.usage_models_dev_syncing;
        let catalog_sig = self.usage_pricing_catalog;
        let loaded_sig = self.usage_pricing_catalog_source_loaded;
        let (source, include_common, selected_keys) = self.with_settings(|s| {
            let is_mi = s.usage_pricing_source == "modelinfo.dev";
            let filtered: Vec<String> = s
                .usage_pricing_selected_models
                .iter()
                .filter(|k| {
                    let has_mi = k.starts_with(aitoolplus_core::usage::MODELINFO_KEY_PREFIX);
                    if is_mi { has_mi } else { !has_mi }
                })
                .cloned()
                .collect();
            (
                s.usage_pricing_source.clone(),
                s.usage_pricing_include_common,
                filtered,
            )
        });
        let source_for_task = source.clone();
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                let r = db.sync_from_pricing_source(
                    &source_for_task,
                    &selected_keys,
                    include_common,
                )?;
                Ok::<_, String>((db, r))
            })
            .await;
            syncing_sig.set(false);
            match res {
                Ok(Ok((db, (report, entries)))) => {
                    db_store.replace(Some(db));
                    catalog_sig.set(entries);
                    loaded_sig.set(Some(source.clone()));
                    let count = report.added_models + report.updated_models;
                    app.update_settings(|s| {
                        s.usage_models_dev_last_sync_at = chrono::Utc::now().timestamp();
                    });
                    app.show_toast(
                        app.raw(
                            &format!("已从 {source} 同步 {count} 条模型定价"),
                            &format!("Synced {count} model prices from {source}"),
                        ),
                        false,
                    );
                    app.refresh_usage();
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn save_app_pricing_configs(&self, configs: Vec<aitoolplus_core::usage::AppPricingConfig>) {
        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let db_store = self.usage_db;
        let app = *self;
        let lang = self.language();
        self.spawn_app(async move {
            let res = blocking(move || -> Result<UsageDb, String> {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                for cfg in &configs {
                    let mult = cfg.cost_multiplier.trim();
                    let parsed = mult.parse::<f64>().map_err(|_| {
                        crate::i18n::raw(
                            lang,
                            &format!("{} 的倍率无效: {mult}", cfg.app_type),
                            &format!("Invalid multiplier for {}: {mult}", cfg.app_type),
                        )
                        .to_string()
                    })?;
                    if !parsed.is_finite() || parsed < 0.0 {
                        return Err(crate::i18n::raw(
                            lang,
                            &format!("{} 的倍率不能为负数", cfg.app_type),
                            &format!("Multiplier must be >= 0 for {}", cfg.app_type),
                        )
                        .to_string());
                    }
                    let src = if cfg.pricing_model_source == "request" {
                        "request"
                    } else {
                        "response"
                    };
                    db.set_app_pricing_config(&cfg.app_type, mult, src)?;
                }
                Ok(db)
            })
            .await;
            match res {
                Ok(Ok(db)) => {
                    db_store.replace(Some(db));
                    app.show_toast(
                        app.raw("全局计费默认配置已保存", "Global pricing defaults saved"),
                        false,
                    );
                    app.refresh_usage();
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn save_model_pricing(&self) {
        let Some(mut info) = self.usage_pricing_dialog.get_untracked() else {
            return;
        };
        let norm_id = aitoolplus_core::usage::normalize_models_dev_model_id(info.model_id.trim());
        if norm_id.is_empty() {
            self.show_toast(self.raw("请输入有效的模型 ID", "Enter a valid model ID"), true);
            return;
        }
        let lang = self.language();
        let parse_price = |raw: &str, zh_field: &str, en_field: &str| -> Result<String, String> {
            let cleaned = raw.trim().trim_start_matches('$').trim();
            if cleaned.is_empty() {
                return Ok("0".into());
            }
            let val = cleaned.parse::<f64>().map_err(|_| {
                crate::i18n::raw(
                    lang,
                    &format!("{zh_field} 必须是有效数字"),
                    &format!("{en_field} must be a valid number"),
                )
                .to_string()
            })?;
            if !val.is_finite() || val < 0.0 {
                return Err(crate::i18n::raw(
                    lang,
                    &format!("{zh_field} 不能为负数"),
                    &format!("{en_field} cannot be negative"),
                )
                .to_string());
            }
            Ok(aitoolplus_core::usage::format_models_dev_price(val))
        };
        let input_p = match parse_price(&info.input_cost_per_million, "输入单价", "Input price") {
            Ok(v) => v,
            Err(e) => {
                self.show_toast(e, true);
                return;
            }
        };
        let output_p = match parse_price(&info.output_cost_per_million, "输出单价", "Output price") {
            Ok(v) => v,
            Err(e) => {
                self.show_toast(e, true);
                return;
            }
        };
        let cache_r_p = match parse_price(&info.cache_read_cost_per_million, "缓存命中单价", "Cache read price") {
            Ok(v) => v,
            Err(e) => {
                self.show_toast(e, true);
                return;
            }
        };
        let cache_w_p = match parse_price(&info.cache_creation_cost_per_million, "缓存写入单价", "Cache write price") {
            Ok(v) => v,
            Err(e) => {
                self.show_toast(e, true);
                return;
            }
        };
        info.model_id = norm_id.clone();
        if info.display_name.trim().is_empty() {
            info.display_name = norm_id;
        }
        info.input_cost_per_million = input_p;
        info.output_cost_per_million = output_p;
        info.cache_read_cost_per_million = cache_r_p;
        info.cache_creation_cost_per_million = cache_w_p;

        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let db_store = self.usage_db;
        let app = *self;
        self.usage_pricing_dialog.set(None);
        self.spawn_app(async move {
            let res = blocking(move || {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                db.update_model_pricing(&info)?;
                let backfilled = db.backfill_missing_costs().unwrap_or(0);
                Ok::<(UsageDb, u64), String>((db, backfilled))
            })
            .await;
            match res {
                Ok(Ok((db, backfilled))) => {
                    db_store.replace(Some(db));
                    app.show_toast(
                        if backfilled > 0 {
                            app.raw(
                                &format!("定价已保存，并已回填 {backfilled} 条历史 $0 记录"),
                                &format!("Pricing saved & backfilled {backfilled} historical rows"),
                            )
                        } else {
                            app.raw("定价已保存", "Pricing saved")
                        },
                        false,
                    );
                    app.refresh_usage();
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn delete_model_pricing(&self, model_id: &str) {
        let id = model_id.to_owned();
        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let db_store = self.usage_db;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                db.delete_model_pricing(&id)?;
                Ok::<UsageDb, String>(db)
            })
            .await;
            match res {
                Ok(Ok(db)) => {
                    db_store.replace(Some(db));
                    app.show_toast(app.raw("定价已删除", "Pricing deleted"), false);
                    app.refresh_usage();
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn backfill_usage_costs(&self) {
        if self.usage_backfilling.get_untracked() {
            return;
        }
        self.usage_backfilling.set(true);
        let busy_sig = self.usage_backfilling;
        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let db_store = self.usage_db;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let db = match cached_db {
                    Some(existing) => existing,
                    None => UsageDb::open(&paths)?,
                };
                let n = db.backfill_missing_costs()?;
                Ok::<(UsageDb, u64), String>((db, n))
            })
            .await;
            busy_sig.set(false);
            match res {
                Ok(Ok((db, n))) => {
                    db_store.replace(Some(db));
                    app.show_toast(
                        app.raw(&format!("已补全 {n} 条费用记录"), &format!("Backfilled {n} records")),
                        false,
                    );
                    app.refresh_usage();
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    // -----------------------------------------------------------------------
    // Phase 2C: Sessions & Detail
    // -----------------------------------------------------------------------

    pub fn load_tool_sessions(&self, tool: ToolId) {
        self.load_sessions(crate::store::SessionScope::Tool(tool));
    }

    pub fn load_sessions(&self, scope: crate::store::SessionScope) {
        let seq = self.tool_sessions_gen.with(|v| {
            *v = v.wrapping_add(1);
            *v
        });
        self.tool_sessions_loading.set(true);
        let paths = self.paths();
        let sig = self.tool_sessions;
        let loading_sig = self.tool_sessions_loading;
        let gen_store = self.tool_sessions_gen;
        let app = *self;
        self.spawn_app(async move {
            let paths_for_idx = paths.clone();
            let res = blocking(move || {
                let mut list: Vec<SessionMeta> = match scope {
                    crate::store::SessionScope::Tool(tool) => {
                        session::scan_sessions(&paths, tool, 300)
                    }
                    crate::store::SessionScope::Antigravity => {
                        antigravity::scan_antigravity_sessions(&paths.home, 300)
                            .into_iter()
                            .map(SessionMeta::from)
                            .collect()
                    }
                };
                for m in &mut list {
                    if let Some(st) = session::sidecar_title(m) {
                        m.title = Some(st);
                    }
                }
                list
            })
            .await;
            let is_latest = gen_store.with(|v| *v) == seq;
            if is_latest {
                if let Ok(list) = res {
                    let list_for_idx = list.clone();
                    sig.set(Some((scope, list)));
                    loading_sig.set(false);
                    // Sync FTS5 content search index asynchronously so the 461 MB index never blocks rendering.
                    app.spawn_app(async move {
                        let _ = blocking(move || {
                            let scopes = scope.search_scopes();
                            let _ = session_search::sync_sessions_with_progress(
                                &paths_for_idx,
                                &scopes,
                                &list_for_idx,
                                |_, _| {},
                            );
                        })
                        .await;
                    });
                } else {
                    loading_sig.set(false);
                }
            }
        });
    }

    pub fn search_tool_sessions(&self, tool: ToolId, query: String) {
        self.search_sessions(crate::store::SessionScope::Tool(tool), query);
    }

    pub fn search_sessions(&self, scope: crate::store::SessionScope, query: String) {
        self.session_search_query.set(query.clone());
        let seq = self.session_search_seq.with(|v| {
            *v = v.wrapping_add(1);
            *v
        });
        if query.trim().is_empty() {
            self.session_content_hits.set(Default::default());
            return;
        }
        let paths = self.paths();
        let hits_sig = self.session_content_hits;
        let seq_store = self.session_search_seq;
        let q = query.trim().to_owned();
        self.spawn_app(async move {
            let scopes = scope.search_scopes();
            let res = blocking(move || {
                session_search::search_sessions_content(&paths, Some(&scopes), &q, 50)
            })
            .await;
            if seq_store.with(|v| *v) != seq {
                return;
            }
            if let Ok(Ok(hits)) = res {
                let mut map = std::collections::HashMap::new();
                for h in hits {
                    map.insert(h.source_path.clone(), h);
                }
                hits_sig.set(map);
            }
        });
    }

    pub fn open_session_detail(&self, tool: Option<ToolId>, meta: SessionMeta) {
        let seq = self.session_detail_seq.with(|v| {
            *v = v.wrapping_add(1);
            *v
        });
        self.open_session.set(Some((tool, meta.clone())));
        self.session_messages.set(Vec::new());
        self.session_expanded_blocks.set(Default::default());
        self.session_messages_loading.set(true);
        self.session_role_filter.set(None);
        let paths = self.paths();
        let msgs_sig = self.session_messages;
        let loading_sig = self.session_messages_loading;
        let seq_store = self.session_detail_seq;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || session::load_messages(&paths, &meta)).await;
            if seq_store.with(|v| *v) != seq {
                return;
            }
            match res {
                Ok(Ok(msgs)) => msgs_sig.set(msgs),
                Ok(Err(e)) => app.show_toast(
                    app.raw(
                        &format!("加载会话消息失败：{e}"),
                        &format!("Failed to load messages: {e}"),
                    ),
                    true,
                ),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
            loading_sig.set(false);
        });
    }

    pub fn close_session_detail(&self) {
        self.session_detail_seq.with(|v| *v = v.wrapping_add(1));
        self.open_session.set(None);
        self.session_messages.set(Vec::new());
        self.session_expanded_blocks.set(Default::default());
        self.session_messages_loading.set(false);
        self.session_role_filter.set(None);
    }

    /// Release only buffers belonging to views that are already closed so
    /// reopening the window restores the exact visible state with zero flicker.
    pub fn release_hidden_transient_buffers(&self) {
        if self.open_session.with_untracked(Option::is_none) {
            if self.session_messages.with_untracked(|v| !v.is_empty()) {
                self.session_messages.set(Vec::new());
            }
            if self.session_expanded_blocks.with_untracked(|s| !s.is_empty()) {
                self.session_expanded_blocks.set(Default::default());
            }
        }
        if self.usage_heatmap_selection.with_untracked(Option::is_none)
            && self
                .usage_heatmap_drawer_trends
                .with_untracked(|v| !v.is_empty())
        {
            self.usage_heatmap_drawer_trends.set(Vec::new());
        }
        if !self.usage_pricing_picker_open.get_untracked()
            && !self.usage_pricing_sync_picker_open.get_untracked()
            && self.usage_pricing_catalog.with_untracked(|v| !v.is_empty())
        {
            self.usage_pricing_catalog.set(Vec::new());
            self.usage_pricing_catalog_source_loaded.set(None);
        }
        if self.provider_dialog.with_untracked(Option::is_none)
            && !self.provider_raw_json.with_untracked(String::is_empty)
        {
            self.provider_raw_json.set(String::new());
        }
        if self.session_search_query.with_untracked(|q| q.trim().is_empty())
            && self.session_content_hits.with_untracked(|m| !m.is_empty())
        {
            self.session_content_hits.set(std::collections::HashMap::new());
        }
        if self.session_cleanup_modal.with_untracked(Option::is_none)
            && self.session_cleanup_candidates.with_untracked(Option::is_some)
        {
            self.session_cleanup_candidates.set(None);
        }
        if self.skill_multi_select_modal.with_untracked(Option::is_none)
            && self
                .skill_multi_select_selected
                .with_untracked(|s| !s.is_empty())
        {
            self.skill_multi_select_selected.set(Default::default());
        }
        let cur_page = untracked(|| self.page());
        let on_sessions_tab = (cur_page == Page::Antigravity
            && self.ag_tab.get_untracked() == crate::store::AntigravityPageTab::Sessions)
            || (matches!(cur_page, Page::Tool(_))
                && untracked(|| self.tool_tab()) == crate::store::ToolTab::Sessions);
        if !on_sessions_tab
            && self.open_session.with_untracked(Option::is_none)
            && self.session_cleanup_modal.with_untracked(Option::is_none)
            && self.tool_sessions.with_untracked(Option::is_some)
        {
            self.tool_sessions.set(None);
        }
    }

    /// Release closed transient buffers plus short-lived disk scan caches when
    /// hiding the window to the system tray.
    pub fn release_tray_background_caches(&self) {
        self.release_hidden_transient_buffers();
        aitoolplus_core::session::invalidate_cache();
    }

    pub fn save_session_rename(&self) {
        let Some((meta, title)) = self.session_rename_modal.get_untracked() else {
            return;
        };
        self.session_rename_modal.set(None);
        match session::rename_session(&meta, title.trim()) {
            Ok(()) => {
                self.show_toast(self.raw("会话已重命名", "Session renamed"), false);
                if let Some((scope, _)) = self.tool_sessions.get_untracked() {
                    session::invalidate_cache();
                    self.load_sessions(scope);
                }
            }
            Err(e) => self.show_toast(e, true),
        }
    }

    pub fn delete_session(&self, meta: SessionMeta) {
        let paths = self.paths();
        let deleted_path = meta.source_path.clone();
        let deleted_provider = meta.provider_id.clone();
        match session::delete_session_with_paths(&paths, &meta) {
            Ok(()) => {
                session::invalidate_cache();
                session_search::forget_indexed_sources(
                    &paths,
                    &[(deleted_provider, deleted_path.clone())],
                );
                if self
                    .open_session
                    .with_untracked(|o| o.as_ref().is_some_and(|(_, m)| m.source_path == deleted_path))
                {
                    self.close_session_detail();
                }
                self.show_toast(self.raw("会话已删除", "Session deleted"), false);
                if let Some((scope, _)) = self.tool_sessions.get_untracked() {
                    self.load_sessions(scope);
                } else if meta.provider_id == "antigravity"
                    || meta.provider_id.starts_with("antigravity:")
                {
                    self.load_antigravity_sessions();
                }
            }
            Err(e) => self.show_toast(e, true),
        }
    }

    pub fn open_session_cleanup_modal(&self, scope: crate::store::SessionScope) {
        let seq = self.session_cleanup_gen.with(|v| {
            *v = v.wrapping_add(1);
            *v
        });
        self.session_cleanup_candidates.set(None);
        self.session_cleanup_scanning.set(true);
        self.session_cleanup_modal.set(Some("30".into()));

        let paths = self.paths();
        let candidates_sig = self.session_cleanup_candidates;
        let scanning_sig = self.session_cleanup_scanning;
        let modal_sig = self.session_cleanup_modal;
        let gen_store = self.session_cleanup_gen;
        self.spawn_app(async move {
            let res = blocking(move || {
                let mut list: Vec<SessionMeta> = match scope {
                    crate::store::SessionScope::Tool(tool) => {
                        session::scan_all_sessions(&paths, tool)
                    }
                    crate::store::SessionScope::Antigravity => {
                        antigravity::scan_antigravity_sessions(&paths.home, usize::MAX)
                            .into_iter()
                            .map(SessionMeta::from)
                            .collect()
                    }
                };
                for m in &mut list {
                    if let Some(st) = session::sidecar_title(m) {
                        m.title = Some(st);
                    }
                }
                list
            })
            .await;
            let is_latest = gen_store.with(|v| *v) == seq;
            if is_latest {
                if modal_sig.with_untracked(Option::is_some)
                    && let Ok(list) = res
                {
                    candidates_sig.set(Some((scope, list)));
                }
                scanning_sig.set(false);
            }
        });
    }

    pub fn close_session_cleanup_modal(&self) {
        self.session_cleanup_gen.with(|v| {
            *v = v.wrapping_add(1);
        });
        self.session_cleanup_modal.set(None);
        self.session_cleanup_scanning.set(false);
        self.session_cleanup_candidates.set(None);
    }

    pub fn cleanup_stale_sessions(&self, scope: crate::store::SessionScope, days: u64) {
        let paths = self.paths();
        let source_filter = self.session_source_filter.get_untracked();
        let list: Vec<SessionMeta> = self
            .session_cleanup_candidates
            .with_untracked(|o| {
                o.as_ref()
                    .filter(|(sc, _)| *sc == scope)
                    .map(|(_, v)| v.clone())
            })
            .unwrap_or_else(|| {
                self.tool_sessions.with_untracked(|o| {
                    o.as_ref()
                        .filter(|(sc, _)| *sc == scope)
                        .map(|(_, v)| v.clone())
                        .unwrap_or_default()
                })
            })
            .into_iter()
            .filter(|m| source_filter.as_deref().is_none_or(|f| m.provider_id == f))
            .collect();
        let stale = session::filter_stale_sessions(
            &list,
            days as u32,
            chrono::Utc::now().timestamp_millis(),
        );
        self.close_session_cleanup_modal();
        if stale.is_empty() {
            return;
        }
        let forget: Vec<(String, String)> = stale
            .iter()
            .map(|m| (m.provider_id.clone(), m.source_path.clone()))
            .collect();
        self.tool_sessions_loading.set(true);
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let (ok, fail) = session::delete_sessions_batch_with_paths(&paths, &stale);
                session::invalidate_cache();
                if !forget.is_empty() {
                    session_search::forget_indexed_sources(&paths, &forget);
                }
                (ok, fail)
            })
            .await;
            if let Ok((ok, fail)) = res {
                app.show_toast(
                    app.raw(
                        &format!("已清理 {ok} 个会话（失败 {fail}）"),
                        &format!("Cleaned {ok} sessions ({fail} failed)"),
                    ),
                    fail > 0 && ok == 0,
                );
                app.load_sessions(scope);
            } else {
                app.tool_sessions_loading.set(false);
            }
        });
    }

    pub fn export_session_markdown(&self, meta: SessionMeta) {
        let paths = self.paths();
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || session::export_session_markdown(&paths, &meta)).await;
            match res {
                Ok(Ok(md)) => {
                    let _ = nsh_core::prelude::set_clipboard_text(md).await;
                    app.show_toast(
                        app.raw("已复制 Markdown 到剪贴板", "Copied Markdown to clipboard"),
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    // -----------------------------------------------------------------------
    // Phase 3A: Local Proxy Gateway
    // -----------------------------------------------------------------------

    pub fn refresh_gateway_state(&self) {
        let paths = self.paths();
        let status = self.gateway_handle.with(|h| h.as_ref().map(|x| x.status()));
        self.gw_status.set(status);
        let need_logs = untracked(|| self.page()) == Page::Gateway
            || self.gw_requests.with_untracked(Vec::is_empty);
        if !os().is_desktop() {
            let takeovers = vec![
                gateway::get_cli_takeover_status(&paths, GatewayCliKey::Claude),
                gateway::get_cli_takeover_status(&paths, GatewayCliKey::Codex),
            ];
            batch(|| {
                self.gw_takeovers.set(takeovers);
                if need_logs {
                    let reqs = RequestLogStore::list(&paths, 100, 0).unwrap_or_default();
                    self.gw_requests.set(reqs);
                }
            });
            return;
        }
        let takeovers_sig = self.gw_takeovers;
        let reqs_sig = self.gw_requests;
        self.spawn_app(async move {
            let res = blocking(move || {
                let takeovers = vec![
                    gateway::get_cli_takeover_status(&paths, GatewayCliKey::Claude),
                    gateway::get_cli_takeover_status(&paths, GatewayCliKey::Codex),
                ];
                let reqs = if need_logs {
                    Some(RequestLogStore::list(&paths, 100, 0).unwrap_or_default())
                } else {
                    None
                };
                (takeovers, reqs)
            })
            .await;
            if let Ok((takeovers, reqs)) = res {
                batch(|| {
                    takeovers_sig.set(takeovers);
                    if let Some(reqs) = reqs {
                        reqs_sig.set(reqs);
                    }
                });
            }
        });
    }

    pub fn init_gateway_on_startup(&self) {
        let paths = (*self.paths()).clone();
        let settings = self.gw_settings.get_untracked();
        let apps_to_takeover: Vec<(GatewayCliKey, GatewayProxyMode, Option<String>)> = settings
            .takeover_apps
            .iter()
            .filter(|(_, st)| st.enabled)
            .filter_map(|(k, st)| {
                let cli = match k.as_str() {
                    "claude_code" | "claude" => GatewayCliKey::Claude,
                    "codex" => GatewayCliKey::Codex,
                    _ => return None,
                };
                Some((cli, st.mode, st.primary_provider_id.clone()))
            })
            .collect();
        let should_start = settings.enabled || !apps_to_takeover.is_empty();
        if !should_start {
            gateway::cleanup_takeover_placeholders_in_live(&paths, GatewayCliKey::Claude);
            gateway::cleanup_takeover_placeholders_in_live(&paths, GatewayCliKey::Codex);
            self.refresh_gateway_state();
            return;
        }
        if self.gateway_handle.with(|h| h.is_some()) {
            self.refresh_gateway_state();
            return;
        }
        let handle_slot = self.gateway_handle;
        let app = *self;
        self.spawn_app(async move {
            let paths_srv = paths.clone();
            let res = blocking(move || GatewayServer::start_sync(paths_srv, settings)).await;
            if let Ok(Ok(handle)) = res {
                let bound_port = handle.status().port;
                handle_slot.replace(Some(Arc::new(handle)));
                for (cli, mode, primary_id) in apps_to_takeover {
                    let _ = gateway::engage_cli_proxy(&paths, cli, bound_port, mode, primary_id, None);
                }
            }
            app.refresh_gateway_state();
        });
    }

    pub fn start_gateway(&self) {
        if self.gw_busy.get_untracked() {
            return;
        }
        if self.gateway_handle.with(|h| h.is_some()) {
            self.refresh_gateway_state();
            return;
        }
        self.gw_busy.set(true);
        let paths = (*self.paths()).clone();
        let paths_save = paths.clone();
        let settings = self.gw_settings.get_untracked();
        let handle_slot = self.gateway_handle;
        let busy_sig = self.gw_busy;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || GatewayServer::start_sync(paths, settings)).await;
            busy_sig.set(false);
            match res {
                Ok(Ok(handle)) => {
                    handle_slot.replace(Some(Arc::new(handle)));
                    app.gw_settings.update(|gs| {
                        gs.enabled = true;
                        let _ = gs.save(&paths_save);
                    });
                    app.refresh_gateway_state();
                    app.show_toast(app.raw("本地网关已启动", "Local gateway started"), false);
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn stop_gateway(&self) {
        let paths = self.paths();
        for cli in [GatewayCliKey::Claude, GatewayCliKey::Codex] {
            let _ = gateway::restore_cli_direct(&paths, cli);
            gateway::cleanup_takeover_placeholders_in_live(&paths, cli);
        }
        if let Some(h) = self.gateway_handle.replace(None) {
            h.stop();
        }
        self.gw_settings.update(|gs| {
            gs.enabled = false;
            for entry in gs.takeover_apps.values_mut() {
                entry.enabled = false;
            }
            let _ = gs.save(&paths);
        });
        self.refresh_gateway_state();
        self.show_toast(self.raw("本地网关已停止", "Local gateway stopped"), false);
    }

    pub fn engage_cli_takeover(&self, cli: GatewayCliKey) {
        let tool_id = match cli {
            GatewayCliKey::Claude => ToolId::ClaudeCode,
            GatewayCliKey::Codex => ToolId::Codex,
            _ => ToolId::ClaudeCode,
        };
        let (primary_id, primary_name) = self.with_store(|st| {
            let list = &st.tool(tool_id).providers;
            let p = list
                .iter()
                .find(|x| x.is_applied && !x.is_disabled)
                .or_else(|| list.iter().find(|x| !x.is_disabled));
            (p.map(|x| x.id.clone()), p.map(|x| x.name.clone()))
        });
        let paths = self.paths();
        let existing_port = self.gateway_handle.with(|h| h.as_ref().map(|x| x.status().port));
        let app = *self;
        let finish_engage = move |bound_port: u16| {
            let mode = GatewayProxyMode::Failover;
            match gateway::engage_cli_proxy(
                &paths,
                cli,
                bound_port,
                mode,
                primary_id.clone(),
                primary_name.clone(),
            ) {
                Ok(_) => {
                    let app_key = match cli {
                        GatewayCliKey::Claude => "claude_code".to_owned(),
                        GatewayCliKey::Codex => "codex".to_owned(),
                        _ => cli.key().to_owned(),
                    };
                    app.gw_settings.update(|gs| {
                        gs.enabled = true;
                        gs.takeover_apps.insert(
                            app_key,
                            gateway::settings::GatewayCliTakeoverSetting {
                                enabled: true,
                                mode,
                                primary_provider_id: primary_id.clone(),
                            },
                        );
                        let _ = gs.save(&paths);
                    });
                    app.refresh_gateway_state();
                    app.show_toast(
                        app.raw(
                            &format!("{} 已切换为网关接管", cli.as_str()),
                            &format!("{} routed through gateway", cli.as_str()),
                        ),
                        false,
                    );
                }
                Err(e) => app.show_toast(e, true),
            }
        };

        if let Some(port) = existing_port {
            finish_engage(port);
        } else {
            // Start gateway first and await its actual bound port before patching live CLI configs.
            let srv_paths = (*self.paths()).clone();
            let settings = self.gw_settings.get_untracked();
            let handle_slot = self.gateway_handle;
            let busy_sig = self.gw_busy;
            busy_sig.set(true);
            self.spawn_app(async move {
                let res = blocking(move || GatewayServer::start_sync(srv_paths, settings)).await;
                busy_sig.set(false);
                match res {
                    Ok(Ok(handle)) => {
                        let bound_port = handle.status().port;
                        handle_slot.replace(Some(Arc::new(handle)));
                        finish_engage(bound_port);
                    }
                    Ok(Err(e)) => app.show_toast(e, true),
                    Err(e) => app.show_toast(format!("{e}"), true),
                }
            });
        }
    }

    pub fn restore_cli_takeover(&self, cli: GatewayCliKey) {
        let paths = self.paths();
        match gateway::restore_cli_direct(&paths, cli) {
            Ok(_) => {
                gateway::cleanup_takeover_placeholders_in_live(&paths, cli);
                let app_key = match cli {
                    GatewayCliKey::Claude => "claude_code",
                    GatewayCliKey::Codex => "codex",
                    _ => cli.key(),
                };
                self.gw_settings.update(|gs| {
                    if let Some(entry) = gs.takeover_apps.get_mut(app_key) {
                        entry.enabled = false;
                    }
                    let _ = gs.save(&paths);
                });
                self.refresh_gateway_state();
                self.show_toast(
                    self.raw(&format!("{} 已恢复直连", cli.as_str()), &format!("{} restored to direct mode", cli.as_str())),
                    false,
                );
            }
            Err(e) => self.show_toast(e, true),
        }
    }

    pub fn switch_gateway_cli_mode(&self, cli: GatewayCliKey, mode: GatewayProxyMode) {
        let port = self
            .gateway_handle
            .with(|h| h.as_ref().map(|x| x.status().port))
            .unwrap_or_else(|| self.gw_settings.with_untracked(|s| s.port));
        let paths = self.paths();
        let manifest = gateway::CliProxyManifest::read(&paths, cli);
        let primary_id = manifest.as_ref().map(|m| m.primary_provider_id.clone());
        match gateway::engage_cli_proxy(&paths, cli, port, mode, primary_id.clone(), None) {
            Ok(_) => {
                let app_key = match cli {
                    GatewayCliKey::Claude => "claude_code".to_owned(),
                    GatewayCliKey::Codex => "codex".to_owned(),
                    _ => cli.key().to_owned(),
                };
                self.gw_settings.update(|gs| {
                    if let Some(entry) = gs.takeover_apps.get_mut(&app_key) {
                        entry.mode = mode;
                        if primary_id.is_some() {
                            entry.primary_provider_id = primary_id;
                        }
                    }
                    let _ = gs.save(&paths);
                });
                self.refresh_gateway_state();
                self.show_toast(self.raw("接管模式已切换", "Takeover mode switched"), false);
            }
            Err(e) => self.show_toast(e, true),
        }
    }

    pub fn save_gateway_settings(&self, next: GatewaySettings) {
        let paths = self.paths();
        match next.save(&paths) {
            Ok(()) => {
                self.gw_settings.set(next);
                self.show_toast(self.raw("网关设置已保存", "Gateway settings saved"), false);
            }
            Err(e) => self.show_toast(format!("{e}"), true),
        }
    }

    pub fn set_gateway_primary_provider(&self, cli: GatewayCliKey, provider_id: &str) {
        let tool = match cli {
            GatewayCliKey::Claude => ToolId::ClaudeCode,
            GatewayCliKey::Codex => ToolId::Codex,
            _ => return,
        };
        let pid = provider_id.to_owned();
        let mut p_name = None;
        self.mutate_store(|st| {
            let section = st.tool_mut(tool);
            p_name = aitoolplus_core::providers::select(&mut section.providers, &pid)
                .map(|p| p.name);
        });
        let paths = self.paths();
        if let Some(mut manifest) = gateway::CliProxyManifest::read(&paths, cli)
            && manifest.enabled
        {
            manifest.primary_provider_id = provider_id.to_owned();
            let _ = manifest.write(&paths);
            let port = self
                .gateway_handle
                .with(|h| h.as_ref().map(|x| x.status().port))
                .unwrap_or_else(|| self.gw_settings.with_untracked(|s| s.port));
            let _ = gateway::engage_cli_proxy(
                &paths,
                cli,
                port,
                manifest.mode,
                Some(provider_id.to_owned()),
                p_name,
            );
        }
        // Also place at front of failover_priorities preserving relative order
        let mut settings = self.gw_settings.get_untracked();
        let list = settings.failover_priorities.entry(cli.as_str().to_owned()).or_default();
        list.retain(|x| x != provider_id);
        list.insert(0, provider_id.to_owned());
        let _ = settings.save(&paths);
        self.gw_settings.set(settings);
        self.refresh_gateway_state();
        self.show_toast(self.raw("已设为 P0 主渠道", "Promoted to P0 primary"), false);
    }

    pub fn reorder_failover_item(&self, cli: GatewayCliKey, from: usize, to: usize) {
        if from == to {
            return;
        }
        let tool = match cli {
            GatewayCliKey::Claude => ToolId::ClaudeCode,
            GatewayCliKey::Codex => ToolId::Codex,
            _ => return,
        };
        let saved_order = self.gw_settings.with_untracked(|s| {
            s.failover_priorities
                .get(cli.as_str())
                .cloned()
                .unwrap_or_default()
        });
        let active_primary = self.gw_takeovers.with_untracked(|list| {
            list.iter()
                .find(|t| t.cli_key == cli && t.enabled)
                .and_then(|t| t.primary_provider_id.clone())
        });
        let mut moved_ids: Option<Vec<String>> = None;
        let mut new_primary: Option<String> = None;
        self.mutate_store(|st| {
            let provs = &mut st.tool_mut(tool).providers;
            let mut by_sort: Vec<&aitoolplus_core::providers::ProviderRecord> =
                provs.iter().filter(|p| !p.is_disabled).collect();
            by_sort.sort_by_key(|p| p.sort_index);

            let mut ordered_ids: Vec<String> = Vec::with_capacity(by_sort.len());
            if let Some(ref pid) = active_primary
                && by_sort.iter().any(|p| &p.id == pid)
            {
                ordered_ids.push(pid.clone());
            }
            for id in &saved_order {
                if !ordered_ids.contains(id) && by_sort.iter().any(|p| &p.id == id) {
                    ordered_ids.push(id.clone());
                }
            }
            for p in by_sort {
                if !ordered_ids.contains(&p.id) {
                    ordered_ids.push(p.id.clone());
                }
            }

            let len = ordered_ids.len();
            let to = to.min(len.saturating_sub(1));
            if from < len && to < len && from != to {
                let item = ordered_ids.remove(from);
                ordered_ids.insert(to, item);
                for (rank, id) in ordered_ids.iter().enumerate() {
                    if let Some(p) = provs.iter_mut().find(|p| &p.id == id) {
                        p.sort_index = rank as i32;
                    }
                }
                provs.sort_by_key(|p| p.sort_index);
                if from == 0 || to == 0 {
                    new_primary = ordered_ids.first().cloned();
                }
                moved_ids = Some(ordered_ids);
            }
        });
        if let Some(ids) = moved_ids {
            let mut settings = self.gw_settings.get_untracked();
            settings.failover_priorities.insert(cli.as_str().to_owned(), ids);
            let paths = self.paths();
            let _ = settings.save(&paths);
            self.gw_settings.set(settings);
            if let Some(pid) = new_primary {
                self.set_gateway_primary_provider(cli, &pid);
            } else {
                self.refresh_gateway_state();
                self.show_toast(self.raw("已更新故障转移顺序", "Failover order updated"), false);
            }
        }
    }

    pub fn clear_gateway_request_logs(&self) {
        let paths = self.paths();
        match RequestLogStore::clear(&paths) {
            Ok(_) => {
                self.gw_requests.set(Vec::new());
                self.show_toast(self.raw("已清空网关请求日志", "Gateway request logs cleared"), false);
            }
            Err(e) => self.show_toast(e, true),
        }
    }

    pub fn open_gateway_request_detail(&self, id: String) {
        let paths = self.paths();
        if let Ok(Some(detail)) = RequestLogStore::get_detail(&paths, &id) {
            self.gw_selected_request.set(Some(detail));
        }
    }

    // -----------------------------------------------------------------------
    // Phase 3B: MCP Servers & Skills
    // -----------------------------------------------------------------------

    pub fn save_mcp_draft(&self) {
        let Some(draft) = self.mcp_dialog.get_untracked() else {
            return;
        };
        let name = draft.name.trim().to_owned();
        if name.is_empty() {
            self.show_toast(self.raw("请输入 MCP 服务名称", "Enter an MCP server name"), true);
            return;
        }
        let existing = draft
            .editing_id
            .as_deref()
            .and_then(|id| self.with_store(|st| st.mcp.servers.iter().find(|s| s.id == id).cloned()));
        let mut cfg = if let Some(ref ex) = existing
            && ex.server_type == draft.server_type
            && let Some(map) = ex.server_config.as_object()
        {
            map.clone()
        } else {
            serde_json::Map::new()
        };
        match draft.server_type {
            McpServerType::Stdio => {
                let cmd = draft.command.trim();
                if cmd.is_empty() {
                    self.show_toast(self.raw("请输入启动命令", "Enter a command"), true);
                    return;
                }
                cfg.insert("command".into(), Value::String(cmd.into()));
                let args: Vec<Value> = mcp::split_shell_args(&draft.args)
                    .into_iter()
                    .map(Value::String)
                    .collect();
                if !args.is_empty() {
                    cfg.insert("args".into(), Value::Array(args));
                } else {
                    cfg.remove("args");
                }
                if !draft.env_json.trim().is_empty() {
                    match serde_json::from_str::<Value>(&draft.env_json) {
                        Ok(v) if v.is_object() => {
                            cfg.insert("env".into(), v);
                        }
                        Ok(_) => {
                            self.show_toast(
                                self.raw("Env 必须是 JSON 对象", "Env must be a JSON object"),
                                true,
                            );
                            return;
                        }
                        Err(e) => {
                            self.show_toast(
                                self.raw(&format!("Env JSON 格式错误: {e}"), &format!("Invalid Env JSON: {e}")),
                                true,
                            );
                            return;
                        }
                    }
                } else {
                    cfg.remove("env");
                }
            }
            McpServerType::Http | McpServerType::Sse => {
                let url = draft.url.trim();
                if url.is_empty() {
                    self.show_toast(self.raw("请输入服务 URL", "Enter a server URL"), true);
                    return;
                }
                cfg.insert("url".into(), Value::String(url.into()));
                if !draft.headers_json.trim().is_empty() {
                    match serde_json::from_str::<Value>(&draft.headers_json) {
                        Ok(v) if v.is_object() => {
                            cfg.insert("headers".into(), v);
                        }
                        Ok(_) => {
                            self.show_toast(
                                self.raw("Headers 必须是 JSON 对象", "Headers must be a JSON object"),
                                true,
                            );
                            return;
                        }
                        Err(e) => {
                            self.show_toast(
                                self.raw(
                                    &format!("Headers JSON 格式错误: {e}"),
                                    &format!("Invalid Headers JSON: {e}"),
                                ),
                                true,
                            );
                            return;
                        }
                    }
                } else {
                    cfg.remove("headers");
                }
            }
        }
        let prev_tools: Vec<String> = existing
            .as_ref()
            .map(|ex| ex.enabled_tools.clone())
            .unwrap_or_default();
        let prev_name = existing.as_ref().map(|ex| ex.name.clone());
        let mut server = match existing {
            Some(mut ex) => {
                ex.name = name;
                ex.server_type = draft.server_type;
                ex.server_config = Value::Object(cfg);
                ex
            }
            None => {
                let mut s = McpServer::new(name, draft.server_type, Value::Object(cfg));
                if let Some(id) = draft.editing_id {
                    s.id = id;
                }
                s
            }
        };
        server.user_group = if draft.group.trim().is_empty() {
            None
        } else {
            Some(draft.group.trim().into())
        };
        server.enabled_tools = draft.enabled_tools.iter().map(|t| t.key().to_owned()).collect();
        let paths = self.paths();
        let sync_server = server.clone();
        let sync_id = sync_server.id.clone();
        let mut sync_results: Vec<(ToolId, Result<(), String>)> = Vec::new();
        let mut removed_tools: Vec<ToolId> = Vec::new();
        let mut first_err: Option<String> = None;

        if sync_server.management_enabled {
            for key in &prev_tools {
                if !sync_server.enabled_tools.iter().any(|k| k == key)
                    && let Some(tool) = ToolId::from_key(key)
                {
                    let rm_name = prev_name.as_deref().unwrap_or(&sync_server.name);
                    if let Err(e) = mcp::remove_server_from_tool(&paths, rm_name, tool)
                        && first_err.is_none()
                    {
                        first_err = Some(format!("{}: {e}", tool.name_en()));
                    }
                    removed_tools.push(tool);
                }
            }
            if let Some(ref old_n) = prev_name
                && old_n != &sync_server.name
            {
                for key in &prev_tools {
                    if let Some(tool) = ToolId::from_key(key)
                        && let Err(e) = mcp::remove_server_from_tool(&paths, old_n, tool)
                        && first_err.is_none()
                    {
                        first_err = Some(format!("{}: {e}", tool.name_en()));
                    }
                }
            }
            for key in &sync_server.enabled_tools {
                if let Some(tool) = ToolId::from_key(key) {
                    let res = mcp::sync_server_to_tool(&paths, &sync_server, tool);
                    if let Err(ref e) = res
                        && first_err.is_none()
                    {
                        first_err = Some(format!("{}: {e}", tool.name_en()));
                    }
                    sync_results.push((tool, res));
                }
            }
        }

        let mut persisted = server;
        if let Some(details) = persisted.sync_details.as_mut().and_then(Value::as_object_mut) {
            for tool in &removed_tools {
                details.remove(tool.key());
            }
        }
        for (tool, res) in sync_results {
            match res {
                Ok(()) => persisted.record_sync_pub(tool, true, None),
                Err(e) => persisted.record_sync_pub(tool, false, Some(e)),
            }
        }
        let _ = sync_id;
        self.mutate_store(|st| mcp::upsert(&mut st.mcp, persisted));
        self.mcp_dialog.set(None);
        if let Some(err) = first_err {
            self.show_toast(
                self.raw(
                    &format!("MCP 服务已保存，但部分工具同步失败：{err}"),
                    &format!("Saved, but tool sync failed: {err}"),
                ),
                true,
            );
        } else {
            self.show_toast(self.raw("MCP 服务已保存", "MCP server saved"), false);
        }
    }

    pub fn import_discovered_mcp(&self) {
        let paths = self.paths();
        let mut tmp_mcp = self.store_snapshot().mcp;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let (count, _) = mcp::import_discovered(&paths, &mut tmp_mcp);
                (count, tmp_mcp)
            })
            .await;
            match res {
                Ok((count, discovered)) => {
                    app.mutate_store(|st| {
                        for srv in discovered.servers {
                            if let Some(existing) = st
                                .mcp
                                .servers
                                .iter_mut()
                                .find(|e| e.id == srv.id || e.name == srv.name)
                            {
                                let mut merged = false;
                                for tk in srv.enabled_tools {
                                    if !existing.enabled_tools.contains(&tk) {
                                        existing.enabled_tools.push(tk);
                                        merged = true;
                                    }
                                }
                                if merged {
                                    existing.touch();
                                }
                            } else {
                                mcp::upsert(&mut st.mcp, srv);
                            }
                        }
                    });
                    app.show_toast(
                        app.raw(
                            &format!("发现并导入 {count} 个 MCP 服务"),
                            &format!("Discovered & imported {count} MCP server(s)"),
                        ),
                        false,
                    );
                }
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn toggle_mcp_management(&self, id: &str, enabled: bool) {
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        mcp::set_management_enabled(&mut snap.mcp, id, enabled);
        let mut first_err: Option<String> = None;
        if let Some(server) = snap.mcp.servers.iter_mut().find(|s| s.id == id) {
            let server_name = server.name.clone();
            let server_snapshot = server.clone();
            for key in server_snapshot.enabled_tools.clone() {
                if let Some(tool) = ToolId::from_key(&key) {
                    let res = if enabled {
                        mcp::sync_server_to_tool(&paths, &server_snapshot, tool)
                    } else {
                        mcp::remove_server_from_tool(&paths, &server_name, tool)
                    };
                    match res {
                        Ok(()) => server.record_sync_pub(tool, true, None),
                        Err(e) => {
                            server.record_sync_pub(tool, false, Some(e.clone()));
                            if first_err.is_none() {
                                first_err = Some(format!("{}: {e}", tool.name_en()));
                            }
                        }
                    }
                }
            }
        }
        self.mutate_store(|st| st.mcp = snap.mcp);
        if let Some(err) = first_err {
            self.show_toast(
                self.raw(
                    &format!("部分工具同步失败：{err}"),
                    &format!("MCP sync failed for some tools: {err}"),
                ),
                true,
            );
        }
    }

    pub fn toggle_mcp_tool(&self, id: &str, tool: ToolId) {
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        mcp::toggle_tool(&mut snap.mcp, id, tool);
        let mut sync_err: Option<String> = None;
        if let Some(server) = snap.mcp.servers.iter_mut().find(|s| s.id == id)
            && server.management_enabled
        {
            let server_snapshot = server.clone();
            let res = if server_snapshot.is_enabled_in(tool) {
                mcp::sync_server_to_tool(&paths, &server_snapshot, tool)
            } else {
                mcp::remove_server_from_tool(&paths, &server_snapshot.name, tool)
            };
            match res {
                Ok(()) => server.record_sync_pub(tool, true, None),
                Err(e) => {
                    server.record_sync_pub(tool, false, Some(e.clone()));
                    sync_err = Some(e);
                }
            }
        }
        self.mutate_store(|st| st.mcp = snap.mcp);
        if let Some(err) = sync_err {
            self.show_toast(
                self.raw(
                    &format!("{} 同步失败：{err}", tool.name_zh()),
                    &format!("{} sync failed: {err}", tool.name_en()),
                ),
                true,
            );
        }
    }

    pub fn delete_mcp_server(&self, id: &str) {
        let paths = self.paths();
        let existing =
            self.with_store(|st| st.mcp.servers.iter().find(|s| s.id == id).cloned());
        let mut rm_err: Option<String> = None;
        if let Some(server) = existing
            && server.management_enabled
        {
            for key in &server.enabled_tools {
                if let Some(tool) = ToolId::from_key(key)
                    && let Err(e) = mcp::remove_server_from_tool(&paths, &server.name, tool)
                    && rm_err.is_none()
                {
                    rm_err = Some(format!("{}: {e}", tool.name_en()));
                }
            }
        }
        let id = id.to_owned();
        self.mutate_store(|st| {
            mcp::delete(&mut st.mcp, &id);
        });
        if let Some(err) = rm_err {
            self.show_toast(
                self.raw(
                    &format!("已删除，但部分工具配置清理失败：{err}"),
                    &format!("Deleted, but tool cleanup failed: {err}"),
                ),
                true,
            );
        } else {
            self.show_toast(self.raw("MCP 服务已删除", "MCP server deleted"), false);
        }
    }

    pub fn sync_all_mcp(&self) {
        let paths = self.paths();
        let mut snapshot = self.store_snapshot();
        let results = mcp::sync_all_enabled(&paths, &mut snapshot.mcp);
        self.mutate_store(|st| st.mcp = snapshot.mcp);
        let ok: usize = results.iter().map(|(_, o, _)| o).sum();
        let fail: usize = results.iter().map(|(_, _, f)| f).sum();
        self.show_toast(
            self.raw(
                &format!("MCP 同步完成：{ok} 成功 / {fail} 失败"),
                &format!("MCP synced: {ok} ok / {fail} failed"),
            ),
            fail > 0 && ok == 0,
        );
    }

    pub fn import_mcp_from_json(&self) {
        self.import_mcp_from_json_with_tools(&[]);
    }

    pub fn import_mcp_from_json_with_tools(&self, target_tools: &[ToolId]) {
        let Some(raw) = self.mcp_import_json_modal.get_untracked() else {
            return;
        };
        let mut count = 0usize;
        let res = mcp::parse_mcp_servers_from_json(&raw);
        match res {
            Ok(servers) if servers.is_empty() => {
                self.show_toast(
                    self.raw("未在 JSON 中找到有效的 MCP 服务", "No valid MCP servers found in JSON"),
                    true,
                );
            }
            Ok(servers) => {
                let paths = self.paths();
                let mut to_resync: Vec<McpServer> = Vec::new();
                self.mutate_store(|st| {
                    for (name, server_type, cfg) in servers {
                        if let Some(existing) =
                            st.mcp.servers.iter_mut().find(|e| e.name == name)
                        {
                            existing.server_type = server_type;
                            existing.server_config = cfg;
                            for tool in target_tools {
                                let key = tool.key().to_owned();
                                if !existing.enabled_tools.contains(&key) {
                                    existing.enabled_tools.push(key);
                                }
                            }
                            existing.touch();
                            if existing.management_enabled {
                                to_resync.push(existing.clone());
                            }
                        } else {
                            let mut s = McpServer::new(name, server_type, cfg);
                            for tool in target_tools {
                                let key = tool.key().to_owned();
                                if !s.enabled_tools.contains(&key) {
                                    s.enabled_tools.push(key);
                                }
                            }
                            if !s.enabled_tools.is_empty() && s.management_enabled {
                                to_resync.push(s.clone());
                            }
                            mcp::upsert(&mut st.mcp, s);
                        }
                        count += 1;
                    }
                });
                let mut sync_err: Option<String> = None;
                let mut sync_records: Vec<(String, ToolId, Result<(), String>)> = Vec::new();
                for server in &to_resync {
                    for key in &server.enabled_tools {
                        if let Some(tool) = ToolId::from_key(key) {
                            let res = mcp::sync_server_to_tool(&paths, server, tool);
                            if let Err(ref e) = res
                                && sync_err.is_none()
                            {
                                sync_err = Some(format!("{}/{}: {e}", server.name, tool.name_en()));
                            }
                            sync_records.push((server.id.clone(), tool, res));
                        }
                    }
                }
                if !sync_records.is_empty() {
                    self.mutate_store(|st| {
                        for (id, tool, res) in sync_records {
                            if let Some(srv) = st.mcp.servers.iter_mut().find(|x| x.id == id) {
                                match res {
                                    Ok(()) => srv.record_sync_pub(tool, true, None),
                                    Err(e) => srv.record_sync_pub(tool, false, Some(e)),
                                }
                            }
                        }
                    });
                }
                self.mcp_import_json_modal.set(None);
                if let Some(err) = sync_err {
                    self.show_toast(
                        self.raw(
                            &format!("已导入 {count} 个服务，但部分工具同步失败：{err}"),
                            &format!("Imported {count} server(s), sync failed: {err}"),
                        ),
                        true,
                    );
                } else {
                    self.show_toast(
                        self.raw(
                            &format!("已导入 {count} 个 MCP 服务"),
                            &format!("Imported {count} MCP server(s)"),
                        ),
                        false,
                    );
                }
            }
            Err(e) => self.show_toast(e, true),
        }
    }

    pub fn ensure_default_skill_repos(&self) {
        let mut changed = false;
        let has_legacy = self.with_store(|st| {
            st.skills.settings.repos.iter().any(|r| {
                r.owner.eq_ignore_ascii_case("cexll") && r.name.eq_ignore_ascii_case("myclaude")
            })
        });
        if has_legacy {
            changed = true;
            self.mutate_store(|st| {
                let has_new = st.skills.settings.repos.iter().any(|r| {
                    r.owner.eq_ignore_ascii_case("stellarlinkco")
                        && r.name.eq_ignore_ascii_case("myclaude")
                });
                if has_new {
                    st.skills.settings.repos.retain(|r| {
                        !(r.owner.eq_ignore_ascii_case("cexll")
                            && r.name.eq_ignore_ascii_case("myclaude"))
                    });
                } else {
                    for r in &mut st.skills.settings.repos {
                        if r.owner.eq_ignore_ascii_case("cexll")
                            && r.name.eq_ignore_ascii_case("myclaude")
                        {
                            r.owner = "stellarlinkco".to_string();
                        }
                    }
                }
            });
        }
        let missing: Vec<skills::SkillRepo> = self.with_store(|st| {
            skills::default_skill_repos()
                .into_iter()
                .filter(|def_repo| {
                    !st.skills.settings.repos.iter().any(|r| {
                        r.owner.eq_ignore_ascii_case(&def_repo.owner)
                            && r.name.eq_ignore_ascii_case(&def_repo.name)
                    })
                })
                .collect()
        });
        if !missing.is_empty() {
            changed = true;
            self.mutate_store(|st| {
                for r in missing {
                    st.skills.settings.repos.push(r);
                }
            });
        }
        let _ = changed;
    }

    pub fn import_existing_skills(&self) {
        if self.skills_busy.get_untracked() {
            return;
        }
        self.skills_busy.set(true);
        self.skills_busy_action.set(Some("import"));
        let paths = self.paths();
        let mut tmp = self.store_snapshot().skills;
        let busy_sig = self.skills_busy;
        let action_sig = self.skills_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let imported = skills::scan_and_import_existing(&paths, &mut tmp)?;
                skills::scan_central(&mut tmp, &paths);
                Ok::<_, String>((tmp, imported))
            })
            .await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok((tmp_skills, imported))) => {
                    let count = imported.len();
                    let paths_merge = app.paths();
                    app.mutate_store(|st| {
                        for sk in tmp_skills.skills {
                            if !st.skills.skills.iter().any(|e| e.id == sk.id || e.name == sk.name) {
                                skills::upsert(&mut st.skills, sk);
                            }
                        }
                        skills::scan_central(&mut st.skills, &paths_merge);
                    });
                    app.show_toast(
                        app.raw(
                            &format!("已导入 {count} 个现有技能"),
                            &format!("Imported {count} existing skill(s)"),
                        ),
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn scan_and_sync_skills(&self) {
        if self.skills_busy.get_untracked() {
            return;
        }
        self.skills_busy.set(true);
        self.skills_busy_action.set(Some("sync_all"));
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        let busy_sig = self.skills_busy;
        let action_sig = self.skills_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let found = skills::scan_central(&mut snap.skills, &paths);
                let _ = skills::sync_all(&mut snap.skills, &paths);
                (snap.skills, found)
            })
            .await;
            busy_sig.set(false);
            action_sig.set(None);
            if let Ok((next_skills, found)) = res {
                let paths_merge = app.paths();
                app.mutate_store(|st| {
                    for sk in next_skills.skills {
                        if !st.skills.skills.iter().any(|e| e.id == sk.id) {
                            skills::upsert(&mut st.skills, sk);
                        }
                    }
                    skills::scan_central(&mut st.skills, &paths_merge);
                });
                app.show_toast(
                    app.raw(&format!("已扫描并同步（新增 {found}）"), &format!("Scanned & synced ({found} new)")),
                    false,
                );
            }
        });
    }

    fn format_duplicate_skill_message(app: AppStore, conflicts: &[String]) -> SharedString {
        let joined = conflicts.join("\n");
        app.raw(
            &format!("以下技能已存在，继续操作将覆盖原有目录：\n{joined}\n\n确定覆盖吗？"),
            &format!(
                "The following skills already exist and will be overwritten:\n{joined}\n\nOverwrite anyway?"
            ),
        )
    }

    pub fn restore_skills_to_plain(&self) {
        if self.skills_busy.get_untracked() {
            return;
        }
        self.skills_busy.set(true);
        self.skills_busy_action.set(Some("restore"));
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        let busy_sig = self.skills_busy;
        let action_sig = self.skills_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let (restored, failed) = skills::restore_all_to_plain(&mut snap.skills, &paths);
                (snap.skills, restored, failed)
            })
            .await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok((next_skills, restored, failed)) => {
                    app.mutate_store(|st| {
                        st.skills = next_skills;
                    });
                    let msg = if failed > 0 {
                        app.raw(
                            &format!("已将 {restored} 个目录还原为普通目录，{failed} 个失败"),
                            &format!("Restored {restored} folder(s) to plain directories ({failed} failed)"),
                        )
                    } else {
                        app.raw(
                            &format!("已将 {restored} 个目录还原为普通目录"),
                            &format!("Restored {restored} folder(s) to plain directories"),
                        )
                    };
                    app.show_toast(msg, failed > 0 && restored == 0);
                }
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn pick_and_import_skill_dir(&self) {
        if self.skills_busy.get_untracked() {
            return;
        }
        let app = *self;
        #[cfg(not(target_arch = "wasm32"))]
        self.spawn_app(async move {
            let title = app
                .raw("选择包含 SKILL.md 的目录", "Select folder containing SKILL.md")
                .to_string();
            let dialog = rfd::AsyncFileDialog::new().set_title(&title);
            if let Some(folder) = dialog.pick_folder().await {
                let path = folder.path().to_path_buf();
                let folder_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.trim_end_matches(skills::DISABLED_SUFFIX).to_string())
                    .unwrap_or_default();
                let paths = app.paths();
                let conflicts = if folder_name.is_empty() {
                    Vec::new()
                } else {
                    app.with_store(|st| {
                        skills::find_existing_skill_conflicts(&st.skills, &paths, &[folder_name])
                    })
                };
                if !conflicts.is_empty() {
                    app.confirm_modal.set(Some(ConfirmModal {
                        title: app.raw("技能已存在", "Skill Already Exists"),
                        message: Self::format_duplicate_skill_message(app, &conflicts),
                        action: ConfirmAction::OverwriteImportSkillDir(path),
                    }));
                } else {
                    app.run_import_skill_dir(path, false);
                }
            }
        });
    }

    pub fn run_import_skill_dir(&self, path: PathBuf, overwrite: bool) {
        if self.skills_busy.get_untracked() {
            return;
        }
        self.skills_busy.set(true);
        self.skills_busy_action.set(Some("import_dir"));
        let paths = self.paths();
        let settings = self.store_snapshot().skills.settings;
        let busy_sig = self.skills_busy;
        let action_sig = self.skills_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || skills::install_into_central(&settings, &paths, &path)).await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok(name)) => {
                    let paths_merge = app.paths();
                    app.mutate_store(|st| {
                        skills::scan_central(&mut st.skills, &paths_merge);
                    });
                    let msg = if overwrite {
                        app.raw(
                            &format!("已覆盖导入技能 “{name}”"),
                            &format!("Overwrote and imported skill \"{name}\""),
                        )
                    } else {
                        app.raw(
                            &format!("已导入技能 “{name}”"),
                            &format!("Imported skill \"{name}\""),
                        )
                    };
                    app.show_toast(msg, false);
                }
                Ok(Err(e)) => app.show_toast(
                    app.raw(&format!("导入失败: {e}"), &format!("Import failed: {e}")),
                    true,
                ),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn pick_and_install_skill_zip(&self) {
        if self.skills_busy.get_untracked() {
            return;
        }
        let app = *self;
        #[cfg(not(target_arch = "wasm32"))]
        self.spawn_app(async move {
            let title = app
                .raw("选择包含 Skill 的 ZIP 压缩包", "Select Skill ZIP archive")
                .to_string();
            let filter_label = app
                .raw("ZIP 压缩包 (*.zip)", "ZIP Archive (*.zip)")
                .to_string();
            let dialog = rfd::AsyncFileDialog::new()
                .set_title(&title)
                .add_filter(&filter_label, &["zip"]);
            if let Some(handle) = dialog.pick_file().await {
                let zip_path = handle.path().to_path_buf();
                app.skills_busy.set(true);
                app.skills_busy_action.set(Some("import_zip"));
                let zip_for_inspect = zip_path.clone();
                let inspect_res =
                    blocking(move || skills::inspect_zip_skill_names(&zip_for_inspect)).await;
                app.skills_busy.set(false);
                app.skills_busy_action.set(None);
                match inspect_res {
                    Ok(Ok(candidate_names)) => {
                        let paths = app.paths();
                        let conflicts = app.with_store(|st| {
                            skills::find_existing_skill_conflicts(
                                &st.skills,
                                &paths,
                                &candidate_names,
                            )
                        });
                        if !conflicts.is_empty() {
                            app.confirm_modal.set(Some(ConfirmModal {
                                title: app.raw("存在重复技能", "Duplicate Skills Detected"),
                                message: Self::format_duplicate_skill_message(app, &conflicts),
                                action: ConfirmAction::OverwriteInstallSkillZip(zip_path),
                            }));
                        } else {
                            app.run_install_skill_zip(zip_path, false);
                        }
                    }
                    Ok(Err(e)) => app.show_toast(
                        app.raw(&format!("ZIP 安装失败: {e}"), &format!("ZIP install failed: {e}")),
                        true,
                    ),
                    Err(e) => app.show_toast(format!("{e}"), true),
                }
            }
        });
    }

    pub fn run_install_skill_zip(&self, zip_path: PathBuf, overwrite: bool) {
        if self.skills_busy.get_untracked() {
            return;
        }
        self.skills_busy.set(true);
        self.skills_busy_action.set(Some("import_zip"));
        let paths = self.paths();
        let mut store = self.store_snapshot().skills;
        let busy_sig = self.skills_busy;
        let action_sig = self.skills_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                skills::install_from_zip(&paths, &mut store, &zip_path)
                    .map(|installed| (installed, store))
            })
            .await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok((installed, next_skills))) => {
                    let paths_merge = app.paths();
                    app.mutate_store(|st| {
                        for sk in next_skills.skills {
                            skills::upsert(&mut st.skills, sk);
                        }
                        skills::scan_central(&mut st.skills, &paths_merge);
                    });
                    let count = installed.len();
                    let names = installed.join(", ");
                    let msg = if overwrite {
                        app.raw(
                            &format!("成功从 ZIP 覆盖安装 {count} 个技能: {names}"),
                            &format!("Overwrote and installed {count} skill(s) from ZIP: {names}"),
                        )
                    } else {
                        app.raw(
                            &format!("成功从 ZIP 安装 {count} 个技能: {names}"),
                            &format!("Installed {count} skill(s) from ZIP: {names}"),
                        )
                    };
                    app.show_toast(msg, false);
                }
                Ok(Err(e)) => app.show_toast(
                    app.raw(&format!("ZIP 安装失败: {e}"), &format!("ZIP install failed: {e}")),
                    true,
                ),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn update_all_skills(&self) {
        if self.skills_busy.get_untracked() {
            return;
        }
        self.skills_busy.set(true);
        self.skills_busy_action.set(Some("update_all"));
        self.skills_update_progress.set(None);
        self.show_toast(
            self.raw("正在检查并更新远程 Skill…", "Checking & updating remote skills…"),
            false,
        );
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        let busy_sig = self.skills_busy;
        let action_sig = self.skills_busy_action;
        let progress_sig = self.skills_update_progress;
        let app = *self;
        self.spawn_app(async move {
            let prep = blocking(move || {
                let linked = skills::sync_skill_sources_from_lockfiles(&mut snap.skills, &paths);
                let repo_dir = skills::central_repo_path(&snap.skills.settings, &paths);
                let mut groups: Vec<(String, Vec<skills::Skill>)> = Vec::new();
                let mut gh_groups: std::collections::BTreeMap<
                    (String, String),
                    (String, Vec<skills::Skill>),
                > = std::collections::BTreeMap::new();
                let mut skipped_local = 0usize;

                for sk in snap.skills.skills {
                    let central_dir = repo_dir.join(&sk.central_path);
                    if sk.source_type == "git"
                        && aitoolplus_core::skill_git::is_git_repository(&central_dir)
                    {
                        groups.push((sk.name.clone(), vec![sk]));
                    } else if let Some((owner, repo)) = sk
                        .source_ref
                        .as_deref()
                        .and_then(skills::parse_github_owner_repo)
                    {
                        let key = (owner.to_lowercase(), repo.to_lowercase());
                        gh_groups
                            .entry(key)
                            .or_insert_with(|| (format!("{owner}/{repo}"), Vec::new()))
                            .1
                            .push(sk);
                    } else {
                        skipped_local += 1;
                    }
                }
                for (_, entry) in gh_groups {
                    groups.push(entry);
                }
                (snap.skills.settings, linked, skipped_local, groups)
            })
            .await;

            let (settings, linked, skipped_local, groups) = match prep {
                Ok(v) => v,
                Err(e) => {
                    busy_sig.set(false);
                    action_sig.set(None);
                    progress_sig.set(None);
                    app.show_toast(format!("{e}"), true);
                    return;
                }
            };

            let total_groups = groups.len();
            if total_groups == 0 {
                busy_sig.set(false);
                action_sig.set(None);
                progress_sig.set(None);
                let msg = if skipped_local > 0 {
                    app.raw(
                        &format!(
                            "已检查全部技能（跳过 {skipped_local} 个本地技能，无远程技能可更新）"
                        ),
                        &format!(
                            "Checked all skills ({skipped_local} local skipped, no remote updates)"
                        ),
                    )
                } else {
                    app.raw("暂无可更新的技能", "No skills to update")
                };
                app.show_toast(msg, false);
                return;
            }

            progress_sig.set(Some((0, total_groups)));

            struct UpdateAllAcc {
                done_groups: usize,
                total_groups: usize,
                updated: usize,
                skipped_local: usize,
                linked: usize,
                failed: Vec<(String, String)>,
                remaining_workers: usize,
            }

            let worker_count = total_groups.min(4);
            let queue = std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::VecDeque::from(groups),
            ));
            let acc = std::rc::Rc::new(std::cell::RefCell::new(UpdateAllAcc {
                done_groups: 0,
                total_groups,
                updated: 0,
                skipped_local,
                linked,
                failed: Vec::new(),
                remaining_workers: worker_count,
            }));

            for _ in 0..worker_count {
                let queue = queue.clone();
                let acc = acc.clone();
                let settings = settings.clone();
                app.spawn_app(async move {
                    loop {
                        let next_item = queue.lock().ok().and_then(|mut q| q.pop_front());
                        let Some((repo_label, group_skills)) = next_item else {
                            break;
                        };
                        let group_ids: std::collections::HashSet<String> =
                            group_skills.iter().map(|s| s.id.clone()).collect();
                        let paths_w = app.paths();
                        let mut mini = skills::SkillsStore {
                            settings: settings.clone(),
                            skills: group_skills,
                            ..Default::default()
                        };
                        let res = blocking(move || {
                            let rep = skills::update_all_skills_detailed(&mut mini, &paths_w);
                            (mini.skills, rep)
                        })
                        .await;

                        match res {
                            Ok((mini_skills, rep)) => {
                                app.update_store_mem(|st| {
                                    for updated in mini_skills {
                                        if !group_ids.contains(&updated.id) {
                                            continue;
                                        }
                                        if let Some(existing) = st
                                            .skills
                                            .skills
                                            .iter_mut()
                                            .find(|e| e.id == updated.id)
                                        {
                                            existing.name = updated.name;
                                            existing.description = updated.description;
                                            existing.tags = updated.tags;
                                            existing.source_type = updated.source_type;
                                            existing.source_ref = updated.source_ref;
                                            existing.central_path = updated.central_path;
                                            existing.updated_at = updated.updated_at;
                                        }
                                    }
                                });
                                let mut a = acc.borrow_mut();
                                a.updated += rep.updated;
                                a.skipped_local += rep.skipped_local;
                                a.failed.extend(rep.failed);
                                a.done_groups += 1;
                                progress_sig.set(Some((a.done_groups, a.total_groups)));
                            }
                            Err(e) => {
                                let mut a = acc.borrow_mut();
                                a.failed.push((repo_label, format!("{e}")));
                                a.done_groups += 1;
                                progress_sig.set(Some((a.done_groups, a.total_groups)));
                            }
                        }
                    }

                    let finished = {
                        let mut a = acc.borrow_mut();
                        a.remaining_workers = a.remaining_workers.saturating_sub(1);
                        if a.remaining_workers == 0 {
                            Some((
                                a.updated,
                                a.skipped_local,
                                a.linked,
                                std::mem::take(&mut a.failed),
                            ))
                        } else {
                            None
                        }
                    };

                    if let Some((updated, skipped_local, linked, failed)) = finished {
                        let paths_final = app.paths();
                        app.mutate_store(|st| {
                            skills::scan_central(&mut st.skills, &paths_final);
                        });
                        if let Some(active_id) = app
                            .skill_detail_modal
                            .with_untracked(|d| d.as_ref().map(|x| x.skill.id.clone()))
                            && let Some(fresh) = app.with_store(|st| {
                                st.skills
                                    .skills
                                    .iter()
                                    .find(|s| s.id == active_id)
                                    .cloned()
                            })
                        {
                            app.skill_detail_modal.update(|d| {
                                if let Some(x) = d.as_mut()
                                    && x.skill.id == active_id
                                {
                                    x.skill = fresh;
                                }
                            });
                        }
                        busy_sig.set(false);
                        action_sig.set(None);
                        progress_sig.set(None);
                        if failed.is_empty() {
                            let msg = if updated == 0 && skipped_local > 0 {
                                app.raw(
                                    &format!(
                                        "已检查全部技能（跳过 {skipped_local} 个本地技能，无远程技能可更新）"
                                    ),
                                    &format!(
                                        "Checked all skills ({skipped_local} local skipped, no remote updates)"
                                    ),
                                )
                            } else {
                                app.raw(
                                    &format!(
                                        "更新完成：已更新 {updated} 个技能（跳过 {skipped_local} 个本地技能，同步 {linked} 处链接）"
                                    ),
                                    &format!(
                                        "Updated {updated} skill(s) ({skipped_local} local skipped, {linked} link(s) synced)"
                                    ),
                                )
                            };
                            app.show_toast(msg, false);
                        } else {
                            let preview = failed
                                .iter()
                                .take(2)
                                .map(|(n, e)| format!("{n}: {e}"))
                                .collect::<Vec<_>>()
                                .join("; ");
                            app.show_toast(
                                app.raw(
                                    &format!(
                                        "更新完成：成功 {updated}，失败 {}（{preview}）",
                                        failed.len()
                                    ),
                                    &format!(
                                        "Updated {updated}, failed {} ({preview})",
                                        failed.len()
                                    ),
                                ),
                                true,
                            );
                        }
                    }
                });
            }
        });
    }

    pub fn update_single_skill(&self, id: String) {
        if self.skills_busy.get_untracked() {
            return;
        }
        let skill_name = self.with_store(|st| {
            st.skills
                .skills
                .iter()
                .find(|s| s.id == id)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| id.clone())
        });
        self.skills_busy.set(true);
        self.skills_busy_action.set(Some("update_single"));
        self.show_toast(
            self.raw(
                &format!("正在更新 Skill「{skill_name}」…"),
                &format!("Updating skill \"{skill_name}\"…"),
            ),
            false,
        );
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        let busy_sig = self.skills_busy;
        let action_sig = self.skills_busy_action;
        let id_run = id.clone();
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let outcome = skills::update_single_skill(&mut snap.skills, &paths, &id_run)?;
                Ok::<_, String>((snap.skills, outcome))
            })
            .await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok((next_skills, outcome))) => match outcome {
                    skills::SkillUpdateOutcome::Updated => {
                        if let Some(updated) =
                            next_skills.skills.into_iter().find(|s| s.id == id)
                        {
                            app.mutate_store(|st| {
                                if let Some(existing) =
                                    st.skills.skills.iter_mut().find(|e| e.id == updated.id)
                                {
                                    existing.name = updated.name;
                                    existing.description = updated.description;
                                    existing.tags = updated.tags;
                                    existing.source_type = updated.source_type;
                                    existing.source_ref = updated.source_ref;
                                    existing.central_path = updated.central_path;
                                    existing.updated_at = updated.updated_at;
                                } else {
                                    skills::upsert(&mut st.skills, updated);
                                }
                            });
                        }
                        if let Some(fresh) = app.with_store(|st| {
                            st.skills.skills.iter().find(|s| s.id == id).cloned()
                        }) {
                            app.skill_detail_modal.update(|d| {
                                if let Some(x) = d.as_mut()
                                    && x.skill.id == id
                                {
                                    x.skill = fresh;
                                }
                            });
                        }
                        app.show_toast(
                            app.raw(
                                &format!("Skill「{skill_name}」已更新"),
                                &format!("Skill \"{skill_name}\" updated"),
                            ),
                            false,
                        );
                    }
                    skills::SkillUpdateOutcome::SkippedLocal => {
                        app.show_toast(
                            app.raw(
                                &format!("Skill「{skill_name}」为本地来源，无需远程更新"),
                                &format!(
                                    "Skill \"{skill_name}\" is local and cannot be updated remotely"
                                ),
                            ),
                            false,
                        );
                    }
                },
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn toggle_skill_management(&self, id: &str, enabled: bool) {
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        skills::set_management_enabled(&mut snap.skills, id, enabled);
        let settings = snap.skills.settings.clone();
        if let Some(sk) = snap.skills.skills.iter_mut().find(|s| s.id == id) {
            let tools_to_sync: Vec<ToolId> = skills::skills_tools()
                .iter()
                .copied()
                .filter(|t| sk.is_enabled_in(*t))
                .collect();
            for tool in tools_to_sync {
                if enabled {
                    let _ = skills::sync_skill_to_tool(&settings, &paths, sk, tool);
                } else {
                    let _ = skills::unlink_skill_from_tool(&paths, sk, tool);
                }
            }
        }
        self.mutate_store(|st| st.skills = snap.skills);
    }

    pub fn toggle_skill_tool(&self, id: &str, tool: ToolId) {
        let id = id.to_owned();
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        skills::toggle_tool(&mut snap.skills, &id, tool);
        let settings = snap.skills.settings.clone();
        if let Some(sk) = snap.skills.skills.iter_mut().find(|s| s.id == id) {
            if sk.management_enabled {
                if sk.is_enabled_in(tool) {
                    let _ = skills::sync_skill_to_tool(&settings, &paths, sk, tool);
                } else {
                    let _ = skills::remove_skill_from_tool(&settings, &paths, sk, tool);
                }
            }
        }
        self.mutate_store(|st| st.skills = snap.skills);
    }

    pub fn delete_skill(&self, id: &str) {
        let id = id.to_owned();
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        skills::delete_skills_by_ids(&mut snap.skills, &paths, &[id.clone()]);
        self.mutate_store(|st| st.skills = snap.skills);
        if self
            .skill_detail_modal
            .with_untracked(|d| d.as_ref().is_some_and(|x| x.skill.id == id))
        {
            self.skill_detail_modal.set(None);
        }
        self.show_toast(self.raw("Skill 已删除", "Skill deleted"), false);
    }

    pub fn close_skill_multi_select_modal(&self) {
        self.skill_multi_select_search.set(String::new());
        self.skill_multi_select_selected
            .set(std::collections::HashSet::new());
        if let Some(prev) = self.skill_multi_select_modal.get_untracked() {
            self.skill_multi_select_modal.set(None);
            if let crate::store::SkillMultiSelectMode::InstallFromGit { cloned } = prev.mode {
                std::thread::spawn(move || {
                    aitoolplus_core::skill_git::cleanup_cloned_repo(&cloned.temp_dir);
                });
            }
        }
    }

    pub fn open_batch_delete_skills_modal(&self) {
        let all_skills = self.with_store(|st| skills::list(&st.skills));
        if all_skills.is_empty() {
            self.show_toast(
                self.raw("当前没有已安装技能", "No installed skills to delete"),
                false,
            );
            return;
        }
        let items: Vec<crate::store::SkillMultiSelectItem> = all_skills
            .into_iter()
            .map(|s| {
                let tool_count = s.enabled_tools.len();
                let subtitle = self
                    .raw(
                        &format!("{} · 已启用 {tool_count} 个工具", s.source_type),
                        &format!("{} · {tool_count} tools enabled", s.source_type),
                    )
                    .to_string();
                crate::store::SkillMultiSelectItem {
                    key: s.id,
                    name: s.name,
                    subtitle,
                    description: s.description.or(s.user_note),
                    badge: None,
                }
            })
            .collect();
        self.close_skill_multi_select_modal();
        self.skill_multi_select_search.set(String::new());
        self.skill_multi_select_selected
            .set(std::collections::HashSet::new());
        self.skill_multi_select_modal
            .set(Some(crate::store::SkillMultiSelectModalState {
                title: self.raw("批量删除技能", "Batch Delete Skills").to_string(),
                subtitle: self
                    .raw(
                        "勾选要删除的技能（将从中央仓库及所有已启用工具目录中移除）",
                        "Select skills to delete (removed from central repository and all enabled tools)",
                    )
                    .to_string(),
                mode: crate::store::SkillMultiSelectMode::BatchDelete,
                items,
                busy: false,
            }));
    }

    pub fn batch_delete_skills(&self, ids: Vec<String>) {
        if ids.is_empty() {
            return;
        }
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        let deleted = skills::delete_skills_by_ids(&mut snap.skills, &paths, &ids);
        let count = deleted.len().max(ids.len());
        self.mutate_store(|st| st.skills = snap.skills);
        if self
            .skill_detail_modal
            .with_untracked(|d| d.as_ref().is_some_and(|x| ids.contains(&x.skill.id)))
        {
            self.skill_detail_modal.set(None);
        }
        self.show_toast(
            self.raw(
                &format!("已批量删除 {count} 个技能"),
                &format!("Deleted {count} skill(s)"),
            ),
            false,
        );
    }

    pub fn confirm_skill_multi_select_action(&self) {
        let Some(modal) = self.skill_multi_select_modal.get_untracked() else {
            return;
        };
        if modal.busy {
            return;
        }
        let selected_keys = self.skill_multi_select_selected.get_untracked();
        let selected_items: Vec<(String, String)> = modal
            .items
            .iter()
            .filter(|it| selected_keys.contains(&it.key))
            .map(|it| (it.key.clone(), it.name.clone()))
            .collect();
        if selected_items.is_empty() {
            self.show_toast(
                self.raw("请至少选择一个技能", "Select at least one skill"),
                true,
            );
            return;
        }
        match modal.mode {
            crate::store::SkillMultiSelectMode::BatchDelete => {
                let count = selected_items.len();
                let sample_names: Vec<String> = selected_items
                    .iter()
                    .take(5)
                    .map(|(_, name)| name.clone())
                    .collect();
                let suffix = if count > 5 {
                    format!(" 等共 {count} 个")
                } else {
                    format!("（共 {count} 个）")
                };
                let ids: Vec<String> = selected_items.into_iter().map(|(id, _)| id).collect();
                self.skill_multi_select_modal.set(None);
                self.skill_multi_select_search.set(String::new());
                self.skill_multi_select_selected
                    .set(std::collections::HashSet::new());
                self.dismiss_confirm_modal();
                self.confirm_modal.set(Some(ConfirmModal {
                    title: self.raw("确认批量删除技能", "Confirm Batch Delete"),
                    message: self.raw(
                        &format!(
                            "确定要删除以下技能吗？此操作将移除中央仓库及各工具目录中的对应技能：{}{}。",
                            sample_names.join("、"),
                            suffix
                        ),
                        &format!(
                            "Delete {} selected skill(s) ({}) from the central repository and all enabled tool directories?",
                            count,
                            sample_names.join(", ")
                        ),
                    ),
                    action: ConfirmAction::BatchDeleteSkills(ids),
                }));
            }
            crate::store::SkillMultiSelectMode::InstallFromGit { cloned } => {
                let selected_subpaths: Vec<String> =
                    selected_items.iter().map(|(k, _)| k.clone()).collect();
                let selected_names: Vec<String> =
                    selected_items.iter().map(|(_, n)| n.clone()).collect();
                let paths = self.paths();
                let conflicts = self.with_store(|st| {
                    skills::find_existing_skill_conflicts(&st.skills, &paths, &selected_names)
                });
                if !conflicts.is_empty() {
                    // Transfer cloned temp_dir ownership to ConfirmAction without deleting it.
                    self.skill_multi_select_modal.set(None);
                    self.skill_multi_select_search.set(String::new());
                    self.skill_multi_select_selected
                        .set(std::collections::HashSet::new());
                    self.dismiss_confirm_modal();
                    self.confirm_modal.set(Some(ConfirmModal {
                        title: self.raw("存在重复技能", "Duplicate Skills Detected"),
                        message: format_duplicate_skills_message(*self, &conflicts),
                        action: ConfirmAction::OverwriteGitSkills {
                            cloned,
                            selected_subpaths,
                        },
                    }));
                    return;
                }
                self.skill_multi_select_modal.update(|m| {
                    if let Some(x) = m.as_mut() {
                        x.busy = true;
                    }
                });
                self.execute_install_git_candidates(cloned, selected_subpaths);
            }
        }
    }

    pub fn install_skill_from_git(&self) {
        let Some(url) = self.skill_git_modal.get_untracked() else {
            return;
        };
        let url = url.trim().to_owned();
        if url.is_empty() {
            self.show_toast(
                self.raw("请输入有效的 Git 仓库 URL", "Enter a valid Git repository URL"),
                true,
            );
            return;
        }
        self.skills_busy.set(true);
        self.skills_busy_action.set(Some("git_install"));
        self.skill_git_modal.set(None);
        let busy_sig = self.skills_busy;
        let action_sig = self.skills_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || aitoolplus_core::skill_git::clone_and_inspect(&url)).await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok(cloned)) => {
                    let auto_install = cloned.candidates.len() == 1
                        && (cloned.requested_subpath.is_some()
                            || cloned.candidates[0].subpath.is_empty());
                    if auto_install {
                        let cand = cloned.candidates[0].clone();
                        let paths = app.paths();
                        let conflicts = app.with_store(|st| {
                            skills::find_existing_skill_conflicts(
                                &st.skills,
                                &paths,
                                &[cand.name.clone()],
                            )
                        });
                        if !conflicts.is_empty() {
                            app.dismiss_confirm_modal();
                            app.confirm_modal.set(Some(ConfirmModal {
                                title: app.raw("存在重复技能", "Duplicate Skills Detected"),
                                message: format_duplicate_skills_message(app, &conflicts),
                                action: ConfirmAction::OverwriteGitSkills {
                                    cloned,
                                    selected_subpaths: vec![cand.subpath],
                                },
                            }));
                        } else {
                            app.execute_install_git_candidates(cloned, vec![cand.subpath]);
                        }
                        return;
                    }

                    let paths = app.paths();
                    let existing_names: std::collections::HashSet<String> = app.with_store(|st| {
                        let names: Vec<String> =
                            cloned.candidates.iter().map(|c| c.name.clone()).collect();
                        skills::find_existing_skill_conflicts(&st.skills, &paths, &names)
                            .into_iter()
                            .map(|n| n.to_lowercase())
                            .collect()
                    });
                    let mut selected_keys = std::collections::HashSet::new();
                    let items: Vec<crate::store::SkillMultiSelectItem> = cloned
                        .candidates
                        .iter()
                        .map(|c| {
                            let exists = existing_names.contains(&c.name.to_lowercase());
                            if !exists {
                                selected_keys.insert(c.subpath.clone());
                            }
                            let subtitle = if c.subpath.is_empty() {
                                app.raw("仓库根目录", "Repository root").to_string()
                            } else {
                                c.subpath.clone()
                            };
                            crate::store::SkillMultiSelectItem {
                                key: c.subpath.clone(),
                                name: c.name.clone(),
                                subtitle,
                                description: c.description.clone(),
                                badge: exists
                                    .then(|| app.raw("已存在", "Existing").to_string()),
                            }
                        })
                        .collect();
                    if selected_keys.is_empty() {
                        for it in &items {
                            selected_keys.insert(it.key.clone());
                        }
                    }
                    let count = items.len();
                    app.close_skill_multi_select_modal();
                    app.skill_multi_select_search.set(String::new());
                    app.skill_multi_select_selected.set(selected_keys);
                    app.skill_multi_select_modal
                        .set(Some(crate::store::SkillMultiSelectModalState {
                            title: app
                                .raw("选择要安装的技能", "Select Skills to Install")
                                .to_string(),
                            subtitle: app
                                .raw(
                                    &format!("在仓库中发现 {count} 个技能，请勾选要安装的项"),
                                    &format!("Found {count} skill(s) in repository. Select which to install."),
                                )
                                .to_string(),
                            mode: crate::store::SkillMultiSelectMode::InstallFromGit { cloned },
                            items,
                            busy: false,
                        }));
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn execute_install_git_candidates(
        &self,
        cloned: aitoolplus_core::skill_git::ClonedGitSkillRepo,
        selected_subpaths: Vec<String>,
    ) {
        self.skills_busy.set(true);
        self.skills_busy_action.set(Some("git_install"));
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        let busy_sig = self.skills_busy;
        let action_sig = self.skills_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let install_res = aitoolplus_core::skill_git::install_candidates_from_clone(
                    &mut snap.skills,
                    &paths,
                    &cloned,
                    &selected_subpaths,
                    None,
                );
                aitoolplus_core::skill_git::cleanup_cloned_repo(&cloned.temp_dir);
                let names = install_res?;
                Ok::<_, String>((snap.skills, names))
            })
            .await;
            busy_sig.set(false);
            action_sig.set(None);
            app.skill_multi_select_modal.set(None);
            app.skill_multi_select_search.set(String::new());
            app.skill_multi_select_selected
                .set(std::collections::HashSet::new());
            match res {
                Ok(Ok((next_skills, names))) => {
                    let paths_merge = app.paths();
                    app.mutate_store(|st| {
                        for sk in next_skills.skills {
                            if !st.skills.skills.iter().any(|e| e.id == sk.id) {
                                skills::upsert(&mut st.skills, sk);
                            }
                        }
                        skills::scan_central(&mut st.skills, &paths_merge);
                    });
                    let summary = if names.len() == 1 {
                        app.raw(
                            &format!("已安装 Skill：{}", names[0]),
                            &format!("Installed skill: {}", names[0]),
                        )
                    } else {
                        app.raw(
                            &format!("已成功安装 {} 个技能", names.len()),
                            &format!("Installed {} skill(s)", names.len()),
                        )
                    };
                    app.show_toast(summary, false);
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn save_skill_metadata(&self) {
        let Some(draft) = self.skill_metadata_modal.get_untracked() else {
            return;
        };
        let group = {
            let t = draft.group.trim();
            (!t.is_empty()).then(|| t.to_owned())
        };
        let note = {
            let t = draft.note.trim();
            (!t.is_empty()).then(|| t.to_owned())
        };
        let sid = draft.skill_id;
        self.mutate_store(|st| {
            if let Some(sk) = st.skills.skills.iter_mut().find(|s| s.id == sid) {
                sk.user_group = group;
                sk.user_note = note;
                sk.touch();
            }
        });
        self.skill_metadata_modal.set(None);
        self.show_toast(
            self.raw("已保存分组与备注", "Metadata saved"),
            false,
        );
    }

    pub fn save_skill_add_tag(&self) {
        let Some(draft) = self.skill_add_tag_modal.get_untracked() else {
            return;
        };
        let new_tag = draft.tag.trim().to_owned();
        let sid = draft.skill_id;
        if !new_tag.is_empty() {
            self.mutate_store(|st| {
                if let Some(sk) = st.skills.skills.iter_mut().find(|s| s.id == sid)
                    && !sk.tags.contains(&new_tag)
                {
                    sk.tags.push(new_tag);
                    sk.touch();
                }
            });
        }
        self.skill_add_tag_modal.set(None);
    }

    pub fn remove_skill_tag(&self, skill_id: &str, tag: &str) {
        let sid = skill_id.to_owned();
        let tag = tag.to_owned();
        self.mutate_store(|st| {
            if let Some(sk) = st.skills.skills.iter_mut().find(|s| s.id == sid) {
                sk.tags.retain(|t| t != &tag);
                sk.touch();
            }
        });
    }

    pub fn set_skill_store_sort(&self, sort: skills::StoreSkillSort) {
        self.skill_store_sort.set(sort);
        if matches!(
            sort,
            skills::StoreSkillSort::Stars | skills::StoreSkillSort::Updated
        ) {
            self.enrich_skill_store_metadata();
        }
    }

    pub fn enrich_skill_store_metadata(&self) {
        let mut applied_cached = false;
        self.skill_store_results.update(|list| {
            if skills::apply_cached_repo_meta(list) {
                applied_cached = true;
            }
        });
        if applied_cached {
            self.skill_store_meta_rev.update(|v| *v = v.wrapping_add(1));
        }

        let mut missing: Vec<(String, String)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        self.skill_store_results.with_untracked(|list| {
            for item in list {
                let key = format!(
                    "{}/{}",
                    item.repo_owner.to_lowercase(),
                    item.repo_name.to_lowercase()
                );
                if seen.insert(key)
                    && skills::cached_repo_meta(&item.repo_owner, &item.repo_name).is_none()
                {
                    missing.push((item.repo_owner.clone(), item.repo_name.clone()));
                }
            }
        });
        self.with_store(|st| {
            for repo in &st.skills.settings.repos {
                let key = format!(
                    "{}/{}",
                    repo.owner.to_lowercase(),
                    repo.name.to_lowercase()
                );
                if seen.insert(key) && skills::cached_repo_meta(&repo.owner, &repo.name).is_none() {
                    missing.push((repo.owner.clone(), repo.name.clone()));
                }
            }
        });

        if missing.is_empty() {
            return;
        }

        let seq = self.skill_store_meta_gen.with(|v| {
            *v = v.wrapping_add(1);
            *v
        });
        self.skill_store_meta_loading.set(true);
        let gen_store = self.skill_store_meta_gen;
        let loading_sig = self.skill_store_meta_loading;
        let results_sig = self.skill_store_results;
        let rev_sig = self.skill_store_meta_rev;
        self.spawn_app(async move {
            let _ = blocking(move || skills::fetch_github_repos_meta(&missing, 20)).await;
            if gen_store.with(|v| *v) == seq {
                results_sig.update(|list| {
                    skills::apply_cached_repo_meta(list);
                });
                rev_sig.update(|v| *v = v.wrapping_add(1));
                loading_sig.set(false);
            }
        });
    }

    pub fn search_skill_store(&self, query: String) {
        let expected_query = query.clone();
        self.skill_store_search.set(query.clone());
        self.skill_store_query.set(query.clone());
        self.skill_store_error.set(None);
        self.skill_store_loading.set(true);
        self.skill_store_results.set(Vec::new());
        let list_sig = self.skill_store_results;
        let loading_sig = self.skill_store_loading;
        let err_sig = self.skill_store_error;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                skills::search_skills_store(&query, skills::SKILLS_SH_MAX_FETCH_LIMIT, 0)
            })
            .await;
            if app.skill_store_query.get_untracked() != expected_query {
                return;
            }
            loading_sig.set(false);
            match res {
                Ok(Ok(result)) => {
                    err_sig.set(None);
                    list_sig.set(result.skills);
                    if matches!(
                        app.skill_store_sort.get_untracked(),
                        skills::StoreSkillSort::Stars | skills::StoreSkillSort::Updated
                    ) {
                        app.enrich_skill_store_metadata();
                    }
                }
                Ok(Err(e)) => {
                    err_sig.set(Some(e.clone()));
                    app.show_toast(
                        app.raw(&format!("搜索失败：{e}"), &format!("Search failed: {e}")),
                        true,
                    );
                }
                Err(e) => {
                    let msg = format!("{e}");
                    err_sig.set(Some(msg.clone()));
                    app.show_toast(msg, true);
                }
            }
        });
    }

    pub fn install_store_skill(&self, item: StoreSkillItem) {
        if self.skill_store_installing.with_untracked(Option::is_some) {
            return;
        }
        let key = item.id.clone();
        let name = item.name.clone();
        self.skill_store_installing.set(Some(key));
        self.show_toast(
            self.raw(
                &format!("正在下载并安装技能 {name}..."),
                &format!("Installing skill {name}..."),
            ),
            false,
        );
        let paths = self.paths();
        let mut snap = self.store_snapshot();
        let inst_sig = self.skill_store_installing;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                let installed_name = skills::install_from_store(&paths, &mut snap.skills, &item)?;
                skills::scan_central(&mut snap.skills, &paths);
                Ok::<_, String>((installed_name, snap.skills))
            })
            .await;
            inst_sig.set(None);
            match res {
                Ok(Ok((installed_name, next_skills))) => {
                    let paths_merge = app.paths();
                    app.mutate_store(|st| {
                        for sk in next_skills.skills {
                            if !st.skills.skills.iter().any(|e| e.id == sk.id) {
                                skills::upsert(&mut st.skills, sk);
                            }
                        }
                        skills::scan_central(&mut st.skills, &paths_merge);
                    });
                    app.show_toast(
                        app.raw(
                            &format!("Skill「{installed_name}」安装成功"),
                            &format!("Skill \"{installed_name}\" installed"),
                        ),
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    // -----------------------------------------------------------------------
    // Phase 3C: Extensions, Plugins, Addons, Backup & CC-Switch Import
    // -----------------------------------------------------------------------

    pub fn load_pi_extensions(&self) {
        self.pi_extensions_loading.set(true);
        let paths = self.paths();
        let sig = self.pi_extensions;
        let loading_sig = self.pi_extensions_loading;
        self.spawn_app(async move {
            let res = blocking(move || aitoolplus_core::pi_extensions::list_extensions(&paths)).await;
            if let Ok(r) = res {
                sig.set(Some(r));
            }
            loading_sig.set(false);
        });
    }

    pub fn install_pi_extension(&self, source: String) {
        if self.pi_ext_installing.get_untracked() {
            return;
        }
        let source = source.trim().to_owned();
        if source.is_empty() {
            return;
        }
        self.pi_ext_installing.set(true);
        let busy_sig = self.pi_ext_installing;
        let paths = self.paths();
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || aitoolplus_core::pi_extensions::install_extension(&paths, &source)).await;
            busy_sig.set(false);
            match res {
                Ok(Ok(_)) => {
                    app.pi_ext_input.set(String::new());
                    app.show_toast(app.raw("扩展已安装", "Extension installed"), false);
                    app.load_pi_extensions();
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn remove_pi_extension(&self, source: String) {
        let paths = self.paths();
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || aitoolplus_core::pi_extensions::remove_extension(&paths, &source)).await;
            match res {
                Ok(Ok(_)) => {
                    app.show_toast(app.raw("扩展已移除", "Extension removed"), false);
                    app.load_pi_extensions();
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn install_pi_manual_package(&self, source: String) {
        if self.pi_ext_installing.get_untracked() {
            return;
        }
        let source = source.trim().to_owned();
        if source.is_empty() {
            return;
        }
        self.pi_ext_installing.set(true);
        let busy_sig = self.pi_ext_installing;
        let paths = self.paths();
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || {
                aitoolplus_core::plugin_manager::install_plugin(
                    aitoolplus_core::plugin_manager::PluginApp::Pi,
                    &paths,
                    &source,
                )
            })
            .await;
            busy_sig.set(false);
            match res {
                Ok(Ok(_)) => {
                    app.pi_ext_input.set(String::new());
                    app.show_toast(app.raw("扩展包已安装", "Package installed"), false);
                    app.load_plugins_installed(
                        aitoolplus_core::plugin_manager::PluginApp::Pi,
                        true,
                    );
                }
                Ok(Err(e)) => app.show_toast(
                    app.format_plugin_error(aitoolplus_core::plugin_manager::PluginApp::Pi, e),
                    true,
                ),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn format_plugin_error(&self, papp: aitoolplus_core::plugin_manager::PluginApp, err: String) -> String {
        use aitoolplus_core::plugin_manager as pm;
        let name = papp.display_name();
        match err.as_str() {
            pm::ERR_CLI_NOT_INSTALLED => self
                .raw(
                    &format!("未检测到 {name} CLI，请先前往「应用」页安装"),
                    &format!("{name} CLI not found. Install it from the Apps page."),
                )
                .to_string(),
            pm::ERR_NEEDS_TERMINAL_CONFIRM => self
                .raw(
                    "该插件需要执行市场命令，请在终端手动运行 `claude plugin install <id>`",
                    "This plugin requires running a marketplace command in a terminal (`claude plugin install <id>`).",
                )
                .to_string(),
            pm::ERR_AUTH_REQUIRED => self
                .raw(
                    "请先在终端运行 `mcode login` 登录后再操作插件",
                    "Please run `mcode login` in a terminal before managing plugins.",
                )
                .to_string(),
            pm::ERR_IN_USE => self
                .raw(
                    "插件正在被其他进程占用，请先关闭相关会话或守护进程后重试",
                    "Plugin is in use by another process. Close active sessions and retry.",
                )
                .to_string(),
            pm::ERR_UPDATE_NEEDS_REINSTALL => self
                .raw(
                    "旧版数字目录插件不支持原地更新，请卸载后从「发现」重新安装",
                    "Legacy numeric-directory plugin cannot update in place. Uninstall and reinstall from Discover.",
                )
                .to_string(),
            pm::ERR_UPDATE_UNSUPPORTED_SOURCE => self
                .raw(
                    "非官方市场来源插件不支持自动更新，请使用原始来源重新安装",
                    "Non-marketplace plugins cannot auto-update. Reinstall from original source.",
                )
                .to_string(),
            _ => err,
        }
    }

    pub fn load_plugins_installed(&self, papp: aitoolplus_core::plugin_manager::PluginApp, force: bool) {
        if !force && self.pm_installed.with_untracked(|m| m.contains_key(&papp)) {
            return;
        }
        if self.pm_installed_loading.with_untracked(|s| s.contains(&papp)) {
            return;
        }
        self.pm_installed_loading.update(|s| {
            s.insert(papp);
        });
        let paths = self.paths();
        let data_sig = self.pm_installed;
        let load_sig = self.pm_installed_loading;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || aitoolplus_core::plugin_manager::list_installed(papp, &paths)).await;
            load_sig.update(|s| {
                s.remove(&papp);
            });
            let ok = matches!(&res, Ok(Ok(_)));
            match res {
                Ok(r) => {
                    data_sig.update(|m| {
                        m.insert(papp, r);
                    });
                    if ok
                        && (app.pm_catalog.with_untracked(|m| !m.contains_key(&papp))
                            || force)
                    {
                        app.load_plugins_catalog(papp, force);
                    }
                }
                Err(e) => {
                    data_sig.update(|m| {
                        m.insert(papp, Err(format!("{e}")));
                    });
                }
            }
        });
    }

    pub fn load_plugins_catalog(&self, papp: aitoolplus_core::plugin_manager::PluginApp, force: bool) {
        if !force && self.pm_catalog.with_untracked(|m| m.contains_key(&papp)) {
            return;
        }
        if self.pm_catalog_loading.with_untracked(|s| s.contains(&papp)) {
            return;
        }
        self.pm_catalog_loading.update(|s| {
            s.insert(papp);
        });
        let paths = self.paths();
        let data_sig = self.pm_catalog;
        let load_sig = self.pm_catalog_loading;
        self.spawn_app(async move {
            let res = blocking(move || aitoolplus_core::plugin_manager::list_catalog(papp, &paths)).await;
            load_sig.update(|s| {
                s.remove(&papp);
            });
            match res {
                Ok(r) => {
                    data_sig.update(|m| {
                        m.insert(papp, r);
                    });
                }
                Err(e) => {
                    data_sig.update(|m| {
                        m.insert(papp, Err(format!("{e}")));
                    });
                }
            }
        });
    }

    pub fn load_plugin_marketplaces(&self, papp: aitoolplus_core::plugin_manager::PluginApp, force: bool) {
        if !papp.features().marketplaces {
            return;
        }
        if !force && self.pm_marketplaces.with_untracked(|m| m.contains_key(&papp)) {
            return;
        }
        if self.pm_marketplaces_loading.with_untracked(|s| s.contains(&papp)) {
            return;
        }
        self.pm_marketplaces_loading.update(|s| {
            s.insert(papp);
        });
        let paths = self.paths();
        let data_sig = self.pm_marketplaces;
        let load_sig = self.pm_marketplaces_loading;
        self.spawn_app(async move {
            let res = blocking(move || aitoolplus_core::plugin_manager::list_marketplaces(papp, &paths)).await;
            load_sig.update(|s| {
                s.remove(&papp);
            });
            match res {
                Ok(r) => {
                    data_sig.update(|m| {
                        m.insert(papp, r);
                    });
                }
                Err(e) => {
                    data_sig.update(|m| {
                        m.insert(papp, Err(format!("{e}")));
                    });
                }
            }
        });
    }

    pub fn toggle_plugin_enabled(
        &self,
        papp: aitoolplus_core::plugin_manager::PluginApp,
        entry: aitoolplus_core::plugin_manager::PluginEntry,
        enabled: bool,
    ) {
        let busy_key = format!("{}::{}", papp.key(), entry.id);
        if self.pm_busy_keys.with_untracked(|s| s.contains(&busy_key)) {
            return;
        }
        self.pm_busy_keys.update(|s| {
            s.insert(busy_key.clone());
        });
        let prev_enabled = entry.enabled;
        let row_id = entry.id.clone();
        self.pm_installed.update(|m| {
            if let Some(Ok(list)) = m.get_mut(&papp)
                && let Some(item) = list.iter_mut().find(|p| p.id == row_id)
            {
                item.enabled = enabled;
            }
        });

        let paths = self.paths();
        let app = *self;
        let plugin_id = entry.id.clone();
        let busy_sig = self.pm_busy_keys;
        self.spawn_app(async move {
            let id_for_task = plugin_id.clone();
            let res = blocking(move || {
                aitoolplus_core::plugin_manager::set_plugin_enabled(papp, &paths, &id_for_task, enabled)
            })
            .await;
            busy_sig.update(|s| {
                s.remove(&busy_key);
            });
            match res {
                Ok(Ok(_)) => {
                    app.show_toast(
                        if enabled {
                            app.raw("插件已启用", "Plugin enabled")
                        } else {
                            app.raw("插件已禁用", "Plugin disabled")
                        },
                        false,
                    );
                }
                Ok(Err(e)) => {
                    app.pm_installed.update(|m| {
                        if let Some(Ok(list)) = m.get_mut(&papp)
                            && let Some(item) = list.iter_mut().find(|p| p.id == plugin_id)
                        {
                            item.enabled = prev_enabled;
                        }
                    });
                    app.show_toast(app.format_plugin_error(papp, e), true);
                }
                Err(e) => {
                    app.pm_installed.update(|m| {
                        if let Some(Ok(list)) = m.get_mut(&papp)
                            && let Some(item) = list.iter_mut().find(|p| p.id == plugin_id)
                        {
                            item.enabled = prev_enabled;
                        }
                    });
                    app.show_toast(format!("{e}"), true);
                }
            }
        });
    }

    pub fn install_plugin_entry(
        &self,
        papp: aitoolplus_core::plugin_manager::PluginApp,
        entry: aitoolplus_core::plugin_manager::PluginEntry,
    ) {
        let busy_key = format!("{}::{}", papp.key(), entry.id);
        if self.pm_busy_keys.with_untracked(|s| s.contains(&busy_key)) {
            return;
        }
        self.pm_busy_keys.update(|s| {
            s.insert(busy_key.clone());
        });
        let paths = self.paths();
        let app = *self;
        let plugin_id = entry.id.clone();
        let busy_sig = self.pm_busy_keys;
        self.spawn_app(async move {
            let res = blocking(move || {
                aitoolplus_core::plugin_manager::install_plugin(papp, &paths, &plugin_id)
            })
            .await;
            busy_sig.update(|s| {
                s.remove(&busy_key);
            });
            match res {
                Ok(Ok(outcome)) => {
                    let msg = if outcome.needs_configuration {
                        app.raw(
                            "插件已安装，但需在终端执行 /plugin 完成配置后方可启用",
                            "Installed, but disabled until configured via /plugin in terminal.",
                        )
                    } else {
                        app.raw("插件安装成功", "Plugin installed")
                    };
                    app.show_toast(msg, false);
                    app.load_plugins_installed(papp, true);
                }
                Ok(Err(e)) => app.show_toast(app.format_plugin_error(papp, e), true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn update_plugin_entry(
        &self,
        papp: aitoolplus_core::plugin_manager::PluginApp,
        entry: aitoolplus_core::plugin_manager::PluginEntry,
    ) {
        let busy_key = format!("{}::{}", papp.key(), entry.id);
        if self.pm_busy_keys.with_untracked(|s| s.contains(&busy_key)) {
            return;
        }
        self.pm_busy_keys.update(|s| {
            s.insert(busy_key.clone());
        });
        let paths = self.paths();
        let app = *self;
        let busy_sig = self.pm_busy_keys;
        self.spawn_app(async move {
            let res = blocking(move || {
                aitoolplus_core::plugin_manager::update_plugin(papp, &paths, &entry)
            })
            .await;
            busy_sig.update(|s| {
                s.remove(&busy_key);
            });
            match res {
                Ok(Ok(outcome)) => {
                    if outcome.changed {
                        app.show_toast(app.raw("插件已更新", "Plugin updated"), false);
                        app.load_plugins_installed(papp, true);
                    } else {
                        app.show_toast(app.raw("已是最新版本", "Already up to date"), false);
                    }
                }
                Ok(Err(e)) => app.show_toast(app.format_plugin_error(papp, e), true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn uninstall_plugin_entry(
        &self,
        papp: aitoolplus_core::plugin_manager::PluginApp,
        plugin_id: String,
    ) {
        let busy_key = format!("{}::{}", papp.key(), plugin_id);
        if self.pm_busy_keys.with_untracked(|s| s.contains(&busy_key)) {
            return;
        }
        self.pm_busy_keys.update(|s| {
            s.insert(busy_key.clone());
        });
        let paths = self.paths();
        let app = *self;
        let busy_sig = self.pm_busy_keys;
        self.spawn_app(async move {
            let id_for_task = plugin_id.clone();
            let res = blocking(move || {
                aitoolplus_core::plugin_manager::uninstall_plugin(papp, &paths, &id_for_task)
            })
            .await;
            busy_sig.update(|s| {
                s.remove(&busy_key);
            });
            match res {
                Ok(Ok(_)) => {
                    app.pm_installed.update(|m| {
                        if let Some(Ok(list)) = m.get_mut(&papp) {
                            list.retain(|p| p.id != plugin_id);
                        }
                    });
                    app.show_toast(app.raw("插件已卸载", "Plugin uninstalled"), false);
                    app.load_plugins_installed(papp, true);
                }
                Ok(Err(e)) => app.show_toast(app.format_plugin_error(papp, e), true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn add_plugin_marketplace(
        &self,
        papp: aitoolplus_core::plugin_manager::PluginApp,
        source: String,
    ) {
        let busy_key = format!("{}::mkt:add", papp.key());
        if self.pm_busy_keys.with_untracked(|s| s.contains(&busy_key)) {
            return;
        }
        self.pm_busy_keys.update(|s| {
            s.insert(busy_key.clone());
        });
        let paths = self.paths();
        let app = *self;
        let busy_sig = self.pm_busy_keys;
        self.spawn_app(async move {
            let res = blocking(move || {
                aitoolplus_core::plugin_manager::add_marketplace(papp, &paths, &source)
            })
            .await;
            busy_sig.update(|s| {
                s.remove(&busy_key);
            });
            match res {
                Ok(Ok(outcome)) => {
                    app.pm_add_market_modal.set(None);
                    let msg = if outcome.changed {
                        app.raw("市场源已添加", "Marketplace added")
                    } else {
                        app.raw("该市场源已存在", "Marketplace already added")
                    };
                    app.show_toast(msg, false);
                    app.load_plugin_marketplaces(papp, true);
                    app.load_plugins_catalog(papp, true);
                }
                Ok(Err(e)) => app.show_toast(app.format_plugin_error(papp, e), true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn remove_plugin_marketplace(
        &self,
        papp: aitoolplus_core::plugin_manager::PluginApp,
        name: String,
    ) {
        let busy_key = format!("{}::mkt:{}", papp.key(), name);
        if self.pm_busy_keys.with_untracked(|s| s.contains(&busy_key)) {
            return;
        }
        self.pm_busy_keys.update(|s| {
            s.insert(busy_key.clone());
        });
        let paths = self.paths();
        let app = *self;
        let busy_sig = self.pm_busy_keys;
        self.spawn_app(async move {
            let res = blocking(move || {
                aitoolplus_core::plugin_manager::remove_marketplace(papp, &paths, &name)
            })
            .await;
            busy_sig.update(|s| {
                s.remove(&busy_key);
            });
            match res {
                Ok(Ok(_)) => {
                    app.show_toast(app.raw("市场源已移除", "Marketplace removed"), false);
                    app.load_plugin_marketplaces(papp, true);
                    app.load_plugins_installed(papp, true);
                    app.load_plugins_catalog(papp, true);
                }
                Ok(Err(e)) => app.show_toast(app.format_plugin_error(papp, e), true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn refresh_plugin_marketplaces(&self, papp: aitoolplus_core::plugin_manager::PluginApp) {
        let busy_key = format!("{}::mkt:refresh", papp.key());
        if self.pm_busy_keys.with_untracked(|s| s.contains(&busy_key)) {
            return;
        }
        self.pm_busy_keys.update(|s| {
            s.insert(busy_key.clone());
        });
        let paths = self.paths();
        let app = *self;
        let busy_sig = self.pm_busy_keys;
        self.spawn_app(async move {
            let res = blocking(move || {
                aitoolplus_core::plugin_manager::refresh_marketplaces(papp, &paths)
            })
            .await;
            busy_sig.update(|s| {
                s.remove(&busy_key);
            });
            match res {
                Ok(Ok(outcome)) => {
                    if let Some(note) = outcome.message {
                        app.show_toast(
                            app.raw(
                                &format!("部分市场刷新失败：{note}"),
                                &format!("Some marketplaces failed: {note}"),
                            ),
                            true,
                        );
                    } else {
                        app.show_toast(
                            app.raw("目录与市场已刷新", "Catalog & marketplaces refreshed"),
                            false,
                        );
                    }
                    app.load_plugins_installed(papp, true);
                    app.load_plugins_catalog(papp, true);
                    if papp.features().marketplaces {
                        app.load_plugin_marketplaces(papp, true);
                    }
                }
                Ok(Err(e)) => app.show_toast(app.format_plugin_error(papp, e), true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn save_opencode_addon(&self, kind: AddonKind) {
        let name = self.addon_draft_name.get_untracked();
        let raw = self.addon_draft_json.get_untracked();
        if name.trim().is_empty() {
            self.show_toast(self.raw("请输入配置名称", "Enter a profile name"), true);
            return;
        }
        let Ok(cfg) = serde_json::from_str::<Value>(&raw) else {
            self.show_toast(self.raw("JSON 格式无效", "Invalid JSON"), true);
            return;
        };
        let profile = AddonProfile::new(name.trim(), kind, cfg);
        self.mutate_store(|st| opencode_addons::upsert(&mut st.opencode_addons, profile));
        self.addon_draft_name.set(String::new());
        self.show_toast(self.raw("伴生配置已保存", "Addon profile saved"), false);
    }

    pub fn refresh_backup_files(&self) {
        let dir = self.paths().local_snapshots_dir();
        let scan = move || {
            let mut list = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.extension().and_then(|x| x.to_str()) == Some("zip") {
                        let meta = e.metadata().ok();
                        let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                        let modified_ts = meta
                            .and_then(|m| m.modified().ok())
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0);
                        list.push(BackupFileEntry {
                            name: e.file_name().to_string_lossy().into_owned(),
                            path: p,
                            size_bytes,
                            modified_ts,
                        });
                    }
                }
            }
            list.sort_by(|a, b| b.modified_ts.cmp(&a.modified_ts));
            list
        };
        if !os().is_desktop() {
            self.backup_files.set(scan());
            return;
        }
        let backup_sig = self.backup_files;
        self.spawn_app(async move {
            if let Ok(list) = blocking(scan).await {
                backup_sig.set(list);
            }
        });
    }

    pub fn create_local_backup(&self) {
        if self.backup_busy.get_untracked() {
            return;
        }
        self.backup_busy.set(true);
        self.backup_busy_action.set(Some("local_create"));
        let paths = self.paths();
        let settings = self.settings_snapshot();
        let snapshots_dir = paths.local_snapshots_dir();
        let _ = std::fs::create_dir_all(&snapshots_dir);
        let out = snapshots_dir.join(format!(
            "aitoolplus-backup-{}.zip",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        ));
        let busy_sig = self.backup_busy;
        let action_sig = self.backup_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || backup::create_backup(&paths, &settings, &out)).await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok(report)) => {
                    app.refresh_backup_files();
                    app.show_toast(
                        app.raw(
                            &format!("备份成功（{} 个文件）", report.file_count),
                            &format!("Backup created ({} files)", report.file_count),
                        ),
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn reload_all_after_restore(&self) {
        let paths = self.paths();
        let store = aitoolplus_core::store::StoreHandle::open(&paths)
            .map(|h| h.store().clone())
            .unwrap_or_default();
        let settings = aitoolplus_core::settings::AppSettings::load(&paths.settings_file());
        self.replace_loaded_state(store, settings);
        self.ag_loaded.set(false);
        self.load_antigravity();
        self.usage_db.replace(None);
        self.refresh_backup_files();
        self.runtime_rev.update(|r| *r = r.wrapping_add(1));
        self.refresh_usage();
    }

    pub fn restore_local_backup(&self, path: PathBuf) {
        if self.backup_busy.get_untracked() {
            return;
        }
        self.backup_busy.set(true);
        self.backup_busy_action.set(Some("local_restore"));
        let paths = self.paths();
        let busy_sig = self.backup_busy;
        let action_sig = self.backup_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || backup::restore_backup(&paths, &path, false)).await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok(_)) => {
                    app.reload_all_after_restore();
                    app.show_toast(
                        app.raw("已从快照恢复配置并重载", "Restored from backup snapshot"),
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn delete_backup_file(&self, path: PathBuf) {
        match std::fs::remove_file(&path) {
            Ok(()) => {
                self.refresh_backup_files();
                self.show_toast(self.raw("备份已删除", "Backup deleted"), false);
            }
            Err(e) => self.show_toast(
                self.raw(
                    &format!("删除备份失败: {e}"),
                    &format!("Failed to delete backup: {e}"),
                ),
                true,
            ),
        }
    }

    pub fn test_webdav_connection(&self) {
        if self.backup_busy.get_untracked() {
            return;
        }
        let cfg = self.webdav_cfg.get_untracked();
        self.update_settings(|s| s.webdav = cfg.clone());
        self.backup_busy.set(true);
        self.backup_busy_action.set(Some("webdav_test"));
        let busy_sig = self.backup_busy;
        let action_sig = self.backup_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || aitoolplus_core::webdav::test_connection(&cfg)).await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok(())) => app.show_toast(app.raw("WebDAV 连接成功", "WebDAV connection succeeded"), false),
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn upload_webdav_backup(&self) {
        if self.backup_busy.get_untracked() {
            return;
        }
        let cfg = self.webdav_cfg.get_untracked();
        self.update_settings(|s| s.webdav = cfg.clone());
        self.backup_busy.set(true);
        self.backup_busy_action.set(Some("webdav_upload"));
        let paths = self.paths();
        let settings = self.settings_snapshot();
        let busy_sig = self.backup_busy;
        let action_sig = self.backup_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || -> Result<String, String> {
                let tmp = std::env::temp_dir().join(format!(
                    "aitoolplus-backup-{}.zip",
                    chrono::Local::now().format("%Y%m%d-%H%M%S")
                ));
                let r = backup::create_backup(&paths, &settings, &tmp);
                if let Err(e) = r {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                let up = aitoolplus_core::webdav::upload(&cfg, &tmp);
                let _ = std::fs::remove_file(&tmp);
                up.map(|b| b.name)
            })
            .await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok(name)) => app.show_toast(
                    app.raw(&format!("已上传 WebDAV 备份：{name}"), &format!("Uploaded WebDAV backup: {name}")),
                    false,
                ),
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn restore_latest_webdav_backup(&self) {
        if self.backup_busy.get_untracked() {
            return;
        }
        let cfg = self.webdav_cfg.get_untracked();
        self.update_settings(|s| s.webdav = cfg.clone());
        self.backup_busy.set(true);
        self.backup_busy_action.set(Some("webdav_restore"));
        let paths = self.paths();
        let busy_sig = self.backup_busy;
        let action_sig = self.backup_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || -> Result<String, String> {
                let mut list = aitoolplus_core::webdav::list(&cfg)?;
                list.sort_by(|a, b| b.name.cmp(&a.name));
                let latest = list.into_iter().next().ok_or_else(|| "No WebDAV backups found".to_string())?;
                let tmp = std::env::temp_dir().join(format!("aitoolplus-restore-{}.zip", chrono::Utc::now().timestamp_millis()));
                let dl = aitoolplus_core::webdav::download(&cfg, &latest.name, &tmp);
                if let Err(e) = dl {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                let rst = backup::restore_backup(&paths, &tmp, false);
                let _ = std::fs::remove_file(&tmp);
                rst?;
                Ok(latest.name)
            })
            .await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok(name)) => {
                    app.reload_all_after_restore();
                    app.show_toast(
                        app.raw(&format!("已恢复最新 WebDAV 备份：{name}"), &format!("Restored WebDAV backup: {name}")),
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn test_s3_connection(&self) {
        if self.backup_busy.get_untracked() {
            return;
        }
        let cfg = self.s3_cfg.get_untracked();
        self.update_settings(|s| s.s3 = cfg.clone());
        self.backup_busy.set(true);
        self.backup_busy_action.set(Some("s3_test"));
        let busy_sig = self.backup_busy;
        let action_sig = self.backup_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || aitoolplus_core::s3::test_connection(&cfg)).await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok(())) => app.show_toast(app.raw("S3 连接成功", "S3 connection succeeded"), false),
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn upload_s3_backup(&self) {
        if self.backup_busy.get_untracked() {
            return;
        }
        let cfg = self.s3_cfg.get_untracked();
        self.update_settings(|s| s.s3 = cfg.clone());
        self.backup_busy.set(true);
        self.backup_busy_action.set(Some("s3_upload"));
        let paths = self.paths();
        let settings = self.settings_snapshot();
        let busy_sig = self.backup_busy;
        let action_sig = self.backup_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || -> Result<String, String> {
                let tmp = std::env::temp_dir().join(format!(
                    "aitoolplus-backup-{}.zip",
                    chrono::Local::now().format("%Y%m%d-%H%M%S")
                ));
                let r = backup::create_backup(&paths, &settings, &tmp);
                if let Err(e) = r {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                let up = aitoolplus_core::s3::upload(&cfg, &tmp);
                let _ = std::fs::remove_file(&tmp);
                up.map(|b| b.name)
            })
            .await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok(name)) => app.show_toast(
                    app.raw(&format!("已上传 S3 备份：{name}"), &format!("Uploaded S3 backup: {name}")),
                    false,
                ),
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn restore_latest_s3_backup(&self) {
        if self.backup_busy.get_untracked() {
            return;
        }
        let cfg = self.s3_cfg.get_untracked();
        self.update_settings(|s| s.s3 = cfg.clone());
        self.backup_busy.set(true);
        self.backup_busy_action.set(Some("s3_restore"));
        let paths = self.paths();
        let busy_sig = self.backup_busy;
        let action_sig = self.backup_busy_action;
        let app = *self;
        self.spawn_app(async move {
            let res = blocking(move || -> Result<String, String> {
                let mut list = aitoolplus_core::s3::list(&cfg)?;
                list.sort_by(|a, b| b.name.cmp(&a.name));
                let latest = list.into_iter().next().ok_or_else(|| "No S3 backups found".to_string())?;
                let tmp = std::env::temp_dir().join(format!("aitoolplus-restore-{}.zip", chrono::Utc::now().timestamp_millis()));
                let dl = aitoolplus_core::s3::download(&cfg, &latest.name, &tmp);
                if let Err(e) = dl {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                let rst = backup::restore_backup(&paths, &tmp, false);
                let _ = std::fs::remove_file(&tmp);
                rst?;
                Ok(latest.name)
            })
            .await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok(name)) => {
                    app.reload_all_after_restore();
                    app.show_toast(
                        app.raw(&format!("已恢复最新 S3 备份：{name}"), &format!("Restored S3 backup: {name}")),
                        false,
                    );
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }

    pub fn run_cc_switch_import(&self, include_usage: bool) {
        if self.cc_switch_busy.get_untracked() {
            return;
        }
        let path_str = self.cc_switch_path.get_untracked();
        if path_str.trim().is_empty() {
            self.show_toast(self.raw("请填写 CC-Switch 数据库路径", "Enter CC-Switch DB path"), true);
            return;
        }
        self.cc_switch_busy.set(true);
        self.cc_switch_busy_action
            .set(Some(if include_usage { "usage" } else { "providers" }));
        let paths = self.paths();
        let cached_db = self.cached_usage_db();
        let db_store = self.usage_db;
        let db_path = PathBuf::from(path_str.trim());
        let busy_sig = self.cc_switch_busy;
        let action_sig = self.cc_switch_busy_action;
        let app = *self;
        let lang = self.language();
        self.spawn_app(async move {
            let res = blocking(move || -> Result<
                (
                    Option<UsageDb>,
                    Option<Vec<aitoolplus_core::cc_switch_import::CcSwitchProviderRow>>,
                    u64,
                ),
                String,
            > {
                if include_usage {
                    let db = match cached_db {
                        Some(existing) => existing,
                        None => UsageDb::open(&paths)?,
                    };
                    let r = db.import_from_cc_switch(&db_path)?;
                    Ok((Some(db), None, r.logs_imported as u64))
                } else {
                    let rows = aitoolplus_core::cc_switch_import::read_cc_switch_providers(&db_path)?;
                    Ok((None, Some(rows), 0))
                }
            })
            .await;
            busy_sig.set(false);
            action_sig.set(None);
            match res {
                Ok(Ok((maybe_db, maybe_rows, logs_imported))) => {
                    if let Some(db) = maybe_db {
                        db_store.replace(Some(db));
                        app.refresh_usage();
                        app.show_toast(
                            crate::i18n::raw(
                                lang,
                                &format!("已导入 {logs_imported} 条用量记录"),
                                &format!("Imported {logs_imported} usage rows"),
                            ),
                            false,
                        );
                    } else if let Some(rows) = maybe_rows {
                        let mut report = None;
                        app.mutate_store(|st| {
                            report = Some(aitoolplus_core::cc_switch_import::apply_cc_switch_providers(st, rows));
                        });
                        if let Some(r) = report {
                            app.show_toast(
                                crate::i18n::raw(
                                    lang,
                                    &format!("已导入 {} 个供应商（更新 {} 个）", r.imported_count, r.updated_count),
                                    &format!("Imported {} provider(s) ({} updated)", r.imported_count, r.updated_count),
                                ),
                                false,
                            );
                        }
                    }
                }
                Ok(Err(e)) => app.show_toast(e, true),
                Err(e) => app.show_toast(format!("{e}"), true),
            }
        });
    }
}

fn format_duplicate_skills_message(app: AppStore, duplicates: &[String]) -> SharedString {
    let count = duplicates.len();
    let sample_zh = duplicates
        .iter()
        .take(5)
        .cloned()
        .collect::<Vec<_>>()
        .join("、");
    let sample_en = duplicates
        .iter()
        .take(5)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let suffix_zh = if count > 5 {
        format!(" 等 {count} 个")
    } else {
        String::new()
    };
    let suffix_en = if count > 5 {
        format!(" and {} more", count - 5)
    } else {
        String::new()
    };
    app.raw(
        &format!("本地已存在同名技能：{sample_zh}{suffix_zh}，继续安装将覆盖现有目录与配置。是否确认覆盖？"),
        &format!("Skill(s) already exist locally: {sample_en}{suffix_en}. Installing again will overwrite existing files. Continue?"),
    )
}

pub(crate) fn sidebar_today_sync_interval_secs(interval_secs: u64) -> Option<u64> {
    (interval_secs > 0).then(|| interval_secs.max(600))
}

pub(crate) fn sidebar_today_gateway_refresh_interval_secs(
    interval_secs: u64,
    proxy_active: bool,
) -> Option<u64> {
    (proxy_active && interval_secs > 0).then(|| interval_secs.max(60))
}

pub(crate) fn should_show_usage_sync_toast(
    notify_toast: bool,
    on_usage_page: bool,
    imported: u32,
) -> bool {
    notify_toast || (on_usage_page && imported > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_today_intervals_stay_conservative() {
        assert_eq!(sidebar_today_sync_interval_secs(0), None);
        assert_eq!(sidebar_today_sync_interval_secs(10), Some(600));
        assert_eq!(sidebar_today_sync_interval_secs(30), Some(600));
        assert_eq!(sidebar_today_sync_interval_secs(900), Some(900));

        assert_eq!(sidebar_today_gateway_refresh_interval_secs(30, false), None);
        assert_eq!(sidebar_today_gateway_refresh_interval_secs(0, true), None);
        assert_eq!(
            sidebar_today_gateway_refresh_interval_secs(10, true),
            Some(60)
        );
        assert_eq!(
            sidebar_today_gateway_refresh_interval_secs(120, true),
            Some(120)
        );
    }

    #[test]
    fn usage_sync_toast_is_quiet_off_usage_page_unless_manual() {
        assert!(!should_show_usage_sync_toast(false, false, 0));
        assert!(!should_show_usage_sync_toast(false, false, 5));
        assert!(should_show_usage_sync_toast(true, false, 0));
        assert!(!should_show_usage_sync_toast(false, true, 0));
        assert!(should_show_usage_sync_toast(false, true, 3));
    }
}
