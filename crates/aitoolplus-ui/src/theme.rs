//! Semantic theme tokens, dark & light. Mirrors the quiet workbench palette:
//! calm backgrounds, restrained accent, semantic status colors only.

use crate::rgba_const;

/// Re-export the core enum so every layer agrees on one definition.
pub use aitoolplus_core::settings::ThemeMode;

#[derive(Clone, Debug)]
pub struct Theme {
    pub is_dark: bool,
    // surfaces
    pub bg: gpui::Rgba,
    pub sidebar_bg: gpui::Rgba,
    pub sidebar_border: gpui::Rgba,
    pub header_bg: gpui::Rgba,
    pub card_bg: gpui::Rgba,
    pub card_hover: gpui::Rgba,
    pub card_border: gpui::Rgba,
    pub card_border_hover: gpui::Rgba,
    pub row_hover: gpui::Rgba,
    pub row_selected: gpui::Rgba,
    pub table_header: gpui::Rgba,
    pub input_bg: gpui::Rgba,
    pub input_border: gpui::Rgba,
    // tab bar
    pub tab_bar_bg: gpui::Rgba,
    pub tab_active_bg: gpui::Rgba,
    // text
    pub text_primary: gpui::Rgba,
    pub text_secondary: gpui::Rgba,
    pub text_muted: gpui::Rgba,
    // accent
    pub accent: gpui::Rgba,
    pub accent_hover: gpui::Rgba,
    pub accent_subtle: gpui::Rgba,
    // status
    pub success: gpui::Rgba,
    pub success_subtle: gpui::Rgba,
    pub warning: gpui::Rgba,
    pub warning_subtle: gpui::Rgba,
    pub danger: gpui::Rgba,
    pub danger_subtle: gpui::Rgba,
    // misc
    pub hover_overlay: gpui::Rgba,
    pub active_overlay: gpui::Rgba,
    pub track_on: gpui::Rgba,
    pub track_off: gpui::Rgba,
    pub thumb: gpui::Rgba,
    pub modal_backdrop: gpui::Rgba,
    pub pill_bg: gpui::Rgba,
    pub pill_border: gpui::Rgba,
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            bg: rgba_const(0x1c1c1eff),
            sidebar_bg: rgba_const(0x161618ff),
            sidebar_border: rgba_const(0xffffff14),
            header_bg: rgba_const(0x1c1c1eff),
            card_bg: rgba_const(0x242426ff),
            card_hover: rgba_const(0x2c2c2eff),
            card_border: rgba_const(0xffffff14),
            card_border_hover: rgba_const(0xffffff24),
            row_hover: rgba_const(0xffffff0b),
            row_selected: rgba_const(0xffffff16),
            table_header: rgba_const(0x1f1f21ff),
            input_bg: rgba_const(0x18181aff),
            input_border: rgba_const(0xffffff1a),
            tab_bar_bg: rgba_const(0x0000003d),
            tab_active_bg: rgba_const(0x3a3a3cff),
            text_primary: rgba_const(0xf5f5f7ff),
            text_secondary: rgba_const(0xaeaeb2ff),
            text_muted: rgba_const(0x8e8e93ff),
            accent: rgba_const(0x0a84ffff),
            accent_hover: rgba_const(0x409cffff),
            accent_subtle: rgba_const(0x0a84ff22),
            success: rgba_const(0x30d158ff),
            success_subtle: rgba_const(0x30d15824),
            warning: rgba_const(0xff9f0aff),
            warning_subtle: rgba_const(0xff9f0a24),
            danger: rgba_const(0xff453aff),
            danger_subtle: rgba_const(0xff453a24),
            hover_overlay: rgba_const(0xffffff0a),
            active_overlay: rgba_const(0xffffff14),
            track_on: rgba_const(0x30d158ff),
            track_off: rgba_const(0xffffff28),
            thumb: rgba_const(0xffffffff),
            modal_backdrop: rgba_const(0x000000bf),
            pill_bg: rgba_const(0x242426f2),
            pill_border: rgba_const(0xffffff16),
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            bg: rgba_const(0xf5f5f7ff),
            sidebar_bg: rgba_const(0xededf0ff),
            sidebar_border: rgba_const(0x00000012),
            header_bg: rgba_const(0xf5f5f7ff),
            card_bg: rgba_const(0xffffffff),
            card_hover: rgba_const(0xfafafcff),
            card_border: rgba_const(0x00000012),
            card_border_hover: rgba_const(0x00000022),
            row_hover: rgba_const(0x00000008),
            row_selected: rgba_const(0x0000000e),
            table_header: rgba_const(0xf5f5f7ff),
            input_bg: rgba_const(0xffffffff),
            input_border: rgba_const(0x0000001f),
            tab_bar_bg: rgba_const(0x0000000e),
            tab_active_bg: rgba_const(0xffffffff),
            text_primary: rgba_const(0x1d1d1fff),
            text_secondary: rgba_const(0x515156ff),
            text_muted: rgba_const(0x86868bff),
            accent: rgba_const(0x007affff),
            accent_hover: rgba_const(0x0066d6ff),
            accent_subtle: rgba_const(0x007aff18),
            success: rgba_const(0x248a3dff),
            success_subtle: rgba_const(0x34c75920),
            warning: rgba_const(0xc96400ff),
            warning_subtle: rgba_const(0xff950020),
            danger: rgba_const(0xd70015ff),
            danger_subtle: rgba_const(0xff3b301c),
            hover_overlay: rgba_const(0x00000008),
            active_overlay: rgba_const(0x00000012),
            track_on: rgba_const(0x34c759ff),
            track_off: rgba_const(0x00000022),
            thumb: rgba_const(0xffffffff),
            modal_backdrop: rgba_const(0x00000066),
            pill_bg: rgba_const(0xffffffeb),
            pill_border: rgba_const(0x00000012),
        }
    }

    pub fn for_mode(mode: ThemeMode, system_dark: bool) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
            ThemeMode::System => {
                if system_dark {
                    Self::dark()
                } else {
                    Self::light()
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_and_light_differ() {
        let d = Theme::dark();
        let l = Theme::light();
        assert!(d.is_dark);
        assert!(!l.is_dark);
        assert_ne!(d.bg, l.bg);
    }

    #[test]
    fn system_resolves() {
        assert!(Theme::for_mode(ThemeMode::System, true).is_dark);
        assert!(!Theme::for_mode(ThemeMode::System, false).is_dark);
    }
}
