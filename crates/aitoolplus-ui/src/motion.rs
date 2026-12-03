//! Purposeful, brief Apple HIG motion primitives, easing curves, and spring configs.

use std::time::Duration;

/// Brief entrance duration for tooltips.
pub const TOOLTIP_ENTER: Duration = Duration::from_millis(140);
/// Crisp reveal duration for menus and combobox popovers.
pub const POPOVER_ENTER: Duration = Duration::from_millis(175);
/// Subtle cross-fade duration for page and sub-tab switches.
pub const PAGE_TRANSITION: Duration = Duration::from_millis(210);
/// Backdrop scrim fade-in duration for modal sheets and drawers.
pub const MODAL_BACKDROP_ENTER: Duration = Duration::from_millis(200);
/// Entrance duration for modal dialog sheets.
pub const MODAL_ENTER: Duration = Duration::from_millis(240);
/// Notification toast entrance duration.
pub const TOAST_ENTER: Duration = Duration::from_millis(260);
/// Right-side inspector drawer slide-in duration.
pub const DRAWER_ENTER: Duration = Duration::from_millis(280);

/// Smooth Apple spring (`zeta` ~ 0.895) for toggle switches (~210ms settle, minimal overshoot).
pub const SPRING_TOGGLE: gpui::SpringConfig = gpui::SpringConfig::new(300.0, 31.0, 1.0);

/// Fluid macOS spring for sliding segmented-control pills and sidebar selection highlights.
pub fn spring_indicator() -> gpui_kit::base::Spring {
    gpui_kit::base::Spring::new(Duration::from_millis(240)).with_damping(0.90)
}

/// Standard macOS deceleration curve (`1 - (1 - t)^3`).
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Snappier macOS deceleration curve (`1 - (1 - t)^5`) for drawers and toasts.
pub fn ease_out_quint(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u.powi(5)
}

/// Linearly interpolates between two `Rgba` colors, clamping `t` to `0.0..=1.0`.
pub fn lerp_rgba(from: gpui::Rgba, to: gpui::Rgba, t: f32) -> gpui::Rgba {
    let t = t.clamp(0.0, 1.0);
    gpui::Rgba {
        r: from.r + (to.r - from.r) * t,
        g: from.g + (to.g - from.g) * t,
        b: from.b + (to.b - from.b) * t,
        a: from.a + (to.a - from.a) * t,
    }
}

/// Scales the alpha channel of an `Rgba` color by `factor.clamp(0.0, 1.0)` without mutating RGB.
pub fn scale_alpha(color: gpui::Rgba, factor: f32) -> gpui::Rgba {
    gpui::Rgba {
        a: (color.a * factor.clamp(0.0, 1.0)).clamp(0.0, 1.0),
        ..color
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_boundaries_monotonicity_and_clamping() {
        for curve in [ease_out_cubic, ease_out_quint] {
            assert_eq!(curve(-0.5), 0.0);
            assert_eq!(curve(0.0), 0.0);
            assert_eq!(curve(1.0), 1.0);
            assert_eq!(curve(1.5), 1.0);

            let mut prev = 0.0;
            for step in 1..=20 {
                let t = step as f32 / 20.0;
                let v = curve(t);
                assert!(v >= prev, "curve must be monotonic at t={t}");
                assert!((0.0..=1.0).contains(&v));
                prev = v;
            }
        }
        // Quint decelerates faster upfront than cubic.
        assert!(ease_out_quint(0.25) > ease_out_cubic(0.25));
    }

    #[test]
    fn lerp_rgba_and_scale_alpha_behave_as_expected() {
        let from = gpui::Rgba {
            r: 0.2,
            g: 0.4,
            b: 0.6,
            a: 0.5,
        };
        let to = gpui::Rgba {
            r: 0.6,
            g: 0.8,
            b: 1.0,
            a: 1.0,
        };

        assert_eq!(lerp_rgba(from, to, -1.0), from);
        assert_eq!(lerp_rgba(from, to, 0.0), from);
        assert_eq!(lerp_rgba(from, to, 1.0), to);
        assert_eq!(lerp_rgba(from, to, 2.0), to);

        let mid = lerp_rgba(from, to, 0.5);
        assert!((mid.r - 0.4).abs() < 1e-6);
        assert!((mid.g - 0.6).abs() < 1e-6);
        assert!((mid.b - 0.8).abs() < 1e-6);
        assert!((mid.a - 0.75).abs() < 1e-6);

        let scaled_zero = scale_alpha(to, -0.5);
        assert_eq!(scaled_zero.a, 0.0);
        assert_eq!(scaled_zero.r, to.r);

        let scaled_half = scale_alpha(to, 0.5);
        assert!((scaled_half.a - 0.5).abs() < 1e-6);

        let scaled_over = scale_alpha(to, 2.0);
        assert_eq!(scaled_over.a, 1.0);
    }

    #[test]
    fn spring_toggle_is_critically_damped() {
        let (_omega, zeta) = SPRING_TOGGLE.canonical();
        assert!(
            (0.85..=1.05).contains(&zeta),
            "expected near-critical damping ratio, got {zeta}"
        );
        let _indicator = spring_indicator();
    }
}
