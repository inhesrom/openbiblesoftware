//! Making and showing Highlights in a GPUI reading pane (#62, #181, on GPUI #382): the egui
//! Shell's `shell/annotate.rs` (the popup Note editor is `note_popup.rs`, #395). The engine
//! stores the
//! Annotations and keeps undo (#61); this is the UI round a pane's selection:
//!
//! - **The Marks:** [`MarkCache`] loads the Annotations shown in text and the Highlight styles
//!   from the User database when the engine's annotation revision moves (an Annotation made,
//!   edited, undone or redone, a Notebook's Show in text, View → Show Highlights, a style or
//!   palette edited or switched), and makes each Resource's [`Mark`]s once
//!   ([`obs_reading::marks_for`]); none while the Resource is being re-anchored (#65). Each
//!   frame the Shell hands every pane drawn its Resource's Marks
//!   ([`Shell::sync_reading_extras`]).
//! - **The selection toolbar:** a selection made (a drag let go, a word or Verse double- or
//!   triple-clicked) in the focused Tab shows a floating toolbar just above it (below it at the
//!   top of the pane): the active Highlight palette's swatches, Highlight styles, Note, Copy and
//!   Search this. A press, a right-click or Esc puts it away.
//! - **The Selection keys:** Ctrl+Shift+N writes a Note on the selection; Alt+1…9 highlight it
//!   with the active palette's first nine styles (as the user has them bound, #177), unless a
//!   text field has the keyboard.
//! - **The right-click menu** offers the same styles (`crate::context_menu`).
//! - A Note marker clicked opens the Note in the Notes Tool (`notes.open`); the pointer on one
//!   previews the Note.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use gpui_kit::base::{Button, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, Context, Div, ElementId, Entity, Hsla, Keystroke, MouseButton,
    SharedString, Window, anchored, div, point, px,
};
use obs_engine::{
    Annotation, HighlightLook, HighlightPalette, HighlightStyle, SELECTION_KEYS, STYLE_SLOTS,
    SelectionAction, Session, StyleAppearance, TabId, WindowId, style_label,
};
use obs_model::ResourceType;
use obs_reading::{HighlightLooks, Mark, ReadingDoc, Selection, TonePalette, marks_for};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::icons::Icon;
use crate::reading::{ReadingPane, has_text};
use crate::theme::Look;
use crate::tokens::{self, inset, mark, radius, rgba, size, space, stroke};
use crate::workspace::ResourcePane;

/// The Highlight styles and palettes as loaded from the User database (#181).
#[derive(Debug, Clone, Default)]
pub struct StyleBook {
    /// Every style, by palette and then in order.
    pub all: Vec<HighlightStyle>,
    pub palettes: Vec<HighlightPalette>,
    /// The active palette's id.
    pub active: String,
    /// How many Highlights use each style.
    pub uses: HashMap<String, u64>,
}

impl StyleBook {
    pub fn load(session: &Session) -> Self {
        if session.user.is_none() {
            return Self::default();
        }
        Self {
            all: session.highlight_styles().unwrap_or_default(),
            palettes: session.highlight_palettes().unwrap_or_default(),
            active: session
                .active_highlight_palette()
                .map(|p| p.id)
                .unwrap_or_default(),
            uses: session.highlight_style_uses().unwrap_or_default(),
        }
    }

    /// The styles of palette `id`, in order (the Highlight styles window, #396).
    pub fn of_palette<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a HighlightStyle> {
        self.all.iter().filter(move |s| s.palette_id == id)
    }

    /// The active palette's styles, in order (Alt+1 … Alt+9 for the first nine).
    pub fn active_styles(&self) -> Vec<&HighlightStyle> {
        self.of_palette(&self.active).collect()
    }

    pub fn get(&self, id: &str) -> Option<&HighlightStyle> {
        self.all.iter().find(|s| s.id == id)
    }

    /// What the UI calls style `id`: its name, or its place ("Style 3").
    pub fn label(&self, id: &str) -> String {
        self.get(id)
            .map_or_else(|| id.to_string(), |s| style_label(s, &self.all))
    }
}

/// Annotations shown in text as loaded from the User database, and each Resource's
/// [`Mark`]s, reloaded when the engine's annotation revision moves.
#[derive(Default)]
pub struct MarkCache {
    revision: Option<u64>,
    annotations: Vec<Annotation>,
    styles: StyleBook,
    looks: HighlightLooks,
    /// Notebook names by id (for Note previews).
    notebooks: BTreeMap<String, String>,
    margin_text: Option<(Option<u64>, Arc<crate::note_margin::CardTexts>)>,
    by_resource: BTreeMap<String, Arc<Vec<Mark>>>,
}

impl MarkCache {
    /// Read the Annotations and styles again when the revision moved (the only User database
    /// reads here: never on a frame where nothing changed).
    fn refresh(&mut self, session: &Session) {
        let revision = session.annotations_revision();
        if self.revision == Some(revision) {
            return;
        }
        self.revision = Some(revision);
        let user = session.user.is_some();
        // Only what shows in text: Notebooks with Show in text on, Highlights unless View →
        // Show Highlights is off (#63).
        self.annotations = if user {
            session.annotations_in_text().unwrap_or_default()
        } else {
            Vec::new()
        };
        self.notebooks = if user {
            session.notebooks().unwrap_or_default()
        } else {
            Vec::new()
        }
        .into_iter()
        .map(|n| (n.id, n.name))
        .collect();
        self.styles = StyleBook::load(session);
        self.looks = HighlightLooks::new(&self.styles.all);
        self.by_resource.clear();
    }

    fn margin_text(&mut self) -> Arc<crate::note_margin::CardTexts> {
        if let Some((revision, cards)) = &self.margin_text
            && *revision == self.revision
        {
            return Arc::clone(cards);
        }
        let previous = self.margin_text.take().map(|(_, cards)| cards);
        let cards: Arc<crate::note_margin::CardTexts> = Arc::new(
            self.annotations
                .iter()
                .filter(|a| a.is_note())
                .map(|a| {
                    let notebook = self
                        .notebooks
                        .get(&a.notebook_id)
                        .cloned()
                        .unwrap_or_default();
                    let old = previous.as_ref().and_then(|cards| cards.get(&a.id));
                    (
                        a.id.clone(),
                        crate::note_margin::CardText::reusing(notebook, a.body(), old),
                    )
                })
                .collect(),
        );
        self.margin_text = Some((self.revision, Arc::clone(&cards)));
        cards
    }

    /// The Highlight styles as of the engine's annotation revision now.
    pub fn styles(&mut self, session: &Session) -> &StyleBook {
        self.refresh(session);
        &self.styles
    }

    /// The Marks to draw in `doc`. None while its Resource's Annotations are being
    /// re-anchored (#65): they may point at text that moved; they show once the job is
    /// applied (which moves the annotation revision).
    pub fn marks(&mut self, session: &Session, doc: &ReadingDoc) -> Arc<Vec<Mark>> {
        if session.is_reanchoring(&doc.manifest.resource_id) {
            return Arc::new(Vec::new());
        }
        self.refresh(session);
        let (annotations, looks) = (&self.annotations, &self.looks);
        Arc::clone(
            self.by_resource
                .entry(doc.manifest.resource_id.clone())
                .or_insert_with(|| Arc::new(marks_for(doc, annotations, looks))),
        )
    }

    /// Forget a Resource's Marks (it was replaced: its text units may have changed).
    pub fn forget(&mut self, resource_id: &str) {
        self.by_resource.remove(resource_id);
    }

    pub fn annotation(&self, id: &str) -> Option<&Annotation> {
        self.annotations.iter().find(|a| a.id == id)
    }

    /// A Notebook's name, by id.
    pub fn notebook_name(&self, id: &str) -> Option<&str> {
        self.notebooks.get(id).map(String::as_str)
    }
}

/// The Selection keys as text, for tooltips and menus (empty: no key), as the platform
/// writes keys.
#[derive(Debug, Clone, Default)]
pub struct SelectionKeyText {
    note: String,
    /// By place in the active palette.
    slots: [String; STYLE_SLOTS],
}

impl SelectionKeyText {
    pub fn of(session: &Session) -> Self {
        let key = |action: SelectionAction| {
            (SELECTION_KEYS.iter())
                .find(|k| k.action == action)
                .and_then(|k| session.shortcut(k.id))
                .map(crate::workspace::key_label)
                .unwrap_or_default()
        };
        Self {
            note: key(SelectionAction::Note),
            slots: std::array::from_fn(|i| key(SelectionAction::Highlight(i))),
        }
    }

    pub fn note(&self) -> &str {
        &self.note
    }

    /// The key of the active palette's style at place `i` (0 first); none past the ninth.
    pub fn slot(&self, i: usize) -> &str {
        self.slots.get(i).map_or("", String::as_str)
    }
}

/// `text (key)`, or `text` when `key` is empty.
pub fn with_key_text(text: &str, key: &str) -> String {
    if key.is_empty() {
        text.to_string()
    } else {
        format!("{text} ({key})")
    }
}

/// Something done to a reading pane's selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Annotate {
    /// Highlight with the style of this id.
    Highlight(String),
    Copy,
    /// Search for the selected text (#59, #142).
    Search,
    /// Open the Highlight styles window (#181).
    Styles,
    /// Write a Note on it: the popup Note editor (#395).
    Note,
}

/// The selection as command params: resource, start_unit, start, end_unit, end, and the
/// revision (content hash) its offsets belong to, so the engine refuses them once the
/// Resource has been replaced (#259).
pub fn selection_params(doc: &ReadingDoc, sel: &Selection) -> Option<Value> {
    let (a, b) = sel.range(doc);
    if a >= b {
        return None;
    }
    Some(json!({
        "resource": doc.manifest.resource_id,
        "start_unit": doc.units.get(a.unit)?.id.as_str(),
        "start": a.byte,
        "end_unit": doc.units.get(b.unit)?.id.as_str(),
        "end": b.byte,
        "revision": doc.manifest.content_hash,
    }))
}

/// Search for selected text (#142), always quoted so it is searched literally: a selected
/// `OR`, `AND`, `NOT`, `G25`, `-word` or `word*` is the text, not query syntax. In a Bible,
/// Bible search in that Bible; elsewhere, Library search in that Resource; in a new Tab with
/// `new_tab`. `None` with no words.
pub fn search_params(text: &str, resource: &str, ty: ResourceType, new_tab: bool) -> Option<Value> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let query = format!("\"{}\"", words.join(" ").replace('"', ""));
    Some(if ty == ResourceType::Bible {
        json!({ "text": query, "mode": "bible", "bibles": resource, "split": new_tab })
    } else {
        json!({ "text": query, "mode": "library", "resources": resource, "split": new_tab })
    })
}

fn hsla(c: obs_engine::Rgb) -> Hsla {
    rgba(c).into()
}

/// How UI tests read a style's swatch where it stands beside a name (the Filters menu, #382).
pub const SWATCH_ALT: &str = "[swatch]";

/// One style's swatch, `width` by `height` points, as it shows on the page of `palette`'s
/// tone: a background, a line under a sample stroke, a box, or a letter in its colour, sized by
/// its height (the egui `paint_swatch`).
pub fn swatch(
    style: &StyleAppearance,
    palette: &TonePalette,
    (width, height): (f32, f32),
    look: &Look,
) -> Div {
    let side = height;
    let paint = palette.paint(style);
    let frame = div()
        .flex_none()
        .relative()
        .w(px(width))
        .h(px(height))
        .rounded(px(look.pt(radius::S)))
        .border(px(stroke::HAIR))
        .border_color(rgba(look.chrome.rule))
        .overflow_hidden();
    match paint.look {
        HighlightLook::Background => frame.bg(hsla(paint.color)),
        HighlightLook::Underline => {
            let pad = mark::SAMPLE_PAD.0;
            frame.bg(hsla(palette.page)).child(
                div()
                    .absolute()
                    .left(px(pad))
                    .right(px(pad))
                    .bottom(px(side * mark::SWATCH_UNDERLINE - stroke::THICK / 2.0))
                    .h(px(stroke::THICK))
                    .bg(hsla(paint.color)),
            )
        }
        HighlightLook::Box => {
            let inner = side * mark::SWATCH_INSET;
            frame.bg(hsla(palette.page)).child(
                div()
                    .absolute()
                    .top(px(inner))
                    .left(px(inner))
                    .right(px(inner))
                    .bottom(px(inner))
                    .rounded(px(mark::RADIUS))
                    .border(px(stroke::THICK))
                    .border_color(hsla(paint.color)),
            )
        }
        HighlightLook::TextColor => frame
            .bg(hsla(palette.page))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(side * mark::SWATCH_LETTER))
            .text_color(hsla(paint.color))
            .child("A"),
    }
}

/// A style's colour on the chrome (a menu): its margin-mark colour for the chrome's theme,
/// strong enough to see against it (#182), as the egui `menu_label` draws it.
pub fn chrome_mark(style: &StyleAppearance, look: &Look) -> obs_engine::Rgb {
    let tone = if look.chrome.dark {
        obs_engine::PageTone::Dark
    } else {
        obs_engine::PageTone::Paper
    };
    TonePalette::for_theme(tone, look.chrome.high_contrast)
        .paint(style)
        .mark
}

/// A canonical key (`Ctrl+Shift+Alt+F7`) as whether it holds Ctrl and Shift, and its key's
/// name (Alt is left out: an extra Alt never presses a Selection key).
fn ctrl_shift_key(key: &str) -> (bool, bool, &str) {
    let ctrl = key.starts_with("Ctrl+");
    let shift = key.contains("Shift+");
    let name = key.rsplit('+').next().unwrap_or(key);
    (ctrl, shift, name)
}

/// Whether some binding (a command's or a Selection key's) is `plain`'s key with the same
/// Ctrl and Shift held: then Shift tells the two apart and is never extra (the egui
/// `extra_held`: Ctrl+Shift+Z is never Ctrl+Z).
fn shift_needed(session: &obs_engine::Session, plain: &str) -> bool {
    let (ctrl, _, name) = ctrl_shift_key(plain);
    session
        .commands()
        .iter()
        .map(|spec| spec.id)
        .chain(SELECTION_KEYS.iter().map(|k| k.id))
        .filter_map(|id| session.shortcut(id))
        .filter_map(|k| obs_engine::key_bindings::canonical_key(k).ok())
        .any(|k| {
            let (c, shift, n) = ctrl_shift_key(&k);
            shift && c == ctrl && n == name
        })
}

/// A menu item for a Highlight style: a swatch of its colour, then its name (underlined in
/// its colour for an underline style), and its key after them (the egui `menu_label`).
pub fn style_menu_item(
    id: impl Into<ElementId>,
    name: &str,
    style: &StyleAppearance,
    key: &str,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let mark = chrome_mark(style, look);
    let label: SharedString = name.to_string().into();
    let underline = style.look == HighlightLook::Underline;
    let ring = rgba(ch.lapis);
    let ring_width = look.focus_width();
    Button::new(id)
        .role(gpui_kit::Role::MenuItem)
        .accessibility_label(label.clone())
        .justify_between()
        .gap(px(look.pt(space::XL)))
        .h(px(look.pt(size::ROW)))
        .px(px(look.pt(space::M)))
        .rounded(px(look.pt(radius::S)))
        .text_size(px(look.pt(tokens::text::BODY)))
        .text_color(rgba(ch.ink))
        // The ring's room is kept when unfocused, so focus does not move the label.
        .border(px(ring_width))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.bg(rgba(ch.selection)).border_color(ring))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::S)))
                .child(Icon::Swatch.element_with_alt(look.pt(size::ICON_SMALL), hsla(mark)))
                .child(
                    div()
                        .when(underline, |d| {
                            d.border_b(px(stroke::THICK)).border_color(hsla(mark))
                        })
                        .child(label),
                ),
        )
        .when(!key.is_empty(), |b| {
            b.child(
                div()
                    .text_color(rgba(ch.muted))
                    .text_size(px(look.pt(tokens::text::SMALL)))
                    .child(SharedString::from(key.to_string())),
            )
        })
}

impl Shell {
    /// Hand every reading pane that is drawn what it draws with its text besides the text: its
    /// Resource's Marks and its Tab's Note display (#62, #210), its Tab's Visual filters (#211)
    /// and interlinear lines (#143). Each frame, before the panes are drawn; nothing is read
    /// from a file or the User database unless what they show changed. As in egui, only for
    /// the panes drawn: those drawn last frame and the Tabs their tab groups show now (a Tab
    /// just brought forward is drawn with them in its first frame); a Tab behind another is
    /// handed them when it is shown.
    pub(crate) fn sync_reading_extras(&mut self, cx: &mut Context<Self>) {
        let shown = self.dock_shown_tabs(cx);
        let panes: Vec<(TabId, Entity<ReadingPane>)> = self
            .panes
            .iter()
            .filter_map(|(tab, pane)| {
                let ResourcePane::Reading(pane) = pane else {
                    return None;
                };
                let drawn = pane.read(cx).drawn();
                let shown = shown.as_ref().is_none_or(|tabs| tabs.contains(tab));
                if !shown {
                    let workspace = &self.session.workspace;
                    let active = workspace
                        .panel_of(*tab)
                        .and_then(|p| workspace.active_in(p));
                    // A Tab moving between docks can be absent from this snapshot.
                    if active != Some(*tab) && !self.floating_insert_pending(*tab) {
                        pane.read(cx).suspend_margin_layout();
                        return None;
                    }
                }
                (drawn || shown).then(|| (*tab, pane.clone()))
            })
            .collect();
        for (tab, pane) in panes {
            let (doc, current) = {
                let view = pane.read(cx).view();
                (Arc::clone(&view.doc), view.interlinear().cloned())
            };
            let marks = self.marks.marks(&self.session, &doc);
            let display = self
                .session
                .workspace
                .tab(tab)
                .map_or_else(Default::default, |t| t.note_display);
            let cards =
                (display == obs_engine::NoteDisplay::Margin).then(|| self.marks.margin_text());
            let margin = crate::note_margin::MarginContext {
                tab,
                column: self.session.reading_layout(tab).column,
                shell: cx.weak_entity(),
                hovered_link: self.hovered_margin_link(tab),
            };
            let filters = crate::filters::source_for(&self.session, tab);
            let lines = self.interlinear_for(tab, &doc, current.as_ref());
            pane.update(cx, |p, _| {
                p.set_marks(&marks, display);
                p.set_margin_text(cards, margin);
                p.set_filters(filters);
                if let Some(source) = lines {
                    p.view_mut().set_interlinear(source);
                }
            });
        }
    }

    /// The Highlight styles as of now (#181).
    pub fn highlight_styles(&mut self) -> &StyleBook {
        self.marks.styles(&self.session)
    }

    /// Whether Tab `tab`'s pane has some text selected.
    pub fn has_selection(&self, tab: TabId, cx: &gpui_kit::App) -> bool {
        self.pane(tab).is_some_and(|p| {
            let v = p.read(cx).view();
            v.selection.is_some_and(|s| has_text(v, &s))
        })
    }

    /// Act on Tab `tab`'s selection, as the egui Shell's `annotate`: Highlight it (the
    /// selection goes, so the Highlight's colour shows at once), copy it, search for it, or
    /// open the Highlight styles. `new_tab`: Search this in a new Tab (Ctrl/Cmd held).
    pub fn annotate(
        &mut self,
        tab: TabId,
        action: Annotate,
        new_tab: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.pane(tab).cloned() else {
            return;
        };
        let (doc, sel, copied) = {
            let p = pane.read(cx);
            let view = p.view();
            let Some(sel) = view.selection.filter(|s| has_text(view, s)) else {
                return;
            };
            // Copy takes the Tab's interlinear lines along (#143).
            let copied = matches!(action, Annotate::Copy).then(|| view.copy_text(&sel));
            (Arc::clone(&view.doc), sel, copied)
        };
        self.session.workspace.user_focused(tab);
        // The Note editor takes the keyboard (#395).
        if action == Annotate::Note {
            self.note_on_selection(tab, cx);
            return;
        }
        pane.update(cx, |p, cx| {
            p.hide_toolbar();
            cx.notify();
        });
        let focus = pane.read(cx).focus_handle().clone();
        self.focus_after_in(tab, focus);
        match action {
            Annotate::Copy => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                    copied.unwrap_or_default(),
                ));
            }
            Annotate::Styles => {
                self.run_in(cx, "view.highlight_styles", &json!({}));
            }
            Annotate::Highlight(style) => {
                let Some(mut params) = selection_params(&doc, &sel) else {
                    return;
                };
                params["style"] = json!(style);
                if self.run_in(cx, "annotation.highlight", &params).is_some() {
                    pane.update(cx, |p, cx| {
                        p.view_mut().selection = None;
                        cx.notify();
                    });
                }
            }
            Annotate::Search => {
                let text = obs_reading::selected_text(&doc, &sel);
                let (id, ty) = (&doc.manifest.resource_id, doc.manifest.resource_type);
                if let Some(params) = search_params(&text, id, ty, new_tab) {
                    self.run_in(cx, "search.run", &params);
                }
            }
            Annotate::Note => {}
        }
    }

    /// A Selection key (#177) typed as `key` (the engine's key name for `keystroke`), on the
    /// selection of the Tab the keyboard is in (else the one window `in_window` acts on,
    /// [`Shell::focus_in`]): Ctrl+Shift+N writes a Note on it (#395), Alt+1…9 highlight it
    /// with the active palette's first nine styles. Whether one ran. Not while a text field
    /// has the keyboard; a key whose place has no style, or with nothing selected, is left to
    /// the shortcuts.
    pub(crate) fn selection_key(
        &mut self,
        in_window: Option<WindowId>,
        key: &str,
        keystroke: &Keystroke,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if crate::keyboard::typing(window) {
            return false;
        }
        let Some(tab) = self
            .keyboard_tab(window, cx)
            .or_else(|| self.focus_in(in_window))
        else {
            return false;
        };
        if !self.has_selection(tab, cx) {
            return false;
        }
        let bound = |k: &str| obs_engine::key_bindings::canonical_key(k).ok();
        // As a command's key: the key itself, Ctrl+= as Ctrl+Plus (the egui `pressed_as`), and
        // with Shift held the key without it unless another binding needs Shift (digits need
        // it on AZERTY), never with an extra Alt (the egui `extra_held`).
        let mut pressed = vec![key.to_string()];
        if keystroke.modifiers.shift {
            let plain = key.replace("Shift+", "");
            if !shift_needed(&self.session, &plain) {
                pressed.push(plain);
            }
        }
        for k in pressed.clone() {
            if let Some(plus) = k
                .strip_suffix("Equals")
                .and_then(|p| bound(&format!("{p}Plus")))
            {
                pressed.push(plus);
            }
        }
        let active: Vec<String> = self
            .marks
            .styles(&self.session)
            .active_styles()
            .iter()
            .map(|s| s.id.clone())
            .collect();
        let hit = SELECTION_KEYS.iter().find(|k| {
            self.session
                .shortcut(k.id)
                .and_then(bound)
                .is_some_and(|s| pressed.contains(&s))
        });
        let slot = match hit.map(|k| k.action) {
            Some(SelectionAction::Highlight(slot)) => slot,
            // The popup Note editor (#395); without a User database it says why.
            Some(SelectionAction::Note) => {
                self.annotate(tab, Annotate::Note, false, cx);
                return true;
            }
            None => return false,
        };
        let Some(style) = active.get(slot).cloned() else {
            return false;
        };
        if !self.session.is_enabled("annotation.highlight") {
            return false;
        }
        self.annotate(tab, Annotate::Highlight(style), false, cx);
        true
    }

    /// What the pointer did to Note markers in the panes: a click opens the Note in the Notes
    /// Tool (in a new split with Ctrl/Cmd).
    pub(crate) fn note_markers_clicked(&mut self, cx: &mut Context<Self>) {
        let clicked: Vec<(String, bool)> = self
            .panes
            .values()
            .filter_map(|p| match p {
                ResourcePane::Reading(p) => p.update(cx, |p, _| p.take_clicked_note()),
                ResourcePane::Failed { .. } => None,
            })
            .collect();
        for (id, split) in clicked {
            self.run_in(cx, "notes.open", &json!({ "id": id, "split": split }));
        }
    }

    /// The selection toolbar over the focused Tab's selection, and the preview of the Note
    /// marker under the pointer, each drawn by the window showing its Tab (`in_window`; none:
    /// the main one, #388).
    pub(crate) fn annotation_overlays(
        &mut self,
        in_window: Option<WindowId>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        out.extend(self.selection_toolbar(in_window, look, cx));
        out.extend(self.note_preview(in_window, look, cx));
        out
    }

    /// The floating selection toolbar (#18 rule 8), just above the focused Tab's selection
    /// (below it at the top of the pane), inside the pane. Without a User database only Copy
    /// and Search this work.
    fn selection_toolbar(
        &mut self,
        in_window: Option<WindowId>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.context_menu.is_some() {
            return None;
        }
        let tab =
            (self.session.workspace.focused()).filter(|t| self.window_showing(*t) == in_window)?;
        let pane = self.pane(tab)?.clone();
        let (sel, bounds) = {
            let p = pane.read(cx);
            if !p.toolbar() {
                return None;
            }
            (p.selection_bounds()?, p.bounds())
        };
        let palette = crate::reading::palette_for(&self.session, look);
        let can_annotate = self.session.is_enabled("annotation.highlight");
        let keys = SelectionKeyText::of(&self.session);
        let styles: Vec<(String, String, StyleAppearance)> = {
            let book = self.marks.styles(&self.session);
            book.active_styles()
                .iter()
                .map(|s| (s.id.clone(), style_label(s, &book.all), s.appearance))
                .collect()
        };
        let ch = look.chrome;
        let side = look.pt(size::CONTROL_COMPACT);
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::XS)));
        for (i, (id, label, appearance)) in styles.into_iter().enumerate() {
            let name = format!("Highlight: {label}");
            let ring = rgba(ch.lapis);
            row = row.child(
                Button::new(SharedString::from(format!("toolbar-style-{i}")))
                    .accessibility_label(name.clone())
                    .disabled(!can_annotate)
                    .flex_none()
                    .p(px(look.pt(space::XXS) - stroke::MEDIUM))
                    .rounded(px(look.pt(radius::S)))
                    .border(px(stroke::MEDIUM))
                    .border_color(gpui_kit::transparent_black())
                    .hover(move |s| s.border_color(ring))
                    .focus_visible(move |s| s.border_color(ring))
                    .with_tip(with_key_text(&name, keys.slot(i)))
                    .child({
                        let side = side - 2.0 * look.pt(space::XXS);
                        swatch(&appearance, &palette, (side, side), look)
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.annotate(tab, Annotate::Highlight(id.clone()), false, cx);
                    })),
            );
        }
        let rule = || {
            div()
                .w(px(stroke::HAIR))
                .h(px(side))
                .bg(rgba(ch.rule))
                .flex_none()
        };
        row = row
            // The Highlight styles window (#181, #396).
            .child(
                components::button("toolbar-styles", "…", look)
                    .accessibility_label("Highlight styles")
                    .with_tip("Highlight styles")
                    .disabled(!can_annotate)
                    .when(!can_annotate, |b| b.opacity(0.4))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.annotate(tab, Annotate::Styles, false, cx);
                    })),
            )
            .child(rule())
            // The popup Note editor (#395).
            .child(
                components::button("toolbar-note", "Note", look)
                    .with_tip(with_key_text("Write a Note on the selection", keys.note()))
                    .disabled(!can_annotate)
                    .when(!can_annotate, |b| b.opacity(0.4))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.annotate(tab, Annotate::Note, false, cx);
                    })),
            )
            .child(
                components::button("toolbar-copy", "Copy", look)
                    .with_tip(format!(
                        "Copy the text with its reference ({})",
                        crate::workspace::key_label("Ctrl+C")
                    ))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.annotate(tab, Annotate::Copy, false, cx);
                    })),
            )
            .child(
                components::button("toolbar-search", "Search this", look)
                    .with_tip("Search for the selected words")
                    .on_click(cx.listener(move |s, ev: &gpui_kit::ClickEvent, _, cx| {
                        let new_tab = crate::workspace::command_held(&ev.modifiers());
                        s.annotate(tab, Annotate::Search, new_tab, cx);
                    })),
            );
        // Above the selection when there is room, else below it; inside the pane, its right
        // edge too (egui's `constrain_to(pane)`): laid in a row as wide as the pane, after
        // room up to the selection's left that gives way when the toolbar would pass the
        // pane's right edge.
        let room = look.pt(size::CONTROL) + look.pt(space::XL);
        let above = f32::from(sel.origin.y - bounds.origin.y) > room;
        let lead = (sel.origin.x - bounds.origin.x).max(px(0.0));
        let (y, corner) = if above {
            (sel.origin.y - px(look.pt(space::S)), Anchor::BottomLeft)
        } else {
            (
                sel.origin.y + sel.size.height + px(look.pt(space::S)),
                Anchor::TopLeft,
            )
        };
        Some(
            anchored()
                .position(point(bounds.origin.x, y))
                .anchor(corner)
                .snap_to_window()
                .child(
                    div()
                        .w(bounds.size.width)
                        .flex()
                        .flex_row()
                        .child(div().flex_shrink(1.0).min_w(px(0.0)).w(lead))
                        .child(
                            components::popover_frame("Selection toolbar", look)
                                .flex_none()
                                // As wide as its row: a popover's width limit is for text.
                                .max_w(px(look.pt(size::POPOVER) * 2.0))
                                .occlude()
                                .px(px(look.pt(inset::BAR.0)))
                                .py(px(look.pt(inset::BAR.1)))
                                // A click on the toolbar is not a press on the text under it.
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(row)
                                .test_support(),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Hovering a Note marker previews the Note: its Notebook, its first lines, and that a
    /// click opens it in Notes.
    fn note_preview(
        &mut self,
        in_window: Option<WindowId>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (id, marker) = (self.panes.iter())
            .filter(|(t, _)| self.window_showing(**t) == in_window)
            .find_map(|(_, p)| match p {
                ResourcePane::Reading(p) => {
                    let n = p.read(cx).hovered_note()?;
                    Some((n.id.clone(), n.bounds))
                }
                ResourcePane::Failed { .. } => None,
            })?;
        let a = self.marks.annotation(&id)?;
        let notebook = self
            .marks
            .notebook_name(&a.notebook_id)
            .unwrap_or_default()
            .to_string();
        let ch = look.chrome;
        let hint = |t: String| {
            div()
                .text_size(px(look.pt(tokens::text::SMALL)))
                .text_color(rgba(ch.muted))
                .child(t)
        };
        let mut card = components::popover_frame(format!("Note · {notebook}"), look)
            .w(px(look.pt(size::POPOVER)))
            .child(hint(format!("Note · {notebook}")));
        for (i, line) in note_preview_lines(a.body()).into_iter().enumerate() {
            let line: SharedString = line.into();
            card = card.child(
                div()
                    .id(("note-preview-line", i))
                    .role(gpui_kit::Role::Label)
                    .aria_label(line.clone())
                    .min_h(px(look.pt(space::XS)))
                    .child(line)
                    .test_support(),
            );
        }
        card = card.child(hint("Click to open it in Notes".into()));
        let at = point(
            marker.origin.x,
            marker.origin.y + marker.size.height + px(look.pt(space::XS)),
        );
        Some(
            anchored()
                .position(at)
                .snap_to_window()
                .child(card.test_support())
                .into_any_element(),
        )
    }
}

/// A Note's text in its marker's preview: its first 600 characters as shown, a list item
/// after its bullet or number, a quote line in quotation marks (#186), as the egui
/// `note_preview_lines`. A blank line is an empty row.
pub fn note_preview_lines(body: &str) -> Vec<String> {
    note_lines(body, 600)
}

fn note_lines(body: &str, mut left: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in obs_model::parse_note_text(body) {
        if left == 0 {
            out.push("…".into());
            break;
        }
        let mut text: String = line.text.chars().take(left).collect();
        left = left.saturating_sub(line.text.chars().count());
        if left == 0 && text.chars().count() < line.text.chars().count() {
            text.push('…');
        }
        let indent = |level: u8| "    ".repeat(usize::from(level));
        out.push(match line.kind {
            obs_model::NoteLineKind::Blank => String::new(),
            obs_model::NoteLineKind::Bullet { level } => format!("{}• {text}", indent(level)),
            obs_model::NoteLineKind::Numbered { level, number } => {
                format!("{}{number}. {text}", indent(level))
            }
            obs_model::NoteLineKind::Quote => format!("“{text}”"),
            obs_model::NoteLineKind::Heading(_) | obs_model::NoteLineKind::Text => text,
        });
    }
    out
}
