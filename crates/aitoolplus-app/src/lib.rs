//! AI ToolPlus pure-Rust desktop UI.
//! `nsh.json` `"root"` names [`App`].

rust_i18n::i18n!("locales", fallback = "en");

pub mod agent_api;
mod config_watch;
pub mod desktop;
mod i18n;
pub mod nsh_update;
mod pages;
mod shell;
pub mod store;
mod store_ops;
pub mod ui;

use nsh_base::theme;
use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;

use crate::store::{AppStore, mode_to_appearance};

#[native_module("aitoolplus/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// Root component: installs theme tokens, loads isolated/system store, wires
/// native tray lifecycle, and hosts the main desktop window.
#[component]
pub fn App() -> impl IntoElement {
    ui::apply_app_theme();
    let app = AppStore::load();
    let initial_mode = app.with_settings(|s| s.theme_mode);
    set_color_scheme(mode_to_appearance(initial_mode));
    provide_context(app);

    let tray_key = nsh_core::element::computed(move || desktop::compute_tray_key(app));
    effect(move || {
        let key = tray_key.get();
        desktop::install_tray(app, key);
    });
    effect(move || {
        desktop::sync_app_menu(app);
    });
    desktop::start_background_loops(app);
    // Start gateway and usage background worker once on App mount so they run
    // even with `start_minimized = true` and don't re-run on tray reopen.
    app.init_gateway_on_startup();
    app.init_agent_api_on_startup();
    app.ensure_usage_background_worker();
    cleanup(|| {
        let _ = crate::agent_api::stop_server();
    });

    let mut tb = nsh_core::desktop::TitleBarOptions::default();
    tb.style = nsh_core::desktop::TitleBarStyle::Hidden;
    tb.height = Some(px(48.0));
    tb.controls = nsh_core::desktop::TitleBarControls::System;
    let mut attrs = nsh_core::desktop::WindowAttributes::default();
    attrs.title_bar = Some(tb);
    attrs.close_on_press = Some(false);
    attrs.min_size = Some(Some(Size::new(px(900.0), px(600.0))));
    #[cfg(target_os = "macos")]
    {
        attrs.backdrop = Some(nsh_core::desktop::Backdrop::Sidebar);
    }

    app_window()
        .id("main")
        .open(app.window_open())
        .on_open_change(move |ev: &nsh_core::element::desktop::OpenChange| app.set_window_open(ev.open))
        .title("AI ToolPlus")
        .default_size(Size::new(px(1180.0), px(760.0)))
        .restore_bounds(true)
        .attributes(attrs)
        .on_close_press(move |_| app.handle_window_close_press())
        .content(move || {
            let wr = nsh_core::element::desktop::current_window();
            app.set_main_window_ref(Some(wr));
            cleanup(move || app.set_main_window_ref(None));
            view()
                .flex_1()
                .bg(move || theme().background)
                .text_color(move || theme().foreground)
                .child(shell::shell(app))
        })
}
