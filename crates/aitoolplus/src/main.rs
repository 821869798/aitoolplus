//! AI ToolPlus — a Rust + GPUI desktop workbench to manage coding-assistant
//! CLI configurations (providers, prompts, MCP, skills, sessions), mirroring
//! the feature set of coulsontl/ai-toolbox.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod app;
mod autostart;
mod config_watch;
mod icon;
mod log;
mod single_instance;
mod tray;

use aitoolplus_core::paths::Paths;

fn main() {
    let paths = Paths::system();
    let _ = std::fs::create_dir_all(&paths.app_data);
    log::init(&paths.app_data.join("aitoolplus.log"));

    std::panic::set_hook(Box::new(|info| {
        tracing::error!("PANIC: {info}");
        eprintln!("PANIC: {info}");
    }));

    let incoming = std::env::args()
        .skip(1)
        .find(|argument| {
            argument.starts_with("aitoolplus://")
                || argument.starts_with("aitoolbox://")
                || argument.starts_with("ccswitch://")
        });

    // Single instance: second launches forward their URL/activation payload.
    let mut instance = match single_instance::acquire() {
        Some(instance) => instance,
        None => {
            #[cfg(windows)]
            unsafe {
                use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
                let _ = AllowSetForegroundWindow(ASFW_ANY);
            }
            let message = incoming.as_deref().unwrap_or("activate");
            if let Err(error) = single_instance::forward_to_existing(message) {
                tracing::warn!("failed to forward to running instance: {error}");
            }
            return;
        }
    };
    let message_receiver = instance.take_receiver();
    if let Err(error) = single_instance::register_protocol() {
        tracing::debug!("deep-link protocol registration failed: {error}");
    }

    let mut application = app::App::load().expect("failed to load app state");
    let config_events = config_watch::spawn(&application.paths);
    if let Some(url) = incoming {
        match aitoolplus_core::deeplink::import_into_store(
            &url,
            application
                .store
                .as_mut()
                .expect("store")
                .store_mut(),
        ) {
            Ok((tool, name)) => {
                let _ = application.store.as_ref().expect("store").save();
                application.settings.last_page = tool.key().to_string();
                let _ = application
                    .settings
                    .save(&application.paths.settings_file());
                tracing::info!(
                    url = %aitoolplus_core::deeplink::redact(&url),
                    provider = %name,
                    "cold-start deep-link import completed"
                );
            }
            Err(error) => tracing::warn!(
                url = %aitoolplus_core::deeplink::redact(&url),
                "deep-link import failed: {error}"
            ),
        }
    }

    tracing::info!("starting aitoolplus (data at {})", paths.app_data.display());

    let gpui_app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    gpui_app.on_reopen(|cx| {
        if let Some(existing) = cx
            .windows()
            .into_iter()
            .find_map(|window| window.downcast::<gpui_kit::component::Root>())
        {
            let _ = existing.update(cx, |_, window, cx| {
                app::restore_window_from_tray(window);
                cx.activate(true);
            });
        }
    });

    gpui_app.run(move |cx| {
        aitoolplus_ui::init_i18n();
        gpui_kit::init(cx);

        // Keep running with no windows: GPUI must not quit when the
        // last window closes; the tray reopens it.
        cx.set_quit_mode(gpui_kit::QuitMode::Explicit);

        let paths_for_quit = application.paths.clone();
        cx.on_app_quit(move |_| {
            app::cleanup_on_app_exit(&paths_for_quit);
            async {}
        })
        .detach();

        let initial_groups = tray::snapshot_from_store(
            application.store.as_ref().expect("store").store(),
        );
        let tray_updater = tray::init_tray(initial_groups, application.paths.clone(), cx);

        let open_task = app::open_main_window(&mut application, tray_updater.clone(), cx);
        cx.spawn(async move |cx| {
            if let Err(e) = open_task.await {
                tracing::error!("failed to open main window: {e}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();

        single_instance::pump_messages(message_receiver, tray_updater, cx);
        config_watch::pump(config_events, cx);
    });

    drop(instance);
}
