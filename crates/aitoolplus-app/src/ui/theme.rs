//! App theme tokens loaded from `theme.json`.
//! All UI controls and pages read semantic colors through `nsh_base::theme()`
//! or the typed helpers below — never raw hex literals in presentation code.

use nsh_base::theme;
use nsh_core::element::AdaptiveColor;

/// Embedded shadcn `cssVars` theme JSON for AI ToolPlus.
pub const THEME_JSON: &str = include_str!("../../../../theme.json");

/// Parse `theme.json` into NSH design tokens.
pub fn app_tokens() -> nsh_core::element::Tokens {
    nsh_base::tokens_of(Some(THEME_JSON)).expect("theme.json must parse cleanly")
}

/// Install `theme.json` into the active NSH surface so custom semantic tokens
/// are available in `cargo run`, `cargo test` (`Headless`), and `nsh run/test`.
pub fn apply_app_theme() {
    nsh_core::element::set_tokens(app_tokens());
}

fn custom(name: &str, fallback: AdaptiveColor) -> AdaptiveColor {
    theme().color(name).unwrap_or(fallback)
}

pub fn primary_hover() -> AdaptiveColor {
    custom("primary-hover", theme().primary)
}

pub fn primary_active() -> AdaptiveColor {
    custom("primary-active", theme().primary)
}

pub fn btn_secondary() -> AdaptiveColor {
    custom("btn-secondary", theme().card)
}

pub fn btn_secondary_hover() -> AdaptiveColor {
    custom("btn-secondary-hover", theme().muted)
}

pub fn btn_secondary_active() -> AdaptiveColor {
    custom("btn-secondary-active", theme().accent)
}

pub fn accent_subtle() -> AdaptiveColor {
    custom("accent-subtle", theme().primary)
}

pub fn accent_border() -> AdaptiveColor {
    custom("accent-border", theme().primary)
}

pub fn accent_text() -> AdaptiveColor {
    custom("accent-text", theme().primary)
}

pub fn placeholder() -> AdaptiveColor {
    custom("placeholder", theme().muted_foreground)
}

pub fn success() -> AdaptiveColor {
    custom("success", theme().chart_2)
}

pub fn success_subtle() -> AdaptiveColor {
    custom("success-subtle", theme().muted)
}

pub fn warning() -> AdaptiveColor {
    custom("warning", theme().chart_3)
}

pub fn warning_subtle() -> AdaptiveColor {
    custom("warning-subtle", theme().muted)
}

pub fn danger_subtle() -> AdaptiveColor {
    custom("danger-subtle", theme().muted)
}

pub fn danger_active() -> AdaptiveColor {
    custom("danger-active", danger_subtle())
}

pub fn card_hover() -> AdaptiveColor {
    custom("card-hover", theme().card)
}

pub fn card_border_hover() -> AdaptiveColor {
    custom("card-border-hover", theme().border)
}

pub fn row_hover() -> AdaptiveColor {
    custom("row-hover", theme().muted)
}

pub fn row_selected() -> AdaptiveColor {
    custom("row-selected", theme().accent)
}

pub fn tab_bar() -> AdaptiveColor {
    custom("tab-bar", theme().muted)
}

pub fn tab_active() -> AdaptiveColor {
    custom("tab-active", theme().background)
}

pub fn table_header() -> AdaptiveColor {
    custom("table-header", theme().muted)
}

pub fn hover_overlay() -> AdaptiveColor {
    custom("hover-overlay", theme().muted)
}

pub fn active_overlay() -> AdaptiveColor {
    custom("active-overlay", theme().accent)
}

pub fn track_on() -> AdaptiveColor {
    custom("track-on", theme().chart_2)
}

pub fn track_off() -> AdaptiveColor {
    custom("track-off", theme().muted)
}

pub fn thumb() -> AdaptiveColor {
    custom("thumb", theme().primary_foreground)
}

pub fn modal_backdrop() -> AdaptiveColor {
    custom("modal-backdrop", theme().foreground)
}

pub fn ag_pro() -> AdaptiveColor {
    custom("ag-pro", success())
}

pub fn ag_pro_subtle() -> AdaptiveColor {
    custom("ag-pro-subtle", success_subtle())
}

pub fn ag_plus() -> AdaptiveColor {
    custom("ag-plus", warning())
}

pub fn ag_plus_subtle() -> AdaptiveColor {
    custom("ag-plus-subtle", warning_subtle())
}

#[allow(dead_code)]
pub fn ag_plus_fg() -> AdaptiveColor {
    custom("ag-plus-fg", theme().foreground)
}

pub fn ag_ultra() -> AdaptiveColor {
    custom("ag-ultra", theme().chart_4)
}

pub fn ag_ultra_subtle() -> AdaptiveColor {
    custom("ag-ultra-subtle", accent_subtle())
}

pub fn ag_enterprise() -> AdaptiveColor {
    custom("ag-enterprise", theme().chart_4)
}

pub fn ag_enterprise_subtle() -> AdaptiveColor {
    custom("ag-enterprise-subtle", accent_subtle())
}

pub fn ag_app() -> AdaptiveColor {
    custom("ag-app", theme().primary)
}

pub fn ag_app_subtle() -> AdaptiveColor {
    custom("ag-app-subtle", accent_subtle())
}

pub fn ag_ide() -> AdaptiveColor {
    custom("ag-ide", theme().primary)
}

pub fn ag_ide_subtle() -> AdaptiveColor {
    custom("ag-ide-subtle", accent_subtle())
}

pub fn ag_cli() -> AdaptiveColor {
    custom("ag-cli", success())
}

pub fn ag_cli_subtle() -> AdaptiveColor {
    custom("ag-cli-subtle", success_subtle())
}

pub fn ag_quota_track() -> AdaptiveColor {
    custom("ag-quota-track", theme().sidebar)
}

pub fn ag_quota_success() -> AdaptiveColor {
    custom("ag-quota-success", success_subtle())
}

pub fn ag_quota_warning() -> AdaptiveColor {
    custom("ag-quota-warning", warning_subtle())
}

pub fn ag_quota_danger() -> AdaptiveColor {
    custom("ag-quota-danger", danger_subtle())
}

pub fn ag_quota_ultra() -> AdaptiveColor {
    custom("ag-quota-ultra", ag_ultra_subtle())
}

pub fn chart_usage() -> AdaptiveColor {
    custom("chart-usage", theme().chart_1)
}

pub fn chart_usage_subtle() -> AdaptiveColor {
    custom("chart-usage-subtle", accent_subtle())
}

pub fn heat_level(level: u8) -> AdaptiveColor {
    match level {
        1 => custom("heat-1", accent_subtle()),
        2 => custom("heat-2", accent_subtle()),
        3 => custom("heat-3", theme().primary),
        4 => custom("heat-4", primary_hover()),
        _ => custom("heat-0", theme().muted),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_json_parses_with_zero_ignored_keys() {
        let (parsed, ignored) =
            nsh_base::Theme::from_json_lenient(THEME_JSON).expect("theme.json parse failed");
        assert!(ignored.is_empty(), "unexpected ignored theme keys: {ignored:?}");
        for key in [
            "primary-hover",
            "primary-active",
            "btn-secondary",
            "btn-secondary-hover",
            "btn-secondary-active",
            "accent-subtle",
            "accent-border",
            "accent-text",
            "placeholder",
            "success",
            "success-subtle",
            "warning",
            "warning-subtle",
            "danger-subtle",
            "danger-active",
            "card-hover",
            "card-border-hover",
            "row-hover",
            "row-selected",
            "tab-bar",
            "tab-active",
            "table-header",
            "track-on",
            "track-off",
            "thumb",
            "modal-backdrop",
            "chart-usage",
            "chart-usage-subtle",
            "ag-pro-subtle",
            "ag-plus-subtle",
            "ag-enterprise-subtle",
            "ag-quota-track",
            "ag-quota-success",
            "ag-quota-warning",
            "ag-quota-danger",
            "ag-quota-ultra",
            "heat-0",
            "heat-1",
            "heat-2",
            "heat-3",
            "heat-4",
        ] {
            assert!(parsed.color(key).is_some(), "missing custom token: {key}");
        }
        assert_ne!(
            parsed.color("chart-usage"),
            Some(parsed.primary),
            "chart-usage should be distinct from CTA primary"
        );
        assert_ne!(
            parsed.color("heat-4"),
            Some(parsed.primary),
            "heat-4 should be distinct from CTA primary"
        );
    }
}
