//! Runs AI ToolPlus directly on the platform's native NSH backend (`cargo run`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
const APP_ID: &str = "com.unifan.aitoolplus";

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
const URL_SCHEMES: &[&str] = &["aitoolplus", "aitoolbox", "ccswitch"];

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
    nsh_core::restart::remember_program();
    let root = Root::of::<aitoolplus_app::App>()
        .tokens(aitoolplus_app::ui::theme::app_tokens())
        .app_id(APP_ID)
        .url_schemes(URL_SCHEMES.iter().copied());
    run_app(
        AppSource::Rust(root),
        AppOptions {
            title: "AI ToolPlus".to_owned(),
            app_id: APP_ID.to_owned(),
            size: (1180, 760),
            appearance: Appearance::System,
            limits: Limits::standalone(),
            single_instance: true,
            login_item: true,
            schemes: URL_SCHEMES.iter().map(|s| (*s).to_owned()).collect(),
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
    let bytes = include_bytes!("../../../assets/aitoolplus_icon.png");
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
    nsh_core::restart::remember_program();
    let root = Root::of::<aitoolplus_app::App>()
        .tokens(aitoolplus_app::ui::theme::app_tokens())
        .app_id(APP_ID)
        .url_schemes(URL_SCHEMES.iter().copied());
    run_app(
        AppSource::Rust(root),
        AppOptions {
            title: "AI ToolPlus".to_owned(),
            app_id: APP_ID.to_owned(),
            icon: macos_dev_icon_path(),
            size: (1180, 760),
            appearance: Appearance::System,
            limits: Limits::standalone(),
            keep_alive_on_close: true,
            login_item: true,
            ..Default::default()
        },
    )
}

#[cfg(target_os = "linux")]
fn main() -> impl std::process::Termination {
    use nsh_core::platform::Appearance;
    use nsh_platform_linux::{AppOptions, AppSource, Limits, Root, run_app};

    init_tracing();
    nsh_core::restart::remember_program();
    let root = Root::of::<aitoolplus_app::App>()
        .tokens(aitoolplus_app::ui::theme::app_tokens())
        .app_id(APP_ID)
        .url_schemes(URL_SCHEMES.iter().copied());
    run_app(
        AppSource::Rust(root),
        AppOptions {
            title: "AI ToolPlus".to_owned(),
            app_id: APP_ID.to_owned(),
            size: (1180, 760),
            appearance: Appearance::System,
            limits: Limits::standalone(),
            single_instance: true,
            login_item: true,
            schemes: URL_SCHEMES.iter().map(|s| (*s).to_owned()).collect(),
            ..Default::default()
        },
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
compile_error!("AI ToolPlus NSH desktop targets macOS, Windows, and Linux.");
