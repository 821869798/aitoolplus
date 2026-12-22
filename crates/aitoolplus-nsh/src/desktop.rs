//! Native system tray wiring through NSH's built-in desktop tray API.

use std::time::Duration;

use aitoolplus_core::ToolId;
use aitoolplus_core::antigravity;
use aitoolplus_core::providers;
use nsh_core::element::desktop::{MenuItem, set_tray, tray};
use nsh_core::prelude::*;

use crate::store::AppStore;

/// Start decoupled background timers (10s CLI-lock check, 60s auto-refresh/auto-backup).
/// No-op on headless/non-desktop targets so automated tests exit immediately.
pub fn start_background_loops(app: AppStore) {
    if !os().is_desktop() {
        return;
    }

    // 10s Antigravity CLI-lock enforcement loop (silent zero-network keyring guard)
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
            let _ = blocking(move || {
                let st = antigravity::load_store(&paths.app_data);
                let _ = antigravity::enforce_locked_cli_keyring(&paths.home, &st, &target_id);
            })
            .await;
        }
    });

    // 60s periodic maintenance loop (Antigravity auto-refresh tick)
    spawn(async move {
        let mut elapsed_mins: u32 = 0;
        loop {
            timer(Duration::from_secs(60)).await;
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

/// Rebuild and install the native system tray menu from current store state.
pub fn sync_tray(app: AppStore) {
    if !os().is_desktop() {
        return;
    }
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

    let mut items = vec![
        MenuItem::new(app.raw("打开 AI ToolPlus", "Open AI ToolPlus").to_string()).on_select(
            move || {
                app.set_window_open(true);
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
                            app.set_window_open(true);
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

    set_tray(
        tray()
            .tooltip("AI ToolPlus")
            .menu(items)
            .on_click(move |_| {
                app.set_window_open(true);
            }),
    );
}
