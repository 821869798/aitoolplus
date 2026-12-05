//! Application assembly: window creation and state loading.

use std::sync::Arc;

use aitoolplus_core::paths::Paths;
use aitoolplus_core::settings::AppSettings;
use aitoolplus_core::store::StoreHandle;
use aitoolplus_ui::{Workspace, WorkspaceCallbacks};
use gpui::{Focusable, TitlebarOptions, WindowBounds, WindowKind, WindowOptions, prelude::*};

static ALLOW_WINDOW_CLOSE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn request_quit() {
    ALLOW_WINDOW_CLOSE.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Parity with cc-switch cleanup_before_exit:
/// If any CLI config is taken over by Gateway proxy (has backup/manifest or 127.0.0.1),
/// restore the real configuration back before quitting so CLI tools don't try to connect to a dead port!
pub fn cleanup_on_app_exit(paths: &Paths) {
    tracing::info!("cleanup_on_app_exit: checking active Gateway CLI takeovers before quit (parity with cc-switch)");

    for cli in [
        aitoolplus_core::gateway::GatewayCliKey::Claude,
        aitoolplus_core::gateway::GatewayCliKey::Codex,
    ] {
        let manifest_exists = aitoolplus_core::gateway::CliProxyManifest::read(paths, cli).is_some();
        let status = aitoolplus_core::gateway::get_cli_takeover_status(paths, cli);
        let backup_dir = aitoolplus_core::gateway::CliProxyManifest::backup_dir(paths, cli);
        let has_backup = backup_dir.exists() && std::fs::read_dir(&backup_dir).map(|mut d| d.next().is_some()).unwrap_or(false);

        if manifest_exists || status.enabled || has_backup {
            tracing::info!("Restoring {:?} to direct mode before exit", cli);
            let _ = aitoolplus_core::gateway::restore_cli_direct(paths, cli);
        }
    }
}

#[cfg(windows)]
pub fn get_window_hwnd(window: &gpui::Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = match HasWindowHandle::window_handle(window) {
        Ok(h) => h,
        Err(e) => {
            tracing::warn!("get_window_hwnd HasWindowHandle failed: {e}");
            return None;
        }
    };
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => {
            let hwnd = windows::Win32::Foundation::HWND(win32.hwnd.get() as _);
            tracing::info!(hwnd = ?hwnd, "get_window_hwnd resolved HWND");
            Some(hwnd)
        }
        other => {
            tracing::warn!("get_window_hwnd unhandled RawWindowHandle: {other:?}");
            None
        }
    }
}

#[cfg(target_os = "macos")]
fn get_macos_window(window: &gpui::Window) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = match HasWindowHandle::window_handle(window) {
        Ok(h) => h,
        Err(e) => {
            tracing::warn!("get_macos_window HasWindowHandle failed: {e}");
            return None;
        }
    };
    match handle.as_raw() {
        RawWindowHandle::AppKit(appkit) => {
            let view = unsafe { &*appkit.ns_view.as_ptr().cast::<objc2_app_kit::NSView>() };
            view.window()
        }
        other => {
            tracing::warn!("get_macos_window unhandled RawWindowHandle: {other:?}");
            None
        }
    }
}

/// Trims the process working set memory on Windows, releasing idle pages to the OS (parity with flyclip).
#[cfg(windows)]
pub fn trim_working_set() {
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        let process = GetCurrentProcess();
        let _ = SetProcessWorkingSetSize(process, usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
pub fn trim_working_set() {}

struct AntigravityStoreCache {
    mtime: Option<std::time::SystemTime>,
    store: aitoolplus_core::antigravity::AntigravityStore,
}

fn antigravity_store_mtime(app_data: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(app_data.join("antigravity_accounts.json"))
        .and_then(|m| m.modified())
        .ok()
}

/// Load `antigravity_accounts.json` only when its mtime changed (or cache is empty).
/// Returns `(&AntigravityStore, reloaded)`.
fn load_antigravity_store_cached<'a>(
    app_data: &std::path::Path,
    cache: &'a mut Option<AntigravityStoreCache>,
) -> (&'a aitoolplus_core::antigravity::AntigravityStore, bool) {
    let disk_mtime = antigravity_store_mtime(app_data);
    let cache_hit = cache
        .as_ref()
        .is_some_and(|c| c.mtime.is_some() && c.mtime == disk_mtime);
    if !cache_hit {
        let store = aitoolplus_core::antigravity::load_store(app_data);
        *cache = Some(AntigravityStoreCache {
            mtime: disk_mtime,
            store,
        });
        return (&cache.as_ref().expect("cache populated").store, true);
    }
    (&cache.as_ref().expect("cache hit").store, false)
}

pub fn hide_window_to_tray(window: &gpui::Window) {
    aitoolplus_ui::set_window_on_screen(false);
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
        if let Some(hwnd) = get_window_hwnd(window) {
            tracing::info!(hwnd = ?hwnd, "hide_window_to_tray calling SW_HIDE");
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            trim_working_set();
            return;
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(ns_window) = get_macos_window(window) {
            tracing::info!("hide_window_to_tray ordering out macOS NSWindow");
            ns_window.orderOut(None);
            if let Some(mtm) = objc2_foundation::MainThreadMarker::new() {
                let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
                app.setActivationPolicy(
                    objc2_app_kit::NSApplicationActivationPolicy::Accessory,
                );
            }
            trim_working_set();
            return;
        }
    }
    window.minimize_window();
    trim_working_set();
}

pub fn restore_window_from_tray(window: &gpui::Window) {
    tracing::info!("restore_window_from_tray called");
    aitoolplus_ui::set_window_on_screen(true);
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsZoomed,
            SetForegroundWindow, SetWindowPos, ShowWindow, HWND_TOP, SW_RESTORE, SW_SHOW,
            SW_SHOWMAXIMIZED, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
        };
        use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};

        if let Some(hwnd) = get_window_hwnd(window) {
            unsafe {
                let iconic = IsIconic(hwnd).as_bool();
                let zoomed = IsZoomed(hwnd).as_bool();
                tracing::info!(hwnd = ?hwnd, iconic, zoomed, "restore_window_from_tray restoring HWND");
                if iconic {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                } else if zoomed {
                    let _ = ShowWindow(hwnd, SW_SHOWMAXIMIZED);
                } else {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOP),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );

                let fg_hwnd = GetForegroundWindow();
                let fg_thread = GetWindowThreadProcessId(fg_hwnd, None);
                let cur_thread = GetCurrentThreadId();

                if fg_thread != 0 && fg_thread != cur_thread {
                    let _ = AttachThreadInput(cur_thread, fg_thread, true);
                    let _ = SetForegroundWindow(hwnd);
                    let _ = BringWindowToTop(hwnd);
                    let _ = AttachThreadInput(cur_thread, fg_thread, false);
                } else {
                    let _ = SetForegroundWindow(hwnd);
                    let _ = BringWindowToTop(hwnd);
                }
            }
        } else {
            tracing::warn!("restore_window_from_tray failed to get HWND");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(mtm) = objc2_foundation::MainThreadMarker::new() {
            let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
            app.setActivationPolicy(
                objc2_app_kit::NSApplicationActivationPolicy::Regular,
            );
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }
        if let Some(ns_window) = get_macos_window(window) {
            ns_window.makeKeyAndOrderFront(None);
        }
    }
    window.activate_window();
}

/// gpui's App context, aliased to avoid colliding with our own `App`.
use gpui::App as GpuiAppContext;

/// Persisted settings.json path.
pub fn settings_path(paths: &Paths) -> std::path::PathBuf {
    paths.settings_file()
}

/// Everything the app needs at startup.
pub struct App {
    pub paths: Arc<Paths>,
    pub settings: AppSettings,
    pub store: Option<StoreHandle>,
}

impl App {
    pub fn load() -> anyhow::Result<Self> {
        let mut paths = Paths::system();
        std::fs::create_dir_all(&paths.app_data)?;
        let mut settings = AppSettings::load(&settings_path(&paths));
        for (key, value) in &settings.tool_root_overrides {
            if let Some(tool) = aitoolplus_core::ToolId::from_key(key)
                && !value.trim().is_empty()
            {
                paths
                    .tool_roots
                    .insert(tool, std::path::PathBuf::from(value));
            }
        }
        // Startup is single-threaded here, so process environment mutation is
        // safe before GPUI/tray/watcher threads are spawned.
        unsafe {
            match settings.proxy_mode {
                aitoolplus_core::settings::ProxyMode::Custom
                    if !settings.proxy_url.trim().is_empty() =>
                {
                    std::env::set_var("HTTP_PROXY", &settings.proxy_url);
                    std::env::set_var("HTTPS_PROXY", &settings.proxy_url);
                    std::env::remove_var("AITOOLPLUS_PROXY_MODE");
                }
                aitoolplus_core::settings::ProxyMode::Direct => {
                    std::env::remove_var("HTTP_PROXY");
                    std::env::remove_var("HTTPS_PROXY");
                    std::env::remove_var("ALL_PROXY");
                    std::env::set_var("AITOOLPLUS_PROXY_MODE", "direct");
                }
                _ => {
                    std::env::remove_var("AITOOLPLUS_PROXY_MODE");
                }
            }
            std::env::set_var(
                "AITOOLPLUS_CODEX_PRESERVE_AUTH",
                if settings.codex_preserve_official_auth_on_switch {
                    "1"
                } else {
                    "0"
                },
            );
            std::env::set_var(
                "AITOOLPLUS_CODEX_UNIFY_HISTORY",
                if settings.codex_unify_session_history {
                    "1"
                } else {
                    "0"
                },
            );
            std::env::set_var(
                "AITOOLPLUS_OMO_LEGACY",
                if settings.opencode_use_legacy_oh_my_config {
                    "1"
                } else {
                    "0"
                },
            );
            std::env::set_var(
                "AITOOLPLUS_OMO_DUAL_REASONING_VARIANT",
                if settings.opencode_dual_write_reasoning_variant {
                    "1"
                } else {
                    "0"
                },
            );
            for (command, path) in &settings.cli_manual_paths {
                std::env::set_var(
                    format!("AITOOLPLUS_CLI_{}", command.to_ascii_uppercase()),
                    path,
                );
            }
        }
        // The registry is authoritative for the current launch-at-login state.
        settings.start_with_system = crate::autostart::is_enabled();
        match aitoolplus_core::backup::run_auto_backup_if_due(&paths, &mut settings) {
            Ok(Some(report)) => {
                tracing::info!(
                    path = %report.output.display(),
                    files = report.file_count,
                    "automatic backup completed"
                );
                let _ = settings.save(&settings_path(&paths));
            }
            Ok(None) => {}
            Err(error) => tracing::warn!("automatic backup failed: {error}"),
        }
        if settings.codex_unify_session_history
            && settings.codex_unify_migrate_existing
            && settings.codex_official_history_unify_migration.is_none()
        {
            let migration_paths = paths.clone();
            let settings_p = settings_path(&paths);
            std::thread::spawn(move || {
                match aitoolplus_core::codex_history::migrate_codex_official_history_unify(&migration_paths) {
                    Ok(outcome) => {
                        tracing::info!(
                            files = outcome.migrated_jsonl_files,
                            rows = outcome.migrated_state_rows,
                            "startup codex unified history migration completed"
                        );
                        let mut current_settings = AppSettings::load(&settings_p);
                        if current_settings.codex_unify_session_history
                            && current_settings.codex_unify_migrate_existing
                        {
                                current_settings.codex_official_history_unify_migration = Some(
                                    aitoolplus_core::codex_history::CodexOfficialHistoryUnifyMigration {
                                        completed_at: chrono::Utc::now().to_rfc3339(),
                                        target_provider_id: aitoolplus_core::codex_history::UNIFIED_CODEX_MODEL_PROVIDER_ID.to_string(),
                                        migrated_jsonl_files: outcome.migrated_jsonl_files,
                                        migrated_state_rows: outcome.migrated_state_rows,
                                        codex_config_dir: Some(
                                            aitoolplus_core::codex_history::canonical_dir_string(
                                                &migration_paths.tool_root(aitoolplus_core::tools::ToolId::Codex),
                                            ),
                                        ),
                                    },
                                );
                                let _ = current_settings.save(&settings_p);
                            }
                        }
                    Err(err) => {
                        tracing::warn!("startup codex unified history migration failed: {err}");
                    }
                }
            });
        }
        if settings.auto_update_check_enabled {
            let due = settings
                .last_update_check_time
                .as_deref()
                .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
                .map(|last| {
                    chrono::Utc::now()
                        .signed_duration_since(last.with_timezone(&chrono::Utc))
                        .num_hours()
                        >= 24
                })
                .unwrap_or(true);
            if due {
                match aitoolplus_core::updater::check_latest(env!("CARGO_PKG_VERSION")) {
                    Ok(update) if update.update_available => tracing::info!(
                        latest = %update.latest_version,
                        url = %update.release_url,
                        "application update available"
                    ),
                    Ok(_) => tracing::debug!("application is up to date"),
                    Err(error) => tracing::debug!("automatic update check failed: {error}"),
                }
                settings.last_update_check_time = Some(chrono::Utc::now().to_rfc3339());
                let _ = settings.save(&settings_path(&paths));
            }
        }
        let store =
            StoreHandle::open(&paths).map_err(|e| anyhow::anyhow!("failed to open store: {e}"))?;
        Ok(Self {
            paths: Arc::new(paths),
            settings,
            store: Some(store),
        })
    }
}

/// Launch the main window hosting the workspace view.
pub fn open_main_window(
    application: &mut App,
    tray: crate::tray::TrayMenuUpdater,
    cx: &mut GpuiAppContext,
) -> anyhow::Result<gpui::WindowHandle<gpui_kit::component::Root>> {
    let paths = application.paths.clone();
    // Move the store loaded at startup. Re-opening here parsed store.json
    // again and kept that second copy for the process lifetime.
    let store = application
        .store
        .take()
        .expect("store already moved into a window");
    let settings = application.settings.clone();
    let settings_file = settings_path(&paths);

    let bounds = match settings.window_bounds {
        Some((x, y, w, h)) => gpui::Bounds::new(
            gpui::point(gpui::px(x as f32), gpui::px(y as f32)),
            gpui::size(gpui::px(w as f32), gpui::px(h as f32)),
        ),
        None => gpui::Bounds::centered(None, gpui::size(gpui::px(1180.0), gpui::px(760.0)), cx),
    };

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: if cfg!(target_os = "macos") {
                None
            } else {
                Some("AI ToolPlus".into())
            },
            appears_transparent: true,
            traffic_light_position: Some(gpui::point(gpui::px(14.0), gpui::px(16.0))),
        }),
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        ..Default::default()
    };

    let start_minimized = settings.start_minimized;
    let handle = cx.open_window(options, |window, cx| {
        // Persist settings on each change (KB file; sync write is fine).
        let settings_file = settings_file.clone();
        let save_settings: Box<dyn Fn(&AppSettings)> = Box::new(move |s| {
            if let Err(e) = s.save(&settings_file) {
                tracing::warn!("failed to save settings: {e}");
            }
            if let Err(e) = crate::autostart::set_enabled(s.start_with_system) {
                tracing::warn!("failed to update autostart: {e}");
            }
        });

        // Workspace owns persistence; this hook remains available for hosts
        // that mirror saved state elsewhere.
        let save_store: Box<dyn Fn(&aitoolplus_core::store::Store)> = Box::new(|_| {});

        let notify: Box<dyn Fn(String)> = Box::new(|msg| {
            // Toasts render inside the workspace; log for the record.
            tracing::debug!("ui notification: {msg}");
        });
        // Tray refresh: the workspace passes the just-saved store; push a
        // fresh provider snapshot to the quick-switch menu.
        let store_changed: Box<dyn Fn(&aitoolplus_core::store::Store)> = Box::new(move |store| {
            tray.update_groups(crate::tray::snapshot_from_store(store));
        });

        let workspace = cx.new(|cx| {
            Workspace::new(
                paths.clone(),
                store,
                settings,
                WorkspaceCallbacks {
                    save_settings,
                    save_store,
                    notify,
                    store_changed,
                },
                cx,
            )
        });
        let weak_workspace = workspace.downgrade();
        let paths_for_close = paths.clone();
        window.on_window_should_close(cx, move |window, cx| {
            if ALLOW_WINDOW_CLOSE.load(std::sync::atomic::Ordering::SeqCst) {
                return true;
            }
            let minimize = weak_workspace
                .update(cx, |workspace, _| {
                    workspace.settings.minimize_to_tray_on_close
                })
                .unwrap_or(false);
            if minimize {
                hide_window_to_tray(window);
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(600))
                        .await;
                    trim_working_set();
                })
                .detach();
                false
            } else {
                crate::app::cleanup_on_app_exit(&paths_for_close);
                crate::app::request_quit();
                cx.quit();
                true
            }
        });
        window.focus(&workspace.read(cx).focus_handle(cx), cx);
        // Antigravity-Manager Parity (`Accounts.tsx:271-275`): re-sync active clients on window focus,
        // and catch up any deferred Usage dashboard refresh when activating on the Usage page.
        workspace.update(cx, |_ws, cx| {
            cx.observe_window_activation(window, |ws, window, cx| {
                if window.is_window_active() {
                    if ws.page == aitoolplus_ui::pages::Page::Antigravity
                        && ws.settings.antigravity_auto_sync
                    {
                        ws.trigger_antigravity_active_sync(cx);
                    }
                    if ws.page == aitoolplus_ui::pages::Page::Usage && ws.ui.usage_data_dirty {
                        ws.refresh_usage_data(cx);
                    }
                }
            })
            .detach();
        });

        // Lightweight 10s guard loop: restores OS Keyring when CLI Lock is enabled and an older `agy`
        // session overwrote `gemini:antigravity` in the background (zero network requests).
        let cli_lock_workspace = workspace.downgrade();
        cx.spawn(async move |cx| {
            let mut store_cache: Option<AntigravityStoreCache> = None;
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(10))
                    .await;
                let guard_cfg = cx.update(|cx| {
                    cli_lock_workspace.update(cx, |ws, _cx| {
                        (
                            ws.settings.antigravity_lock_cli,
                            ws.settings.antigravity_locked_cli_account_id.clone(),
                            ws.paths.app_data.clone(),
                            ws.paths.home.clone(),
                        )
                    })
                });
                let Ok((lock_cli, locked_id, app_data, home_dir)) = guard_cfg else {
                    break;
                };
                if !lock_cli {
                    continue;
                }
                let Some(locked_id) = locked_id else {
                    continue;
                };
                let (restored_store, next_cache) = cx
                    .background_spawn(async move {
                        let restored = {
                            let (store, _reloaded) =
                                load_antigravity_store_cached(&app_data, &mut store_cache);
                            aitoolplus_core::antigravity::enforce_locked_cli_keyring(
                                &home_dir,
                                store,
                                &locked_id,
                            )
                            .unwrap_or(false)
                        };
                        let updated = if restored {
                            if let Some(ref mut cached) = store_cache {
                                aitoolplus_core::antigravity::sync_store_active_flags(
                                    &home_dir,
                                    &mut cached.store,
                                );
                                let _ = aitoolplus_core::antigravity::save_store(
                                    &app_data,
                                    &cached.store,
                                );
                                cached.mtime = antigravity_store_mtime(&app_data);
                                Some(cached.store.clone())
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        (updated, store_cache)
                    })
                    .await;
                store_cache = next_cache;
                if let Some(store) = restored_store {
                    let _ = cx.update(|cx| {
                        let _ = cli_lock_workspace.update(cx, |ws, cx| {
                            ws.ui.antigravity_store = Some(store);
                            if aitoolplus_ui::window_on_screen() {
                                cx.notify();
                            }
                        });
                    });
                }
            }
        })
        .detach();

        // CC-Switch & Antigravity-Manager Parity: Background maintenance timer running while the app is alive
        let periodic_workspace = workspace.downgrade();
        cx.spawn(async move |cx| {
            let mut periodic_store_cache: Option<AntigravityStoreCache> = None;
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(60))
                    .await;
                let check = cx.update(|cx| {
                    periodic_workspace.update(cx, |ws, _cx| {
                        (
                            !ws.ui.backup_busy,
                            ws.paths.clone(),
                            ws.settings.clone(),
                            ws.settings.antigravity_auto_refresh,
                            ws.settings.antigravity_refresh_interval_minutes,
                            ws.settings.antigravity_auto_sync,
                            ws.settings.antigravity_lock_cli,
                            ws.settings.antigravity_locked_cli_account_id.clone(),
                            ws.paths.app_data.clone(),
                            ws.paths.home.clone(),
                            ws.settings.last_antigravity_refresh_time.clone(),
                        )
                    })
                });

                let Ok((
                    backup_idle,
                    paths,
                    mut settings,
                    ag_auto_refresh,
                    ag_interval,
                    ag_auto_sync,
                    ag_lock_cli,
                    ag_locked_cli_id,
                    app_data,
                    home_dir,
                    last_refresh,
                )) = check
                else {
                    break;
                };

                // Skip UI state updates and redraws unless an automatic backup is actually due.
                if backup_idle
                    && settings.auto_backup_enabled
                    && (settings.backup_interval_hours > 0
                        || settings.auto_backup_interval_days > 0)
                {
                    let paths_for_due = paths.clone();
                    let settings_for_due = settings.clone();
                    let due = cx
                        .background_spawn(async move {
                            aitoolplus_core::backup::is_auto_backup_due(
                                &paths_for_due,
                                &settings_for_due,
                            )
                        })
                        .await;
                    if due {
                        let _ = cx.update(|cx| {
                            let _ = periodic_workspace.update(cx, |ws, cx| {
                                ws.ui.backup_busy = true;
                                if aitoolplus_ui::window_on_screen() {
                                    cx.notify();
                                }
                            });
                        });
                        let (backup_result, settings) = cx
                            .background_spawn(async move {
                                let result = aitoolplus_core::backup::run_auto_backup_if_due(
                                    &paths,
                                    &mut settings,
                                );
                                (result, settings)
                            })
                            .await;
                        let _ = cx.update(|cx| {
                            periodic_workspace.update(cx, |ws, cx| {
                                ws.ui.backup_busy = false;
                                if let Ok(Some(report)) = &backup_result {
                                    tracing::info!(
                                        path = %report.output.display(),
                                        files = report.file_count,
                                        "periodic auto backup completed"
                                    );
                                    ws.settings.last_auto_backup_time =
                                        settings.last_auto_backup_time.clone();
                                    (ws.callbacks.save_settings)(&ws.settings);
                                }
                                if let Err(err) = &backup_result {
                                    tracing::warn!("periodic auto backup failed: {err}");
                                }
                                if aitoolplus_ui::window_on_screen() {
                                    cx.notify();
                                }
                            })
                        });
                    }
                }

                let is_due = ag_auto_refresh
                    && aitoolplus_core::antigravity::is_auto_refresh_due(
                        last_refresh.as_deref(),
                        ag_interval,
                    );

                if ag_auto_sync || ag_lock_cli || is_due {
                    let weak_ws = periodic_workspace.clone();
                    let (updated, next_cache) = cx
                        .background_spawn(async move {
                            let _ = load_antigravity_store_cached(
                                &app_data,
                                &mut periodic_store_cache,
                            );
                            let Some(ref mut cached) = periodic_store_cache else {
                                return (None, periodic_store_cache);
                            };
                            let mut changed = false;

                            if ag_lock_cli {
                                if let Some(ref lid) = ag_locked_cli_id {
                                    if aitoolplus_core::antigravity::enforce_locked_cli_keyring(
                                        &home_dir,
                                        &cached.store,
                                        lid,
                                    )
                                    .unwrap_or(false)
                                    {
                                        changed = true;
                                    }
                                }
                            }

                            // Auto-sync active account from system
                            if ag_auto_sync
                                && aitoolplus_core::antigravity::auto_sync_active_account(
                                    &home_dir,
                                    &mut cached.store,
                                )
                            {
                                changed = true;
                            }

                            // Auto-refresh quotas if due
                            if is_due && !cached.store.accounts.is_empty() {
                                let count = aitoolplus_core::antigravity::refresh_all_quotas(
                                    &mut cached.store,
                                );
                                if count > 0 {
                                    changed = true;
                                }
                            }

                            let res = if changed {
                                let _ = aitoolplus_core::antigravity::save_store(
                                    &app_data,
                                    &cached.store,
                                );
                                cached.mtime = antigravity_store_mtime(&app_data);
                                Some((cached.store.clone(), is_due))
                            } else if is_due {
                                Some((cached.store.clone(), true))
                            } else {
                                None
                            };
                            (res, periodic_store_cache)
                        })
                        .await;
                    periodic_store_cache = next_cache;

                    if let Some((store, refreshed)) = updated {
                        let _ = cx.update(|cx| {
                            weak_ws.update(cx, |ws, cx| {
                                ws.ui.antigravity_store = Some(store);
                                if refreshed {
                                    ws.settings.last_antigravity_refresh_time =
                                        Some(chrono::Utc::now().to_rfc3339());
                                    (ws.callbacks.save_settings)(&ws.settings);
                                }
                                if aitoolplus_ui::window_on_screen() {
                                    cx.notify();
                                }
                            })
                        });
                    }
                }

                // Keep tray working set trimmed after 60s background scans & refreshes.
                if !aitoolplus_ui::window_on_screen() {
                    trim_working_set();
                }
            }
        })
        .detach();

        cx.new(|cx| gpui_kit::component::Root::new(workspace, window, cx))
    })?;

    if start_minimized {
        let _ = handle.update(cx, |_, window, _| hide_window_to_tray(window));
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(800))
                .await;
            trim_working_set();
        })
        .detach();
    }
    Ok(handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_request_quit() {
        request_quit();
        assert!(ALLOW_WINDOW_CLOSE.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn test_trim_working_set() {
        trim_working_set();
    }

    #[test]
    fn test_antigravity_store_mtime_cache_skips_redundant_reads() {
        let dir = std::env::temp_dir().join(format!(
            "aitoolplus-app-cache-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("antigravity_accounts.json");
        let mut store = aitoolplus_core::antigravity::AntigravityStore::default();
        store
            .accounts
            .push(aitoolplus_core::antigravity::AntigravityAccount::new(
                "acc-1".into(),
                "first@example.com".into(),
                "ya29.test".into(),
                "1//first".into(),
                9999999999,
            ));
        aitoolplus_core::antigravity::save_store(&dir, &store).unwrap();

        let mut cache = None;
        let (loaded1, reloaded1) = load_antigravity_store_cached(&dir, &mut cache);
        assert!(reloaded1);
        assert_eq!(loaded1.accounts.len(), 1);
        assert_eq!(loaded1.accounts[0].id, "acc-1");

        let (loaded2, reloaded2) = load_antigravity_store_cached(&dir, &mut cache);
        assert!(!reloaded2);
        assert_eq!(loaded2.accounts[0].id, "acc-1");

        // Update file and advance mtime to verify invalidation triggers reload.
        store.accounts[0].id = "acc-2".into();
        aitoolplus_core::antigravity::save_store(&dir, &store).unwrap();
        let bumped = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(bumped)
            .unwrap();

        let (loaded3, reloaded3) = load_antigravity_store_cached(&dir, &mut cache);
        assert!(reloaded3);
        assert_eq!(loaded3.accounts[0].id, "acc-2");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
