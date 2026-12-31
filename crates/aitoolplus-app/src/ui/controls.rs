//! App-owned styled controls wrapping `nsh_base` primitives.
//! Every horizontal control enforces `flex_row().items_center()` and explicit
//! heights with matching line-height so text and icons sit vertically centered
//! with zero clipping or overflow.

use nsh_base::{
    ButtonElement, ComboboxElement, SelectElement, SelectEntry, SelectGroup, SelectItem,
    SwitchElement, TextViewLinkPressEvent, TooltipElement, button, combobox, dialog, input,
    select, switch, tab, tabs, text_view, theme, tooltip,
};
use nsh_core::animation::{Easing, MotionChannel};
use nsh_core::element::{AdaptiveColor, ClaimRequest, ModalAnimation, TouchClaim};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::ui::{icons, theme as ut};

/// Safe single-line text `line_height` for Windows DirectWrite (natural
/// ascent + descent is ~1.35× font size). Rounding `size × 1.44` up to the
/// nearest 0.5px prevents clipping Latin descenders (`g / p / q / y / j`)
/// while staying compact enough for flex-centered controls.
pub fn safe_line_height(size_px: f32) -> Points {
    px((size_px * 1.44 * 2.0).ceil() / 2.0)
}

/// Platform-native monospace font family for tabular figures, timestamps, and code.
pub fn mono_font_family() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "SF Mono"
    }
    #[cfg(not(target_os = "macos"))]
    {
        "Consolas"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Outline,
    Ghost,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonSize {
    Sm,
    Md,
    Lg,
}

impl ButtonSize {
    fn height(self) -> Points {
        match self {
            Self::Sm => px(28.0),
            Self::Md => px(32.0),
            Self::Lg => px(36.0),
        }
    }

    fn px_pad(self) -> Points {
        match self {
            Self::Sm => px(10.0),
            Self::Md => px(12.0),
            Self::Lg => px(16.0),
        }
    }

    fn text_px(self) -> Points {
        match self {
            Self::Sm => px(12.0),
            Self::Md => px(12.0),
            Self::Lg => px(13.0),
        }
    }

    fn icon_px(self) -> f32 {
        match self {
            Self::Sm => 12.0,
            Self::Md => 14.0,
            Self::Lg => 14.0,
        }
    }
}

fn button_fg(variant: ButtonVariant) -> AdaptiveColor {
    match variant {
        ButtonVariant::Primary => theme().primary_foreground,
        ButtonVariant::Secondary | ButtonVariant::Outline => theme().foreground,
        ButtonVariant::Ghost => theme().secondary,
        ButtonVariant::Danger => theme().destructive,
    }
}

fn apply_button_chrome(b: ButtonElement, variant: ButtonVariant, size: ButtonSize) -> ButtonElement {
    let b = b
        .h(size.height())
        .px(size.px_pad())
        .rounded(px(8.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .transition()
        .duration(150.0)
        .ease_out()
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.45));

    match variant {
        ButtonVariant::Primary => b
            .bg(move || theme().primary)
            .hover(|s| s.bg(ut::primary_hover))
            .active(|s| s.bg(ut::primary_active).scale(0.97)),
        ButtonVariant::Secondary => b
            .bg(ut::btn_secondary)
            .border_1()
            .border_color(move || theme().border)
            .shadow_xs()
            .hover(|s| s.bg(ut::btn_secondary_hover).border_color(ut::card_border_hover))
            .active(|s| s.bg(ut::btn_secondary_active).scale(0.97)),
        ButtonVariant::Outline => b
            .bg(move || theme().card)
            .border_1()
            .border_color(move || theme().border)
            .shadow_xs()
            .hover(|s| s.bg(ut::btn_secondary_hover).border_color(ut::card_border_hover))
            .active(|s| s.bg(ut::btn_secondary_active).scale(0.97)),
        ButtonVariant::Ghost => b
            .hover(|s| s.bg(ut::row_hover))
            .active(|s| s.bg(ut::row_selected).scale(0.97)),
        ButtonVariant::Danger => b
            .bg(ut::danger_subtle)
            .border_1()
            .border_color(ut::danger_subtle)
            .hover(|s| s.border_color(move || theme().destructive))
            .active(|s| s.bg(ut::danger_active).border_color(move || theme().destructive).scale(0.97)),
    }
}

/// Styled semantic button with optional leading SVG icon.
pub fn app_button(
    label: impl IntoReactive<SharedString>,
    variant: ButtonVariant,
    size: ButtonSize,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    apply_button_chrome(button().on_press(on_press), variant, size).child(
        text(label)
            .text_size(size.text_px())
            .line_height(safe_line_height(size.text_px().0))
            .font_weight(FontWeight::NORMAL)
            .text_color(move || button_fg(variant))
            .number_of_lines(1),
    )
}

/// Styled semantic text button that reveals a leading GPU-spinning loader and disables while `loading()` is true.
pub fn app_button_loading(
    label: impl IntoReactive<SharedString>,
    variant: ButtonVariant,
    size: ButtonSize,
    loading: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    apply_button_chrome(button().on_press(on_press), variant, size)
        .disabled(loading)
        .child(when(loading, move || {
            icons::spinner(size.icon_px(), move || button_fg(variant))
        }))
        .child(
            text(label)
                .text_size(size.text_px())
                .line_height(safe_line_height(size.text_px().0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || button_fg(variant))
                .number_of_lines(1),
        )
}

/// Styled semantic button with a leading Lucide/brand SVG icon.
pub fn app_button_icon(
    icon_markup: &'static str,
    label: impl IntoReactive<SharedString>,
    variant: ButtonVariant,
    size: ButtonSize,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    apply_button_chrome(button().on_press(on_press), variant, size)
        .child(icons::icon(icon_markup, size.icon_px(), move || {
            button_fg(variant)
        }))
        .child(
            text(label)
                .text_size(size.text_px())
                .line_height(safe_line_height(size.text_px().0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || button_fg(variant))
                .number_of_lines(1),
        )
}

/// Styled semantic button with leading SVG icon that swaps to a smooth GPU-spinning
/// loader while `loading()` is true (GPUI `button_with_icon_loading_l` parity).
/// Keeps the outer `ButtonElement` stable so clicking never tears down its owner.
pub fn app_button_icon_loading(
    icon_markup: &'static str,
    label: impl IntoReactive<SharedString>,
    variant: ButtonVariant,
    size: ButtonSize,
    loading: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    apply_button_chrome(button().on_press(on_press), variant, size)
        .disabled(loading)
        .child(dynamic(move || {
            if loading() {
                icons::spinner(size.icon_px(), move || button_fg(variant)).into_element()
            } else {
                icons::icon(icon_markup, size.icon_px(), move || button_fg(variant))
                    .into_element()
            }
        }))
        .child(
            text(label)
                .text_size(size.text_px())
                .line_height(safe_line_height(size.text_px().0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || button_fg(variant))
                .number_of_lines(1),
        )
}

/// Styled hover tooltip bubble matching GPUI `.tooltip(...)`.
pub fn app_tooltip(tip: impl IntoReactive<SharedString>) -> TooltipElement {
    tooltip()
        .delay(350.0)
        .px(px(8.0))
        .py(px(4.0))
        .max_w(px(320.0))
        .rounded(px(6.0))
        .bg(move || theme().popover)
        .border_1()
        .border_color(move || theme().border)
        .shadow_md()
        .child(
            text(tip)
                .text_size(px(11.0))
                .text_color(move || theme().popover_foreground),
        )
}

/// Wrap any element in a hoverable container that shows a styled tooltip.
pub fn with_tooltip(trigger: impl IntoElement, tip: impl IntoReactive<SharedString>) -> View {
    view().tooltip(app_tooltip(tip)).child(trigger)
}

/// Square icon-only action button with mandatory accessible label and hover tooltip.
pub fn app_icon_button(
    icon_markup: &'static str,
    a11y_label: &'static str,
    danger: bool,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let fg = move || {
        if danger {
            theme().destructive
        } else {
            theme().secondary
        }
    };
    button()
        .accessibility_label(a11y_label)
        .on_press(on_press)
        .size(px(28.0))
        .rounded(px(8.0))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .transition()
        .duration(150.0)
        .ease_out()
        .hover(move |s| {
            if danger {
                s.bg(ut::danger_subtle)
            } else {
                s.bg(ut::row_hover)
            }
        })
        .active(move |s| {
            if danger {
                s.bg(ut::danger_active).scale(0.93)
            } else {
                s.bg(ut::row_selected).scale(0.93)
            }
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.45))
        .child(icons::icon(icon_markup, 14.0, fg))
}

/// Square icon-only action button with custom reactive hover tooltip.
pub fn app_icon_button_tip(
    icon_markup: &'static str,
    a11y_label: &'static str,
    tip: impl IntoReactive<SharedString>,
    danger: bool,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let fg = move || {
        if danger {
            theme().destructive
        } else {
            theme().secondary
        }
    };
    button()
        .accessibility_label(a11y_label)
        .tooltip(app_tooltip(tip))
        .on_press(on_press)
        .size(px(28.0))
        .rounded(px(8.0))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .transition()
        .duration(150.0)
        .ease_out()
        .hover(move |s| {
            if danger {
                s.bg(ut::danger_subtle)
            } else {
                s.bg(ut::row_hover)
            }
        })
        .active(move |s| {
            if danger {
                s.bg(ut::danger_active).scale(0.93)
            } else {
                s.bg(ut::row_selected).scale(0.93)
            }
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.45))
        .child(icons::icon(icon_markup, 14.0, fg))
}

/// Square icon-only action button that swaps its icon to a GPU spinner while `loading()` is true.
pub fn app_icon_button_loading(
    icon_markup: &'static str,
    a11y_label: &'static str,
    tip: impl IntoReactive<SharedString>,
    danger: bool,
    loading: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    let fg = move || {
        if danger {
            theme().destructive
        } else {
            theme().secondary
        }
    };
    button()
        .accessibility_label(a11y_label)
        .tooltip(app_tooltip(tip))
        .disabled(loading)
        .on_press(on_press)
        .size(px(28.0))
        .rounded(px(8.0))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .transition()
        .duration(150.0)
        .ease_out()
        .hover(move |s| {
            if danger {
                s.bg(ut::danger_subtle)
            } else {
                s.bg(ut::row_hover)
            }
        })
        .active(move |s| {
            if danger {
                s.bg(ut::danger_active).scale(0.93)
            } else {
                s.bg(ut::row_selected).scale(0.93)
            }
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.45))
        .child(dynamic(move || {
            if loading() {
                icons::spinner(14.0, fg).into_element()
            } else {
                icons::icon(icon_markup, 14.0, fg).into_element()
            }
        }))
}

/// Controlled single-line text input with semantic borders, focus ring, and centered text.
pub fn app_input(
    value: impl Fn() -> String + 'static,
    placeholder: impl IntoReactive<String>,
    on_change: impl Fn(&str) + 'static,
) -> Input {
    input()
        .value(value)
        .on_change(on_change)
        .placeholder(placeholder)
        .placeholder_color(|| color(ut::placeholder()))
        .caret_color(|| color(theme().primary))
        .h(px(32.0))
        .px(px(10.0))
        .text_size(px(12.0))
        .font_weight(FontWeight::NORMAL)
        .text_color(move || theme().foreground)
        .rounded(move || theme().radius)
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().input)
        .transition()
        .duration(150.0)
        .ease_out()
        .focus(|s| s.border_color(move || theme().ring))
}

/// Controlled multi-line text area with a fixed height for native internal scrolling.
pub fn app_textarea(
    value: impl Fn() -> String + 'static,
    placeholder: impl IntoReactive<String>,
    height_px: f32,
    on_change: impl Fn(&str) + 'static,
) -> Input {
    input()
        .multiline(true)
        .value(value)
        .on_change(on_change)
        .placeholder(placeholder)
        .placeholder_color(|| color(ut::placeholder()))
        .caret_color(|| color(theme().primary))
        .h(px(height_px))
        .p(px(10.0))
        .text_size(px(12.0))
        .font_weight(FontWeight::NORMAL)
        .text_color(move || theme().foreground)
        .rounded(move || theme().radius)
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().input)
        .transition()
        .duration(150.0)
        .ease_out()
        .focus(|s| s.border_color(move || theme().ring))
}

/// Uncontrolled multi-line text area with fixed height and `default_value` so typing
/// in large prompts/JSON/config files avoids per-keystroke Signal broadcasts and clones.
pub fn app_uncontrolled_textarea(
    initial: String,
    placeholder: impl IntoReactive<String>,
    height_px: f32,
    on_change: impl Fn(&str) + 'static,
) -> Input {
    input()
        .multiline(true)
        .default_value(initial)
        .on_change(on_change)
        .placeholder(placeholder)
        .placeholder_color(|| color(ut::placeholder()))
        .caret_color(|| color(theme().primary))
        .h(px(height_px))
        .p(px(10.0))
        .text_size(px(12.0))
        .font_weight(FontWeight::NORMAL)
        .text_color(move || theme().foreground)
        .rounded(move || theme().radius)
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().input)
        .transition()
        .duration(150.0)
        .ease_out()
        .focus(|s| s.border_color(move || theme().ring))
}

/// Truncate a UTF-8 string for UI preview at most `max_bytes` bytes, snapping backward
/// to a newline inside the last quarter of the window when available so Markdown stays clean.
pub fn truncate_utf8_preview(s: &str, max_bytes: usize) -> (&str, bool) {
    if s.len() <= max_bytes {
        return (s, false);
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    let mut snap_floor = max_bytes.saturating_mul(3) / 4;
    while snap_floor < end && !s.is_char_boundary(snap_floor) {
        snap_floor += 1;
    }
    let cut = if snap_floor < end {
        s[snap_floor..end]
            .rfind('\n')
            .map(|rel| snap_floor + rel)
            .filter(|&pos| pos > 0)
            .unwrap_or(end)
    } else {
        end
    };
    (&s[..cut], true)
}

/// Wrap text in a Markdown code fence that safely avoids collision with embedded backticks,
/// optionally truncating long payloads at `max_bytes`. Returns `(markdown, truncated)`.
pub fn safe_code_fence(lang: &str, raw: &str, max_bytes: usize) -> (String, bool) {
    let (slice, truncated) = truncate_utf8_preview(raw, max_bytes);
    let fence = if slice.contains("````") {
        "`````"
    } else if slice.contains("```") {
        "````"
    } else {
        "```"
    };
    let suffix = if truncated { "\n… (truncated)" } else { "" };
    (format!("{fence}{lang}\n{slice}{suffix}\n{fence}"), truncated)
}

/// Search box with leading Apple SF magnifying glass, optional test_id/ElementRef,
/// and conditional `×` clear button.
pub fn app_search_input(
    test_id: Option<&'static str>,
    h_px: f32,
    value: impl Fn() -> String + Copy + 'static,
    placeholder: impl IntoReactive<String>,
    on_change: impl Fn(&str) + 'static,
    on_clear: impl Fn() + 'static,
    input_ref: Option<&ElementRef>,
) -> View {
    build_search_input(test_id, h_px, value, placeholder, on_change, on_clear, None, input_ref)
}

/// Search box identical to `app_search_input` with Enter (`on_submit`) action support.
#[allow(clippy::too_many_arguments)]
pub fn app_search_input_submit(
    test_id: Option<&'static str>,
    h_px: f32,
    value: impl Fn() -> String + Copy + 'static,
    placeholder: impl IntoReactive<String>,
    on_change: impl Fn(&str) + 'static,
    on_clear: impl Fn() + 'static,
    on_submit: impl Fn(&str) + 'static,
    input_ref: Option<&ElementRef>,
) -> View {
    build_search_input(
        test_id,
        h_px,
        value,
        placeholder,
        on_change,
        on_clear,
        Some(std::rc::Rc::new(on_submit)),
        input_ref,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_search_input(
    test_id: Option<&'static str>,
    h_px: f32,
    value: impl Fn() -> String + Copy + 'static,
    placeholder: impl IntoReactive<String>,
    on_change: impl Fn(&str) + 'static,
    on_clear: impl Fn() + 'static,
    on_submit: Option<std::rc::Rc<dyn Fn(&str)>>,
    input_ref: Option<&ElementRef>,
) -> View {
    let on_clear = std::rc::Rc::new(on_clear);
    let composing = signal(false);
    let placeholder_reactive: Reactive<SharedString> = match placeholder.into_reactive() {
        Reactive::Static(s) => Reactive::Static(SharedString::from(s)),
        Reactive::Bound(f) => Reactive::Bound(std::rc::Rc::new(move || SharedString::from(f()))),
    };
    let mut inp = input()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .value(value)
        .on_change(on_change)
        .placeholder("")
        .on_composition_change(move |c: &nsh_core::element::Composition| {
            composing.set(c.composing && !c.text.is_empty());
        })
        .caret_color(|| color(theme().primary))
        .text_size(px(12.0))
        .font_weight(FontWeight::NORMAL)
        .text_color(move || theme().foreground);
    if let Some(tid) = test_id {
        inp = inp.test_id(tid);
    }
    if let Some(submit) = on_submit {
        inp = inp.on_submit(move |v: &str| submit(v));
    }
    if let Some(r) = input_ref {
        inp = inp.element_ref(r);
    }

    view()
        .w_full()
        .h(px(h_px))
        .px(px(8.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .rounded(px(8.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().input)
        .transition()
        .duration(150.0)
        .ease_out()
        .focus_within(|s| s.border_color(move || theme().ring))
        .child(icons::icon(icons::SEARCH_SVG, 14.0, || {
            theme().muted_foreground
        }))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .relative()
                .flex_row()
                .items_center()
                .child(
                    view()
                        .absolute()
                        .top(px(0.0))
                        .right(px(0.0))
                        .bottom(px(0.0))
                        .left(px(0.0))
                        .flex_row()
                        .items_center()
                        .overflow_hidden()
                        .pointer_events(PointerEvents::None)
                        .opacity(move || {
                            if value().is_empty() && !composing.get() {
                                1.0_f32
                            } else {
                                0.0_f32
                            }
                        })
                        .child(
                            text(placeholder_reactive)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(12.0))
                                .line_height(safe_line_height(12.0))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(ut::placeholder)
                                .number_of_lines(1),
                        ),
                )
                .child(inp),
        )
        .child(when(
            move || !value().is_empty(),
            move || {
                let clear = on_clear.clone();
                button()
                    .accessibility_label("Clear search")
                    .on_press(move || clear())
                    .size(px(20.0))
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .transition()
                    .duration(150.0)
                    .ease_out()
                    .hover(|s| s.bg(ut::row_hover))
                    .active(|s| s.bg(ut::row_selected).scale(0.92))
                    .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                    .child(icons::icon(icons::X_SVG, 12.0, || {
                        theme().muted_foreground
                    }))
            },
        ))
}

/// Selectable 28px accent pill button used in dialogs, protocol selectors, and filters.
pub fn app_pill_button(
    label: impl IntoReactive<SharedString>,
    selected: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    button()
        .selected(selected)
        .on_press(on_press)
        .h(px(28.0))
        .px(px(10.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .transition()
        .duration(150.0)
        .ease_out()
        .border_1()
        .border_color(move || {
            if selected() {
                ut::accent_border()
            } else {
                theme().border
            }
        })
        .bg(move || {
            if selected() {
                ut::accent_subtle()
            } else {
                theme().card
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    ut::accent_subtle()
                } else {
                    ut::btn_secondary_hover()
                }
            })
        })
        .active(move |s| {
            s.bg(move || {
                if selected() {
                    ut::accent_subtle()
                } else {
                    ut::btn_secondary_active()
                }
            })
            .scale(0.97)
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(
            text(label)
                .text_size(px(12.0))
                .line_height(safe_line_height(12.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || {
                    if selected() {
                        ut::accent_text()
                    } else {
                        theme().secondary
                    }
                })
                .number_of_lines(1),
        )
}

/// Compact 24px quick-action chip button (presets, headers, model hints).
pub fn app_chip_button(
    label: impl IntoReactive<SharedString>,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    button()
        .on_press(on_press)
        .h(px(24.0))
        .px(px(8.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .transition()
        .duration(150.0)
        .ease_out()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .hover(|s| s.bg(ut::btn_secondary_hover))
        .active(|s| s.bg(ut::btn_secondary_active).scale(0.96))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(
            text(label)
                .text_size(px(11.0))
                .line_height(safe_line_height(11.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || theme().foreground)
                .number_of_lines(1),
        )
}

/// Compact 24px icon + label action pill with optional destructive danger styling.
pub fn app_compact_action_pill(
    icon_markup: &'static str,
    label: impl IntoReactive<SharedString>,
    danger: bool,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    button()
        .on_press(on_press)
        .h(px(24.0))
        .px(px(8.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(4.0))
        .rounded(px(6.0))
        .transition()
        .duration(150.0)
        .ease_out()
        .bg(if danger { ut::danger_subtle } else { ut::row_hover })
        .border_1()
        .border_color(move || theme().border)
        .hover(move |s| {
            if danger {
                s.bg(ut::danger_active)
            } else {
                s.bg(ut::btn_secondary_hover)
            }
        })
        .active(move |s| {
            if danger {
                s.bg(ut::danger_active).scale(0.96)
            } else {
                s.bg(ut::btn_secondary_active).scale(0.96)
            }
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(icons::icon(icon_markup, 12.0, move || {
            if danger {
                theme().destructive
            } else {
                theme().secondary
            }
        }))
        .child(
            text(label)
                .text_size(px(12.0))
                .line_height(safe_line_height(12.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || {
                    if danger {
                        theme().destructive
                    } else {
                        theme().foreground
                    }
                })
                .number_of_lines(1),
        )
}

/// Inline primary link button with trailing Apple SF external-link icon.
pub fn app_link_button(
    label: impl IntoReactive<SharedString>,
    on_press: impl Fn() + 'static,
) -> ButtonElement {
    button()
        .on_press(on_press)
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .gap(px(3.0))
        .transition()
        .duration(150.0)
        .ease_out()
        .hover(|s| s.opacity(0.8))
        .active(|s| s.opacity(0.65).scale(0.98))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .child(
            text(label)
                .text_size(px(11.0))
                .line_height(safe_line_height(11.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(ut::accent_text)
                .number_of_lines(1),
        )
        .child(icons::icon(icons::EXTERNAL_LINK_SVG, 11.0, ut::accent_text))
}

/// Inline semantic callout/alert banner matching `BadgeTone` colors.
pub fn callout_banner(
    tone: BadgeTone,
    icon_markup: &'static str,
    message: impl IntoReactive<SharedString>,
) -> View {
    let (bg, border, fg): (
        fn() -> AdaptiveColor,
        fn() -> AdaptiveColor,
        fn() -> AdaptiveColor,
    ) = match tone {
        BadgeTone::Success => (ut::success_subtle, || theme().border, ut::success),
        BadgeTone::Warning => (ut::warning_subtle, || theme().border, ut::warning),
        BadgeTone::Danger => (
            ut::danger_subtle,
            || theme().border,
            || theme().destructive,
        ),
        BadgeTone::Accent => (
            ut::accent_subtle,
            ut::accent_border,
            || theme().primary,
        ),
        BadgeTone::Neutral => (ut::row_hover, || theme().border, || theme().secondary),
    };
    view()
        .w_full()
        .px(px(12.0))
        .py(px(8.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .rounded(px(8.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .child(icons::icon(icon_markup, 14.0, fg))
        .child(
            text(message)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(12.0))
                .text_color(fg),
        )
}

/// Subtle inset section card (`rounded-10`, sidebar surface) used inside modals and forms.
pub fn section_card(title: impl IntoReactive<SharedString>, content: impl IntoElement) -> View {
    view()
        .w_full()
        .p(px(12.0))
        .gap(px(8.0))
        .rounded(px(10.0))
        .bg(move || theme().sidebar)
        .border_1()
        .border_color(move || theme().border)
        .child(
            text(title)
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(content)
}

/// Subtle inset section card with a custom header element.
pub fn section_card_header(header: impl IntoElement, content: impl IntoElement) -> View {
    view()
        .w_full()
        .p(px(12.0))
        .gap(px(8.0))
        .rounded(px(10.0))
        .bg(move || theme().sidebar)
        .border_1()
        .border_color(move || theme().border)
        .child(header)
        .child(content)
}

/// Apple-style toggle switch matching GPUI `components::toggle` (34×20, 16px thumb) and `mio-proxy/AppleUI`.
pub fn app_switch(
    checked: impl Fn() -> bool + 'static,
    a11y_label: impl Into<SharedString>,
    on_change: impl Fn(bool) + 'static,
) -> SwitchElement {
    let label: SharedString = a11y_label.into();
    switch()
        .checked(checked)
        .accessibility_label(Some(label))
        .on_change(move |next: &bool| on_change(*next))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .track_class("w-[36px] h-[22px] rounded-full bg-track-off flex flex-row items-center px-[3px] transition-colors duration-200 checked:bg-track-on disabled:opacity-45")
        .thumb_class("w-[16px] h-[16px] rounded-full bg-thumb shadow-xs origin-left checked:origin-right active:scale-x-125 transition-transform duration-200 checked:translate-x-[14px]")
}

/// Compact Apple toggle switch for dense card headers (MCP / Skills / pill toggles).
pub fn app_switch_sm(
    checked: impl Fn() -> bool + 'static,
    a11y_label: impl Into<SharedString>,
    on_change: impl Fn(bool) + 'static,
) -> SwitchElement {
    let label: SharedString = a11y_label.into();
    switch()
        .checked(checked)
        .accessibility_label(Some(label))
        .on_change(move |next: &bool| on_change(*next))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .track_class("w-[32px] h-[18px] rounded-full bg-track-off flex flex-row items-center px-[2px] transition-colors duration-200 checked:bg-track-on disabled:opacity-45")
        .thumb_class("w-[14px] h-[14px] rounded-full bg-thumb shadow-xs origin-left checked:origin-right active:scale-x-125 transition-transform duration-200 checked:translate-x-[14px]")
}

/// Styled select dropdown wrapping `nsh_base::select` with token-styled popup and trigger.
pub fn app_select(
    items: Vec<SelectItem>,
    value: impl Fn() -> Option<SharedString> + 'static,
    placeholder: &'static str,
    a11y_label: &'static str,
    display_text: impl Fn() -> SharedString + 'static,
    on_change: impl Fn(Option<SharedString>) + 'static,
) -> SelectElement {
    select()
        .items(items)
        .value(value)
        .placeholder(Some(SharedString::from(placeholder)))
        .accessibility_label(Some(SharedString::from(a11y_label)))
        .on_change(move |next: &Option<SharedString>| on_change(next.clone()))
        .offset(px(4.0))
        .popup_style(|s| {
            s.p_1()
                .max_h(px(280.0))
                .rounded(move || theme().radius)
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().popover)
                .shadow_md()
        })
        .item_class("rounded-md hover:bg-accent focus:bg-accent selected:bg-accent-subtle selected:text-accent-text selected:font-medium disabled:opacity-50")
        .render_item(|entry: &SelectEntry| {
            view()
                .h(px(28.0))
                .px(px(8.0))
                .flex_row()
                .items_center()
                .child(
                    text(entry.title.clone())
                        .text_size(px(12.0))
                        .line_height(safe_line_height(12.0))
                        .text_color(move || theme().popover_foreground)
                        .number_of_lines(1),
                )
        })
        .trigger(
            view()
                .h(px(32.0))
                .px(px(10.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .rounded(move || theme().radius)
                .border_1()
                .border_color(move || theme().input)
                .bg(move || theme().card)
                .cursor(nsh_core::Cursor::Pointer)
                .transition()
                .duration(150.0)
                .ease_out()
                .hover(|s| s.border_color(ut::card_border_hover))
                .focus_within(|s| s.border_color(move || theme().ring))
                .child(
                    text(display_text)
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(12.0))
                        .line_height(safe_line_height(12.0))
                        .text_color(move || theme().foreground)
                        .number_of_lines(1),
                )
                .child(icons::icon(icons::CHEVRON_DOWN_SVG, 13.0, || {
                    theme().muted_foreground
                })),
        )
}

/// Reusable searchable dropdown combobox with typing filter, optional group headers,
/// and a built-in `×` clear button when a value is selected.
pub fn app_combobox(
    items: impl Fn() -> Vec<SelectItem> + 'static,
    value: impl Fn() -> Option<SharedString> + 'static,
    placeholder: impl Fn() -> Option<SharedString> + 'static,
    empty_text: impl IntoReactive<SharedString>,
    a11y_label: &'static str,
    on_change: impl Fn(Option<SharedString>) + 'static,
) -> ComboboxElement {
    combobox()
        .items(items)
        .multiple(false)
        .filterable(true)
        .cleanable(true)
        .value(move || Some(value().into_iter().collect::<Vec<SharedString>>()))
        .on_change(move |vals: &Vec<SharedString>| on_change(vals.first().cloned()))
        .placeholder(placeholder)
        .accessibility_label(Some(SharedString::from(a11y_label)))
        .clear_button_accessibility_label(Some(SharedString::from("Clear selection")))
        .w_full()
        .h(px(32.0))
        .px(px(8.0))
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().input)
        .bg(move || theme().card)
        .transition()
        .duration(150.0)
        .ease_out()
        .hover(|s| s.border_color(ut::card_border_hover))
        .focus_within(|s| s.border_color(move || theme().ring))
        .input_class("flex-1 min-w-0 h-full px-0.5 text-[12px] font-normal text-foreground placeholder:text-placeholder")
        .clear_button_class("w-[20px] h-[20px] rounded shrink-0 flex flex-row items-center justify-center hover:bg-accent")
        .clear_button(icons::icon(icons::X_SVG, 11.5, || theme().muted_foreground))
        .trigger_button(
            view()
                .size(px(20.0))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .justify_center()
                .child(icons::icon(icons::CHEVRON_DOWN_SVG, 13.0, || {
                    theme().muted_foreground
                })),
        )
        .offset(px(4.0))
        .popup_style(|s| {
            s.p_1()
                .min_w(px(210.0))
                .max_h(px(280.0))
                .rounded(move || theme().radius)
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().popover)
                .shadow_md()
        })
        .item_class("rounded-md hover:bg-accent focus:bg-accent selected:bg-accent-subtle selected:text-accent-text selected:font-medium disabled:opacity-50")
        .render_item(|entry: &SelectEntry| {
            view()
                .h(px(28.0))
                .px(px(8.0))
                .flex_row()
                .items_center()
                .child(
                    text(entry.title.clone())
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(12.0))
                        .line_height(safe_line_height(12.0))
                        .text_color(move || theme().popover_foreground)
                        .number_of_lines(1),
                )
        })
        .render_group(|g: &SelectGroup| {
            view()
                .px(px(8.0))
                .pt(px(6.0))
                .pb(px(2.0))
                .child(
                    text(g.title.clone())
                        .text_size(px(11.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(move || theme().muted_foreground)
                        .number_of_lines(1),
                )
        })
        .empty(
            view()
                .h(px(36.0))
                .px(px(10.0))
                .flex_row()
                .items_center()
                .justify_center()
                .child(
                    text(empty_text)
                        .text_size(px(12.0))
                        .line_height(safe_line_height(12.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}

/// Segmented tab bar wrapping `nsh_base::tabs` with a native sliding pill indicator.
pub fn segmented_tabs<T: Copy + PartialEq + 'static>(
    id_prefix: &'static str,
    items: Vec<(T, SharedString)>,
    current: impl Fn() -> T + Copy + 'static,
    on_select: impl Fn(T) + Copy + 'static,
) -> impl IntoElement {
    segmented_tabs_inner(id_prefix, items, current, on_select, false)
}

/// Full-width segmented tab bar distributing tabs evenly across the container width.
pub fn segmented_tabs_full<T: Copy + PartialEq + 'static>(
    id_prefix: &'static str,
    items: Vec<(T, SharedString)>,
    current: impl Fn() -> T + Copy + 'static,
    on_select: impl Fn(T) + Copy + 'static,
) -> impl IntoElement {
    segmented_tabs_inner(id_prefix, items, current, on_select, true)
}

fn segmented_tabs_inner<T: Copy + PartialEq + 'static>(
    id_prefix: &'static str,
    items: Vec<(T, SharedString)>,
    current: impl Fn() -> T + Copy + 'static,
    on_select: impl Fn(T) + Copy + 'static,
    full_width: bool,
) -> impl IntoElement {
    let mut bar = tabs()
        .orientation(Axis::Horizontal)
        .flex_row()
        .flex_shrink_0()
        .style_when(full_width, |s| s.w_full())
        .style_when(!full_width, |s| s.self_start())
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(ut::tab_bar)
        .border_1()
        .border_color(move || theme().border)
        .indicator_style(|s| {
            s.top(px(2.0))
                .bottom(px(2.0))
                .rounded(px(6.0))
                .bg(ut::tab_active)
                .shadow_xs()
        });

    for (idx, (val, label)) in items.into_iter().enumerate() {
        let is_selected = move || current() == val;
        bar = bar.child(
            tab()
                .test_id(&format!("{id_prefix}-tab-{idx}"))
                .selected(is_selected)
                .on_press(move |_: &()| on_select(val))
                .h(px(28.0))
                .px(px(12.0))
                .flex_row()
                .style_when(full_width, |s| s.flex_1().min_w(px(0.0)))
                .style_when(!full_width, |s| s.flex_shrink_0())
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .transition()
                .duration(150.0)
                .ease_out()
                .active(|s| s.scale(0.97))
                .hover(move |s| {
                    s.bg(move || {
                        if is_selected() {
                            AdaptiveColor::TRANSPARENT
                        } else {
                            ut::row_hover()
                        }
                    })
                })
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .child(
                    text(label)
                        .text_size(px(12.0))
                        .line_height(safe_line_height(12.0))
                        .font_weight(FontWeight::NORMAL)
                        .style_when(is_selected, |s| s.font_weight(FontWeight::SEMIBOLD))
                        .text_color(move || {
                            if is_selected() {
                                theme().foreground
                            } else {
                                theme().secondary
                            }
                        })
                        .number_of_lines(1),
                ),
        );
    }
    bar
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

/// Compact pill badge with guaranteed vertical centering and non-shrinking width.
pub fn badge(label: impl IntoReactive<SharedString>, tone: BadgeTone) -> View {
    let (bg, fg) = match tone {
        BadgeTone::Neutral => (ut::row_hover as fn() -> AdaptiveColor, (|| theme().secondary) as fn() -> AdaptiveColor),
        BadgeTone::Accent => (ut::accent_subtle as fn() -> AdaptiveColor, ut::accent_text as fn() -> AdaptiveColor),
        BadgeTone::Success => (ut::success_subtle as fn() -> AdaptiveColor, ut::success as fn() -> AdaptiveColor),
        BadgeTone::Warning => (ut::warning_subtle as fn() -> AdaptiveColor, ut::warning as fn() -> AdaptiveColor),
        BadgeTone::Danger => (ut::danger_subtle as fn() -> AdaptiveColor, (|| theme().destructive) as fn() -> AdaptiveColor),
    };
    view()
        .h(px(20.0))
        .px(px(8.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .bg(bg)
        .style_when(move || tone == BadgeTone::Neutral, |s| {
            s.border_1().border_color(move || theme().border)
        })
        .child(
            text(label)
                .text_size(px(11.0))
                .line_height(safe_line_height(11.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(fg)
                .number_of_lines(1),
        )
}

/// Standard surface card matching GPUI workbench styling (`rounded-12`, `shadow_xs`).
pub fn card() -> View {
    view()
        .w_full()
        .min_w(px(0.0))
        .p(px(16.0))
        .gap(px(12.0))
        .rounded(px(12.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .shadow_xs()
}

/// Clickable surface card with pointer cursor, smooth color transition,
/// hover background/border/shadow elevation, and subtle press feedback.
pub fn interactive_card() -> View {
    view()
        .w_full()
        .min_w(px(0.0))
        .p(px(12.0))
        .gap(px(8.0))
        .rounded(px(10.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .shadow_xs()
        .cursor(nsh_core::Cursor::Pointer)
        .transition()
        .duration(150.0)
        .ease_out()
        .hover(|s| {
            s.bg(ut::card_hover)
                .border_color(ut::card_border_hover)
                .shadow_sm()
        })
        .active(|s| s.opacity(0.96).scale(0.992))
}

/// Neutral pill badge with a 6px semantic status dot (GPUI `BadgeKind::Success` style).
pub fn status_dot_badge(
    label: impl IntoReactive<SharedString>,
    dot_color: impl Fn() -> AdaptiveColor + 'static,
) -> View {
    view()
        .h(px(20.0))
        .px(px(8.0))
        .flex_row()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(6.0))
        .bg(ut::row_hover)
        .border_1()
        .border_color(move || theme().border)
        .child(
            view()
                .size(px(6.0))
                .flex_shrink_0()
                .rounded_full()
                .bg(dot_color),
        )
        .child(
            text(label)
                .text_size(px(11.0))
                .line_height(safe_line_height(11.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || theme().secondary)
                .number_of_lines(1),
        )
}

/// Segmented tab bar with optional leading SVG icons and optional red notification dots.
pub fn segmented_tabs_icons<T: Copy + PartialEq + 'static>(
    id_prefix: &'static str,
    items: Vec<(T, Option<&'static str>, SharedString, bool)>,
    current: impl Fn() -> T + Copy + 'static,
    on_select: impl Fn(T) + Copy + 'static,
) -> impl IntoElement {
    let mut bar = tabs()
        .orientation(Axis::Horizontal)
        .flex_row()
        .flex_shrink_0()
        .self_start()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(ut::tab_bar)
        .border_1()
        .border_color(move || theme().border)
        .indicator_style(|s| {
            s.top(px(2.0))
                .bottom(px(2.0))
                .rounded(px(6.0))
                .bg(ut::tab_active)
                .shadow_xs()
        });

    for (idx, (val, icon_opt, label, show_dot)) in items.into_iter().enumerate() {
        let is_selected = move || current() == val;
        let mut t_el = tab()
            .test_id(&format!("{id_prefix}-tab-{idx}"))
            .selected(is_selected)
            .on_press(move |_: &()| on_select(val))
            .h(px(28.0))
            .px(px(12.0))
            .flex_row()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .rounded(px(6.0))
            .transition()
            .duration(150.0)
            .ease_out()
            .active(|s| s.scale(0.97))
            .hover(move |s| {
                s.bg(move || {
                    if is_selected() {
                        AdaptiveColor::TRANSPARENT
                    } else {
                        ut::row_hover()
                    }
                })
            })
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring));
        if let Some(svg_markup) = icon_opt {
            t_el = t_el.child(icons::icon(svg_markup, 14.0, move || {
                if is_selected() {
                    ut::accent_text()
                } else {
                    theme().muted_foreground
                }
            }));
        }
        t_el = t_el.child(
            text(label)
                .text_size(px(12.0))
                .line_height(safe_line_height(12.0))
                .font_weight(FontWeight::NORMAL)
                .style_when(is_selected, |s| s.font_weight(FontWeight::SEMIBOLD))
                .text_color(move || {
                    if is_selected() {
                        theme().foreground
                    } else {
                        theme().secondary
                    }
                })
                .number_of_lines(1),
        );
        if show_dot {
            t_el = t_el.child(
                view()
                    .size(px(6.0))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(move || theme().destructive),
            );
        }
        bar = bar.child(t_el);
    }
    bar
}

/// Apple-style grouped settings card with external title/subtitle and hairline-divided rows.
pub fn settings_card(
    title: impl IntoReactive<SharedString>,
    subtitle: Option<SharedString>,
    rows: Vec<View>,
) -> View {
    let mut header = view().w_full().px(px(4.0)).gap(px(2.0)).child(
        text(title)
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || theme().foreground),
    );
    if let Some(sub) = subtitle {
        header = header.child(
            text(sub)
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        );
    }

    let mut box_view = view()
        .w_full()
        .min_w(px(0.0))
        .rounded(px(12.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .shadow_xs()
        .overflow_hidden();

    for (idx, row) in rows.into_iter().enumerate() {
        if idx > 0 {
            box_view = box_view.child(
                view()
                    .w_full()
                    .h(px(1.0))
                    .bg(move || theme().border),
            );
        }
        box_view = box_view.child(row);
    }

    view().w_full().min_w(px(0.0)).gap(px(8.0)).child(header).child(box_view)
}

/// Single hairline-delimited row inside [`settings_card`].
pub fn settings_row(
    title: impl IntoReactive<SharedString>,
    desc: impl IntoReactive<SharedString>,
    control: impl IntoElement,
) -> View {
    view()
        .w_full()
        .min_h(px(52.0))
        .px(px(16.0))
        .py(px(12.0))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(
                    text(title)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(move || theme().foreground)
                        .number_of_lines(1),
                )
                .child(
                    text(desc)
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground)
                        .number_of_lines(2),
                ),
        )
        .child(view().flex_shrink_0().child(control))
}

/// Structured bordered table card with tinted header row and 1px hairline-divided rows.
pub fn table_card(header: View, rows: Vec<View>) -> View {
    let mut table = view()
        .w_full()
        .min_w(px(0.0))
        .rounded(px(12.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .shadow_xs()
        .overflow_hidden()
        .child(
            view()
                .w_full()
                .bg(ut::table_header)
                .border_b_1()
                .border_color(move || theme().border)
                .child(header),
        );

    for (idx, row) in rows.into_iter().enumerate() {
        if idx > 0 {
            table = table.child(view().w_full().h(px(1.0)).bg(move || theme().border));
        }
        table = table.child(row);
    }
    table
}

/// Table header cell aligned cleanly with `table_td`.
pub fn table_th(label: impl IntoReactive<SharedString>, width: Option<f32>, right: bool) -> View {
    let mut v = view()
        .flex_row()
        .items_center()
        .overflow_hidden()
        .justify_start()
        .style_when(right, |s| s.justify_end());
    if let Some(w) = width {
        v = v.w(px(w)).min_w(px(0.0)).flex_shrink_0();
    } else {
        v = v.flex_1().min_w(px(80.0));
    }
    v.child(
        text(label)
            .min_w(px(0.0))
            .text_size(px(11.0))
            .font_weight(FontWeight::NORMAL)
            .text_color(move || theme().muted_foreground)
            .number_of_lines(1),
    )
}

/// Table body cell aligned cleanly with `table_th`.
pub fn table_td(content: impl IntoElement, width: Option<f32>, right: bool) -> View {
    let mut v = view()
        .flex_row()
        .items_center()
        .overflow_hidden()
        .justify_start()
        .style_when(right, |s| s.justify_end());
    if let Some(w) = width {
        v = v.w(px(w)).min_w(px(0.0)).flex_shrink_0();
    } else {
        v = v.flex_1().min_w(px(80.0));
    }
    v.child(content)
}

/// Clean 2-column row-paired grid keeping cards strictly 50/50 width.
pub fn grid_2col(items: Vec<View>) -> View {
    let mut col = view().w_full().min_w(px(0.0)).gap(px(12.0));
    let mut iter = items.into_iter();
    while let Some(left) = iter.next() {
        let right = iter.next();
        col = col.child(
            view()
                .w_full()
                .min_w(px(0.0))
                .flex_row()
                .gap(px(12.0))
                .child(view().flex_1().min_w(px(0.0)).child(left))
                .child(if let Some(r) = right {
                    view().flex_1().min_w(px(0.0)).child(r)
                } else {
                    view().flex_1().min_w(px(0.0))
                }),
        );
    }
    col
}

/// Native virtualized 2-column card grid powered by NSH `list` with
/// `ListViewport::Parent` (no nested scrolling) and cell recycling.
pub fn virtual_grid_2col<T, K>(
    get_items: impl Fn() -> Vec<T> + 'static,
    estimated_row_px: f32,
    key_fn: impl Fn(&T) -> K + Copy + 'static,
    render_item: impl Fn(T) -> View + Copy + 'static,
    empty_view: impl IntoElement,
) -> impl IntoElement
where
    T: Clone + 'static,
    K: std::hash::Hash + 'static,
{
    let items: Signal<Vec<T>> = signal_with(get_items(), SignalEquals::Never);
    effect(move || {
        items.set(get_items());
    });
    list(
        move || items.with(Vec::len),
        move |at| {
            dynamic(move || {
                let item = items.with(|v| v.get(at.index()).cloned());
                untracked(|| match item {
                    Some(x) => render_item(x),
                    None => view(),
                })
            })
        },
    )
    .key_at(move |i| items.with(|v| v.get(i).map(key_fn)))
    .columns(2)
    .row_gap(px(12.0))
    .column_gap(px(12.0))
    .estimated_item_size(px(estimated_row_px))
    .viewport(nsh_core::ListViewport::Parent)
    .empty(empty_view)
    .w_full()
}

/// Styled Markdown document viewer with selectable text, clickable links, and theme typography.
pub fn app_markdown_view(content: Option<SharedString>) -> impl IntoElement {
    text_view()
        .markdown(content)
        .selectable(true)
        .on_link_press(|e: &TextViewLinkPressEvent| {
            let _ = nsh_core::prelude::open_url(e.url.as_str());
        })
        .w_full()
        .min_w(px(0.0))
        .gap(px(8.0))
        .text_size(px(12.5))
        .line_height(px(19.5))
        .text_color(move || theme().foreground)
}

/// Right-side slide-over detail drawer (540px wide, matching GPUI `drawer_scaffold`).
/// Slides smoothly right-to-left on the UI thread via `motion()` (no bottom-up dialog bounce)
/// and docks cleanly below the Windows frameless caption controls.
pub fn detail_drawer(
    test_id: &'static str,
    title: impl IntoReactive<SharedString>,
    on_close: impl Fn() + Copy + 'static,
    body: impl IntoElement,
    footer: impl IntoElement,
) -> impl IntoElement {
    let backdrop_motion = motion();
    let drawer_motion = motion();
    if !reduce_motion() {
        backdrop_motion.value(MotionChannel::Opacity).set(0.0);
        let _ = backdrop_motion
            .value(MotionChannel::Opacity)
            .timing(1.0, 180.0, Easing::EaseOut);
        drawer_motion.value(MotionChannel::TranslateX).set(260.0);
        drawer_motion.value(MotionChannel::Opacity).set(0.75);
        let _ = drawer_motion.value(MotionChannel::TranslateX).timing(
            0.0,
            240.0,
            Easing::Bezier(0.16, 1.0, 0.3, 1.0),
        );
        let _ = drawer_motion
            .value(MotionChannel::Opacity)
            .timing(1.0, 180.0, Easing::EaseOut);
    }

    let tb_top = || {
        let tb = nsh_core::element::desktop::title_bar();
        tb.top.0.max(if tb.right.0 > 0.0 { 48.0 } else { 0.0 })
    };

    dialog()
        .animation(ModalAnimation::None)
        .on_cancel(on_close)
        .w_full()
        .h_full()
        .flex_1()
        .flex_row()
        .items_stretch()
        .child(
            // Full-viewport fading scrim behind the drawer
            view()
                .flex_1()
                .h_full()
                .flex_row()
                .items_stretch()
                .bg(ut::modal_backdrop)
                .bind_motion(&backdrop_motion)
                .child(view().flex_1().h_full().on_press(on_close))
                .child(
                    view()
                        .w(px(540.0))
                        .max_w(relative(0.92))
                        .h_full()
                        .flex_shrink_0()
                        .pt(move || px(tb_top()))
                        .child(
                            view()
                                .test_id(test_id)
                                .flex_1()
                                .w_full()
                                .min_h(px(0.0))
                                .bg(move || theme().popover)
                                .border_l_1()
                                .border_color(move || theme().border)
                                .style_when(move || tb_top() > 0.0, |s| {
                                    s.rounded_tl(px(10.0)).border_t_1()
                                })
                                .shadow_lg()
                                .overflow_hidden()
                                .bind_motion(&drawer_motion)
                                .child(
                                    view()
                                        .w_full()
                                        .h(px(52.0))
                                        .px(px(20.0))
                                        .flex_shrink_0()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .border_b_1()
                                        .border_color(move || theme().border)
                                        .child(
                                            text(title)
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .text_size(px(14.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(move || theme().popover_foreground)
                                                .number_of_lines(1),
                                        )
                                        .child(app_icon_button(icons::X_SVG, "Close", false, on_close)),
                                )
                                .child(
                                    scroll()
                                        .flex_1()
                                        .w_full()
                                        .min_w(px(0.0))
                                        .min_h(px(0.0))
                                        .child(
                                            view()
                                                .w_full()
                                                .min_w(px(0.0))
                                                .px(px(20.0))
                                                .pt(px(16.0))
                                                .pb(px(28.0))
                                                .gap(px(12.0))
                                                .child(body),
                                        ),
                                )
                                .child(
                                    view()
                                        .w_full()
                                        .h(px(52.0))
                                        .px(px(20.0))
                                        .flex_shrink_0()
                                        .flex_row()
                                        .items_center()
                                        .justify_end()
                                        .gap(px(8.0))
                                        .border_t_1()
                                        .border_color(move || theme().border)
                                        .bg(move || theme().sidebar)
                                        .child(footer),
                                ),
                        ),
                ),
        )
}

/// Labeled form field container.
pub fn field_group(
    label: impl IntoReactive<SharedString>,
    control: impl IntoElement,
) -> View {
    view()
        .w_full()
        .min_w(px(0.0))
        .gap(px(6.0))
        .child(
            text(label)
                .text_size(px(12.0))
                .font_weight(FontWeight::NORMAL)
                .text_color(move || theme().secondary)
                .number_of_lines(1),
        )
        .child(control)
}

/// Centered empty-state panel with SVG icon, title, and subtitle.
pub fn empty_state(
    icon_markup: &'static str,
    title: impl IntoReactive<SharedString>,
    subtitle: impl IntoReactive<SharedString>,
) -> View {
    view()
        .w_full()
        .min_w(px(0.0))
        .py(px(40.0))
        .px(px(24.0))
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .rounded(px(12.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .shadow_xs()
        .child(
            view()
                .size(px(40.0))
                .rounded(px(8.0))
                .bg(ut::row_hover)
                .items_center()
                .justify_center()
                .child(icons::icon(icon_markup, 18.0, || theme().muted_foreground)),
        )
        .child(
            text(title)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            text(subtitle)
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
}

/// Centered empty-state loading panel with smooth GPU-spinning loader.
pub fn empty_state_loading(
    title: impl IntoReactive<SharedString>,
    subtitle: impl IntoReactive<SharedString>,
) -> View {
    view()
        .w_full()
        .min_w(px(0.0))
        .py(px(40.0))
        .px(px(24.0))
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .rounded(px(12.0))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .shadow_xs()
        .child(
            view()
                .size(px(40.0))
                .rounded(px(8.0))
                .bg(ut::row_hover)
                .items_center()
                .justify_center()
                .child(icons::spinner(18.0, || theme().muted_foreground)),
        )
        .child(
            text(title)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            text(subtitle)
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
}

/// Bounded centered modal dialog with fixed header/footer and scrollable body
/// so tall forms never overflow the viewport.
pub fn modal_dialog(
    test_id: &'static str,
    title: impl IntoReactive<SharedString>,
    width_px: f32,
    max_height_px: f32,
    on_close: impl Fn() + Copy + 'static,
    body: impl IntoElement,
    footer: impl IntoElement,
) -> impl IntoElement {
    dialog()
        .animation(ModalAnimation::Fade)
        .on_cancel(on_close)
        .flex_1()
        .relative()
        .bg(ut::modal_backdrop)
        .items_center()
        .justify_center()
        .pt(px(48.0))
        .px(px(32.0))
        .pb(px(32.0))
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .left(px(0.0))
                .on_press(on_close),
        )
        .child(
            view()
                .test_id(test_id)
                .w_full()
                .max_w(px(width_px))
                .max_h(px(max_height_px))
                .min_h(px(0.0))
                .rounded(px(12.0))
                .bg(move || theme().popover)
                .border_1()
                .border_color(move || theme().border)
                .shadow_lg()
                .overflow_hidden()
                .child(
                    view()
                        .w_full()
                        .h(px(48.0))
                        .px(px(20.0))
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            text(title)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().popover_foreground)
                                .number_of_lines(1),
                        )
                        .child(app_icon_button(icons::X_SVG, "Close", false, on_close)),
                )
                .child(view().w_full().h(px(1.0)).flex_shrink_0().bg(move || theme().border))
                .child(
                    scroll()
                        .w_full()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .max_h(px((max_height_px - 102.0).max(80.0)))
                        .child(
                            view()
                                .w_full()
                                .min_w(px(0.0))
                                .px(px(20.0))
                                .pt(px(16.0))
                                .pb(px(24.0))
                                .gap(px(12.0))
                                .child(body),
                        ),
                )
                .child(view().w_full().h(px(1.0)).flex_shrink_0().bg(move || theme().border))
                .child(
                    view()
                        .w_full()
                        .h(px(52.0))
                        .px(px(20.0))
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap(px(8.0))
                        .bg(move || theme().sidebar)
                        .child(footer),
                ),
        )
}

/// Bounded centered modal dialog with fixed header, pinned subbar (e.g. tab bar),
/// scrollable body, and fixed footer matching GPUI `modal_scaffold_custom`.
#[allow(clippy::too_many_arguments)]
pub fn modal_dialog_with_subbar(
    test_id: &'static str,
    title: impl IntoReactive<SharedString>,
    width_px: f32,
    max_height_px: f32,
    on_close: impl Fn() + Copy + 'static,
    subbar: impl IntoElement,
    body: impl IntoElement,
    footer: impl IntoElement,
) -> impl IntoElement {
    dialog()
        .animation(ModalAnimation::Fade)
        .on_cancel(on_close)
        .flex_1()
        .relative()
        .bg(ut::modal_backdrop)
        .items_center()
        .justify_center()
        .pt(px(48.0))
        .px(px(32.0))
        .pb(px(32.0))
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .left(px(0.0))
                .on_press(on_close),
        )
        .child(
            view()
                .test_id(test_id)
                .w_full()
                .max_w(px(width_px))
                .h(px(max_height_px))
                .max_h(relative(1.0))
                .min_h(px(0.0))
                .rounded(px(12.0))
                .bg(move || theme().popover)
                .border_1()
                .border_color(move || theme().border)
                .shadow_lg()
                .overflow_hidden()
                .child(
                    view()
                        .w_full()
                        .h(px(48.0))
                        .px(px(20.0))
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            text(title)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().popover_foreground)
                                .number_of_lines(1),
                        )
                        .child(app_icon_button(icons::X_SVG, "Close", false, on_close)),
                )
                .child(
                    view()
                        .w_full()
                        .px(px(20.0))
                        .pb(px(12.0))
                        .flex_shrink_0()
                        .child(subbar),
                )
                .child(view().w_full().h(px(1.0)).flex_shrink_0().bg(move || theme().border))
                .child(
                    scroll()
                        .flex_1()
                        .w_full()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .child(
                            view()
                                .w_full()
                                .min_w(px(0.0))
                                .px(px(20.0))
                                .pt(px(16.0))
                                .pb(px(24.0))
                                .gap(px(12.0))
                                .child(body),
                        ),
                )
                .child(view().w_full().h(px(1.0)).flex_shrink_0().bg(move || theme().border))
                .child(
                    view()
                        .w_full()
                        .h(px(52.0))
                        .px(px(20.0))
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap(px(8.0))
                        .bg(move || theme().sidebar)
                        .child(footer),
                ),
        )
}

/// Pure geometry helper: computes the target index (`0..len`) while dragging `from_idx` by `delta_y`.
/// Advances/retreats as the dragged item's center crosses each neighbor's midpoint.
pub fn compute_reorder_target_index(
    heights: &[f32],
    gap_px: f32,
    from_idx: usize,
    delta_y: f32,
) -> usize {
    let len = heights.len();
    if len <= 1 || from_idx >= len {
        return from_idx.min(len.saturating_sub(1));
    }
    let mut start_top = 0.0_f32;
    for &h in &heights[..from_idx] {
        start_top += h.max(1.0) + gap_px;
    }
    let h_from = heights[from_idx].max(1.0);
    let dragged_center = start_top + h_from * 0.5 + delta_y;

    let mut target = from_idx;
    if delta_y > 0.0 {
        let mut y = start_top + h_from + gap_px;
        for (i, &h_raw) in heights.iter().enumerate().skip(from_idx + 1) {
            let h = h_raw.max(1.0);
            if dragged_center >= y + h * 0.5 {
                target = i;
            } else {
                break;
            }
            y += h + gap_px;
        }
    } else if delta_y < 0.0 {
        let mut y = start_top;
        for i in (0..from_idx).rev() {
            let h = heights[i].max(1.0);
            y -= gap_px + h;
            if dragged_center <= y + h * 0.5 {
                target = i;
            } else {
                break;
            }
        }
    }
    target
}

/// Computes the spring displacement (in px) for sibling `sibling_idx` while `from_idx` is dragged to `target_idx`.
pub fn compute_sibling_shift_px(
    from_idx: usize,
    target_idx: usize,
    sibling_idx: usize,
    dragged_height: f32,
    gap_px: f32,
) -> f32 {
    if sibling_idx == from_idx || from_idx == target_idx {
        return 0.0;
    }
    let step = dragged_height.max(1.0) + gap_px;
    if from_idx < target_idx && sibling_idx > from_idx && sibling_idx <= target_idx {
        -step
    } else if target_idx < from_idx && sibling_idx >= target_idx && sibling_idx < from_idx {
        step
    } else {
        0.0
    }
}

/// Clamps raw drag displacement so the dragged card stays near the list bounds (`±12px` overscroll).
pub fn clamp_drag_delta_y(heights: &[f32], gap_px: f32, from_idx: usize, delta_y: f32) -> f32 {
    let len = heights.len();
    if len <= 1 || from_idx >= len {
        return 0.0;
    }
    let mut start_top = 0.0_f32;
    for &h in &heights[..from_idx] {
        start_top += h.max(1.0) + gap_px;
    }
    let h_from = heights[from_idx].max(1.0);
    let total_h: f32 =
        heights.iter().map(|&h| h.max(1.0)).sum::<f32>() + gap_px * (len - 1) as f32;
    let min_dy = -(start_top + 12.0);
    let max_dy = (total_h - start_top - h_from) + 12.0;
    delta_y.clamp(min_dy, max_dy)
}

/// Native NSH 1:1 cursor-following vertical drag-to-reorder container.
/// - Dragged item follows the pointer 1:1 via GPU `bind_translate_y` (zero layout rebuild).
/// - Siblings spring smoothly out of the way when the dragged item crosses their midpoint.
/// - Child buttons/switches/links remain clickable because touches are claimed only after >4px vertical move.
pub fn drag_reorder_list(
    items: Vec<View>,
    gap_px: f32,
    default_item_height: f32,
    draggable: bool,
    on_reorder: impl Fn(usize, usize) + Copy + 'static,
) -> View {
    let count = items.len();
    if !draggable || count <= 1 {
        let mut col = view().w_full().min_w(px(0.0)).gap(px(gap_px));
        for item in items {
            col = col.child(item);
        }
        return col;
    }

    let dragging_idx = signal(None::<usize>);
    let active_target: Stored<Option<usize>> = stored(None);
    let heights = stored(vec![default_item_height.max(1.0); count]);
    let offsets = std::rc::Rc::new(
        (0..count)
            .map(|_| animated_value(0.0))
            .collect::<Vec<_>>(),
    );

    let mut container = view()
        .w_full()
        .min_w(px(0.0))
        .relative()
        .gap(px(gap_px));

    for (idx, item_view) in items.into_iter().enumerate() {
        let start_page_y: Stored<Option<f32>> = stored(None);
        let offsets_g = offsets.clone();
        let offsets_m = offsets.clone();
        let offsets_r = offsets.clone();
        let offsets_t = offsets.clone();

        let wrapped = view()
            .w_full()
            .min_w(px(0.0))
            .bind_translate_y(&offsets[idx])
            .z_index(move || if dragging_idx.get() == Some(idx) { 50 } else { 0 })
            .style_with(move |s| {
                if dragging_idx.get() == Some(idx) {
                    s.shadow_lg().scale(1.008).cursor(Cursor::Grabbing)
                } else {
                    s
                }
            })
            .on_layout(move |b: &Bounds<Points>| {
                let h = b.size.height.0;
                if h > 1.0 {
                    let _ = heights.try_with(|v| {
                        if let Some(slot) = v.get_mut(idx) {
                            *slot = h;
                        }
                    });
                }
            })
            .keep_touches(true)
            .claim_touches(
                TouchClaim::on_move()
                    .capture()
                    .ask(move |req: &ClaimRequest| {
                        if req.event.gesture.delta.y.0.abs() > 4.0 {
                            let _ = start_page_y
                                .try_with(|v| *v = Some(req.event.gesture.origin.y.0));
                            req.claim();
                        }
                    }),
            )
            .on_responder_grant(move |ev: &ResponderEvent| {
                let origin_y = start_page_y
                    .try_with(|v| {
                        if v.is_none() {
                            *v = Some(ev.page.y.0);
                        }
                        v.unwrap_or(ev.page.y.0)
                    })
                    .unwrap_or(ev.page.y.0);
                let dy = heights
                    .try_with(|hs| clamp_drag_delta_y(hs, gap_px, idx, ev.page.y.0 - origin_y))
                    .unwrap_or(0.0);
                offsets_g[idx].set(dy);
                dragging_idx.set(Some(idx));
                let _ = active_target.try_with(|t| *t = Some(idx));
            })
            .on_responder_move(move |ev: &ResponderEvent| {
                let origin_y = start_page_y
                    .try_with(|v| v.unwrap_or(ev.page.y.0))
                    .unwrap_or(ev.page.y.0);
                let Some((dy, next_target, dragged_h)) = heights
                    .try_with(|hs| {
                        let dy = clamp_drag_delta_y(hs, gap_px, idx, ev.page.y.0 - origin_y);
                        let target = compute_reorder_target_index(hs, gap_px, idx, dy);
                        let dh = hs.get(idx).copied().unwrap_or(default_item_height);
                        (dy, target, dh)
                    })
                else {
                    return;
                };
                offsets_m[idx].set(dy);

                let changed = active_target
                    .try_with(|cur| {
                        if *cur == Some(next_target) {
                            false
                        } else {
                            *cur = Some(next_target);
                            true
                        }
                    })
                    .unwrap_or(false);

                if changed {
                    let spring = Spring::from_stiffness(420.0).damping_ratio(0.9);
                    let no_motion = reduce_motion();
                    for (j, anim) in offsets_m.iter().enumerate() {
                        if j == idx {
                            continue;
                        }
                        let shift = compute_sibling_shift_px(idx, next_target, j, dragged_h, gap_px);
                        if no_motion {
                            anim.set(shift);
                        } else {
                            let _ = anim.spring(shift, spring);
                        }
                    }
                }
            })
            .on_responder_release(move |_: &ResponderEvent| {
                let _ = start_page_y.try_with(|v| *v = None);
                let target = active_target
                    .try_with(|t| t.take())
                    .flatten();
                dragging_idx.set(None);
                if let Some(to_idx) = target
                    && to_idx != idx
                {
                    for anim in offsets_r.iter() {
                        anim.set(0.0);
                    }
                    on_reorder(idx, to_idx);
                } else {
                    let spring = Spring::from_stiffness(420.0).damping_ratio(0.9);
                    let no_motion = reduce_motion();
                    for anim in offsets_r.iter() {
                        if no_motion {
                            anim.set(0.0);
                        } else {
                            let _ = anim.spring(0.0, spring);
                        }
                    }
                }
            })
            .on_responder_terminate(move |_: &ResponderEvent| {
                let _ = start_page_y.try_with(|v| *v = None);
                let _ = active_target.try_with(|t| *t = None);
                dragging_idx.set(None);
                let spring = Spring::from_stiffness(420.0).damping_ratio(0.9);
                let no_motion = reduce_motion();
                for anim in offsets_t.iter() {
                    if no_motion {
                        anim.set(0.0);
                    } else {
                        let _ = anim.spring(0.0, spring);
                    }
                }
            })
            .child(item_view);
        container = container.child(wrapped);
    }

    container
}

#[cfg(test)]
mod drag_reorder_tests {
    use super::*;

    #[test]
    fn compute_target_index_handles_equal_and_variable_heights() {
        let eq = [60.0, 60.0, 60.0];
        let gap = 10.0;
        assert_eq!(compute_reorder_target_index(&eq, gap, 0, 20.0), 0);
        assert_eq!(compute_reorder_target_index(&eq, gap, 0, 75.0), 1);
        assert_eq!(compute_reorder_target_index(&eq, gap, 0, 150.0), 2);
        assert_eq!(compute_reorder_target_index(&eq, gap, 2, -75.0), 1);
        assert_eq!(compute_reorder_target_index(&eq, gap, 2, -150.0), 0);

        let var = [60.0, 120.0, 80.0];
        // start_top(0)=0, center(0)=30; item 1=[70..190], mid=130 -> delta=105 crosses mid
        assert_eq!(compute_reorder_target_index(&var, gap, 0, 95.0), 0);
        assert_eq!(compute_reorder_target_index(&var, gap, 0, 105.0), 1);
        // item 2=[200..280], mid=240 -> delta=215 crosses mid
        assert_eq!(compute_reorder_target_index(&var, gap, 0, 215.0), 2);
    }

    #[test]
    fn sibling_shift_moves_only_items_between_from_and_target() {
        // Drag 0 -> 2 (dragged_h=60, gap=10 -> step=70)
        assert_eq!(compute_sibling_shift_px(0, 2, 0, 60.0, 10.0), 0.0);
        assert_eq!(compute_sibling_shift_px(0, 2, 1, 60.0, 10.0), -70.0);
        assert_eq!(compute_sibling_shift_px(0, 2, 2, 60.0, 10.0), -70.0);
        assert_eq!(compute_sibling_shift_px(0, 2, 3, 60.0, 10.0), 0.0);

        // Drag 3 -> 1
        assert_eq!(compute_sibling_shift_px(3, 1, 0, 60.0, 10.0), 0.0);
        assert_eq!(compute_sibling_shift_px(3, 1, 1, 60.0, 10.0), 70.0);
        assert_eq!(compute_sibling_shift_px(3, 1, 2, 60.0, 10.0), 70.0);
        assert_eq!(compute_sibling_shift_px(3, 1, 3, 60.0, 10.0), 0.0);
    }

    #[test]
    fn clamp_drag_delta_respects_list_bounds_with_overscroll() {
        let hs = [60.0, 100.0, 80.0];
        let gap = 10.0; // total = 260
        assert_eq!(clamp_drag_delta_y(&hs, gap, 0, -100.0), -12.0);
        assert_eq!(clamp_drag_delta_y(&hs, gap, 0, 500.0), 212.0);
        assert_eq!(clamp_drag_delta_y(&hs, gap, 2, 100.0), 12.0);
        assert_eq!(clamp_drag_delta_y(&hs, gap, 2, -500.0), -192.0);
    }
}

/// Floating transient toast banner positioned in bottom-right of the shell.
pub fn toast_bar(
    message: impl IntoReactive<SharedString>,
    is_error: impl Fn() -> bool + Copy + 'static,
    on_dismiss: impl Fn() + 'static,
) -> View {
    view()
        .test_id("toast-banner")
        .absolute()
        .bottom(px(16.0))
        .right(px(20.0))
        .max_w(px(420.0))
        .min_h(px(36.0))
        .px(px(12.0))
        .py(px(8.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .rounded(px(10.0))
        .bg(move || theme().popover)
        .border_1()
        .border_color(move || {
            if is_error() {
                theme().destructive
            } else {
                theme().border
            }
        })
        .shadow_md()
        .child(dynamic(move || {
            let err = is_error();
            untracked(|| {
                icons::icon(
                    if err {
                        icons::ALERT_SVG
                    } else {
                        icons::CHECK_SVG
                    },
                    14.0,
                    move || {
                        if err {
                            theme().destructive
                        } else {
                            ut::success()
                        }
                    },
                )
            })
        }))
        .child(
            text(message)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(12.0))
                .text_color(move || theme().popover_foreground)
                .number_of_lines(2),
        )
        .child(app_icon_button(icons::X_SVG, "Dismiss", false, on_dismiss))
}

#[cfg(test)]
mod line_height_tests {
    use super::*;

    #[test]
    fn safe_line_height_prevents_descender_clipping() {
        for size in [10.0, 10.5, 11.0, 11.5, 12.0, 12.5, 13.0, 13.5, 15.5, 16.0] {
            let lh = safe_line_height(size).0;
            assert!(
                lh >= size * 1.44,
                "safe_line_height({size}) = {lh} must be >= {}",
                size * 1.44
            );
        }
    }

    #[test]
    fn truncate_utf8_preview_respects_cjk_and_newlines() {
        let short = "hello 世界";
        assert_eq!(truncate_utf8_preview(short, 64), (short, false));

        let cjk = "你好世界测试文本";
        let (sliced, trunc) = truncate_utf8_preview(cjk, 7);
        assert!(trunc);
        assert_eq!(sliced, "你好");

        let md = format!("{}\nsecond line\n{}", "a".repeat(80), "b".repeat(40));
        let (snapped, trunc2) = truncate_utf8_preview(&md, 100);
        assert!(trunc2);
        assert!(snapped.ends_with("second line"), "got: {snapped:?}");
    }

    #[test]
    fn safe_code_fence_handles_embedded_backticks_and_truncation() {
        let raw = "before\n```\ninside\n```\nafter";
        let (fenced, trunc) = safe_code_fence("md", raw, 1024);
        assert!(!trunc);
        assert!(fenced.starts_with("````md\n"));
        assert!(fenced.ends_with("\n````"));

        let huge = "x".repeat(500);
        let (fenced2, trunc2) = safe_code_fence("json", &huge, 100);
        assert!(trunc2);
        assert!(fenced2.contains("… (truncated)"));
    }
}
