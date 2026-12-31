//! Vector SVG icons (Apple SF Symbols-inspired UI icons + official brand logos).
//! Rendered through NSH's native `svg(ImageSrc::svg_markup(...))` element.

use aitoolplus_core::ToolId;
use nsh_core::element::{AdaptiveColor, ImageSrc};
use nsh_core::prelude::*;

static APP_ICON_DATA_URI: std::sync::LazyLock<SharedString> = std::sync::LazyLock::new(|| {
    use base64::Engine as _;
    let encoded =
        base64::engine::general_purpose::STANDARD.encode(include_bytes!("../../../../assets/aitoolplus_icon.png"));
    SharedString::from(format!("data:image/png;base64,{encoded}"))
});

/// Monochrome `#000000` vector SVG for macOS menu bar template tray icon.
/// NSH enables `NSImage.setTemplate(true)` only for vector SVG sources.
pub const MACOS_TRAY_ICON_SVG: &str = include_str!("../../../../assets/tray_macos.svg");

pub fn app_icon() -> ImageSrc {
    ImageSrc::from(APP_ICON_DATA_URI.clone())
}

pub fn macos_tray_icon() -> ImageSrc {
    ImageSrc::svg_markup(MACOS_TRAY_ICON_SVG)
}

pub fn tray_icon() -> ImageSrc {
    #[cfg(target_os = "macos")]
    {
        macos_tray_icon()
    }
    #[cfg(not(target_os = "macos"))]
    {
        app_icon()
    }
}

pub fn icon(
    markup: &'static str,
    size_px: f32,
    tint: impl Fn() -> AdaptiveColor + 'static,
) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .size(px(size_px))
        .text_color(tint)
        .flex_shrink_0()
}

pub fn icon_static(markup: &'static str, size_px: f32, tint: AdaptiveColor) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .size(px(size_px))
        .text_color(tint)
        .flex_shrink_0()
}

pub fn spinner(
    size_px: f32,
    tint: impl Fn() -> AdaptiveColor + 'static,
) -> impl IntoElement {
    svg(ImageSrc::svg_markup(SPINNER_SVG))
        .size(px(size_px))
        .text_color(tint)
        .flex_shrink_0()
        .animation(KeyframeAnimation::new(Keyframes::Spin).duration(750.0))
}

// ---------------------------------------------------------------------------
// Apple SF Symbols-style UI Action & Navigation Icons (optical weight 1.95)
// ---------------------------------------------------------------------------

pub const PENCIL_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M11.5 4.5H6.5A2 2 0 0 0 4.5 6.5v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-5"/><path d="M18.6 3.5l1.9 1.9-7.9 7.9-3 .9.9-3Z" stroke-width="1.85"/></svg>"#;
pub const BAR_CHART_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="13" width="4" height="7.5" rx="1.4"/><rect x="10" y="9" width="4" height="11.5" rx="1.4"/><rect x="16" y="3.5" width="4" height="17" rx="1.4"/></svg>"#;
pub const LAYOUT_GRID_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect width="7" height="7" x="3.5" y="3.5" rx="2.2"/><rect width="7" height="7" x="13.5" y="3.5" rx="2.2"/><rect width="7" height="7" x="13.5" y="13.5" rx="2.2"/><rect width="7" height="7" x="3.5" y="13.5" rx="2.2"/></svg>"#;
pub const TERMINAL_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3.5" width="18" height="17" rx="4.2"/><path d="M7.5 9.2l3 2.8-3 2.8"/><path d="M12.2 14.8h4.5"/></svg>"#;
pub const TRASH_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M3.8 6.6h16.4"/><path d="M9.2 6.6V4.8a1.4 1.4 0 0 1 1.4-1.4h2.8a1.4 1.4 0 0 1 1.4 1.4v1.8"/><path d="M5.4 6.6l1.1 12.2a2 2 0 0 0 2 1.8h7a2 2 0 0 0 2-1.8l1.1-12.2"/><path d="M10.3 10.6v5.9M13.7 10.6v5.9" stroke-width="1.55"/></svg>"#;
pub const SERVER_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect width="18.4" height="7.4" x="2.8" y="3.2" rx="2.6"/><rect width="18.4" height="7.4" x="2.8" y="13.4" rx="2.6"/><circle cx="7" cy="6.9" r="1.05" fill="currentColor" stroke="none"/><circle cx="7" cy="17.1" r="1.05" fill="currentColor" stroke="none"/><path d="M11 6.9h6.2M11 17.1h6.2" stroke-width="1.6"/></svg>"#;
pub const CHEVRON_DOWN_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M6.5 9.2L12 14.8l5.5-5.6"/></svg>"#;
pub const CHEVRON_RIGHT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M9.2 6.5L14.8 12l-5.6 5.5"/></svg>"#;
pub const CHEVRON_LEFT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M14.8 6.5L9.2 12l5.6 5.5"/></svg>"#;
pub const COLUMNS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="3"/><path d="M9 4v16M15 4v16"/></svg>"#;
pub const FILTER_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 6h17M6.5 12h11M10 18h4"/></svg>"#;
pub const ARROW_UP_DOWN_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M8.5 5.5L5.5 8.5M8.5 5.5l3 3M8.5 5.5v13"/><path d="M15.5 18.5l-3-3M15.5 18.5l3-3M15.5 18.5v-13"/></svg>"#;
pub const EYE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M2.6 12s3.3-6.6 9.4-6.6S21.4 12 21.4 12s-3.3 6.6-9.4 6.6S2.6 12 2.6 12Z"/><circle cx="12" cy="12" r="2.9"/></svg>"#;
pub const EYE_OFF_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/><path d="M10.4 5.6A9.8 9.8 0 0 1 12 5.4c6.1 0 9.4 6.6 9.4 6.6a15.2 15.2 0 0 1-2.2 3.1"/><path d="M6.8 6.8A15.4 15.4 0 0 0 2.6 12s3.3 6.6 9.4 6.6c1.9 0 3.6-.6 5-1.5"/><path d="M4 4l16 16"/></svg>"#;
pub const EXTERNAL_LINK_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 4h5.5v5.5M11.5 12.5L19.8 4.2"/><path d="M19 13.5v4a2.5 2.5 0 0 1-2.5 2.5h-10A2.5 2.5 0 0 1 4 17.5v-10A2.5 2.5 0 0 1 6.5 5h4"/></svg>"#;
pub const CHECK_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"><path d="M5.2 12.6l4.4 4.5L18.8 7.2"/></svg>"#;
pub const PLUS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4.8v14.4M4.8 12h14.4"/></svg>"#;
pub const REFRESH_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M19.05 10.71 A7.3 7.3 0 1 1 14.50 5.74"/><path d="M12.42 2.09 L14.50 5.74 L10.56 7.20"/></svg>"#;
pub const SIDEBAR_LEFT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="3"/><path d="M9.5 4v16"/><path d="M6.2 8.5h1M6.2 12h1" stroke-width="1.8"/></svg>"#;
pub const SPINNER_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>"#;
pub const GAUGE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M4.2 17.6a9 9 0 1 1 15.6 0"/><path d="M12 14.5l4.2-4.3"/><circle cx="12" cy="14.5" r="1.7" fill="currentColor" stroke="none"/></svg>"#;
pub const SLIDERS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M3.8 5.5h3.25M10.95 5.5h9.25"/><circle cx="9" cy="5.5" r="1.95"/><path d="M3.8 12h9.45M17.15 12h3.05"/><circle cx="15.2" cy="12" r="1.95"/><path d="M3.8 18.5h4.75M12.45 18.5h7.75"/><circle cx="10.5" cy="18.5" r="1.95"/></svg>"#;
pub const MOON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M13.2 3.3a8.8 8.8 0 1 0 7.5 13.4A6.9 6.9 0 0 1 13.2 3.3Z"/></svg>"#;
pub const SUN_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4.1"/><path d="M12 2.8v2.1M12 19.1v2.1M2.8 12h2.1M19.1 12h2.1M5.5 5.5l1.5 1.5M17 17l1.5 1.5M5.5 18.5L7 17M17 7l1.5-1.5"/></svg>"#;
pub const GLOBE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.8"/><path d="M12 3.2c2.8 2.4 4.2 5.4 4.2 8.8s-1.4 6.4-4.2 8.8" stroke-width="1.55"/><path d="M12 3.2c-2.8 2.4-4.2 5.4-4.2 8.8s1.4 6.4 4.2 8.8" stroke-width="1.55"/><path d="M3.4 12h17.2" stroke-width="1.55"/><path d="M5.2 7.8h13.6" stroke-width="1.4"/><path d="M5.2 16.2h13.6" stroke-width="1.4"/></svg>"#;
pub const SETTINGS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M10.1 5.37 L10.39 2.84 Q12.0 2.15 13.61 2.84 L13.9 5.37 Q15.38 6.15 16.79 7.04 L19.12 6.02 Q20.53 7.08 20.74 8.82 L18.7 10.33 Q18.75 12.0 18.7 13.67 L20.74 15.18 Q20.53 16.93 19.12 17.98 L16.79 16.96 Q15.38 17.85 13.9 18.63 L13.61 21.16 Q12.0 21.85 10.39 21.16 L10.1 18.63 Q8.63 17.85 7.21 16.96 L4.88 17.98 Q3.47 16.93 3.26 15.18 L5.3 13.67 Q5.25 12.0 5.3 10.33 L3.26 8.82 Q3.47 7.07 4.88 6.02 L7.21 7.04 Q8.62 6.15 10.1 5.37 Z"/><circle cx="12" cy="12" r="3.1"/></svg>"#;
pub const MCP_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M15.688 2.343a2.588 2.588 0 00-3.61 0l-9.626 9.44a.863.863 0 01-1.203 0 .823.823 0 010-1.18l9.626-9.44a4.313 4.313 0 016.016 0 4.116 4.116 0 011.204 3.54 4.3 4.3 0 013.609 1.18l.05.05a4.115 4.115 0 010 5.9l-8.706 8.537a.274.274 0 000 .393l1.788 1.754a.823.823 0 010 1.18.863.863 0 01-1.203 0l-1.788-1.753a1.92 1.92 0 010-2.754l8.706-8.538a2.47 2.47 0 000-3.54l-.05-.049a2.588 2.588 0 00-3.607-.003l-7.172 7.034-.002.002-.098.097a.863.863 0 01-1.204 0 .823.823 0 010-1.18l7.273-7.133a2.47 2.47 0 00-.003-3.537z"/><path d="M14.485 4.703a.823.823 0 000-1.18.863.863 0 00-1.204 0l-7.119 6.982a4.115 4.115 0 000 5.9 4.314 4.314 0 006.016 0l7.12-6.982a.823.823 0 000-1.18.863.863 0 00-1.204 0l-7.119 6.982a2.588 2.588 0 01-3.61 0 2.47 2.47 0 010-3.54l7.12-6.982z"/></svg>"#;
pub const SPARKLES_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M11.6 3.5l1.6 4.7a2.1 2.1 0 0 0 1.3 1.3l4.7 1.6-4.7 1.6a2.1 2.1 0 0 0-1.3 1.3l-1.6 4.7-1.6-4.7a2.1 2.1 0 0 0-1.3-1.3L4 11.1l4.7-1.6A2.1 2.1 0 0 0 10 8.2Z"/><path d="M19 3.6v3.2M17.4 5.2h3.2" stroke-width="1.65"/><path d="M5.2 17v2.8M3.8 18.4h2.8" stroke-width="1.65"/></svg>"#;
pub const BOT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4.2v3.3"/><circle cx="12" cy="3.6" r="1.15" fill="currentColor" stroke="none"/><rect width="15.2" height="11.6" x="4.4" y="7.5" rx="3.4"/><circle cx="9.2" cy="13.3" r="1.25" fill="currentColor" stroke="none"/><circle cx="14.8" cy="13.3" r="1.25" fill="currentColor" stroke="none"/><path d="M2.2 13.3h2.2M19.6 13.3h2.2" stroke-width="1.75"/></svg>"#;
pub const FILE_TEXT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 2.8H7.2A2.4 2.4 0 0 0 4.8 5.2v13.6a2.4 2.4 0 0 0 2.4 2.4h9.6a2.4 2.4 0 0 0 2.4-2.4V7.5Z"/><path d="M14.5 2.8v3.5a1.2 1.2 0 0 0 1.2 1.2h3.5"/><path d="M8.8 12.2h6.4M8.8 16h4.2" stroke-width="1.7"/></svg>"#;
pub const ALERT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M10.4 4.4L3.2 17.2a1.85 1.85 0 0 0 1.6 2.8h14.4a1.85 1.85 0 0 0 1.6-2.8L13.6 4.4a1.85 1.85 0 0 0-3.2 0Z"/><path d="M12 9.4v4.1"/><circle cx="12" cy="16.4" r="1.05" fill="currentColor" stroke="none"/></svg>"#;
pub const X_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M6.2 6.2l11.6 11.6M17.8 6.2L6.2 17.8"/></svg>"#;
pub const FOLDER_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 6.8A2.3 2.3 0 0 1 5.8 4.5h3.9a2 2 0 0 1 1.5.7l1.2 1.4a1.5 1.5 0 0 0 1.1.5h4.7a2.3 2.3 0 0 1 2.3 2.3v8.2a2.3 2.3 0 0 1-2.3 2.3H5.8a2.3 2.3 0 0 1-2.3-2.3Z"/></svg>"#;
pub const COPY_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect x="8.8" y="8.2" width="11" height="12.6" rx="2.5"/><path d="M6.2 15.8h-.5a2.3 2.3 0 0 1-2.3-2.3V5.6a2.3 2.3 0 0 1 2.3-2.3h6.8a2.3 2.3 0 0 1 2.3 2.3v.5"/></svg>"#;
pub const SEARCH_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><circle cx="10.6" cy="10.6" r="6.6"/><path d="M15.4 15.4L20 20"/></svg>"#;
pub const POWER_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3.4v8.2"/><path d="M17.8 6.8a8.2 8.2 0 1 1-11.6 0"/></svg>"#;
pub const BAN_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.8"/><path d="M5.8 5.8l12.4 12.4"/></svg>"#;
pub const GITHUB_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path fill-rule="evenodd" clip-rule="evenodd" d="M12 2C6.477 2 2 6.484 2 12.017c0 4.425 2.865 8.18 6.839 9.504.5.092.682-.217.682-.483 0-.237-.008-.868-.013-1.703-2.782.605-3.369-1.343-3.369-1.343-.454-1.158-1.11-1.466-1.11-1.466-.908-.62.069-.608.069-.608 1.003.07 1.53 1.032 1.53 1.032.892 1.53 2.341 1.088 2.91.832.092-.647.35-1.088.636-1.338-2.22-.253-4.555-1.113-4.555-4.951 0-1.093.39-1.988 1.029-2.688-.103-.253-.446-1.272.098-2.65 0 0 .84-.27 2.75 1.026A9.564 9.564 0 0112 6.844c.85.004 1.705.115 2.504.337 1.909-1.296 2.747-1.027 2.747-1.027.546 1.379.202 2.398.1 2.651.64.7 1.028 1.595 1.028 2.688 0 3.848-2.339 4.695-4.566 4.943.359.309.678.92.678 1.855 0 1.338-.012 2.419-.012 2.747 0 .268.18.58.688.482A10.019 10.019 0 0022 12.017C22 6.484 17.522 2 12 2z"/></svg>"#;
pub const INFO_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.8"/><path d="M12 11.4v4.8"/><circle cx="12" cy="8.1" r="1.05" fill="currentColor" stroke="none"/></svg>"#;
pub const DOWNLOAD_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12v5.5A2.5 2.5 0 0 0 7.5 20h9a2.5 2.5 0 0 0 2.5-2.5V12"/><path d="M12 4v10.5M8 10.5l4 4 4-4"/></svg>"#;
pub const ARROW_LEFT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M19 12H5M10.5 6.5L5 12l5.5 5.5"/></svg>"#;
pub const ARROW_RIGHT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14M13.5 6.5L19 12l-5.5 5.5"/></svg>"#;
pub const CHEVRON_UP_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M6.5 14.8L12 9.2l5.5 5.6"/></svg>"#;
pub const GRIP_VERTICAL_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" stroke="none"><circle cx="9" cy="6" r="1.45"/><circle cx="9" cy="12" r="1.45"/><circle cx="9" cy="18" r="1.45"/><circle cx="15" cy="6" r="1.45"/><circle cx="15" cy="12" r="1.45"/><circle cx="15" cy="18" r="1.45"/></svg>"#;
pub const ZAP_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round"><path d="M13.4 2.4L5.8 13h5.6l-.8 8.6L18.2 11h-5.6Z"/></svg>"#;
pub const WAND_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M4.2 19.8L17.4 6.6a1.7 1.7 0 0 1 2.4 0l.4.4a1.7 1.7 0 0 1 0 2.4L7 22.6a1.7 1.7 0 0 1-2.4 0l-.4-.4a1.7 1.7 0 0 1 0-2.4Z" transform="translate(0 -2.6)"/><path d="M13.6 7.8l2.6 2.6"/><path d="M6.2 3.8v3M4.7 5.3h3M18.6 15.2v2.8M17.2 16.6h2.8" stroke-width="1.65"/></svg>"#;
pub const PLAY_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M8 5.6L18.4 12 8 18.4Z"/></svg>"#;
pub const DATABASE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5.5" rx="8" ry="2.8"/><path d="M20 12c0 1.55-3.58 2.8-8 2.8s-8-1.25-8-2.8"/><path d="M4 5.5v13c0 1.55 3.58 2.8 8 2.8s8-1.25 8-2.8v-13"/></svg>"#;
pub const CPU_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="5" y="5" rx="3"/><rect width="5.2" height="5.2" x="9.4" y="9.4" rx="1.2"/><path d="M9.2 2.4V5M14.8 2.4V5M9.2 19v2.6M14.8 19v2.6M2.4 9.2H5M2.4 14.8H5M19 9.2h2.6M19 14.8h2.6" stroke-width="1.75"/></svg>"#;
pub const CALENDAR_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect width="17.6" height="16.4" x="3.2" y="4.6" rx="3.2"/><path d="M8 2.6v3.4M16 2.6v3.4M3.4 9.8h17.2"/></svg>"#;
pub const CLOCK_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.8"/><path d="M12 7.2v5l3.3 2"/></svg>"#;
pub const LAYERS_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M12.6 2.9a1.4 1.4 0 0 0-1.2 0L3.3 6.8a.6.6 0 0 0 0 1.1l8.1 3.9a1.4 1.4 0 0 0 1.2 0l8.1-3.9a.6.6 0 0 0 0-1.1Z"/><path d="M3.2 12l8.2 3.9a1.4 1.4 0 0 0 1.2 0l8.2-3.9"/><path d="M3.2 16.6l8.2 3.9a1.4 1.4 0 0 0 1.2 0l8.2-3.9"/></svg>"#;
pub const CLOCK_UP_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M20.4 12a8.4 8.4 0 1 0-8.4 8.4"/><path d="M12 7.2v4.8l2.6 1.6"/><path d="M18 21v-7M15.4 16.6L18 14l2.6 2.6"/></svg>"#;
pub const CLOCK_DOWN_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M20.4 12a8.4 8.4 0 1 0-8.4 8.4"/><path d="M12 7.2v4.8l2.6 1.6"/><path d="M18 14v7M15.4 18.4L18 21l2.6-2.6"/></svg>"#;
pub const TAG_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M12.3 3.2H5.6a2.4 2.4 0 0 0-2.4 2.4v6.7a2.4 2.4 0 0 0 .7 1.7l7.2 7.2a2.4 2.4 0 0 0 3.4 0l6.7-6.7a2.4 2.4 0 0 0 0-3.4l-7.2-7.2a2.4 2.4 0 0 0-1.7-.7Z"/><circle cx="7.9" cy="7.9" r="1.15" fill="currentColor" stroke="none"/></svg>"#;
pub const FINGERPRINT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M12 10.2a2 2 0 0 0-2 2c0 1.4-.15 3.1-.5 4.6"/><path d="M14 12.8c0 2.6-.1 5.6-1 8.1"/><path d="M17.2 19.8c.25-1.4.45-2.9.45-4.3"/><path d="M4.2 10.8a8.4 8.4 0 0 1 15.6 0"/><path d="M6.3 18.8c.45-1.9.7-4.1.7-6.3a5 5 0 0 1 10 0"/><path d="M9.4 7.4a5.4 5.4 0 0 1 7.6 5.1v1.9"/></svg>"#;
pub const ARROW_RIGHT_LEFT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 8h15M15.8 4.2L19.5 8l-3.7 3.8"/><path d="M19.5 16h-15M8.2 12.2L4.5 16l3.7 3.8"/></svg>"#;
pub const CODE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M15.8 17.2L20.8 12l-5-5.2"/><path d="M8.2 6.8L3.2 12l5 5.2"/></svg>"#;
pub const PACKAGE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M10.8 3.2a2.5 2.5 0 0 1 2.4 0l6.2 3.5a2.3 2.3 0 0 1 1.2 2v6.6a2.3 2.3 0 0 1-1.2 2l-6.2 3.5a2.5 2.5 0 0 1-2.4 0l-6.2-3.5a2.3 2.3 0 0 1-1.2-2V8.7a2.3 2.3 0 0 1 1.2-2Z"/><path d="M3.9 7.6L12 12.2l8.1-4.6M12 12.2V21M7.9 5.3l8.2 4.6" stroke-width="1.65"/></svg>"#;
pub const PUZZLE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M14.7 6.5a2.4 2.4 0 1 0-4.8 0H6.2A2.2 2.2 0 0 0 4 8.7v3.4a2.4 2.4 0 1 1 0 4.8v2.9A2.2 2.2 0 0 0 6.2 22h3.1a2.4 2.4 0 1 1 4.8 0h3.7a2.2 2.2 0 0 0 2.2-2.2v-3.1a2.4 2.4 0 1 0 0-4.8V8.7a2.2 2.2 0 0 0-2.2-2.2Z"/></svg>"#;
pub const REPEAT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M16.5 3.6l3.3 3.3-3.3 3.3"/><path d="M4.2 11V9.9a3 3 0 0 1 3-3h12.6"/><path d="M7.5 20.4l-3.3-3.3 3.3-3.3"/><path d="M19.8 13v1.1a3 3 0 0 1-3 3H4.2"/></svg>"#;
pub const ACTIVITY_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 12h4l2.7-7.2 5.2 14.4 2.8-7.2h4.3"/></svg>"#;
pub const HISTORY_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M4.95 10.71 A7.3 7.3 0 1 0 9.50 5.74"/><path d="M11.58 2.09 L9.50 5.74 L13.44 7.20"/><path d="M12 8.4v3.8l2.6 1.5" stroke-width="1.75"/></svg>"#;
pub const USER_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8.2" r="3.9"/><path d="M4.8 20.2a7.2 7.2 0 0 1 14.4 0"/></svg>"#;
pub const LOCK_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect width="15.6" height="10.8" x="4.2" y="10.2" rx="2.8"/><path d="M7.8 10.2V7.6a4.2 4.2 0 0 1 8.4 0v2.6"/></svg>"#;
pub const SUN_MOON_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.8"/><path d="M12 3.2a8.8 8.8 0 0 1 0 17.6Z" fill="currentColor" stroke="none"/></svg>"#;
pub const CLOUD_UPLOAD_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12v5.5A2.5 2.5 0 0 0 7.5 20h9a2.5 2.5 0 0 0 2.5-2.5V12"/><path d="M12 14.5V4M8 8l4-4 4 4"/></svg>"#;
pub const HARD_DRIVE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M3.2 12.6h17.6"/><path d="M5.6 5.2L3.2 12.6v5a2.6 2.6 0 0 0 2.6 2.6h12.4a2.6 2.6 0 0 0 2.6-2.6v-5l-2.4-7.4a2.4 2.4 0 0 0-2.3-1.6H7.9a2.4 2.4 0 0 0-2.3 1.6Z"/><circle cx="7.4" cy="16.4" r="1.05" fill="currentColor" stroke="none"/><circle cx="11" cy="16.4" r="1.05" fill="currentColor" stroke="none"/></svg>"#;
pub const TOGGLE_LEFT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect width="19" height="11.6" x="2.5" y="6.2" rx="5.8"/><circle cx="8.3" cy="12" r="2.7" fill="currentColor" stroke="none"/></svg>"#;
pub const TOGGLE_RIGHT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect width="19" height="11.6" x="2.5" y="6.2" rx="5.8"/><circle cx="15.7" cy="12" r="2.7" fill="currentColor" stroke="none"/></svg>"#;
pub const STAR_FILL_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"><path d="M12 3.2l2.68 5.43 6 .87-4.34 4.23 1.02 5.97L12 16.88 6.64 19.7l1.02-5.97L3.32 9.5l6-.87Z"/></svg>"#;
pub const BUILDING_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect x="4.5" y="3.5" width="10.2" height="17" rx="2.2"/><path d="M14.7 9.5h3.1a1.8 1.8 0 0 1 1.8 1.8v9.2h-4.9"/><path d="M8.2 8h2.8M8.2 12h2.8M8.2 16h2.8" stroke-width="1.65"/></svg>"#;
pub const DIAMOND_FILL_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"><path d="M12 3.4L20.6 12 12 20.6 3.4 12Z"/></svg>"#;
pub const CIRCLE_DOT_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95"><circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="2.8" fill="currentColor" stroke="none"/></svg>"#;
pub const FLAME_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M12.2 2.8c.7 3.1-.5 5-2.1 6.7-.9.9-1.9 2.1-1.9 3.9a3.9 3.9 0 0 0 7.8 0c0-1.4-.6-2.5-1.3-3.4"/><path d="M12 21.2a6.8 6.8 0 0 0 6.8-6.8c0-3.7-2.4-6.3-4.6-8.4-.2 2.2-1.4 3.4-2.5 4.4-1.3 1.2-2.7 2.5-2.7 4.7"/><path d="M12 21.2a6.8 6.8 0 0 1-6.8-6.8c0-2.8 1.5-5.3 3.4-7.1"/></svg>"#;
pub const STAR_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3.2l2.65 5.38 5.94.86-4.3 4.19 1.02 5.91L12 16.74l-5.31 2.8 1.02-5.91-4.3-4.19 5.94-.86L12 3.2Z"/></svg>"#;

// ---------------------------------------------------------------------------
// Brand Logos
// ---------------------------------------------------------------------------

pub const CLAUDE_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M4.709 15.955l4.72-2.647.08-.23-.08-.128H9.2l-.79-.048-2.698-.073-2.339-.097-2.266-.122-.571-.121L0 11.784l.055-.352.48-.321.686.06 1.52.103 2.278.158 1.652.097 2.449.255h.389l.055-.157-.134-.098-.103-.097-2.358-1.596-2.552-1.688-1.336-.972-.724-.491-.364-.462-.158-1.008.656-.722.881.06.225.061.893.686 1.908 1.476 2.491 1.833.365.304.145-.103.019-.073-.164-.274-1.355-2.446-1.446-2.49-.644-1.032-.17-.619a2.97 2.97 0 01-.104-.729L6.283.134 6.696 0l.996.134.42.364.62 1.414 1.002 2.229 1.555 3.03.456.898.243.832.091.255h.158V9.01l.128-1.706.237-2.095.23-2.695.08-.76.376-.91.747-.492.584.28.48.685-.067.444-.286 1.851-.559 2.903-.364 1.942h.212l.243-.242.985-1.306 1.652-2.064.73-.82.85-.904.547-.431h1.033l.76 1.129-.34 1.166-1.064 1.347-.881 1.142-1.264 1.7-.79 1.36.073.11.188-.02 2.856-.606 1.543-.28 1.841-.315.833.388.091.395-.328.807-1.969.486-2.309.462-3.439.813-.042.03.049.061 1.549.146.662.036h1.622l3.02.225.79.522.474.638-.079.485-1.215.62-1.64-.389-3.829-.91-1.312-.329h-.182v.11l1.093 1.068 2.006 1.81 2.509 2.33.127.578-.322.455-.34-.049-2.205-1.657-.851-.747-1.926-1.62h-.128v.17l.444.649 2.345 3.521.122 1.08-.17.353-.608.213-.668-.122-1.374-1.925-1.415-2.167-1.143-1.943-.14.08-.674 7.254-.316.37-.729.28-.607-.461-.322-.747.322-1.476.389-1.924.315-1.53.286-1.9.17-.632-.012-.042-.14.018-1.434 1.967-2.18 2.945-1.726 1.845-.414.164-.717-.37.067-.662.401-.589 2.388-3.036 1.44-1.882.93-1.086-.006-.158h-.055L4.132 18.56l-1.13.146-.487-.456.061-.746.231-.243 1.908-1.312-.006.006z"/></svg>"#;
pub const CLAUDE_DESKTOP_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="3.5" width="19" height="13.5" rx="2.6"/><path d="M8.5 20.5h7M12 17v3.5"/><path d="M12 7.2v5.8M9.5 8.7l5 2.8M14.5 8.7l-5 2.8" stroke-width="1.65"/></svg>"#;
pub const OPENAI_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M21.55 10.004a5.416 5.416 0 00-.478-4.501c-1.217-2.09-3.662-3.166-6.05-2.66A5.59 5.59 0 0010.831 1C8.39.995 6.224 2.546 5.473 4.838A5.553 5.553 0 001.76 7.496a5.487 5.487 0 00.691 6.5 5.416 5.416 0 00.477 4.502c1.217 2.09 3.662 3.165 6.05 2.66A5.586 5.586 0 0013.168 23c2.443.006 4.61-1.546 5.361-3.84a5.553 5.553 0 003.715-2.66 5.488 5.488 0 00-.693-6.497v.001zm-8.381 11.558a4.199 4.199 0 01-2.675-.954c.034-.018.093-.05.132-.074l4.44-2.53a.71.71 0 00.364-.623v-6.176l1.877 1.069c.02.01.033.029.036.05v5.115c-.003 2.274-1.87 4.118-4.174 4.123zM4.192 17.78a4.059 4.059 0 01-.498-2.763c.032.02.09.055.131.078l4.44 2.53c.225.13.504.13.73 0l5.42-3.088v2.138a.068.068 0 01-.027.057L9.9 19.288c-1.999 1.136-4.552.46-5.707-1.51h-.001zM3.023 8.216A4.15 4.15 0 015.198 6.41l-.002.151v5.06a.711.711 0 00.364.624l5.42 3.087-1.876 1.07a.067.067 0 01-.063.005l-4.489-2.559c-1.995-1.14-2.679-3.658-1.53-5.63h.001zm15.417 3.54l-5.42-3.088L14.896 7.6a.067.067 0 01.063-.006l4.489 2.557c1.998 1.14 2.683 3.662 1.529 5.633a4.163 4.163 0 01-2.174 1.807V12.38a.71.71 0 00-.363-.623zm1.867-2.773a6.04 6.04 0 00-.132-.078l-4.44-2.53a.731.731 0 00-.729 0l-5.42 3.088V7.325a.068.068 0 01.027-.057L14.1 4.713c2-1.137 4.555-.46 5.707 1.513.487.833.664 1.809.499 2.757h.001zm-11.741 3.81l-1.877-1.068a.065.065 0 01-.036-.051V6.559c.001-2.277 1.873-4.122 4.181-4.12.976 0 1.92.338 2.671.954-.034.018-.092.05-.131.073l-4.44 2.53a.71.71 0 00-.365.623l-.003 6.173v.002zm1.02-2.168L12 9.25l2.414 1.375v2.75L12 14.75l-2.415-1.375v-2.75z"/></svg>"#;
pub const DEEPSEEK_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M23.748 4.482c-.254-.124-.364.113-.512.234-.051.039-.094.09-.137.136-.372.397-.806.657-1.373.626-.829-.046-1.537.214-2.163.848-.133-.782-.575-1.248-1.247-1.548-.352-.156-.708-.311-.955-.65-.172-.241-.219-.51-.305-.774-.055-.16-.11-.323-.293-.35-.2-.031-.278.136-.356.276-.313.572-.434 1.202-.422 1.84.027 1.436.633 2.58 1.838 3.393.137.093.172.187.129.323-.082.28-.18.552-.266.833-.055.179-.137.217-.329.14a5.526 5.526 0 01-1.736-1.18c-.857-.828-1.631-1.742-2.597-2.458a11.365 11.365 0 00-.689-.471c-.985-.957.13-1.743.388-1.836.27-.098.093-.432-.779-.428-.872.004-1.67.295-2.687.684a3.055 3.055 0 01-.465.137 9.597 9.597 0 00-2.883-.102c-1.885.21-3.39 1.102-4.497 2.623C.082 8.606-.231 10.684.152 12.85c.403 2.284 1.569 4.175 3.36 5.653 1.858 1.533 3.997 2.284 6.438 2.14 1.482-.085 3.133-.284 4.994-1.86.47.234.962.327 1.78.397.63.059 1.236-.03 1.705-.128.735-.156.684-.837.419-.961-2.155-1.004-1.682-.595-2.113-.926 1.096-1.296 2.746-2.642 3.392-7.003.05-.347.007-.565 0-.845-.004-.17.035-.237.23-.256a4.173 4.173 0 001.545-.475c1.396-.763 1.96-2.015 2.093-3.517.02-.23-.004-.467-.247-.588z"/></svg>"#;
pub const GEMINI_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M20.616 10.835a14.147 14.147 0 01-4.45-3.001 14.111 14.111 0 01-3.678-6.452.503.503 0 00-.975 0 14.134 14.134 0 01-3.679 6.452 14.155 14.155 0 01-4.45 3.001c-.65.28-1.318.505-2.002.678a.502.502 0 000 .975c.684.172 1.35.397 2.002.677a14.147 14.147 0 014.45 3.001 14.112 14.112 0 013.679 6.453.502.502 0 00.975 0c.172-.685.397-1.351.677-2.003a14.145 14.145 0 013.001-4.45 14.113 14.113 0 016.453-3.678.503.503 0 000-.975 13.245 13.245 0 01-2.003-.678z"/></svg>"#;
pub const GROK_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M9.27 15.29l7.978-5.897c.391-.29.95-.177 1.137.272.98 2.369.542 5.215-1.41 7.169-1.951 1.954-4.667 2.382-7.149 1.406l-2.711 1.257c3.889 2.661 8.611 2.003 11.562-.953 2.341-2.344 3.066-5.539 2.388-8.42l.006.007c-.983-4.232.242-5.924 2.75-9.383.06-.082.12-.164.179-.248l-3.301 3.305v-.01L9.267 15.292M7.623 16.723c-2.792-2.67-2.31-6.801.071-9.184 1.761-1.763 4.647-2.483 7.166-1.425l2.705-1.25a7.808 7.808 0 00-1.829-1A8.975 8.975 0 005.984 5.83c-2.533 2.536-3.33 6.436-1.962 9.764 1.022 2.487-.653 4.246-2.34 6.022-.599.63-1.199 1.259-1.682 1.925l7.62-6.815"/></svg>"#;
pub const KIMI_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M19.738 5.776c.163-.209.306-.4.457-.585.07-.087.064-.153-.004-.244-.655-.861-.717-1.817-.34-2.787.283-.73.909-1.072 1.674-1.145.477-.045.945.004 1.379.236.57.305.902.77 1.01 1.412.086.512.07 1.012-.075 1.508-.257.878-.888 1.333-1.753 1.448-.718.096-1.446.108-2.17.157-.056.004-.113 0-.178 0z"/><path d="M17.962 1.844h-4.326l-3.425 7.81H5.369V1.878H1.5V22h3.87v-8.477h6.824a3.025 3.025 0 002.743-1.75V22h3.87v-8.477a3.87 3.87 0 00-3.588-3.86v-.01h-2.125a3.94 3.94 0 002.323-2.12l2.545-5.689z"/></svg>"#;
pub const PI_SVG: &str = r#"<svg viewBox="110 110 580 580" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path fill-rule="evenodd" d="M165.29 165.29H517.36V400H400V517.36H282.65V634.72H165.29ZM282.65 282.65V400H400V282.65Z"/><path d="M517.36 400H634.72V634.72H517.36Z"/></svg>"#;
pub const OPENCODE_SVG: &str = r#"<svg viewBox="-24 -18 288 336" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M180 240H60V120H180V240Z" opacity="0.6"/><path d="M180 60H60V240H180V60ZM240 300H0V0H240V300Z"/></svg>"#;
pub const CLAW_SVG: &str = r#"<svg viewBox="0 0 120 120" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M60 10 C30 10 15 35 15 55 C15 75 30 95 45 100 L45 110 L55 110 L55 100 C55 100 60 102 65 100 L65 110 L75 110 L75 100 C90 95 105 75 105 55 C105 35 90 10 60 10Z"/><path d="M20 45 C5 40 0 50 5 60 C10 70 20 65 25 55 C28 48 25 45 20 45Z"/><path d="M100 45 C115 40 120 50 115 60 C110 70 100 65 95 55 C92 48 95 45 100 45Z"/></svg>"#;
pub const MINIMAX_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><g transform="translate(-5.7 0)"><path d="M16.278 2c1.156 0 2.093.927 2.093 2.07v12.501a.74.74 0 00.744.709.74.74 0 00.743-.709V9.099a2.06 2.06 0 012.071-2.049A2.06 2.06 0 0124 9.1v6.561a.649.649 0 01-.652.645.649.649 0 01-.653-.645V9.1a.762.762 0 00-.766-.758.762.762 0 00-.766.758v7.472a2.037 2.037 0 01-2.048 2.026 2.037 2.037 0 01-2.048-2.026v-12.5a.785.785 0 00-.788-.753.785.785 0 00-.789.752l-.001 15.904A2.037 2.037 0 0113.441 22a2.037 2.037 0 01-2.048-2.026V18.04c0-.356.292-.645.652-.645.36 0 .652.289.652.645v1.934c0 .263.142.506.372.638.23.131.514.131.744 0a.734.734 0 00.372-.638V4.07c0-1.143.937-2.07 2.093-2.07z"/></g></svg>"#;
pub const HERMES_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round"><path d="M10.9 3.6Q12 3 13.1 3.6L19.6 7Q20.7 7.6 19.6 8.2L13.1 11.6Q12 12.2 10.9 11.6L4.4 8.2Q3.3 7.6 4.4 7Z"/><path d="M3.8 12.1L10.9 15.8Q12 16.4 13.1 15.8L20.2 12.1"/><path d="M3.8 16.5L10.9 20.2Q12 20.8 13.1 20.2L20.2 16.5"/></svg>"#;
pub const ANTHROPIC_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M13.827 3.52h3.603L24 20h-3.603l-6.57-16.48zm-7.258 0h3.767L16.906 20h-3.674l-1.343-3.461H5.017l-1.344 3.46H0L6.57 3.522zm4.132 9.959L8.453 7.687 6.205 13.48H10.7z"/></svg>"#;
pub const QWEN_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M12.604 1.34c.393.69.784 1.382 1.174 2.075a.18.18 0 00.157.091h5.552c.174 0 .322.11.446.327l1.454 2.57c.19.337.24.478.024.837-.26.43-.513.864-.76 1.3l-.367.658c-.106.196-.223.28-.04.512l2.652 4.637c.172.301.111.494-.043.77-.437.785-.882 1.564-1.335 2.34-.159.272-.352.375-.68.37-.777-.016-1.552-.01-2.327.016a.099.099 0 00-.081.05 575.097 575.097 0 01-2.705 4.74c-.169.293-.38.363-.725.364-.997.003-2.002.004-3.017.002a.537.537 0 01-.465-.271l-1.335-2.323a.09.09 0 00-.083-.049H4.982c-.285.03-.553-.001-.805-.092l-1.603-2.77a.543.543 0 01-.002-.54l1.207-2.12a.198.198 0 000-.197 550.951 550.951 0 01-1.875-3.272l-.79-1.395c-.16-.31-.173-.496.095-.965.465-.813.927-1.625 1.387-2.436.132-.234.304-.334.584-.335a338.3 338.3 0 012.589-.001.124.124 0 00.107-.063l2.806-4.895a.488.488 0 01.422-.246c.524-.001 1.053 0 1.583-.006L11.704 1c.341-.003.724.032.9.34zm-3.432.403a.06.06 0 00-.052.03L6.254 6.788a.157.157 0 01-.135.078H3.253c-.056 0-.07.025-.041.074l5.81 10.156c.025.042.013.062-.034.063l-2.795.015a.218.218 0 00-.2.116l-1.32 2.31c-.044.078-.021.118.068.118l5.716.008c.046 0 .08.02.104.061l1.403 2.454c.046.081.092.082.139 0l5.006-8.76.783-1.382a.055.055 0 01.096 0l1.424 2.53a.122.122 0 00.107.062l2.763-.02a.04.04 0 00.035-.02.041.041 0 000-.04l-2.9-5.086a.108.108 0 010-.113l.293-.507 1.12-1.977c.024-.041.012-.062-.035-.062H9.2c-.059 0-.073-.026-.043-.077l1.434-2.505a.107.107 0 000-.114L9.225 1.774a.06.06 0 00-.053-.031zm6.29 8.02c.046 0 .058.02.034.06l-.832 1.465-2.613 4.585a.056.056 0 01-.05.029.058.058 0 01-.05-.029L8.498 9.841c-.02-.034-.01-.052.028-.054l.216-.012 6.722-.012z"/></svg>"#;
pub const ZHIPU_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M12 2a10 10 0 1 0 10 10A10 10 0 0 0 12 2zm1 14.93V17a1 1 0 0 1-2 0v-.07A7.003 7.003 0 0 1 5.07 11H5a1 1 0 0 1 0-2h.07A7.003 7.003 0 0 1 11 5.07V5a1 1 0 0 1 2 0v.07A7.003 7.003 0 0 1 18.93 11H19a1 1 0 0 1 0 2h-.07A7.003 7.003 0 0 1 13 16.93zM12 7a5 5 0 1 0 5 5 5 5 0 0 0-5-5z"/></svg>"#;
pub const DOUBAO_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M5.31 15.756c.172-3.75 1.883-5.999 2.549-6.739-3.26 2.058-5.425 5.658-6.358 8.308v1.12C1.501 21.513 4.226 24 7.59 24a6.59 6.59 0 002.2-.375c.353-.12.7-.248 1.039-.378.913-.899 1.65-1.91 2.243-2.992-4.877 2.431-7.974.072-7.763-4.5l.002.001z"/><path d="M22.57 10.283c-1.212-.901-4.109-2.404-7.397-2.8.295 3.792.093 8.766-2.1 12.773a12.782 12.782 0 01-2.244 2.992c3.764-1.448 6.746-3.457 8.596-5.219 2.82-2.683 3.353-5.178 3.361-6.66a2.737 2.737 0 00-.216-1.084v-.002z"/><path d="M14.303 1.867C12.955.7 11.248 0 9.39 0 7.532 0 5.883.677 4.545 1.807 2.791 3.29 1.627 5.557 1.5 8.125v9.201c.932-2.65 3.097-6.25 6.357-8.307.5-.318 1.025-.595 1.569-.829 1.883-.801 3.878-.932 5.746-.706-.222-2.83-.718-5.002-.87-5.617h.001z"/></svg>"#;
pub const SILICONFLOW_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path clip-rule="evenodd" d="M22.956 6.521H12.522c-.577 0-1.044.468-1.044 1.044v3.13c0 .577-.466 1.044-1.043 1.044H1.044c-.577 0-1.044.467-1.044 1.044v4.174C0 17.533.467 18 1.044 18h10.434c.577 0 1.044-.467 1.044-1.043v-3.13c0-.578.466-1.044 1.043-1.044h9.391c.577 0 1.044-.467 1.044-1.044V7.565c0-.576-.467-1.044-1.044-1.044z" fill-rule="evenodd"/></svg>"#;
pub const OPENROUTER_SVG: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M16.804 1.957l7.22 4.105v.087L16.73 10.21l.017-2.117-.821-.03c-1.059-.028-1.611.002-2.268.11-1.064.175-2.038.577-3.147 1.352L8.345 11.03c-.284.195-.495.336-.68.455l-.515.322-.397.234.385.23.53.338c.476.314 1.17.796 2.701 1.866 1.11.775 2.083 1.177 3.147 1.352l.3.045c.694.091 1.375.094 2.825.033l.022-2.159 7.22 4.105v.087L16.589 22l.014-1.862-.635.022c-1.386.042-2.137.002-3.138-.162-1.694-.28-3.26-.926-4.881-2.059l-2.158-1.5a21.997 21.997 0 00-.755-.498l-.467-.28a55.927 55.927 0 00-.76-.43C2.908 14.73.563 14.116 0 14.116V9.888l.14.004c.564-.007 2.91-.622 3.809-1.124l1.016-.58.438-.274c.428-.28 1.072-.726 2.686-1.853 1.621-1.133 3.186-1.78 4.881-2.059 1.152-.19 1.974-.213 3.814-.138l.02-1.907z"/></svg>"#;

pub const fn tool_icon(tool: ToolId) -> &'static str {
    match tool {
        ToolId::ClaudeCode => CLAUDE_SVG,
        ToolId::ClaudeDesktop => CLAUDE_DESKTOP_SVG,
        ToolId::Agents => BOT_SVG,
        ToolId::Codex => OPENAI_SVG,
        ToolId::Grok => GROK_SVG,
        ToolId::Kimi => KIMI_SVG,
        ToolId::OpenCode => OPENCODE_SVG,
        ToolId::OpenClaw => CLAW_SVG,
        ToolId::Hermes => HERMES_SVG,
        ToolId::Pi => PI_SVG,
        ToolId::Mcode => MINIMAX_SVG,
        ToolId::Dsh => DEEPSEEK_SVG,
    }
}

fn extract_initials(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return "?".to_string();
    }
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if words.len() >= 2 {
        let c1 = words[0].chars().next().unwrap_or('?');
        let c2 = words[1].chars().next().unwrap_or('?');
        format!("{}{}", c1.to_uppercase(), c2.to_uppercase())
    } else {
        let chars: Vec<char> = trimmed.chars().collect();
        if chars.len() >= 2 && chars[0].is_alphabetic() && !chars[0].is_ascii() {
            format!("{}{}", chars[0], chars[1])
        } else if let Some(c) = chars.first() {
            c.to_uppercase().to_string()
        } else {
            "?".to_string()
        }
    }
}

fn mono_brand_colors() -> (AdaptiveColor, AdaptiveColor) {
    (
        AdaptiveColor::new(
            nsh_core::color::rgba(0x0000000c),
            nsh_core::color::rgba(0xffffff18),
        ),
        AdaptiveColor::new(
            nsh_core::color::rgba(0x1d1d1fff),
            nsh_core::color::rgba(0xe4e4e7ff),
        ),
    )
}

fn fixed_pair(bg_hex: u32, fg_hex: u32) -> (AdaptiveColor, AdaptiveColor) {
    (
        nsh_core::color::rgba(bg_hex).into(),
        nsh_core::color::rgba(fg_hex).into(),
    )
}

/// 32×32 rounded brand avatar (brand SVG or 1–2 char initials).
pub fn provider_avatar(tool: ToolId, name: &str, category: &str, dimmed: bool) -> View {
    let lower = name.to_lowercase();
    let is_official = category == "official" || lower.contains("official") || lower.contains("官方");

    let spec: Result<(&'static str, AdaptiveColor, AdaptiveColor), (String, AdaptiveColor, AdaptiveColor)> =
        // Check known vendor brands BEFORE official/tool fallbacks so e.g. Pi's
        // OpenRouter & Zhipu GLM cards display their real vendor SVG avatars.
        if lower.contains("anthropic") {
            let (bg, fg) = fixed_pair(0xd4915d20, 0xd4915dff);
            Ok((ANTHROPIC_SVG, bg, fg))
        } else if lower.contains("claude") {
            let (bg, fg) = fixed_pair(0xe07a5f22, 0xd97757ff);
            Ok((CLAUDE_SVG, bg, fg))
        } else if lower.contains("deepseek") {
            let (bg, fg) = fixed_pair(0x4d6bfe22, 0x4d6bfeff);
            Ok((DEEPSEEK_SVG, bg, fg))
        } else if lower.contains("openai") || lower.contains("codex") || lower.contains("chatgpt") {
            let (bg, fg) = fixed_pair(0x10a37f22, 0x10a37fff);
            Ok((OPENAI_SVG, bg, fg))
        } else if lower.contains("gemini") || lower.contains("google") {
            let (bg, fg) = fixed_pair(0x3186ff22, 0x3186ffff);
            Ok((GEMINI_SVG, bg, fg))
        } else if lower.contains("grok") || lower.contains("xai") {
            let (bg, fg) = mono_brand_colors();
            Ok((GROK_SVG, bg, fg))
        } else if lower.contains("kimi") || lower.contains("moonshot") {
            let (bg, fg) = fixed_pair(0x027aff22, 0x027affff);
            Ok((KIMI_SVG, bg, fg))
        } else if lower.contains("qwen")
            || lower.contains("ali")
            || lower.contains("bailian")
            || lower.contains("tongyi")
            || name.contains("千问")
        {
            let (bg, fg) = fixed_pair(0x5b57c71a, 0x5b57c7ff);
            Ok((QWEN_SVG, bg, fg))
        } else if lower.contains("zhipu") || lower.contains("glm") || name.contains("智谱") {
            let (bg, fg) = fixed_pair(0x3859ff20, 0x3859ffff);
            Ok((ZHIPU_SVG, bg, fg))
        } else if lower.contains("minimax") {
            let (bg, fg) = fixed_pair(0xd65a3e1a, 0xd65a3eff);
            Ok((MINIMAX_SVG, bg, fg))
        } else if lower.contains("doubao")
            || lower.contains("bytedance")
            || lower.contains("volc")
            || name.contains("豆包")
            || name.contains("火山")
        {
            let bg = nsh_core::color::rgba(0x0d94881a).into();
            let fg = AdaptiveColor::new(
                nsh_core::color::rgba(0x0f766eff),
                nsh_core::color::rgba(0x45c4b0ff),
            );
            Ok((DOUBAO_SVG, bg, fg))
        } else if lower.contains("silicon") || lower.contains("siliconflow") || name.contains("硅基") {
            let (bg, fg) = fixed_pair(0x6350b81a, 0x6350b8ff);
            Ok((SILICONFLOW_SVG, bg, fg))
        } else if lower.contains("openrouter") {
            let (bg, fg) = fixed_pair(0x3b82f620, 0x3b82f6ff);
            Ok((OPENROUTER_SVG, bg, fg))
        } else if lower.contains("copilot") || lower.contains("github") {
            let (bg, fg) = mono_brand_colors();
            Ok((GITHUB_SVG, bg, fg))
        } else if lower.contains("opencode") && tool != ToolId::OpenCode {
            let (bg, fg) = mono_brand_colors();
            Ok((OPENCODE_SVG, bg, fg))
        } else if lower.contains("openclaw") && tool != ToolId::OpenClaw {
            let (bg, fg) = fixed_pair(0xf43f5e20, 0xf43f5eff);
            Ok((CLAW_SVG, bg, fg))
        } else if is_official {
            match tool {
                ToolId::ClaudeCode | ToolId::ClaudeDesktop => {
                    let (bg, fg) = fixed_pair(0xd4915d20, 0xd4915dff);
                    Ok((ANTHROPIC_SVG, bg, fg))
                }
                ToolId::Codex => {
                    let (bg, fg) = fixed_pair(0x10a37f22, 0x10a37fff);
                    Ok((OPENAI_SVG, bg, fg))
                }
                ToolId::Grok => {
                    let (bg, fg) = mono_brand_colors();
                    Ok((GROK_SVG, bg, fg))
                }
                ToolId::Kimi => {
                    let (bg, fg) = fixed_pair(0x027aff22, 0x027affff);
                    Ok((KIMI_SVG, bg, fg))
                }
                ToolId::Pi => {
                    let bg = nsh_core::color::rgba(0xf59e0b20).into();
                    let fg = AdaptiveColor::new(
                        nsh_core::color::rgba(0xb45309ff),
                        nsh_core::color::rgba(0xfbbf24ff),
                    );
                    Ok((PI_SVG, bg, fg))
                }
                ToolId::Mcode => {
                    let (bg, fg) = fixed_pair(0xfe603c20, 0xfe603cff);
                    Ok((MINIMAX_SVG, bg, fg))
                }
                ToolId::OpenCode => {
                    let (bg, fg) = mono_brand_colors();
                    Ok((OPENCODE_SVG, bg, fg))
                }
                ToolId::OpenClaw => {
                    let (bg, fg) = fixed_pair(0xf43f5e20, 0xf43f5eff);
                    Ok((CLAW_SVG, bg, fg))
                }
                ToolId::Hermes => {
                    let (bg, fg) = fixed_pair(0x6650b01a, 0x6650b0ff);
                    Ok((HERMES_SVG, bg, fg))
                }
                ToolId::Dsh => {
                    let (bg, fg) = fixed_pair(0x4d6bfe20, 0x4d6bfeff);
                    Ok((DEEPSEEK_SVG, bg, fg))
                }
                ToolId::Agents => {
                    let (bg, fg) = fixed_pair(0x10b98120, 0x10b981ff);
                    Ok((BOT_SVG, bg, fg))
                }
            }
        } else if tool == ToolId::Pi {
            let bg = nsh_core::color::rgba(0xf59e0b20).into();
            let fg = AdaptiveColor::new(
                nsh_core::color::rgba(0xb45309ff),
                nsh_core::color::rgba(0xfbbf24ff),
            );
            Ok((PI_SVG, bg, fg))
        } else {
            let bg = AdaptiveColor::new(
                nsh_core::color::rgba(0x0000000a),
                nsh_core::color::rgba(0xffffff0e),
            );
            let fg = AdaptiveColor::new(
                nsh_core::color::rgba(0x1d1d1fcc),
                nsh_core::color::rgba(0xe4e4e7cc),
            );
            Err((extract_initials(name), bg, fg))
        };

    match spec {
        Ok((svg_markup, bg, fg)) => view()
            .size(px(32.0))
            .flex_shrink_0()
            .rounded(px(8.0))
            .bg(bg)
            .items_center()
            .justify_center()
            .style_when(dimmed, |s| s.opacity(0.55))
            .child(icon_static(svg_markup, 16.0, fg)),
        Err((initials, bg, fg)) => view()
            .size(px(32.0))
            .flex_shrink_0()
            .rounded(px(8.0))
            .bg(bg)
            .items_center()
            .justify_center()
            .style_when(dimmed, |s| s.opacity(0.55))
            .child(
                text(initials)
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg),
            ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_macos_svg_is_pure_black_vector() {
        assert!(MACOS_TRAY_ICON_SVG.contains("<svg "));
        assert!(MACOS_TRAY_ICON_SVG.contains("viewBox=\"0 0 24 24\""));
        assert!(MACOS_TRAY_ICON_SVG.contains("fill=\"#000000\""));
        assert!(MACOS_TRAY_ICON_SVG.contains("fill-rule=\"evenodd\""));
    }

    #[test]
    fn app_icon_data_uri_is_embedded_png() {
        let uri = APP_ICON_DATA_URI.as_ref();
        assert!(uri.starts_with("data:image/png;base64,"));
        assert!(uri.len() > 100);
        let _ = app_icon();
        let _ = macos_tray_icon();
        let _ = tray_icon();
    }
}
