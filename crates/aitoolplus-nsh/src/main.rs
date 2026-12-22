//! Runs AI ToolPlus directly on the platform's native NSH backend (`cargo run`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn init_tracing() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init()
        .ok();
}

#[cfg(target_os = "windows")]
fn main() -> impl std::process::Termination {
    use nsh_core::platform::Appearance;
    use nsh_platform_windows::{AppOptions, AppSource, Limits, Root, run_app};

    init_tracing();
    run_app(
        AppSource::Rust(Root::of::<aitoolplus_nsh::App>()),
        AppOptions {
            title: "AI ToolPlus".to_owned(),
            app_id: "com.aitoolplus.app".to_owned(),
            size: (1180, 760),
            appearance: Appearance::System,
            limits: Limits::standalone(),
            single_instance: true,
            ..Default::default()
        },
    )
}

#[cfg(target_os = "macos")]
fn macos_dev_icon_path() -> Option<std::path::PathBuf> {
    // Packaged .app bundles supply their native AppIcon.icns via Info.plist.
    if std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned))
        .is_some_and(|s| s.contains(".app/Contents/MacOS/"))
    {
        return None;
    }
    let bytes = include_bytes!("../assets/icon.png");
    let path = std::env::temp_dir().join("aitoolplus-app-icon.png");
    let already_current = std::fs::metadata(&path)
        .map(|m| m.len() == bytes.len() as u64)
        .unwrap_or(false);
    if !already_current && std::fs::write(&path, bytes).is_err() {
        return None;
    }
    Some(path)
}

#[cfg(target_os = "macos")]
fn main() -> impl std::process::Termination {
    use nsh_core::platform::Appearance;
    use nsh_platform_macos::{AppOptions, AppSource, Limits, Root, run_app};

    init_tracing();
    run_app(
        AppSource::Rust(Root::of::<aitoolplus_nsh::App>()),
        AppOptions {
            title: "AI ToolPlus".to_owned(),
            app_id: "com.aitoolplus.app".to_owned(),
            icon: macos_dev_icon_path(),
            size: (1180, 760),
            appearance: Appearance::System,
            limits: Limits::standalone(),
            keep_alive_on_close: true,
            ..Default::default()
        },
    )
}

#[cfg(target_os = "linux")]
fn main() -> impl std::process::Termination {
    use nsh_core::platform::Appearance;
    use nsh_platform_linux::{AppOptions, AppSource, Limits, Root, run_app};

    init_tracing();
    run_app(
        AppSource::Rust(Root::of::<aitoolplus_nsh::App>()),
        AppOptions {
            title: "AI ToolPlus".to_owned(),
            app_id: "com.aitoolplus.app".to_owned(),
            size: (1180, 760),
            appearance: Appearance::System,
            limits: Limits::standalone(),
            single_instance: true,
            ..Default::default()
        },
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("AI ToolPlus NSH desktop targets macOS, Windows, and Linux.");
