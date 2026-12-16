//! Multi-line text editor backed by `gpui-kit`'s `Textarea` / `TextareaState`.

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    Render, ScrollHandle, Styled, Window, div, prelude::*, px, relative,
};
use gpui_kit::component::{
    ActiveTheme as _,
    input::{InputEvent, Textarea, TextareaState},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyntaxMode {
    #[default]
    Plain,
    Json,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextAreaEvent {
    Change(String),
    Escape,
}

pub struct TextArea {
    pub focus_handle: FocusHandle,
    pub scroll_handle: ScrollHandle,
    pub content: String,
    pub placeholder: String,
    pub max_lines: usize,
    pub soft_wrap: bool,
    pub read_only: bool,
    pub borderless: bool,
    pub syntax_mode: SyntaxMode,
    pub error_location: Option<(usize, usize)>,
    pending_sync: bool,
    pub state: Option<Entity<TextareaState>>,
    initial_focus_handle: FocusHandle,
    synced_soft_wrap: bool,
    synced_rows: usize,
    _subscription: Option<gpui::Subscription>,
    _keystroke_sub: Option<gpui::Subscription>,
}

impl gpui::EventEmitter<TextAreaEvent> for TextArea {}

impl TextArea {
    pub fn new(placeholder: impl Into<String>, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        Self {
            focus_handle: focus_handle.clone(),
            initial_focus_handle: focus_handle,
            scroll_handle: ScrollHandle::new(),
            content: String::new(),
            placeholder: placeholder.into(),
            max_lines: 14,
            soft_wrap: true,
            read_only: false,
            borderless: true,
            syntax_mode: SyntaxMode::Plain,
            error_location: None,
            pending_sync: false,
            state: None,
            synced_soft_wrap: true,
            synced_rows: 14,
            _subscription: None,
            _keystroke_sub: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.content = text.into();
        self.pending_sync = true;
        cx.emit(TextAreaEvent::Change(self.content.clone()));
        cx.notify();
    }

    pub fn set_text_silent(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.content = text.into();
        self.pending_sync = true;
        cx.notify();
    }

    pub fn set_max_lines(&mut self, lines: usize, cx: &mut Context<Self>) {
        self.max_lines = lines.max(1);
        cx.notify();
    }

    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        self.read_only = read_only;
        if let Some(state) = &self.state {
            state.update(cx, |s, cx| s.set_readonly(read_only, cx));
        }
        cx.notify();
    }

    pub fn set_borderless(&mut self, borderless: bool, cx: &mut Context<Self>) {
        self.borderless = borderless;
        cx.notify();
    }

    pub fn set_soft_wrap(&mut self, soft_wrap: bool, cx: &mut Context<Self>) {
        self.soft_wrap = soft_wrap;
        cx.notify();
    }

    pub fn set_syntax_mode(&mut self, mode: SyntaxMode, cx: &mut Context<Self>) {
        self.syntax_mode = mode;
        cx.notify();
    }

    pub fn set_error_location(&mut self, loc: Option<(usize, usize)>, cx: &mut Context<Self>) {
        self.error_location = loc;
        cx.notify();
    }

    pub fn start_blink(&mut self, _cx: &mut Context<Self>) {}

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        if let Some(state) = &self.state {
            state.read(cx).presentation().focus_handle().focus(window, cx);
        } else {
            self.focus_handle.focus(window, cx);
        }
    }
}

impl Focusable for TextArea {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn mono_font_family() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(target_os = "windows") {
        "Consolas"
    } else {
        "monospace"
    }
}

impl Render for TextArea {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = match &self.state {
            Some(state) => {
                if self.pending_sync {
                    self.pending_sync = false;
                    if state.read(cx).value() != self.content.as_str() {
                        state.update(cx, |s, cx| {
                            s.set_value(self.content.clone(), window, cx);
                        });
                    }
                }
                let pres = state.read(cx).presentation();
                if pres.placeholder().as_str() != self.placeholder.as_str() {
                    state.update(cx, |s, cx| {
                        s.set_placeholder(self.placeholder.clone(), window, cx);
                    });
                }
                if pres.is_readonly() != self.read_only {
                    state.update(cx, |s, cx| {
                        s.set_readonly(self.read_only, cx);
                    });
                }
                if self.synced_soft_wrap != self.soft_wrap {
                    self.synced_soft_wrap = self.soft_wrap;
                    state.update(cx, |s, cx| {
                        s.set_soft_wrap(self.soft_wrap, window, cx);
                    });
                }
                if self.synced_rows != self.max_lines {
                    self.synced_rows = self.max_lines;
                    state.update(cx, |s, cx| {
                        s.set_rows(self.max_lines, cx);
                    });
                }
                state.clone()
            }
            None => {
                let content = self.content.clone();
                let placeholder = self.placeholder.clone();
                let read_only = self.read_only;
                let soft_wrap = self.soft_wrap;
                let rows = self.max_lines.max(1);
                self.synced_soft_wrap = soft_wrap;
                self.synced_rows = rows;

                let state = cx.new(|cx| {
                    let mut s = TextareaState::new(window, cx)
                        .placeholder(placeholder)
                        .default_value(content)
                        .soft_wrap(soft_wrap)
                        .rows(rows);
                    s.set_readonly(read_only, cx);
                    s
                });

                self.pending_sync = false;
                let sub = cx.subscribe(&state, move |this, state, event: &InputEvent, cx| {
                    if let InputEvent::Change = event {
                        let val = state.read(cx).value().to_string();
                        this.content = val.clone();
                        this.pending_sync = false;
                        cx.emit(TextAreaEvent::Change(val));
                    }
                });

                let entity = cx.entity().clone();
                let focus_handle = state.read(cx).presentation().focus_handle().clone();
                let key_sub = cx.intercept_keystrokes({
                    let focus_handle = focus_handle.clone();
                    let entity = entity.clone();
                    move |event, window, cx| {
                        if focus_handle.is_focused(window)
                            && event.keystroke.key.as_str() == "escape"
                        {
                            entity.update(cx, |_, cx| cx.emit(TextAreaEvent::Escape));
                        }
                    }
                });

                if self.initial_focus_handle.is_focused(window) {
                    state.update(cx, |s, cx| s.focus(window, cx));
                }

                self.focus_handle = focus_handle;
                self._subscription = Some(sub);
                self._keystroke_sub = Some(key_sub);
                self.state = Some(state.clone());

                state
            }
        };

        let is_focused = state.read(cx).presentation().focus_handle().is_focused(window);
        let focus_ring = cx.theme().ring;

        div()
            .id(("text_area_wrapper", cx.entity_id()))
            .size_full()
            .when(self.syntax_mode == SyntaxMode::Json, |d| {
                d.font_family(mono_font_family()).text_size(px(12.5))
            })
            .when(!self.borderless && is_focused, |d| {
                d.rounded(px(8.0)).border_1().border_color(focus_ring)
            })
            .child(
                Textarea::new(&state)
                    .appearance(false)
                    .bordered(false)
                    .readonly(self.read_only)
                    .w_full()
                    .h(relative(1.0)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syntax_mode_defaults_to_plain() {
        assert_eq!(SyntaxMode::default(), SyntaxMode::Plain);
    }

    #[test]
    fn text_area_event_variants_and_font_family() {
        let ch = TextAreaEvent::Change("{\"a\":1}".to_string());
        assert_eq!(ch, TextAreaEvent::Change("{\"a\":1}".to_string()));
        assert_ne!(ch, TextAreaEvent::Escape);
        assert!(!mono_font_family().is_empty());
    }
}
