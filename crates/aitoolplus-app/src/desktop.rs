//! Native system tray wiring through NSH's built-in desktop tray API.

use std::time::Duration;

use aitoolplus_core::ToolId;
use aitoolplus_core::antigravity;
use aitoolplus_core::providers;
use nsh_core::desktop::MenuRole;
use nsh_core::element::desktop::{
    MenuItem, launch, launch_at_login, on_reopen, set_application_menu, set_tray, tray,
};
use nsh_core::platform::Os;
use nsh_core::prelude::*;

use crate::store::{AppStore, Page};

/// Start decoupled background timers, OS reopen/deep-link listeners, login-item sync,
/// external config watcher, and startup auto-update check.
/// No-op on headless/non-desktop targets so automated tests exit immediately.
pub fn start_background_loops(app: AppStore) {
    if !os().is_desktop() {
        return;
    }

    nsh_core::element::desktop::set_quit_mode(nsh_core::desktop::QuitMode::Explicit);
    nsh_core::element::desktop::on_quit_request(move || {
        app.cleanup_and_quit();
    });

    // Clean up `.nsh-updater-old-*` leftovers from prior in-place updates off the UI thread.
    app.spawn_app(async move {
        let _ = blocking(crate::nsh_update::cleanup_leftovers).await;
    });

    // Reopen listener (macOS Dock/Finder reopen or second launch on Windows/Linux).
    on_reopen(move || {
        app.show_main_window();
    });

    // Cold-start deep link arguments (e.g. `aitoolplus://`, `aitoolbox://`, `ccswitch://`).
    let launch_args = launch().args;
    let initial_args: Vec<String> = if launch_args.is_empty() {
        std::env::args().skip(1).collect()
    } else {
        launch_args
    };
    for arg in initial_args {
        if AppStore::is_supported_deep_link(&arg) {
            app.handle_deep_link(&arg);
            break;
        }
    }

    // Live URL-scheme deep link listener.
    app.spawn_app(async move {
        loop {
            let url = nsh_core::element::next_url_scheme_open().await;
            app.handle_deep_link(&url);
        }
    });

    // Single-instance second-launch listener (Windows/Linux).
    #[cfg(not(target_os = "macos"))]
    app.spawn_app(async move {
        loop {
            let inst = nsh_core::element::next_second_instance().await;
            for arg in &inst.args {
                if AppStore::is_supported_deep_link(arg) {
                    app.handle_deep_link(arg);
                }
            }
            app.show_main_window();
        }
    });

    // One-shot login-item state sync (reflects system Settings when enabled in OS).
    app.spawn_app(async move {
        let os_enabled = launch_at_login().await;
        if os_enabled {
            let cur = app.with_settings(|s| s.start_with_system);
            if !cur {
                app.update_settings(|s| s.start_with_system = true);
            }
        }
    });

    // External CLI runtime config file watcher (throttled when hidden, instant catch-up on reopen).
    let watch = crate::config_watch::start(app);

    // Zero-side-effect visibility transition hook: release only already-closed buffers and
    // ask the OS to reclaim idle working-set / heap pages after hiding to the tray.
    if os() == Os::MacOs && !app.window_open().get_untracked() {
        set_macos_dock_visible(false);
    }
    let prev_open = stored(true);
    effect(move || {
        let open = app.window_open().get();
        let was_open = prev_open.replace(open);
        if was_open == open {
            return;
        }
        if os() == Os::MacOs {
            set_macos_dock_visible(open);
        }
        if !open {
            app.release_tray_background_caches();
            app.spawn_app(async move {
                timer(Duration::from_millis(150)).await;
                if !app.window_open().get_untracked() {
                    let _ = blocking(trim_process_memory).await;
                }
                timer(Duration::from_secs(2)).await;
                if !app.window_open().get_untracked() {
                    let _ = blocking(trim_process_memory).await;
                }
            });
        } else {
            watch.check_now(app);
            app.catch_up_today_usage_if_due();
            if untracked(|| app.page()) == Page::Antigravity {
                app.catch_up_antigravity_if_due();
            }
            if app.is_auto_update_due_untracked() {
                app.spawn_app(async move {
                    let _ = app.check_updates_silent().await;
                });
            }
        }
    });

    // Silent auto-update loop:
    // - 5s initial delay so first paint stays instant
    // - bounded startup retries (60s, 300s) only on network/check failure
    // - 30m async OS timer wakeup (2 wakeups/hour, 0 CPU while sleeping)
    // - completely skipped while hidden in tray (catches up on reopen above)
    struct DesktopAutoUpdateHost {
        app: AppStore,
        startup_pending: bool,
    }
    impl aitoolplus_core::updater::AutoUpdateHost for DesktopAutoUpdateHost {
        async fn sleep(&mut self, duration: Duration) {
            timer(duration).await;
        }
        async fn run_check(&mut self) -> aitoolplus_core::updater::AutoUpdateStep {
            let step = if self.startup_pending {
                self.app.check_updates_silent_startup().await
            } else {
                self.app.check_updates_silent().await
            };
            if step != aitoolplus_core::updater::AutoUpdateStep::RetryableFailure {
                self.startup_pending = false;
            }
            step
        }
        async fn should_poll(&mut self, check_interval: chrono::Duration) -> Option<bool> {
            self.startup_pending = false;
            if !self.app.window_open().get_untracked() {
                return Some(false);
            }
            Some(self.app.is_auto_update_due_for_interval(check_interval))
        }
    }
    app.spawn_app(async move {
        let mut host = DesktopAutoUpdateHost {
            app,
            startup_pending: true,
        };
        aitoolplus_core::updater::drive_auto_update_loop(
            aitoolplus_core::updater::AutoUpdateSchedule::production(),
            &mut host,
        )
        .await;
    });

    // 10s Antigravity CLI-lock enforcement loop (silent zero-network keyring guard)
    let ag_store_cache: std::sync::Arc<
        std::sync::Mutex<Option<(StoreStamp, antigravity::AntigravityStore)>>,
    > = std::sync::Arc::new(std::sync::Mutex::new(None));
    spawn(async move {
        loop {
            timer(Duration::from_secs(10)).await;
            let (locked, locked_id) = app.with_settings(|s| {
                (
                    s.antigravity_lock_cli,
                    s.antigravity_locked_cli_account_id.clone(),
                )
            });
            if !locked {
                continue;
            }
            let Some(target_id) = locked_id.filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            let paths = app.paths();
            let cache = std::sync::Arc::clone(&ag_store_cache);
            let _ = blocking(move || {
                let st = {
                    let Ok(mut guard) = cache.lock() else {
                        return;
                    };
                    load_antigravity_store_cached(&paths.app_data, &mut guard)
                };
                let _ = antigravity::enforce_locked_cli_keyring(&paths.home, &st, &target_id);
            })
            .await;
        }
    });

    // 60s periodic maintenance loop:
    // - pauses Antigravity quota polling while hidden in tray (catches up on reopen/entry)
    // - trims idle working-set pages every 5m while hidden so background timers stay slim
    spawn(async move {
        let mut elapsed_mins: u32 = 0;
        let mut hidden_trim_mins: u32 = 0;
        loop {
            timer(Duration::from_secs(60)).await;
            if !app.window_open().get_untracked() {
                hidden_trim_mins = hidden_trim_mins.saturating_add(1);
                if hidden_trim_mins >= 5 {
                    hidden_trim_mins = 0;
                    let _ = blocking(trim_process_memory).await;
                }
                continue;
            }
            hidden_trim_mins = 0;
            elapsed_mins = elapsed_mins.saturating_add(1);
            let (auto_refresh, interval_mins) = app.with_settings(|s| {
                (
                    s.antigravity_auto_refresh,
                    s.antigravity_refresh_interval_minutes.max(1),
                )
            });
            if auto_refresh && elapsed_mins >= interval_mins {
                elapsed_mins = 0;
                if app.ag_loaded.get_untracked() && !app.ag_refreshing_all.get_untracked() {
                    app.refresh_all_antigravity();
                }
            }
        }
    });
}

type StoreStamp = (Option<std::time::SystemTime>, u64);

fn load_antigravity_store_cached(
    app_data: &std::path::Path,
    cache: &mut Option<(StoreStamp, antigravity::AntigravityStore)>,
) -> antigravity::AntigravityStore {
    let path = app_data.join("antigravity_accounts.json");
    let stamp = std::fs::metadata(&path)
        .ok()
        .map(|m| (m.modified().ok(), m.len()));
    if let (Some(cur_stamp), Some((cached_stamp, cached_store))) = (stamp, cache.as_ref())
        && cur_stamp == *cached_stamp
    {
        return cached_store.clone();
    }
    let store = antigravity::load_store(app_data);
    if let Some(cur_stamp) = stamp {
        *cache = Some((cur_stamp, store.clone()));
    } else {
        *cache = None;
    }
    store
}

pub type TrayKey = (
    aitoolplus_core::settings::Language,
    Vec<(ToolId, Vec<(String, String, bool)>)>,
);

/// Compute the effective tray state key `(language, enabled providers)`.
/// Use inside `computed(...)` so the tray `effect` only re-runs when the key
/// actually changes — `nsh_core::element::desktop::set_tray` registers a
/// cleanup on its owning effect that wipes all tray handlers when re-run, so
/// an early-return inside the effect would leave a dead tray icon!
pub fn compute_tray_key(app: AppStore) -> TrayKey {
    let snapshot = app.with_store(|store| {
        let mut groups = Vec::new();
        for tool in ToolId::ALL {
            let list = providers::list(&store.tool(tool).providers);
            let active_items: Vec<(String, String, bool)> = list
                .into_iter()
                .filter(|p| !p.is_disabled)
                .map(|p| (p.id, p.name, p.is_applied))
                .collect();
            if !active_items.is_empty() {
                groups.push((tool, active_items));
            }
        }
        groups
    });
    (app.language(), snapshot)
}

/// Unconditionally build and install the native system tray menu for `key`.
pub fn install_tray(app: AppStore, key: TrayKey) {
    if !os().is_desktop() {
        return;
    }
    let (_lang, snapshot) = key;

    let mut items = vec![
        MenuItem::new(app.raw("打开 AI ToolPlus", "Open AI ToolPlus").to_string()).on_select(
            move || {
                app.show_main_window();
            },
        ),
    ];

    if !snapshot.is_empty() {
        items.push(MenuItem::separator());
        for (tool, providers_list) in snapshot {
            let submenu_items: Vec<MenuItem> = providers_list
                .into_iter()
                .map(|(id, name, applied)| {
                    MenuItem::new(name)
                        .checked(applied)
                        .on_select(move || {
                            app.apply_provider(tool, &id);
                            app.show_main_window();
                        })
                })
                .collect();
            let label = app.tool_name(tool).to_string();
            items.push(MenuItem::submenu(label, submenu_items));
        }
    }

    items.push(MenuItem::separator());
    items.push(
        MenuItem::new(app.raw("退出 AI ToolPlus", "Quit AI ToolPlus").to_string()).on_select(
            move || {
                app.cleanup_and_quit();
            },
        ),
    );

    let tray_item = tray()
        .icon(crate::ui::icons::tray_icon())
        .tooltip("AI ToolPlus")
        .menu(items);
    #[cfg(target_os = "macos")]
    {
        set_tray(tray_item);
    }
    #[cfg(not(target_os = "macos"))]
    {
        set_tray(tray_item.on_click(move |_| {
            app.show_main_window();
        }));
    }
}

/// Install or refresh the native desktop application menu with standard HIG shortcuts.
pub fn sync_app_menu(app: AppStore) {
    if !os().is_desktop() {
        return;
    }
    let _lang = app.language();

    let mut app_items = vec![
        MenuItem::new(app.raw("设置…", "Settings…").to_string())
            .shortcut("mod+,")
            .on_select(move || {
                app.navigate(Page::Settings);
                app.show_main_window();
            }),
        MenuItem::separator(),
        MenuItem::role(MenuRole::Hide),
    ];
    if os() == Os::MacOs {
        app_items.push(MenuItem::role(MenuRole::HideOthers));
        app_items.push(MenuItem::role(MenuRole::ShowAll));
    }
    app_items.push(MenuItem::separator());
    app_items.push(
        MenuItem::new(app.raw("退出 AI ToolPlus", "Quit AI ToolPlus").to_string())
            .shortcut("mod+q")
            .on_select(move || app.cleanup_and_quit()),
    );

    let edit_items = vec![
        MenuItem::role(MenuRole::Undo),
        MenuItem::role(MenuRole::Redo),
        MenuItem::separator(),
        MenuItem::role(MenuRole::Cut),
        MenuItem::role(MenuRole::Copy),
        MenuItem::role(MenuRole::Paste),
        MenuItem::role(MenuRole::SelectAll),
    ];

    let view_items = vec![
        MenuItem::new(app.raw("切换侧边栏", "Toggle Sidebar").to_string())
            .shortcut("mod+b")
            .on_select(move || app.toggle_sidebar()),
        MenuItem::new(app.raw("刷新当前页", "Refresh").to_string())
            .shortcut("mod+r")
            .on_select(move || app.refresh_current_page()),
        MenuItem::separator(),
        MenuItem::role(MenuRole::ToggleFullScreen),
    ];

    let window_items = vec![
        MenuItem::role(MenuRole::Minimize),
        MenuItem::role(MenuRole::Zoom),
        MenuItem::separator(),
        MenuItem::role(MenuRole::Close),
    ];

    set_application_menu(vec![
        MenuItem::submenu("AI ToolPlus", app_items),
        MenuItem::submenu(app.raw("编辑", "Edit").to_string(), edit_items),
        MenuItem::submenu(app.raw("视图", "View").to_string(), view_items),
        MenuItem::submenu(app.raw("窗口", "Window").to_string(), window_items),
    ]);
}

/// Hint the OS allocator / virtual memory manager to reclaim unused idle pages
/// after hiding to the system tray. Zero extra crate dependencies and zero state loss.
pub fn trim_process_memory() {
    let _ = aitoolplus_core::usage::release_sqlite_memory();
    #[cfg(target_os = "windows")]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
            fn SetProcessWorkingSetSize(
                h_process: *mut core::ffi::c_void,
                dw_minimum_working_set_size: usize,
                dw_maximum_working_set_size: usize,
            ) -> i32;
        }
        // SAFETY: passing the current-process pseudo-handle with (usize::MAX, usize::MAX)
        // asks Windows to empty the process working set without altering hard quotas.
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut core::ffi::c_void, goal: usize) -> usize;
        }
        // SAFETY: passing NULL relieves idle pages across all registered malloc zones.
        unsafe {
            let _ = malloc_zone_pressure_relief(core::ptr::null_mut(), 0);
        }
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> core::ffi::c_int;
        }
        // SAFETY: releases free top-of-heap memory back to the kernel.
        unsafe {
            let _ = malloc_trim(0);
        }
    }
}

/// Reclaim already-freed allocator heap pages without evicting active foreground
/// working-set pages (safe to call on page navigation with zero page-fault stutter).
pub fn release_unused_heap_pages() {
    let _ = aitoolplus_core::usage::release_sqlite_memory();
    #[cfg(target_os = "windows")]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetProcessHeap() -> *mut core::ffi::c_void;
            fn HeapCompact(h_heap: *mut core::ffi::c_void, dw_flags: u32) -> usize;
        }
        // SAFETY: compacts only free blocks in the default process heap without
        // paging out active memory or altering heap metadata.
        unsafe {
            let heap = GetProcessHeap();
            if !heap.is_null() {
                let _ = HeapCompact(heap, 0);
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut core::ffi::c_void, goal: usize) -> usize;
        }
        // SAFETY: relieves only idle pages across registered malloc zones.
        unsafe {
            let _ = malloc_zone_pressure_relief(core::ptr::null_mut(), 0);
        }
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> core::ffi::c_int;
        }
        // SAFETY: releases free top-of-heap memory back to the kernel.
        unsafe {
            let _ = malloc_trim(0);
        }
    }
}

/// Toggle macOS Dock icon / running dot visibility when hiding to or reopening
/// from the menu bar status item. No-op off macOS or under `Prohibited` policy.
pub fn set_macos_dock_visible(visible: bool) -> bool {
    #[cfg(target_os = "macos")]
    {
        fn apply(mtm: objc2::MainThreadMarker, visible: bool) -> bool {
            use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

            let app = NSApplication::sharedApplication(mtm);
            let current = app.activationPolicy();
            if current == NSApplicationActivationPolicy::Prohibited {
                return false;
            }
            let target = if visible {
                NSApplicationActivationPolicy::Regular
            } else {
                NSApplicationActivationPolicy::Accessory
            };
            let ok = if current != target {
                app.setActivationPolicy(target)
            } else {
                true
            };
            if visible {
                #[allow(deprecated)]
                app.activateIgnoringOtherApps(true);
            }
            ok
        }

        if let Some(mtm) = objc2::MainThreadMarker::new() {
            return apply(mtm, visible);
        }
        dispatch2::DispatchQueue::main().exec_async(move || {
            if let Some(mtm) = objc2::MainThreadMarker::new() {
                let _ = apply(mtm, visible);
            }
        });
        return true;
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = visible;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_process_memory_is_safe() {
        trim_process_memory();
    }

    #[test]
    fn release_unused_heap_pages_is_safe() {
        release_unused_heap_pages();
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn set_macos_dock_visible_returns_false_off_macos() {
        assert!(!set_macos_dock_visible(false));
        assert!(!set_macos_dock_visible(true));
    }

    #[test]
    fn antigravity_store_cache_reuses_unchanged_and_reloads_on_change() {
        let dir = std::env::temp_dir().join(format!(
            "aitoolplus-ag-cache-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut store = antigravity::AntigravityStore::default();
        store.accounts.push(antigravity::AntigravityAccount::new(
            "acc-1".into(),
            "first@example.com".into(),
            "at-1".into(),
            "rt-1".into(),
            1_800_000_000,
        ));
        antigravity::save_store(&dir, &store).unwrap();

        let mut cache = None;
        let loaded_1 = load_antigravity_store_cached(&dir, &mut cache);
        assert_eq!(loaded_1.accounts.len(), 1);
        assert_eq!(loaded_1.accounts[0].email, "first@example.com");

        // Mutate the cached copy in memory to prove the next call hits the cache when unchanged.
        if let Some((_, cached)) = cache.as_mut() {
            cached.accounts[0].email = "cached@example.com".into();
        }
        let loaded_2 = load_antigravity_store_cached(&dir, &mut cache);
        assert_eq!(loaded_2.accounts[0].email, "cached@example.com");

        // Now modify the file on disk (different content length + bumped mtime) -> reloads from disk.
        store.accounts.push(antigravity::AntigravityAccount::new(
            "acc-2".into(),
            "second@example.com".into(),
            "at-2".into(),
            "rt-2".into(),
            1_800_000_000,
        ));
        antigravity::save_store(&dir, &store).unwrap();
        let path = dir.join("antigravity_accounts.json");
        let newer = std::time::SystemTime::now() + std::time::Duration::from_secs(2);
        let _ = std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(newer);

        let loaded_3 = load_antigravity_store_cached(&dir, &mut cache);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(loaded_3.accounts.len(), 2);
        assert_eq!(loaded_3.accounts[0].email, "first@example.com");
        assert_eq!(loaded_3.accounts[1].email, "second@example.com");
    }
}
