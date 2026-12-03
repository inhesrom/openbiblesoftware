//! The Note editor (#186, ADR 0010) on GPUI: a text field for a Note's text with Note
//! formatting, used by the Notes Tool's cards and the popup Note editor (#395), as the egui
//! app's `shell/note_editor.rs`. What its buttons and keys do to the text is
//! [`crate::note_format`]'s.
//!
//! - **Toolbar** above the field: **B**old, *I*talic, Heading, bulleted list, numbered list,
//!   block quote and link. Each acts on the selection and gives the keyboard back to the
//!   field; pressing one, or reaching one with Tab or Shift+Tab (Space or Enter presses it),
//!   does not end the editing pass. A button that would change more than it says is off, with
//!   why on hover and as its description to a screen reader.
//! - **Keys**: Ctrl+B and Ctrl+I (Cmd on macOS); Enter in a list item or quote continues it
//!   (the next number) and in an empty item ends the list; Ctrl+Enter and Esc finish
//!   ([`NoteEditorEvent::Finished`]); Tab and Shift+Tab leave the field, as in egui (the field
//!   grows with its text, so `gpui-base` never indents with Tab).
//! - **Undo**: each toolbar or shortcut change is one step of the field's own undo (Ctrl+Z,
//!   Ctrl+Shift+Z; gpui-base's Ctrl+Y works too off macOS), like typing (`replace_all`).
//! - **IME**, selection and the clipboard are `gpui-base`'s text field's.
//! - **Drawn as written**: the field shows the Markdown, with headings in the strong colour and
//!   bold, bold text bold, italics slanted, markup dimmed and links and Bible references in the
//!   link colour, underlined (text decorations over the field's own text).
//! - **Leaving**: the keyboard moving out of the field and its toolbar, or a press outside
//!   them, is [`NoteEditorEvent::Left`].

use std::ops::Range;

use gpui_kit::base::input::{InputEvent, TextDecoration, Textarea, TextareaState};
use gpui_kit::base::{Button, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, EventEmitter, FocusHandle, Focusable as _, FontStyle, FontWeight, HighlightStyle,
    Hsla, KeyDownEvent, Render, Role, SharedString, Subscription, UnderlineStyle, Window, div, px,
};
use obs_model::{NoteLineKind, NoteMarkKind};

use crate::components::WithTip as _;
use crate::note_format::{Format, apply_format, format_blocked, list_continuation};
use crate::theme::{self, Look};
use crate::tokens::{radius, rgba, size, space, stroke};

/// The field's placeholder.
pub const PLACEHOLDER: &str = "Write a note…";
/// The field's accessible name.
pub const FIELD_NAME: &str = "Note";

/// What the editor tells whoever holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteEditorEvent {
    /// The text changed (typing, a toolbar button, a key, undo).
    Changed,
    /// Ctrl+Enter or Esc in the field.
    Finished,
    /// The keyboard went out of the field and its toolbar, or the pointer pressed outside them.
    Left,
}

/// A Note's text being written: the toolbar and the field, made in the window that shows it.
pub struct NoteEditor {
    state: gpui_kit::Entity<TextareaState>,
    /// The field and its toolbar: the keyboard leaving it is leaving the editor.
    container: FocusHandle,
    buttons: Vec<FocusHandle>,
    /// The text the decorations were made for, and whether in a dark Look.
    decorated: Option<(String, bool)>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<NoteEditorEvent> for NoteEditor {}

/// Char index `c` of `s` as a byte index.
fn byte_at(s: &str, c: usize) -> usize {
    s.char_indices().nth(c).map_or(s.len(), |(b, _)| b)
}

/// Byte index `b` of `s` as a char index.
fn char_at(s: &str, b: usize) -> usize {
    s.get(..b.min(s.len())).map_or(0, |p| p.chars().count())
}

impl NoteEditor {
    /// An editor over `text`, at least `rows` lines tall, growing with its text.
    pub fn new(text: &str, rows: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx)
                .auto_grow(rows, 1000)
                .placeholder(PLACEHOLDER);
            s.set_value(text.to_string(), window, cx);
            s
        });
        let container = cx.focus_handle();
        let mut subs =
            vec![
                cx.subscribe_in(&state, window, |this, _, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::Change => {
                            this.decorate(window, cx);
                            cx.emit(NoteEditorEvent::Changed);
                        }
                        InputEvent::PressEnter {
                            secondary: true, ..
                        } => cx.emit(NoteEditorEvent::Finished),
                        _ => {}
                    }
                }),
            ];
        // Another app taking the keyboard is not leaving the editor (egui keeps its focus),
        // nor is the editor no longer being drawn here (its Tab moved to another window, where
        // it is made again): the keyboard is still on it, not on something else.
        subs.push(cx.on_focus_out(&container, window, |this, _, window, cx| {
            let still = this.field_has_keyboard(window, cx)
                || this.buttons.iter().any(|b| b.is_focused(window));
            if window.is_window_active() && !still {
                cx.emit(NoteEditorEvent::Left);
            }
        }));
        let mut editor = Self {
            state,
            container,
            buttons: (0..Format::TOOLBAR.len())
                .map(|_| cx.focus_handle())
                .collect(),
            decorated: None,
            _subscriptions: subs,
        };
        editor.decorate(window, cx);
        editor
    }

    /// The text as typed.
    pub fn text(&self, cx: &gpui_kit::App) -> String {
        self.state.read(cx).value().to_string()
    }

    /// The field.
    pub fn state(&self) -> &gpui_kit::Entity<TextareaState> {
        &self.state
    }

    /// Put the keyboard in the field, the cursor at the end of the text.
    pub fn focus(&self, window: &mut Window, cx: &mut gpui_kit::App) {
        self.state.update(cx, |s, cx| {
            let end = s.value().len();
            s.set_selected_range(end..end, cx);
            s.focus(window, cx);
        });
    }

    /// Whether the keyboard is in the field or on its toolbar.
    pub fn has_keyboard(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.container.contains_focused(window, cx)
    }

    /// Whether the field itself has the keyboard.
    pub fn field_has_keyboard(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.state.read(cx).focus_handle(cx).is_focused(window)
    }

    /// The selection, in chars of the text.
    fn selection(&self, cx: &gpui_kit::App) -> Range<usize> {
        let s = self.state.read(cx);
        let text = s.value();
        let r = s.selected_range();
        char_at(&text, r.start)..char_at(&text, r.end)
    }

    /// Why `f` is off for the selection now, if it is.
    pub fn blocked(&self, f: Format, cx: &gpui_kit::App) -> Option<&'static str> {
        format_blocked(&self.text(cx), self.selection(cx), f)
    }

    /// Make `f` on the selection, as one undo step of the field, and give the keyboard back
    /// to the field.
    pub fn apply(&mut self, f: Format, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let sel = self.selection(cx);
        let (new, after) = apply_format(&text, sel, f);
        self.replace(&text, new, after, window, cx);
        self.state.update(cx, |s, cx| s.focus(window, cx));
    }

    /// Put `new` in place of `old` (one undo step) with the selection `after` (chars).
    fn replace(
        &mut self,
        old: &str,
        new: String,
        after: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if new == old {
            return;
        }
        let range = byte_at(&new, after.start)..byte_at(&new, after.end);
        self.state.update(cx, |s, cx| {
            s.replace_all(new.clone(), window, cx);
            s.set_selected_range(range, cx);
        });
        self.decorate(window, cx);
        cx.emit(NoteEditorEvent::Changed);
        cx.notify();
    }

    /// Enter at the end of a list item or quote line continues it; in an empty one it ends
    /// it. Whether it took the key.
    fn continue_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let sel = self.selection(cx);
        if !sel.is_empty() {
            return false;
        }
        let text = self.text(cx);
        let Some((new, after)) = list_continuation(&text, sel.start) else {
            return false;
        };
        self.replace(&text, new, after, window, cx);
        true
    }

    /// The keys the field leaves to its container (the container's capture listener):
    /// Ctrl+B, Ctrl+I, Ctrl+Shift+Z, Esc.
    fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        let field = self.field_has_keyboard(window, cx);
        let command = if cx.platform_info().is_mac() {
            m.platform && !m.control
        } else {
            m.control && !m.platform
        };
        match k.key.as_str() {
            "b" | "i" if field && command && !m.shift && !m.alt => {
                let f = if k.key == "b" {
                    Format::Bold
                } else {
                    Format::Italic
                };
                self.apply(f, window, cx);
                cx.stop_propagation();
            }
            // Redo is Ctrl+Shift+Z as in egui (gpui-base binds it on macOS only; Ctrl+Y
            // elsewhere stays too).
            "z" if field && command && m.shift && !m.alt && !cx.platform_info().is_mac() => {
                window.dispatch_action(Box::new(gpui_kit::base::input::Redo), cx);
                cx.stop_propagation();
            }
            "escape" if !m.modified() => {
                cx.emit(NoteEditorEvent::Finished);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    /// Recolour the field's text when it or the Look changed.
    fn decorate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        let look = theme::look(cx);
        let text = self.text(cx);
        let key = (text, look.chrome.dark);
        if self.decorated.as_ref() == Some(&key) {
            return;
        }
        let decorations = decorations(&key.0, &look);
        self.decorated = Some(key);
        self.state
            .update(cx, |s, cx| s.set_decorations(decorations, cx));
    }

    /// The toolbar's button for `f`: off, with why, where `f` would change more than it says.
    fn button(&self, i: usize, f: Format, look: &Look, cx: &mut Context<Self>) -> Button {
        let ch = look.chrome;
        let why = self.blocked(f, cx);
        let (label, child): (SharedString, gpui_kit::AnyElement) = match f.label() {
            Ok(text) => {
                let mut d = div().child(text);
                // In the display face, which has a bold and an italic (egui's `strong` and
                // `italics` labels; the Interface face has neither).
                d = match f {
                    Format::Bold => d
                        .font_family(crate::theme::DISPLAY_FAMILY)
                        .font_weight(FontWeight::BOLD),
                    Format::Italic => d.font_family(crate::theme::DISPLAY_FAMILY).italic(),
                    _ => d,
                };
                (text.into(), d.into_any_element())
            }
            Err((icon, name)) => (
                name.into(),
                icon.element(look.pt(size::ICON), rgba(ch.ink))
                    .into_any_element(),
            ),
        };
        let ring = rgba(ch.lapis);
        let tip = match why {
            Some(why) => why.to_string(),
            None => f.hint(),
        };
        let mut b = Button::new(SharedString::from(format!("note-format-{i}")))
            .accessibility_label(label)
            .track_focus(&self.buttons[i])
            .disabled(why.is_some())
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .min_w(px(look.pt(size::ROW_COMPACT)))
            .h(px(look.pt(size::CONTROL_COMPACT)))
            .px(px(look.pt(space::XXS)))
            .rounded(px(look.pt(radius::S)))
            .text_color(rgba(ch.ink))
            .border(px(look.focus_width()))
            .border_color(gpui_kit::transparent_black())
            .hover(move |s| s.bg(rgba(ch.hover)))
            .focus_visible(move |s| s.border_color(ring))
            .when(why.is_some(), |b| b.opacity(0.4))
            .with_tip(tip)
            .child(child)
            .on_click(cx.listener(move |this, _, window, cx| this.apply(f, window, cx)));
        if let Some(why) = why {
            b = b.aria_description(why);
        }
        b
    }
}

impl Render for NoteEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        self.decorate(window, cx);
        let ch = look.chrome;
        crate::components::style_text_state_as(
            &self.state,
            Role::MultilineTextInput,
            FIELD_NAME,
            &look,
            cx,
        );
        let mut toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(look.pt(space::XXS)));
        for (i, f) in Format::TOOLBAR.into_iter().enumerate() {
            toolbar = toolbar.child(self.button(i, f, &look, cx));
        }
        let focused = self.field_has_keyboard(window, cx);
        let field = div()
            .w_full()
            .min_h(px(look.pt(size::CONTROL)))
            .px(px(look.pt(space::S)))
            .py(px(look.pt(space::XS)))
            .rounded(px(look.pt(radius::S)))
            .bg(rgba(ch.field))
            .border(px(if focused {
                look.focus_width()
            } else {
                stroke::HAIR
            }))
            .border_color(if focused {
                Hsla::from(rgba(ch.lapis))
            } else {
                Hsla::from(rgba(ch.rule))
            })
            .child(Textarea::new(&self.state));
        div()
            .id("note-editor")
            .w_full()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XXS)))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                this.key_down(ev, window, cx);
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(NoteEditorEvent::Left)))
            // Enter in a list or quote continues it, before the field's own Enter (a key
            // binding, so dispatched before key listeners).
            .capture_action(
                cx.listener(|this, a: &gpui_kit::base::input::Enter, window, cx| {
                    if !a.secondary
                        && !a.shift
                        && this.field_has_keyboard(window, cx)
                        && this.continue_list(window, cx)
                    {
                        cx.stop_propagation();
                    }
                }),
            )
            .child(toolbar)
            .child(field)
            .test_support()
            .track_focus(&self.container)
    }
}

/// One format of the field's text.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look1 {
    bold: bool,
    italic: bool,
    color: Option<Hsla>,
    underline: bool,
}

/// How the field draws `text` (see the module docs): its decorations, by byte ranges.
pub fn decorations(text: &str, look: &Look) -> Vec<TextDecoration> {
    let ch = look.chrome;
    let lapis: Hsla = rgba(ch.lapis).into();
    let muted: Hsla = rgba(ch.muted).into();
    let plain = Look1 {
        bold: false,
        italic: false,
        color: None,
        underline: false,
    };
    let mut looks = vec![plain; text.len()];
    for bl in obs_engine::note_body(text) {
        let line = &bl.line;
        let src = line.source.clone();
        if let NoteLineKind::Heading(_) = line.kind {
            for l in &mut looks[src.clone()] {
                l.bold = true;
                l.color = Some(lapis);
            }
        }
        for m in &line.marks {
            let r = line.source_range(m.range.clone());
            for l in &mut looks[r] {
                match m.kind {
                    NoteMarkKind::Bold => l.bold = true,
                    NoteMarkKind::Italic => l.italic = true,
                    NoteMarkKind::Link(_) => {
                        l.color = Some(lapis);
                        l.underline = true;
                    }
                }
            }
        }
        for (r, _) in &bl.references {
            for l in &mut looks[line.source_range(r.clone())] {
                l.color = Some(lapis);
                l.underline = true;
            }
        }
        for r in line.markup() {
            for l in &mut looks[r] {
                l.color = Some(muted);
                l.underline = false;
            }
        }
    }
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..=text.len() {
        if i == text.len() || (text.is_char_boundary(i) && looks[i] != looks[start]) {
            let l = looks[start];
            if l != plain {
                out.push(TextDecoration::new(
                    start..i,
                    HighlightStyle {
                        color: l.color,
                        font_weight: l.bold.then_some(FontWeight::BOLD),
                        font_style: l.italic.then_some(FontStyle::Italic),
                        underline: l.underline.then(|| UnderlineStyle {
                            thickness: px(stroke::HAIR),
                            color: l.color,
                            wavy: false,
                        }),
                        ..HighlightStyle::default()
                    },
                ));
            }
            start = i;
        }
    }
    out
}
