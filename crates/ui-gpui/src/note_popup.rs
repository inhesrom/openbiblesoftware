//! The popup Note editor (#62, #186, on GPUI #395): a Note on the selection (the selection
//! toolbar's Note, the right-click menu's Note… and Add Note on verse, the Selection key
//! Ctrl+Shift+N), as the egui Shell's `note_editor_ui`. It opens beside the selection (below
//! it when there is room, else above it), in the window showing its Tab (#388), with the Note
//! editor (`note_editor.rs`) taking the keyboard, the Notebook it goes into (the last used
//! one first), Save (Ctrl+Enter), Open in Notes and Discard.
//!
//! It saves on a press outside it, Esc or Ctrl+Enter; the Esc it saves on is its own (no
//! window behind it closes too, #182). Nothing is saved when the text is only white space;
//! the text is saved as typed. A save that fails keeps it open with the text and the error;
//! a new revision of the Resource arriving while it is open never makes the Note quote other
//! words (#259).

use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, Bounds, Context, ElementId, Entity, FocusHandle, KeyDownEvent,
    MouseButton, Pixels, SharedString, Subscription, Window, anchored, deferred, div, point, px,
};
use obs_engine::{TabId, WindowId};
use obs_reading::{ReadingDoc, Selection};
use obs_scripture::{Passage, RefStyle, Standard, format_passage};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::icons::Icon;
use crate::note_editor::{NoteEditor, NoteEditorEvent};
use crate::theme::Look;
use crate::tokens::{rgba, size, space, text};

/// The buttons.
pub const SAVE: &str = "Save";
pub const OPEN_IN_NOTES: &str = "Open in Notes";
pub const DISCARD: &str = "Discard";
/// The Notebook drop-down's name.
pub const NOTEBOOK: &str = "Notebook";

/// The line under the buttons.
pub fn saves_hint() -> String {
    format!(
        "Saves when you click away, press Esc or {}.",
        crate::workspace::key_label("Ctrl+Enter")
    )
}

/// The popup Note editor, anchored at the selection it was opened on.
pub struct PopupNote {
    pub tab: TabId,
    /// The selection, as `annotation.note` params (resource, start_unit, start, end_unit,
    /// end, and the revision it was made in), or a `passage`.
    target: Value,
    /// "Genesis 30:3 (TB)": where the Note goes.
    pub label: String,
    pub quote: String,
    /// The text selected, whole: what a new revision of the Resource must still have at
    /// `target` for the Note to be made in it (#259).
    selected: String,
    /// The text as typed.
    pub body: String,
    /// The Notebook chosen (it becomes the last used one when the Note saves).
    pub notebook: String,
    notebooks: Vec<(String, String)>,
    /// Where the selection is in its window, followed while it is in view.
    at: Bounds<Pixels>,
    pub error: Option<String>,
    /// The editor, made in the window that shows the Tab.
    editor: Option<(AnyWindowHandle, Entity<NoteEditor>, Subscription)>,
    /// The Notebook drop-down is open.
    menu_open: bool,
    notebook_button: Option<FocusHandle>,
    items: Vec<FocusHandle>,
}

impl PopupNote {
    /// The editor, if it is made.
    pub fn editor(&self) -> Option<&Entity<NoteEditor>> {
        self.editor.as_ref().map(|(_, e, _)| e)
    }
}

/// The text selection params `target` cover in `doc`, as `selected_text` reads it; `None`
/// when `doc` has no such units or offsets.
fn text_at(doc: &ReadingDoc, target: &Value) -> Option<String> {
    let pos = |unit: &str, byte: &str| {
        let id = target[unit].as_str()?;
        let unit = doc.units.iter().position(|u| u.id.as_str() == id)?;
        let byte = usize::try_from(target[byte].as_u64()?).ok()?;
        doc.units[unit]
            .text
            .is_char_boundary(byte)
            .then_some(obs_reading::DocPos { unit, byte })
    };
    let sel = Selection {
        anchor: pos("start_unit", "start")?,
        head: pos("end_unit", "end")?,
        granularity: obs_reading::Granularity::Grapheme,
    };
    Some(obs_reading::selected_text(doc, &sel))
}

impl Shell {
    /// The popup Note editor, while it is open.
    pub fn popup_note(&self) -> Option<&PopupNote> {
        self.note_editor.as_ref()
    }

    /// Tests: the popup Note editor's Notebook, as a test sets it.
    #[cfg(feature = "test-support")]
    pub fn set_popup_notebook(&mut self, notebook: &str) {
        if let Some(ed) = self.note_editor.as_mut() {
            ed.notebook = notebook.to_string();
        }
    }

    /// A Note on Tab `tab`'s selection (the egui `annotate`'s Note): where it goes, what it
    /// quotes, opened beside the selection.
    pub(crate) fn note_on_selection(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(pane) = self.pane(tab).cloned() else {
            return;
        };
        let (target, label, quote, selected, at) = {
            let p = pane.read(cx);
            let view = p.view();
            let Some(sel) = view.selection.filter(|s| crate::reading::has_text(view, s)) else {
                return;
            };
            let doc = &view.doc;
            let Some(target) = crate::annotate::selection_params(doc, &sel) else {
                return;
            };
            let copied = obs_reading::copy_text(doc, &sel);
            let label = copied.lines().last().unwrap_or_default().to_string();
            let selected = obs_reading::selected_text(doc, &sel);
            let mut quote: String = selected.split_whitespace().collect::<Vec<_>>().join(" ");
            if quote.chars().count() > 90 {
                quote = quote.chars().take(89).collect::<String>() + "…";
            }
            let at = p.selection_bounds().unwrap_or_else(|| {
                let b = p.bounds();
                Bounds::new(
                    point(b.origin.x, b.origin.y + px(space::XXXL)),
                    gpui_kit::size(px(1.0), px(size::CONTROL_COMPACT)),
                )
            });
            (target, label, quote, selected, at)
        };
        pane.update(cx, |p, cx| {
            p.hide_toolbar();
            cx.notify();
        });
        self.open_note_editor(tab, (target, selected), label, quote, at, cx);
    }

    /// Add Note on verse (the egui `note_on_verse`): in a Bible's reading pane, a Note on the
    /// Verse's text (selected while the Note is written); elsewhere (a Commentary, a Search
    /// hit), a Note on the Standard Verse, the editor where the menu was opened (`at`).
    pub(crate) fn note_on_verse(
        &mut self,
        tab: TabId,
        native: Option<obs_scripture::Verse>,
        standard: Option<obs_scripture::Verse>,
        at: gpui_kit::Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(native) = native
            && let Some(pane) = self.pane(tab).cloned()
        {
            let sel = crate::reading::verse_selection(&pane.read(cx).view().doc, native);
            if let Some(sel) = sel {
                pane.update(cx, |p, cx| {
                    p.view_mut().selection = Some(sel);
                    cx.notify();
                });
                self.note_on_selection(tab, cx);
                return;
            }
        }
        let Some(standard) = standard else {
            return;
        };
        let label = format_passage(Passage::verse(standard), &Standard, RefStyle::Long);
        let at = Bounds::new(at, gpui_kit::size(px(1.0), px(size::CONTROL_COMPACT)));
        self.open_note_editor(
            tab,
            (json!({ "passage": label }), String::new()),
            label.clone(),
            String::new(),
            at,
            cx,
        );
    }

    /// Open the popup Note editor at `at` for a Note on `target` (`annotation.note` params: a
    /// selection, with the text selected whole, or a `passage` and no text). A Note open
    /// already is saved first; one that does not save stays, with its error.
    pub(crate) fn open_note_editor(
        &mut self,
        tab: TabId,
        (target, selected): (Value, String),
        label: String,
        quote: String,
        at: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.save_popup_note();
        if self.note_editor.is_some() {
            cx.notify();
            return;
        }
        let notebooks: Vec<(String, String)> = (self.session.notebooks().unwrap_or_default())
            .into_iter()
            .map(|n| (n.id, n.name))
            .collect();
        let notebook = match self.session.last_notebook() {
            Ok(n) => n.id,
            Err(e) => {
                self.show_toast(e, cx);
                return;
            }
        };
        self.note_editor = Some(PopupNote {
            tab,
            target,
            label,
            quote,
            selected,
            body: String::new(),
            notebook,
            notebooks,
            at,
            error: None,
            editor: None,
            menu_open: false,
            notebook_button: None,
            items: Vec::new(),
        });
        cx.notify();
    }

    /// A new revision of Resource `id` replaced the one the popup editor's selection was made
    /// in (#259). Where the new one has the same text there, the Note will be made in it;
    /// otherwise the editor says so, keeping the text, and saving is refused (the selection's
    /// `revision` is the old one).
    pub(crate) fn note_editor_replaced(&mut self, id: &str) {
        let Some(ed) = self.note_editor.as_ref() else {
            return;
        };
        if ed.target["resource"].as_str() != Some(id) {
            return;
        }
        // The one shared read of the new revision (the egui Shell's `doc`), which its Tabs
        // have just made again.
        let doc = self.resource_doc(id).ok();
        let Some(ed) = self.note_editor.as_mut() else {
            return;
        };
        match doc {
            Some(doc) if text_at(&doc, &ed.target).as_deref() == Some(ed.selected.as_str()) => {
                ed.target["revision"] = json!(doc.manifest.content_hash);
            }
            doc => {
                let abbreviation =
                    doc.map_or_else(|| id.to_string(), |d| d.manifest.abbreviation.clone());
                ed.error = Some(format!(
                    "{abbreviation} changed while this Note was open: “{}” is no longer where it \
                     was. Copy your text, then Discard and select the text again.",
                    ed.quote
                ));
            }
        }
    }

    /// Save the popup editor's Note (nothing when it is only white space) and close it,
    /// returning the new Note's id. The text is saved as typed. A save that fails keeps it
    /// open with the error and the text.
    pub(crate) fn save_popup_note(&mut self) -> Option<String> {
        let mut ed = self.note_editor.take()?;
        if ed.body.trim().is_empty() {
            return None;
        }
        let mut params = ed.target.clone();
        params["body"] = json!(ed.body);
        params["notebook"] = json!(ed.notebook);
        match self.session.run("annotation.note", &params) {
            Ok(out) => {
                if let Some(p) = self.pane(ed.tab).cloned() {
                    self.notes.cleared_selection.push(p);
                }
                out["id"].as_str().map(String::from)
            }
            Err(e) => {
                ed.error = Some(e.to_string());
                self.note_editor = Some(ed);
                None
            }
        }
    }

    /// Save the popup Note now (its buttons, keys and a press outside it), and draw.
    fn popup_saved(&mut self, open_in_notes: bool, cx: &mut Context<Self>) {
        let id = self.save_popup_note();
        self.clear_saved_selections(cx);
        if open_in_notes && let Some(id) = id {
            self.run_toasting("notes.open", &json!({ "id": id }), cx);
        }
        cx.notify();
    }

    /// The panes whose selection a saved Note was on lose it, so its marker shows at once.
    pub(crate) fn clear_saved_selections(&mut self, cx: &mut Context<Self>) {
        for p in std::mem::take(&mut self.notes.cleared_selection) {
            p.update(cx, |p, cx| {
                p.view_mut().selection = None;
                cx.notify();
            });
        }
    }

    /// The popup editor, drawn by the window showing its Tab (`in_window`; none: the main
    /// one): its editor made with that window.
    pub(crate) fn popup_note_overlay(
        &mut self,
        in_window: Option<WindowId>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tab = self.note_editor.as_ref()?.tab;
        if self.window_showing(tab) != in_window {
            return None;
        }
        // The selection's place, followed while it is in view.
        if let Some(b) = self.pane(tab).and_then(|p| p.read(cx).selection_bounds())
            && let Some(ed) = self.note_editor.as_mut()
        {
            ed.at = b;
        }
        let editor = self.popup_editor(window, cx)?;
        let ed = self.note_editor.as_mut()?;
        let ch = look.chrome;
        let screen = window.viewport_size();
        let below = f32::from(screen.height - (ed.at.origin.y + ed.at.size.height))
            > look.pt(size::LIST_MAX);
        let current = ed
            .notebooks
            .iter()
            .find(|(id, _)| *id == ed.notebook)
            .map_or_else(String::new, |(_, n)| n.clone());
        let button = ed
            .notebook_button
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        while ed.items.len() < ed.notebooks.len() {
            ed.items.push(cx.focus_handle());
        }
        let menu_open = ed.menu_open;
        let has_text = !ed.body.trim().is_empty();
        let title = format!("Note · {}", ed.label);
        let mut card = components::popover_frame("Note editor", look)
            .w(px(look.pt(size::POPOVER)))
            .occlude()
            // A press outside it saves it (not while its Notebook list is open, as egui's).
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                if s.note_editor.as_ref().is_some_and(|e| !e.menu_open) {
                    s.popup_saved(false, cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // Esc and Ctrl+Enter anywhere in it save it (its own Esc: nothing behind closes).
            .on_key_down(cx.listener(|s, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                let command = crate::workspace::command_held(&k.modifiers);
                if k.key == "escape" && !k.modifiers.modified() {
                    let open = s.note_editor.as_ref().is_some_and(|e| e.menu_open);
                    if open {
                        s.close_notebook_menu(window, cx);
                    } else {
                        s.popup_saved(false, cx);
                    }
                    cx.stop_propagation();
                } else if k.key == "enter" && command {
                    s.popup_saved(false, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::XS)))
                    .child(Icon::Note.element(look.pt(size::ICON), rgba(ch.muted)))
                    .child(
                        div()
                            .text_color(rgba(ch.lapis))
                            .child(title.clone())
                            .test_text(title),
                    ),
            );
        if !ed.quote.is_empty() {
            let quote = format!("“{}”", ed.quote);
            card = card.child(
                div()
                    .italic()
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.muted))
                    .child(quote.clone())
                    .test_text(quote),
            );
        }
        card = card.child(editor.clone());
        // The Notebook it goes into: a drop-down of the Notebooks.
        let mut notebook_row = div()
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(components::hint(NOTEBOOK, look))
            .child(
                components::button("popup-notebook", current.clone(), look)
                    .accessibility_label(format!("{NOTEBOOK}: {current}"))
                    .track_focus(&button)
                    .aria_expanded(menu_open)
                    .on_click(cx.listener(|s, _, window, cx| s.toggle_notebook_menu(window, cx))),
            );
        if menu_open {
            let ed = self.note_editor.as_ref()?;
            let mut m = components::menu(NOTEBOOK, look)
                .occlude()
                .on_key_down(cx.listener(|s, ev: &KeyDownEvent, window, cx| {
                    if s.notebook_menu_key(ev, window, cx) {
                        cx.stop_propagation();
                    }
                }));
            for (i, (id, name)) in ed.notebooks.iter().enumerate() {
                let chosen = *id == ed.notebook;
                let id = id.clone();
                m = m.child(
                    components::menu_item(
                        ElementId::Name(format!("popup-notebook-{i}").into()),
                        name.clone(),
                        None,
                        look,
                    )
                    .track_focus(&ed.items[i])
                    .selected(chosen)
                    .aria_selected(chosen)
                    .when(chosen, |b| b.bg(rgba(ch.selection)))
                    .on_click(cx.listener(move |s, _, window, cx| {
                        if let Some(ed) = s.note_editor.as_mut() {
                            ed.notebook = id.clone();
                        }
                        s.close_notebook_menu(window, cx);
                    })),
                );
            }
            notebook_row = notebook_row.child(
                deferred(
                    anchored()
                        .position(point(px(look.pt(space::XXXL)), px(look.pt(size::CONTROL))))
                        .position_mode(gpui_kit::AnchoredPositionMode::Local)
                        .snap_to_window()
                        .child(m.test_support()),
                )
                .with_priority(3),
            );
        }
        let ed = self.note_editor.as_ref()?;
        card = card
            .child(notebook_row)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(look.pt(space::S)))
                    .child(
                        // Its key beside its name, as egui's `shortcut_text`.
                        components::button("popup-save", SAVE, look)
                            .gap(px(look.pt(space::S)))
                            .child(
                                div()
                                    .text_size(px(look.pt(text::SMALL)))
                                    .text_color(rgba(ch.muted))
                                    .child(crate::workspace::key_label("Ctrl+Enter")),
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.popup_saved(false, cx))),
                    )
                    .child(
                        components::button("popup-open-in-notes", OPEN_IN_NOTES, look)
                            .disabled(!has_text)
                            .when(!has_text, |b| b.opacity(0.4))
                            .with_tip("Save, and go on writing in the Notes Tool")
                            .on_click(cx.listener(|s, _, _, cx| s.popup_saved(true, cx))),
                    )
                    .child(
                        components::button("popup-discard", DISCARD, look)
                            .with_tip("Close without saving")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.note_editor = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(components::hint(saves_hint(), look).test_text(saves_hint()));
        if let Some(e) = &ed.error {
            card = card.child(
                div()
                    .id("popup-note-error")
                    .role(gpui_kit::Role::Alert)
                    .aria_label(SharedString::from(e.clone()))
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.warn))
                    .child(e.clone())
                    .test_text(e.clone())
                    .test_support(),
            );
        }
        let at = ed.at;
        let (y, corner) = if below {
            (
                at.origin.y + at.size.height + px(look.pt(space::S)),
                gpui_kit::Anchor::TopLeft,
            )
        } else {
            (
                at.origin.y - px(look.pt(space::S)),
                gpui_kit::Anchor::BottomLeft,
            )
        };
        Some(
            deferred(
                anchored()
                    .position(point(at.origin.x, y))
                    .anchor(corner)
                    .snap_to_window()
                    .child(card.test_support()),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    /// The popup's editor, made in `window` (again in another window, keeping the text).
    fn popup_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<NoteEditor>> {
        let here = window.window_handle();
        let ed = self.note_editor.as_mut()?;
        if let Some((w, e, _)) = &ed.editor
            && *w == here
        {
            return Some(e.clone());
        }
        let body = ed.body.clone();
        let editor = cx.new(|cx| NoteEditor::new(&body, 5, window, cx));
        let sub = cx.subscribe_in(&editor, window, |s, e, event, _, cx| match event {
            NoteEditorEvent::Changed => {
                let text = e.read(cx).text(cx);
                if let Some(ed) = s.note_editor.as_mut() {
                    ed.body = text;
                }
                cx.notify();
            }
            // Ctrl+Enter or Esc in the field: saved.
            NoteEditorEvent::Finished => s.popup_saved(false, cx),
            // The keyboard leaving the field does not save it (a press outside does).
            NoteEditorEvent::Left => {}
        });
        editor.update(cx, |e, cx| e.focus(window, cx));
        let ed = self.note_editor.as_mut()?;
        ed.editor = Some((here, editor.clone(), sub));
        Some(editor)
    }

    fn toggle_notebook_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.note_editor.as_mut() else {
            return;
        };
        ed.menu_open = !ed.menu_open;
        if ed.menu_open {
            let at = ed
                .notebooks
                .iter()
                .position(|(id, _)| *id == ed.notebook)
                .unwrap_or(0);
            if let Some(f) = ed.items.get(at) {
                window.focus(f, cx);
            }
        }
        cx.notify();
    }

    fn close_notebook_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.note_editor.as_mut() else {
            return;
        };
        ed.menu_open = false;
        if let Some(b) = &ed.notebook_button {
            window.focus(b, cx);
        }
        cx.notify();
    }

    /// Up and Down in the Notebook list.
    fn notebook_menu_key(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(ed) = self.note_editor.as_ref() else {
            return false;
        };
        let n = ed.items.len().min(ed.notebooks.len());
        if n == 0 {
            return false;
        }
        let at = ed.items[..n].iter().position(|f| f.is_focused(window));
        let next = match (ev.keystroke.key.as_str(), at) {
            ("down", Some(i)) => (i + 1) % n,
            ("down", None) => 0,
            ("up", Some(i)) => (i + n - 1) % n,
            ("up", None) => n - 1,
            _ => return false,
        };
        let f = ed.items[next].clone();
        window.focus(&f, cx);
        true
    }
}
