//! Runs AI ToolPlus directly on the platform's native NSH backend (`cargo run`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn main() -> impl std::process::Termination {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init()
        .ok();
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<aitoolplus_nsh::App>()),
        platform::AppOptions {
            title: "AI ToolPlus".to_owned(),
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            app_id: "com.aitoolplus.app".to_owned(),
            size: (1180, 760),
            ..Default::default()
        },
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("AI ToolPlus NSH desktop targets macOS, Windows, and Linux.");
