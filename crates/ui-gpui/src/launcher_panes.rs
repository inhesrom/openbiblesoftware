//! The Launchers' panes (#478): what the Library, Guides, Tools and Layouts Launchers drop down,
//! as the egui app's `shell/toolbar.rs` draws them and `shell/toolbar_look.rs` styles them.
//!
//! - **Library:** a search field ("Find a Resource: title, abbreviation, type, language"), then
//!   Recent, Favorites and each type's Preferred rows (Best matches while searching), each
//!   Resource's abbreviation in a chip, its title and its type and language; then the footer
//!   links (Open full Library, Import…, Get Resources…, Get Bibles…, Starter library). A click
//!   or Enter opens a Resource in the focused Panel, Ctrl/Cmd in a new split; a row dragged
//!   onto a Panel opens it there, onto a Panel's right quarter in a new Panel beside it (the
//!   Panel, or that quarter, marked while it is dragged over it).
//! - **Guides:** each Guide with its own box; Enter opens the Guide at what was typed (Word
//!   Study reads it as the Command box reads `ws …`); a click on a Guide's name opens it as its
//!   menu item did.
//! - **Tools:** a filter ("Filter tools") and the Tools Launcher's commands, each with its icon
//!   and the key the user has for it now (#177).
//! - **Layouts:** a filter ("Filter layouts"), the saved and the Built-in Layouts as cards with
//!   a thumbnail of their Panels; one click loads one; a saved card's Rename and Delete in
//!   place (F2 and Delete from the keyboard); then Save Layout as… and Reset Layout.
//!
//! The keyboard goes into the pane's field (the Guides': the first Guide's box): typing
//! filters, ↑ and ↓ pick a row (in the Layouts' cards while the filter is empty, the card above
//! or below, and ← → too), Enter runs it (Ctrl/Cmd+Enter: a Resource in a new Tab), Escape or
//! a press outside closes the pane and the keyboard goes back. The fields are made with the
//! window that shows them.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use gpui_kit::base::input::{
    Delete, Enter, Escape, InputEvent, InputState, MoveDown, MoveLeft, MoveRight, MoveUp,
};
use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Bounds, ClickEvent, Context, Div, ElementId, Entity,
    FocusHandle, Focusable as _, KeyDownEvent, Pixels, Point, Role, ScrollHandle, SharedString,
    Stateful, Window, canvas, div, px,
};
use obs_engine::{Launcher, LayoutCard, LayoutThumbnail, LibraryLauncherSection, MenuItem};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::icons::Icon;
use crate::menus;
use crate::theme::Look;
use crate::tokens::{radius, rgba, size, space, stroke, text};

/// The Library pane's search field.
pub const SEARCH_HINT: &str = "Find a Resource: title, abbreviation, type, language";
/// The Tools and Layouts panes' filter fields.
pub const TOOLS_HINT: &str = "Filter tools";
pub const LAYOUTS_HINT: &str = "Filter layouts";
/// The line under the Guides' boxes.
pub const GUIDES_NOTE: &str = "Enter opens the Guide at what you typed";
/// The Layout card's rename box.
pub const RENAME_LABEL: &str = "Layout name";

/// One row of a pane's list (the egui `toolbar_look::ROW`).
const ROW: f32 = size::LAUNCHER;
/// The panes' widths (egui's `LIBRARY_WIDTH`, `GUIDES_WIDTH`, `TOOLS_WIDTH`).
const LIBRARY_WIDTH: f32 = size::DIALOG_WIDTH;
const GUIDES_WIDTH: f32 = size::PROSE;
const TOOLS_WIDTH: f32 = size::COLUMN;
/// The Library pane's list at most, before it scrolls.
const LIBRARY_LIST: f32 = size::PROSE;
/// Room kept under a pane's scrolling list, to the window's edge: the footer links, the frame
/// and a gap (egui's `BELOW_LIST`).
const BELOW_LIST: f32 = size::ROW_TRIPLE + space::M;
/// A Layout card (egui's `size::LAYOUT_CARD`), its thumbnail's height, and how many go across.
pub const CARD: (f32, f32) = (150.0, 122.0);
const THUMB_HEIGHT: f32 = 78.0;
const CARDS_ACROSS: usize = 4;
/// The part of a Panel's width at its right where a Resource dropped opens in a new Panel
/// beside it (egui's `DROP_EDGE`).
const DROP_EDGE: f32 = 0.25;
/// A Resource row's abbreviation chip (egui's `size::CHIP_ABBREVIATION`).
const CHIP_ABBREVIATION: f32 = 58.0;
/// A row's text inset from its sides (egui's `ROW_PAD`).
const ROW_PAD: f32 = space::L;

/// What a pane lists that Enter or a click runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Resource(String),
    Favorite(i64),
    /// A command with no parameters (a Tool, a Guide, a footer link).
    Command(&'static str),
    /// A Layout card, by index into the cards.
    Layout(usize),
}

/// A Resource dragged out of the Library pane: its id and abbreviation. It lands on a Panel's
/// frame (`workspace::TabStrip`), not through the dock's own drag, whose edge zones would
/// preview splits.
#[derive(Debug, Clone)]
pub struct LibraryDrag {
    pub id: String,
    pub abbreviation: String,
}

/// What the panes keep between frames (egui's `ToolbarUi`).
#[derive(Default)]
pub struct Panes {
    /// The Library's, Tools' and Layouts' field (egui's one `query`), made in the window that
    /// shows it.
    query: Option<(AnyWindowHandle, Entity<InputState>)>,
    /// The picked row (or card), in the order the pane lists them.
    pub selected: usize,
    /// Guides: each Guide's box, by command id.
    guide_inputs: BTreeMap<&'static str, (AnyWindowHandle, Entity<InputState>)>,
    /// Layouts: a saved Layout being renamed in place, and its box.
    renaming: Option<(String, Entity<InputState>)>,
    /// Layouts: the cards, read from the User database when the pane opens.
    cards: Option<Vec<LayoutCard>>,
    /// The saved card under the pointer (its Rename and Delete show).
    hovered_card: Option<String>,
    /// A Built-in card this library cannot make, pressed: let go on it, it says why.
    pressed_card: Option<usize>,
    /// The pane's scrolling list.
    scroll: ScrollHandle,
    /// The keyboard moved the pick: scroll it into view.
    scroll_to_selected: bool,
    /// The pane opened: its field is emptied and the pick starts at the top.
    fresh: bool,
    /// Put the keyboard in the pane's field (or the picked Guide's box) next frame.
    pub(crate) focus_field: bool,
    /// Where the keyboard was when the pane opened from the keyboard, for it to go back to
    /// when a row runs (Escape and a press outside are the popover's).
    came_from: Option<FocusHandle>,
    /// The hint the shared field shows now (the Library's, the Tools' or the Layouts').
    query_hint: &'static str,
    /// The pane's frame: the keyboard on any of its rows is in it.
    frame_focus: Option<FocusHandle>,
    /// The open pane's frame as laid out: a Resource dragged over it lands nowhere.
    frame_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// A Resource dragged out of the Library pane: the Panel under the pointer, the part of it
    /// a drop there fills (all of it, or its right quarter) and whether that is a new Panel
    /// beside it (egui's `drop_target`).
    drop_target: Option<(obs_engine::PanelId, Bounds<Pixels>, bool)>,
    /// Where each Launcher's pane drops from, as laid out (its button, the » button or the
    /// toolbar's start).
    pub(crate) anchors: Rc<RefCell<HashMap<Launcher, Bounds<Pixels>>>>,
}

impl Panes {
    /// The pane `which` opened: an empty field, the first row picked, the Layouts read again.
    pub(crate) fn opened(&mut self) {
        // The popover gives the keyboard to the pane's field as it opens from its command
        // (`pane_focus`); opened by its button, the pane does as it draws (`focus_field`).
        self.selected = 0;
        self.fresh = true;
        self.focus_field = false;
        self.scroll_to_selected = true;
        self.cards = None;
        self.renaming = None;
        self.hovered_card = None;
        self.pressed_card = None;
    }

    /// The pane closed.
    pub(crate) fn closed(&mut self) {
        self.renaming = None;
        self.hovered_card = None;
        self.came_from = None;
    }

    /// Whether the keyboard is in the pane: one of its fields or rows.
    fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        if (self.frame_focus.as_ref()).is_some_and(|f| f.contains_focused(window, cx)) {
            return true;
        }
        let fields = (self.query.iter().map(|(_, f)| f))
            .chain(self.guide_inputs.values().map(|(_, f)| f))
            .chain(self.renaming.iter().map(|(_, f)| f));
        fields
            .into_iter()
            .any(|f| f.read(cx).focus_handle(cx).is_focused(window))
    }

    /// The pane's frame's focus: a closed pane's popover tracks it.
    pub(crate) fn frame_focus(&mut self, cx: &mut App) -> FocusHandle {
        (self.frame_focus.get_or_insert_with(|| cx.focus_handle())).clone()
    }

    /// Forget the Layouts' cards, so the pane shows them as they are when it opens again.
    pub(crate) fn forget_cards(&mut self) {
        self.cards = None;
    }

    /// The text of the pane's search or filter field.
    pub fn query(&self, cx: &App) -> String {
        self.query
            .as_ref()
            .map(|(_, q)| q.read(cx).value().to_string())
            .unwrap_or_default()
    }

    /// The saved Layout being renamed, if one is.
    pub fn renaming(&self) -> Option<&str> {
        self.renaming.as_ref().map(|(n, _)| n.as_str())
    }

    /// Tests: how many Guides' boxes have been made (each the first time the Guides pane
    /// needs it).
    #[cfg(feature = "test-support")]
    pub fn guide_boxes(&self) -> usize {
        self.guide_inputs.len()
    }
}

/// One Library pane row, as drawn.
struct ResourceRow {
    item: Item,
    abbreviation: String,
    title: String,
    detail: String,
}

/// A key a pane takes before its field.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Up,
    Down,
    Left,
    Right,
}

/// A probe the size of what it is in that notes where `which`'s pane drops from as it is
/// laid out, and redraws the Shell when that moved while the pane is `open` (a pane's list
/// room comes from it).
pub(crate) fn anchor_probe(
    anchors: Rc<RefCell<HashMap<Launcher, Bounds<Pixels>>>>,
    which: &[Launcher],
    open: bool,
    view: gpui_kit::EntityId,
) -> impl IntoElement {
    let which = which.to_vec();
    canvas(
        move |bounds, _, cx| {
            let mut moved = false;
            for w in &which {
                let before = anchors.borrow_mut().insert(*w, bounds);
                moved |= before != Some(bounds);
            }
            if moved && open {
                cx.notify(view);
            }
        },
        |_, _, _, _| (),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl Shell {
    /// Note where the keyboard is as pane `which` opens, before the pane takes it.
    pub(crate) fn note_pane_opener(&mut self, window: &Window, cx: &App) {
        let p = &self.toolbar.panes;
        if p.came_from.is_none() && !p.has_keyboard(window, cx) {
            self.toolbar.panes.came_from = window.focused(cx);
        }
    }

    /// The pane closed as a row ran: the keyboard goes back where it was when it opened from
    /// the keyboard, else to the window, as a menu gives it back as its item runs; the command
    /// then puts it where it goes (a Tab it opens).
    fn pane_gives_keyboard_back(&mut self, window: &mut Window, cx: &mut App) {
        let back = self.toolbar.panes.came_from.take();
        if self.toolbar.panes.has_keyboard(window, cx) {
            self.give_keyboard_back(back, window, cx);
        }
    }

    /// The pane's field, made in this window (and made again in another, as a Tab's fields
    /// are, #388), with the pick going back to the top as it is typed in.
    fn pane_query(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let (state, made) =
            crate::favorites::field_in(&mut self.toolbar.panes.query, "", window, cx);
        if made {
            self.toolbar.panes.query_hint = "";
            cx.subscribe(&state, |s, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    let p = &mut s.toolbar.panes;
                    p.selected = 0;
                    p.scroll_to_selected = true;
                    cx.notify();
                }
            })
            .detach();
        }
        state
    }

    /// Guide `id`'s box, made in this window; the keyboard going into it picks its row.
    fn guide_input(
        &mut self,
        id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let mut slot = self.toolbar.panes.guide_inputs.remove(id);
        let (state, made) = crate::favorites::field_in(&mut slot, guide_hint(id), window, cx);
        if let Some(slot) = slot {
            self.toolbar.panes.guide_inputs.insert(id, slot);
        }
        if made {
            cx.subscribe(&state, move |s, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Focus) {
                    let at = guide_rows(&s.session).iter().position(|(g, _)| *g == id);
                    if let Some(at) = at
                        && s.toolbar.panes.selected != at
                    {
                        s.toolbar.panes.selected = at;
                        cx.notify();
                    }
                }
            })
            .detach();
        }
        state
    }

    /// Where pane `which` puts the keyboard when it opens: its field, or the picked Guide's
    /// box (made here, so the pane's popover can be given it before the pane is drawn).
    pub(crate) fn pane_focus(
        &mut self,
        which: Launcher,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FocusHandle {
        if which == Launcher::Guides {
            let rows = guide_rows(&self.session);
            let at = self
                .toolbar
                .panes
                .selected
                .min(rows.len().saturating_sub(1));
            if let Some((id, _)) = rows.get(at) {
                let input = self.guide_input(id, window, cx);
                return input.read(cx).focus_handle(cx);
            }
        }
        if which == Launcher::Layouts
            && let Some((_, input)) = &self.toolbar.panes.renaming
        {
            return input.read(cx).focus_handle(cx);
        }
        self.pane_query(window, cx).read(cx).focus_handle(cx)
    }

    /// Launcher `which`'s pane, while it is open: its frame, its field and its rows, with the
    /// keys it takes before its field.
    pub(crate) fn launcher_pane(
        &mut self,
        which: Launcher,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let query = self.pane_query(window, cx);
        if std::mem::take(&mut self.toolbar.panes.fresh) && !query.read(cx).value().is_empty() {
            query.update(cx, |s, cx| s.set_value("", window, cx));
        }
        // The Library's, Tools' and Layouts' panes share one field: its hint is set when it
        // changes (setting it redraws the field).
        let hint = match which {
            Launcher::Library => SEARCH_HINT,
            Launcher::Tools => TOOLS_HINT,
            Launcher::Layouts | Launcher::Guides => LAYOUTS_HINT,
        };
        if which != Launcher::Guides && self.toolbar.panes.query_hint != hint {
            self.toolbar.panes.query_hint = hint;
            query.update(cx, |s, cx| s.set_placeholder(hint, window, cx));
        }
        if which == Launcher::Layouts && self.toolbar.panes.cards.is_none() {
            menus::count_user_read();
            self.toolbar.panes.cards = Some(self.session.layout_cards());
        }
        let len = self.pane_items(which, cx).len();
        let p = &mut self.toolbar.panes;
        p.selected = p.selected.min(len.saturating_sub(1));
        if std::mem::take(&mut p.focus_field) {
            let handle = self.pane_focus(which, window, cx);
            if !handle.contains_focused(window, cx) {
                handle.focus(window, cx);
            }
        }
        let body = match which {
            Launcher::Library => self.library_pane(&query, look, window, cx),
            Launcher::Guides => self.guides_pane(look, window, cx),
            Launcher::Tools => self.tools_pane(&query, look, window, cx),
            Launcher::Layouts => self.layouts_pane(&query, look, window, cx),
        };
        let frame_focus = self.toolbar.panes.frame_focus(cx);
        pane_frame(which, look)
            .capture_action(
                cx.listener(move |s, _: &MoveDown, w, cx| s.pane_key(which, Step::Down, w, cx)),
            )
            .capture_action(
                cx.listener(move |s, _: &MoveUp, w, cx| s.pane_key(which, Step::Up, w, cx)),
            )
            .capture_action(
                cx.listener(move |s, _: &MoveLeft, w, cx| s.pane_key(which, Step::Left, w, cx)),
            )
            .capture_action(
                cx.listener(move |s, _: &MoveRight, w, cx| s.pane_key(which, Step::Right, w, cx)),
            )
            .capture_action(cx.listener(move |s, e: &Enter, w, cx| {
                cx.stop_propagation();
                s.pane_enter(which, e.secondary, w, cx);
            }))
            .capture_action(cx.listener(move |s, _: &Escape, w, cx| {
                // Escape while renaming only stops renaming; else the pane closes.
                if which == Launcher::Layouts && s.toolbar.panes.renaming.is_some() {
                    cx.stop_propagation();
                    s.stop_renaming(w, cx);
                }
            }))
            .capture_action(cx.listener(move |s, _: &Delete, _, cx| {
                if which == Launcher::Layouts && s.delete_picked_layout(cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                s.pane_key_down(which, e, w, cx);
            }))
            .child(body)
            .child({
                let at = self.toolbar.panes.frame_bounds.clone();
                canvas(move |bounds, _, _| at.set(Some(bounds)), |_, _, _, _| ())
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
            })
            // Observed, so tests read the pane's texts and controls (it is drawn in the
            // popover's own layer).
            .test_support()
            .track_focus(&frame_focus)
            .into_any_element()
    }

    /// Keys with no binding in a field (F2), and the arrows and Enter while a row has the
    /// keyboard rather than the field.
    fn pane_key_down(
        &mut self,
        which: Launcher,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let k = &e.keystroke;
        if k.modifiers.modified() {
            return;
        }
        let step = match k.key.as_str() {
            "down" => Some(Step::Down),
            "up" => Some(Step::Up),
            // F2 while renaming is ignored, as egui's: the box keeps what was typed.
            "f2" if which == Launcher::Layouts => {
                if self.toolbar.panes.renaming.is_none() {
                    self.rename_picked_layout(window, cx);
                }
                cx.stop_propagation();
                return;
            }
            _ => None,
        };
        if let Some(step) = step {
            self.pane_key(which, step, window, cx);
        }
    }

    /// ↑ ↓ (and in the Layouts' cards ← →) move the pick, as egui's `pane_keys`.
    fn pane_key(
        &mut self,
        which: Launcher,
        step: Step,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let renaming = self.toolbar.panes.renaming.is_some();
        let filtered = !self.toolbar.panes.query(cx).trim().is_empty();
        let sideways = matches!(step, Step::Left | Step::Right);
        // ← → move in a field's text, but walk the cards while the Layouts' filter is empty.
        if renaming || (sideways && (which != Launcher::Layouts || filtered)) {
            return;
        }
        cx.stop_propagation();
        let items = self.pane_items(which, cx);
        let last = items.len().saturating_sub(1);
        let p = &mut self.toolbar.panes;
        let before = p.selected;
        let grid = (which == Launcher::Layouts && !filtered).then(|| {
            let cards = p.cards.clone().unwrap_or_default();
            let shown = cards_matching(&cards, "");
            layout_grid(
                &cards,
                &shown,
                footer(&self.session, Launcher::Layouts).len(),
            )
        });
        let p = &mut self.toolbar.panes;
        p.selected = match (step, &grid) {
            (Step::Down, Some(rows)) => grid_step(rows, p.selected, true),
            (Step::Up, Some(rows)) => grid_step(rows, p.selected, false),
            (Step::Down, None) | (Step::Right, _) => (p.selected + 1).min(last),
            (Step::Up, None) | (Step::Left, _) => p.selected.saturating_sub(1),
        };
        if p.selected != before {
            p.scroll_to_selected = true;
            // The Guides' keyboard goes to the picked Guide's box.
            if which == Launcher::Guides {
                let handle = self.pane_focus(which, window, cx);
                handle.focus(window, cx);
            }
            cx.notify();
        }
    }

    /// Enter: the picked row runs (`new_tab`: Ctrl/Cmd+Enter), as it is after this frame's
    /// typing; while renaming, the new name is kept.
    fn pane_enter(
        &mut self,
        which: Launcher,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if which == Launcher::Layouts && self.toolbar.panes.renaming.is_some() {
            self.finish_renaming(window, cx);
            return;
        }
        let items = self.pane_items(which, cx);
        let p = &mut self.toolbar.panes;
        p.selected = p.selected.min(items.len().saturating_sub(1));
        if let Some(item) = items.get(p.selected).cloned() {
            self.run_pane_item(which, item, new_tab, window, cx);
        }
    }

    /// The rows pane `which` lists now, in order, as Enter and the arrows count them.
    fn pane_items(&self, which: Launcher, cx: &App) -> Vec<Item> {
        let query = self.toolbar.panes.query(cx);
        match which {
            Launcher::Library => {
                let sections = library_sections(&self.session, &query);
                (sections.iter())
                    .flat_map(|(_, rows)| rows.iter().map(|r| r.item.clone()))
                    .chain(
                        (footer(&self.session, Launcher::Library).into_iter())
                            .map(|(id, _, _)| Item::Command(id)),
                    )
                    .collect()
            }
            Launcher::Guides => (guide_rows(&self.session).into_iter())
                .map(|(id, _)| Item::Command(id))
                .collect(),
            Launcher::Tools => (tool_rows(&self.session, &query).into_iter())
                .map(|(id, ..)| Item::Command(id))
                .collect(),
            Launcher::Layouts => {
                let cards = self.toolbar.panes.cards.as_deref().unwrap_or_default();
                let needle = query.trim().to_lowercase();
                layout_items(
                    &cards_matching(cards, &needle),
                    &footer(&self.session, Launcher::Layouts),
                )
            }
        }
    }

    /// Run what a pane's row stands for, then close the pane (egui's `run_item`).
    fn run_pane_item(
        &mut self,
        which: Launcher,
        item: Item,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pane_gives_keyboard_back(window, cx);
        self.toolbar.open = None;
        self.toolbar.panes.closed();
        match item {
            Item::Resource(id) => {
                self.run(
                    "toolbar.open_resource",
                    &json!({ "id": id, "new_tab": new_tab }),
                );
            }
            Item::Favorite(id) => {
                self.run("favorite.open", &json!({ "id": id, "split": new_tab }));
            }
            Item::Command(id) if which == Launcher::Guides => {
                let input = self
                    .toolbar
                    .panes
                    .guide_inputs
                    .get(id)
                    .map(|(_, i)| i.clone());
                let typed = input
                    .as_ref()
                    .map(|i| i.read(cx).value().trim().to_string())
                    .unwrap_or_default();
                if id == "guide.word_study" && !typed.is_empty() {
                    self.word_study_at(&typed);
                } else {
                    let (command, params) = guide_with(id, &typed);
                    self.run(command, &params);
                }
                if let Some(input) = input {
                    input.update(cx, |s, cx| s.set_value("", window, cx));
                }
            }
            Item::Command(id) => {
                let splits = (self.session.commands().get(id))
                    .is_some_and(|c| c.params.iter().any(|p| p.name == "split"));
                let params = if new_tab && splits {
                    json!({ "split": true })
                } else {
                    json!({})
                };
                self.run(id, &params);
            }
            Item::Layout(i) => {
                let card = (self.toolbar.panes.cards.take()).and_then(|c| c.get(i).cloned());
                if let Some(card) = card {
                    if let Some(why) = card.unavailable {
                        self.session
                            .workspace
                            .push_effect(obs_engine::Effect::Message(format!(
                                "{}: {why}",
                                card.name
                            )));
                    } else if card.builtin {
                        self.run("layout.builtin", &json!({ "name": card.name }));
                    } else {
                        self.run("layout.restore", &json!({ "name": card.name }));
                    }
                }
            }
        }
        cx.notify();
    }

    /// Word Study at what was typed: a Strong's number, a Lemma or its transliteration, or
    /// English words (the chooser), read as the Command box reads `ws …` (egui's
    /// `word_study_at`).
    fn word_study_at(&mut self, typed: &str) {
        let s = &mut self.session;
        let best = s
            .command_box_suggestions(&format!("ws {typed}"))
            .into_iter()
            .find(|g| matches!(g.action.kind(), "word_study" | "word_study_words"));
        let ran = match best {
            Some(g) => s.run_command_box_action(&g.action, false).map(|_| ()),
            None => s
                .run("word_study.choose", &json!({ "words": typed }))
                .map(|_| ()),
        };
        if let Err(e) = ran {
            s.workspace
                .push_effect(obs_engine::Effect::Message(e.to_string()));
        }
    }

    /// F2 (or a card's Rename): rename the picked saved Layout in place, its box holding its
    /// name, with the keyboard.
    fn rename_picked_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.pane_items(Launcher::Layouts, cx);
        let picked = items.get(self.toolbar.panes.selected).cloned();
        let cards = self.toolbar.panes.cards.as_deref().unwrap_or_default();
        if let Some(Item::Layout(i)) = picked
            && let Some(card) = cards.get(i)
            && !card.builtin
        {
            let name = card.name.clone();
            self.start_renaming(name, window, cx);
        }
    }

    fn start_renaming(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(name.clone(), window, cx);
            s
        });
        input.read(cx).focus_handle(cx).focus(window, cx);
        self.toolbar.panes.renaming = Some((name, input));
        cx.notify();
    }

    /// Escape while renaming: the card's name stays, the keyboard goes back to the filter.
    fn stop_renaming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toolbar.panes.renaming = None;
        let handle = self.pane_query(window, cx).read(cx).focus_handle(cx);
        handle.focus(window, cx);
        cx.notify();
    }

    /// Enter while renaming: the Layout takes the name typed.
    fn finish_renaming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((name, input)) = self.toolbar.panes.renaming.clone() else {
            return;
        };
        let to = input.read(cx).value().trim().to_string();
        if self
            .run("layout.rename", &json!({ "name": name, "to": to }))
            .is_some()
        {
            self.toolbar.panes.cards = None;
            self.stop_renaming(window, cx);
        }
    }

    /// Delete with the filter empty (or only spaces, egui's trimmed needle): the picked saved
    /// Layout is deleted; the pane stays. Whether it was (else Delete edits the filter).
    fn delete_picked_layout(&mut self, cx: &mut Context<Self>) -> bool {
        let filtered = !self.toolbar.panes.query(cx).trim().is_empty();
        if self.toolbar.panes.renaming.is_some() || filtered {
            return false;
        }
        let items = self.pane_items(Launcher::Layouts, cx);
        let picked = items.get(self.toolbar.panes.selected).cloned();
        let cards = self.toolbar.panes.cards.as_deref().unwrap_or_default();
        let Some(Item::Layout(i)) = picked else {
            return false;
        };
        let Some(card) = cards.get(i).filter(|c| !c.builtin) else {
            return false;
        };
        let name = card.name.clone();
        self.delete_layout(&name, cx);
        true
    }

    fn delete_layout(&mut self, name: &str, cx: &mut Context<Self>) {
        self.run("layout.delete", &json!({ "name": name }));
        let p = &mut self.toolbar.panes;
        p.cards = None;
        p.selected = p.selected.saturating_sub(1);
        p.focus_field = true;
        cx.notify();
    }

    /// A Resource dragged out of the Library pane moved to `at`, seen by `panel`'s frame laid
    /// out at `bounds`: that Panel is the drop target while the pointer is in it and not over
    /// the pane (egui's `library_drag`).
    pub(crate) fn library_drag_moved(
        &mut self,
        panel: obs_engine::PanelId,
        bounds: Bounds<Pixels>,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let p = &mut self.toolbar.panes;
        let over_pane =
            self.toolbar.open.is_some() && p.frame_bounds.get().is_some_and(|f| f.contains(&at));
        let target = (bounds.contains(&at) && !over_pane).then(|| {
            let (area, beside) = drop_area(bounds, at);
            (panel, area, beside)
        });
        let mine = p.drop_target.is_some_and(|(t, ..)| t == panel);
        if (target.is_some() || mine) && p.drop_target != target {
            p.drop_target = target;
            cx.notify();
        }
    }

    /// A Resource dragged out of the Library pane was let go over a Panel's frame: it opens
    /// where it was marked.
    pub(crate) fn library_drag_landed(
        &mut self,
        drag: &LibraryDrag,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((panel, _, beside)) = self.toolbar.panes.drop_target.take() {
            self.library_dropped(drag, panel, beside, window, cx);
        }
    }

    /// The mark over the Panel (or its right quarter) a dragged Resource would land in: egui's
    /// `toolbar_look::drop_target`, the lapis at `alpha::TINT` inside a thick lapis edge. It
    /// goes when the drag ends.
    pub(crate) fn library_drop_mark(&mut self, look: &Look, cx: &App) -> Option<AnyElement> {
        if !cx.has_active_drag() {
            self.toolbar.panes.drop_target = None;
        }
        let (_, area, _) = self.toolbar.panes.drop_target?;
        #[cfg(feature = "test-support")]
        crate::workspace::observed::drew_library_drop_target(area);
        let lapis = look.chrome.lapis;
        Some(
            div()
                .absolute()
                .left(area.origin.x)
                .top(area.origin.y)
                .w(area.size.width)
                .h(area.size.height)
                .rounded(px(look.pt(radius::M)))
                .bg(crate::tokens::with_alpha(lapis, crate::tokens::alpha::TINT))
                .border(px(stroke::THICK))
                .border_color(rgba(lapis))
                .into_any_element(),
        )
    }

    /// A Resource dragged out of the Library pane landed on `panel` (`beside`: its right
    /// quarter, a new Panel beside it): the pane closes and it opens there.
    fn library_dropped(
        &mut self,
        drag: &LibraryDrag,
        panel: obs_engine::PanelId,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pane_gives_keyboard_back(window, cx);
        self.toolbar.open = None;
        self.toolbar.panes.closed();
        let params = if beside {
            json!({ "id": drag.id, "beside": panel.0 })
        } else {
            json!({ "id": drag.id, "panel": panel.0 })
        };
        self.run("toolbar.open_resource", &params);
        cx.notify();
    }

    /// How tall the pane may grow from its anchor to the window's edge (egui's `pane_span`).
    fn pane_span(&self, which: Launcher, look: &Look, window: &Window) -> f32 {
        let height = window.viewport_size().height.as_f32();
        let gap = look.pt(space::S);
        let anchor = self.toolbar.panes.anchors.borrow().get(&which).copied();
        let Some(a) = anchor else {
            return height - crate::menu_bar::menu_bar_height(look) - gap;
        };
        match self.session.toolbar.position {
            obs_engine::ToolbarPosition::Top => height - a.bottom().as_f32() - gap,
            obs_engine::ToolbarPosition::Bottom => a.top().as_f32() - gap,
            _ => height - a.top().as_f32(),
        }
    }

    /// The height left for a pane's scrolling list under `above` (points laid out over it in
    /// the pane), keeping room for the footer links under it; never less than `least`
    /// (egui's `list_room`).
    fn list_room(
        &self,
        which: Launcher,
        above: f32,
        least: f32,
        look: &Look,
        window: &Window,
    ) -> f32 {
        let span = self.pane_span(which, look, window);
        (span - look.pt(above) - look.pt(BELOW_LIST)).max(look.pt(least))
    }

    /// The Library pane: search, Recent, Favorites and Preferred rows, footer links.
    fn library_pane(
        &mut self,
        query: &Entity<InputState>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let typed = query.read(cx).value().to_string();
        let sections = library_sections(&self.session, &typed);
        let footer = footer(&self.session, Launcher::Library);
        let selected = self.toolbar.panes.selected;
        let room = self
            .list_room(
                Launcher::Library,
                size::CONTROL + space::S,
                ROW * 2.0,
                look,
                window,
            )
            .min(look.pt(LIBRARY_LIST));
        let field = pane_field("launcher-search", query, SEARCH_HINT, look, window, cx);
        let mut list = div()
            .id("library-rows")
            .flex()
            .flex_col()
            .gap(px(look.pt(space::S)))
            .w(px(look.pt(LIBRARY_WIDTH)))
            .max_h(px(room))
            .overflow_y_scroll()
            .track_scroll(&self.toolbar.panes.scroll);
        let mut child = 0;
        let mut selected_child = None;
        if sections.is_empty() {
            let note: SharedString = format!("No Resource matches “{}”", typed.trim()).into();
            list = list.child(
                div()
                    .mt(px(look.pt(space::S)))
                    .text_size(px(look.pt(text::BODY)))
                    .text_color(rgba(ch.muted))
                    .child(note.clone())
                    .test_text(note),
            );
        }
        let mut index = 0;
        for (heading, rows) in sections {
            list = list.child(pane_heading(&heading, look));
            child += 1;
            for row in rows {
                if index == selected {
                    selected_child = Some(child);
                }
                list = list.child(self.resource_row(row, index, index == selected, look, cx));
                child += 1;
                index += 1;
            }
        }
        self.scroll_pick_into_view(selected_child);
        let links = self.footer_links(Launcher::Library, &footer, index, look, cx);
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(look.pt(space::S)))
            .child(field.w(px(look.pt(LIBRARY_WIDTH))))
            .child(list)
            .child(pane_rule(LIBRARY_WIDTH, look))
            .child(links)
            .into_any_element()
    }

    /// Scroll the picked row (the list's `child`th) into view when the keyboard moved it.
    fn scroll_pick_into_view(&mut self, child: Option<usize>) {
        if std::mem::take(&mut self.toolbar.panes.scroll_to_selected) {
            match child {
                Some(n) => self.toolbar.panes.scroll.scroll_to_item(n),
                None => self
                    .toolbar
                    .panes
                    .scroll
                    .set_offset(gpui_kit::point(px(0.0), px(0.0))),
            }
        }
    }

    /// One Library pane row, the `index`th: the abbreviation in a chip (a Favorite's star),
    /// the title, and the type and language at the right (egui's `resource_row`). A click
    /// opens it (Ctrl/Cmd: in a new split); dragged, it lands on a Panel.
    fn resource_row(
        &self,
        row: ResourceRow,
        index: usize,
        selected: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Button {
        let ch = look.chrome;
        let name = format!("{} — {}", row.abbreviation, row.title);
        let chip = match &row.item {
            Item::Favorite(_) => div()
                .child(Icon::StarFilled.element(look.pt(size::ICON_SMALL), rgba(ch.gilt)))
                .into_any_element(),
            _ => {
                let abbreviation: SharedString = row.abbreviation.clone().into();
                div()
                    .max_w(px(look.pt(CHIP_ABBREVIATION - 2.0 * space::XS)))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.lapis))
                    .child(abbreviation.clone())
                    .test_text(abbreviation)
                    .into_any_element()
            }
        };
        let title: SharedString = row.title.clone().into();
        let detail: SharedString = row.detail.clone().into();
        let item = row.item.clone();
        let mut b = list_row(
            // By its place in the list: a Resource is in Recent and under its type too.
            ElementId::Name(format!("pane-row-{index}-{name}").into()),
            &name,
            selected,
            look,
        )
        .child(
            div()
                .ml(px(look.pt(ROW_PAD)))
                .w(px(look.pt(CHIP_ABBREVIATION)))
                .h(px(look.pt(size::CHIP)))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(look.pt(radius::S)))
                .border(px(stroke::HAIR))
                .border_color(rgba(ch.rule))
                .bg(rgba(ch.surface))
                .child(chip),
        )
        .child(
            div()
                .ml(px(look.pt(ROW_PAD)))
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(look.pt(text::BODY)))
                .text_color(rgba(ch.ink))
                .child(title.clone())
                .test_text(title),
        )
        .child(
            div()
                .ml(px(look.pt(ROW_PAD)))
                .mr(px(look.pt(ROW_PAD)))
                .flex_none()
                .text_size(px(look.pt(text::SMALL)))
                .text_color(rgba(ch.muted))
                .child(detail.clone())
                .test_text(detail),
        )
        .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
            let new_tab = e.modifiers().secondary(cx);
            s.run_pane_item(Launcher::Library, item.clone(), new_tab, w, cx);
        }));
        if let Item::Resource(id) = &row.item {
            let drag = LibraryDrag {
                id: id.clone(),
                abbreviation: row.abbreviation.clone(),
            };
            let look = look.clone();
            b = b.on_drag(drag, move |drag, _, _, cx| {
                let ghost = DragGhost {
                    abbreviation: drag.abbreviation.clone().into(),
                    look: look.clone(),
                };
                cx.new(|_| ghost)
            });
        }
        b
    }

    /// A pane's footer links (the Launcher's commands that are no rows of their own), picked
    /// from the keyboard after the `before` rows (egui's `footer_link`s).
    fn footer_links(
        &self,
        which: Launcher,
        footer: &[(&'static str, String, bool)],
        before: usize,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Div {
        let selected = self.toolbar.panes.selected;
        let mut out = div()
            .flex()
            .flex_row()
            .flex_none()
            .gap(px(look.pt(space::XXS)));
        for (n, (id, label, enabled)) in footer.iter().enumerate() {
            let id = *id;
            out = out.child(
                footer_link(id, label, *enabled, before + n == selected, look).on_click(
                    cx.listener(move |s, _, w, cx| {
                        s.run_pane_item(which, Item::Command(id), false, w, cx);
                    }),
                ),
            );
        }
        out
    }

    /// The Guides pane: each Guide with a box for its Key, and the line under them.
    fn guides_pane(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let selected = self.toolbar.panes.selected;
        // `space::XXS` between the rows, as egui's pane leaves them: its `ui.put` of each
        // Guide's box moves the cursor to the box's bottom (`space::XS` above the row's) and
        // `space::S` on, 2 points under the row; the note then has `space::XXS` more over it
        // (egui's `add_space`), 4 points in all.
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XXS)))
            .w(px(look.pt(GUIDES_WIDTH)));
        for (i, (id, label)) in guide_rows(&self.session).into_iter().enumerate() {
            let input = self.guide_input(id, window, cx);
            let hint = guide_hint(id);
            let name = Button::new(ElementId::Name(format!("guide-{id}").into()))
                .accessibility_label(label.clone())
                .w(px(look.pt(size::FIELD)))
                .h_full()
                .flex_none()
                .flex()
                .items_center()
                .rounded(px(look.pt(radius::M)))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .focus_visible(move |s| s.border_color(rgba(ch.lapis)))
                .children(plain_row_parts(
                    crate::icons::for_command(id),
                    &label,
                    "",
                    true,
                    look,
                ))
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.run_pane_item(Launcher::Guides, Item::Command(id), false, w, cx);
                }));
            let field = components::text_field_filling(
                ElementId::Name(format!("guide-input-{id}").into()),
                &input,
                format!("{label}: {hint}"),
                look,
                window,
                cx,
            );
            out = out.child(
                row_background(
                    div()
                        .id(ElementId::Name(format!("guide-row-{id}").into()))
                        .h(px(look.pt(ROW + space::M)))
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center(),
                    i == selected,
                    look,
                )
                .child(name)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .mr(px(look.pt(space::M)))
                        .child(field),
                ),
            );
        }
        out.child(
            div()
                .pt(px(look.pt(space::XXS)))
                .text_size(px(look.pt(text::SMALL)))
                .text_color(rgba(ch.muted))
                .child(GUIDES_NOTE)
                .test_text(GUIDES_NOTE),
        )
        .into_any_element()
    }

    /// The Tools pane: a filter and the Tools Launcher's commands with their icons and keys.
    fn tools_pane(
        &mut self,
        query: &Entity<InputState>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let typed = query.read(cx).value().to_string();
        let rows = tool_rows(&self.session, &typed);
        let selected = self.toolbar.panes.selected;
        let field = pane_field("launcher-filter", query, TOOLS_HINT, look, window, cx);
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::S)))
            .mt(px(look.pt(space::XS)))
            .w(px(look.pt(TOOLS_WIDTH)));
        if rows.is_empty() {
            list = list.child(
                div()
                    .text_size(px(look.pt(text::BODY)))
                    .text_color(rgba(ch.muted))
                    .child("No tool matches")
                    .test_text("No tool matches"),
            );
        }
        for (i, (id, label, key, enabled)) in rows.into_iter().enumerate() {
            let b = list_row(
                ElementId::Name(format!("tool-{id}").into()),
                label,
                i == selected,
                look,
            )
            .disabled(!enabled)
            .when_some(key.clone(), |b, k| b.aria_keyshortcuts(k))
            .children(plain_row_parts(
                crate::icons::for_command(id),
                label,
                key.as_deref().unwrap_or_default(),
                enabled,
                look,
            ))
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                let new_tab = e.modifiers().secondary(cx);
                s.run_pane_item(Launcher::Tools, Item::Command(id), new_tab, w, cx);
            }));
            list = list.child(b);
        }
        div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::S)))
            .child(field.w(px(look.pt(TOOLS_WIDTH))))
            .child(list)
            .into_any_element()
    }

    /// The Layouts pane: the saved and Built-in Layouts as cards, then Save and Reset.
    fn layouts_pane(
        &mut self,
        query: &Entity<InputState>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let width = CARDS_ACROSS as f32 * (CARD.0 + space::M) - space::M;
        let typed = query.read(cx).value().to_string();
        let needle = typed.trim().to_lowercase();
        let cards = self.toolbar.panes.cards.clone().unwrap_or_default();
        let shown = cards_matching(&cards, &needle);
        let footer = footer(&self.session, Launcher::Layouts);
        let renaming = self.toolbar.panes.renaming.is_some();
        let selected = self.toolbar.panes.selected;
        let (saved, builtin): (Vec<_>, Vec<_>) =
            (shown.iter().copied().enumerate()).partition(|(_, c)| !cards[*c].builtin);
        let above = if renaming {
            0.0
        } else {
            size::CONTROL + space::S
        };
        let room = self.list_room(Launcher::Layouts, above, CARD.1, look, window);
        // Each row of cards has `space::XS` under it and egui's item spacing (`space::S`)
        // after it, the last one too (the padding at the list's end).
        let mut list = div()
            .id("layout-cards")
            .flex()
            .flex_col()
            .gap(px(look.pt(space::S)))
            .pb(px(look.pt(space::S)))
            .w(px(look.pt(width)))
            .max_h(px(room))
            .overflow_y_scroll()
            .track_scroll(&self.toolbar.panes.scroll);
        let mut child = 0;
        let mut selected_child = None;
        list = list.child(pane_heading("Saved layouts", look));
        child += 1;
        if saved.is_empty() {
            let note = if needle.is_empty() {
                "None yet: Save Layout as… keeps the Workspace as it is now"
            } else {
                "No saved layout matches"
            };
            list = list.child(
                div()
                    .text_size(px(look.pt(text::BODY)))
                    .text_color(rgba(ch.muted))
                    .child(note)
                    .test_text(note),
            );
            child += 1;
        }
        for (group, heading) in [(saved, None), (builtin, Some("Built-in"))] {
            if let Some(h) = heading {
                list = list.child(pane_heading(h, look));
                child += 1;
            }
            for chunk in group.chunks(CARDS_ACROSS) {
                if chunk.iter().any(|(pos, _)| *pos == selected) {
                    selected_child = Some(child);
                }
                let mut row = div()
                    .flex()
                    .flex_row()
                    .flex_none()
                    .gap(px(look.pt(space::M)))
                    .mb(px(look.pt(space::XS)));
                for (pos, i) in chunk {
                    row = row.child(self.layout_card(
                        &cards[*i],
                        *i,
                        *pos == selected,
                        look,
                        window,
                        cx,
                    ));
                }
                list = list.child(row);
                child += 1;
            }
        }
        self.scroll_pick_into_view(selected_child);
        let links = self.footer_links(Launcher::Layouts, &footer, shown.len(), look, cx);
        let field = (!renaming).then(|| {
            pane_field("launcher-filter", query, LAYOUTS_HINT, look, window, cx)
                .w(px(look.pt(width)))
        });
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(look.pt(space::S)))
            .children(field)
            .child(list)
            .child(pane_rule(width, look))
            .child(links)
            .into_any_element()
    }

    /// One Layout card: its thumbnail and its name (egui's `layout_card`); one click loads it.
    /// A saved card hovered or picked has Rename and Delete; renamed, a box for its name.
    fn layout_card(
        &mut self,
        card: &LayoutCard,
        index: usize,
        selected: bool,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let dim = card.unavailable.is_some();
        let name: SharedString = card.name.clone().into();
        let border = if selected { ch.lapis } else { ch.rule };
        // In a High contrast theme (#224) the picked card's border is heavier, not only bluer.
        let edge = if selected && ch.high_contrast {
            stroke::THICK
        } else {
            stroke::HAIR
        };
        let thumb = div()
            .h(px(look.pt(THUMB_HEIGHT)))
            .w_full()
            .flex_none()
            .flex()
            .rounded(px(look.pt(radius::S)))
            .bg(rgba(ch.field))
            .p(px(look.pt(space::XS)))
            .child(match &card.thumbnail {
                Some(t) => thumbnail(t, dim, look),
                None => div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(look.pt(text::BODY)))
                    .text_color(rgba(ch.muted))
                    .child("—"),
            });
        let editing = (self.toolbar.panes.renaming.as_ref())
            .filter(|(from, _)| *from == card.name && !card.builtin)
            .map(|(_, input)| input.clone());
        let mut slot = div()
            .relative()
            .w_full()
            .flex_1()
            .mt(px(look.pt(space::XS)))
            .overflow_hidden();
        if editing.is_none() {
            slot = slot.child(
                div()
                    .mt(px(look.pt(space::XXS)))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_size(px(look.pt(text::LABEL)))
                    .text_color(rgba(if dim { ch.muted } else { ch.ink }))
                    .child(name.clone())
                    .test_text(name.clone()),
            );
            if let Some(why) = card.unavailable {
                slot = slot.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .whitespace_nowrap()
                        .text_size(px(look.pt(text::SMALL)))
                        .text_color(rgba(ch.muted))
                        .child(why)
                        .test_text(why),
                );
            }
        }
        // A Built-in this library cannot make is disabled for a screen reader, as egui's
        // `WidgetInfo`; a click on it still says why (on its slot, below).
        let mut b = Button::new(ElementId::Name(format!("layout-card-{}", card.name).into()))
            .accessibility_label(format!("Layout {}", card.name))
            .disabled(dim)
            .size_full()
            .flex()
            .flex_col()
            .items_start()
            .justify_start()
            .px(px(look.pt(space::M)))
            .pt(px(look.pt(space::M)))
            .pb(px(look.pt(space::XS)))
            .rounded(px(look.pt(radius::L)))
            .border(px(edge))
            .border_color(rgba(border))
            .bg(rgba(if selected { ch.selection } else { ch.surface }))
            .when(!selected, |b| b.hover(move |s| s.bg(rgba(ch.hover))))
            .focus_visible(move |s| s.border_color(rgba(ch.lapis)))
            .child(thumb)
            .child(slot)
            .on_click(cx.listener(move |s, _, w, cx| {
                s.run_pane_item(Launcher::Layouts, Item::Layout(index), false, w, cx);
            }));
        if let Some(why) = card.unavailable {
            b = b.with_tip(why);
        }
        let hovered = self.toolbar.panes.hovered_card.as_deref() == Some(card.name.as_str());
        let actions = (!card.builtin && editing.is_none() && (selected || hovered)).then(|| {
            let rename_name = card.name.clone();
            let delete_name = card.name.clone();
            div()
                .absolute()
                .right(px(look.pt(space::M)))
                .bottom(px(look.pt(space::XS)))
                .flex()
                .flex_row()
                .gap(px(look.pt(space::XXS)))
                .child(
                    card_action(("card-rename", index), "Rename", look).on_click(cx.listener(
                        move |s, _, w, cx| {
                            cx.stop_propagation();
                            s.start_renaming(rename_name.clone(), w, cx);
                        },
                    )),
                )
                .child(
                    card_action(("card-delete", index), "Delete", look).on_click(cx.listener(
                        move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.delete_layout(&delete_name, cx);
                        },
                    )),
                )
        });
        let field = editing.map(|input| {
            div()
                .absolute()
                .left(px(look.pt(space::M)))
                .right(px(look.pt(space::M)))
                .top(px(look.pt(space::M + THUMB_HEIGHT + space::XS)))
                .h(px(look.pt(size::CONTROL_COMPACT)))
                .child(components::text_field_filling(
                    "layout-rename",
                    &input,
                    RENAME_LABEL,
                    look,
                    window,
                    cx,
                ))
        });
        let card_name = card.name.clone();
        div()
            .id(ElementId::Name(
                format!("layout-card-slot-{}", card.name).into(),
            ))
            .relative()
            .flex_none()
            .w(px(look.pt(CARD.0)))
            .h(px(look.pt(CARD.1)))
            .when(dim, |d| {
                d.capture_any_mouse_down(cx.listener(move |s, _, _, _| {
                    s.toolbar.panes.pressed_card = Some(index);
                }))
                .on_mouse_up(
                    gpui_kit::MouseButton::Left,
                    cx.listener(move |s, _, w, cx| {
                        if s.toolbar.panes.pressed_card.take() == Some(index) {
                            s.run_pane_item(Launcher::Layouts, Item::Layout(index), false, w, cx);
                        }
                    }),
                )
            })
            .on_hover(cx.listener(move |s, on: &bool, _, cx| {
                let p = &mut s.toolbar.panes;
                let now = on.then(|| card_name.clone());
                let mine = *on || p.hovered_card.as_deref() == Some(card_name.as_str());
                if mine && p.hovered_card != now {
                    p.hovered_card = now;
                    cx.notify();
                }
            }))
            .child(b)
            .children(actions)
            .children(field)
            .into_any_element()
    }
}

/// The frame of a pane (egui's `dropdown_frame`, `components::popover_frame`): the field
/// colour, a hairline in the rule colour, egui's popover margin and the popup elevation.
fn pane_frame(which: Launcher, look: &Look) -> Stateful<Div> {
    let ch = look.chrome;
    div()
        .id(ElementId::Name(
            format!("launcher-pane-frame-{}", which.id()).into(),
        ))
        .role(Role::Group)
        .aria_label(SharedString::from(which.title()))
        .flex()
        .flex_col()
        .p(px(look.pt(crate::tokens::inset::POPOVER.0)))
        .rounded(px(look.pt(radius::L)))
        .border(px(stroke::HAIR))
        .border_color(rgba(ch.rule))
        .bg(rgba(ch.field))
        .text_color(rgba(ch.ink))
        .shadow(crate::tokens::shadow(
            crate::tokens::elevation::POPUP,
            ch.dark,
        ))
}

/// A pane's field (egui's `pane_field`): its hint as its placeholder and accessible name.
fn pane_field(
    id: &'static str,
    state: &Entity<InputState>,
    hint: &'static str,
    look: &Look,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    div().flex_none().child(components::text_field_filling(
        id, state, hint, look, window, cx,
    ))
}

/// A pane's section heading ("RECENT", "BIBLES"): `space::XS` over egui's section header, a
/// small muted capital caption.
fn pane_heading(title: &str, look: &Look) -> AnyElement {
    let t: SharedString = title.to_uppercase().into();
    div()
        .flex_none()
        .mt(px(look.pt(space::XS)))
        .text_size(px(look.pt(text::CAPTION)))
        .text_color(rgba(look.chrome.muted))
        .child(t.clone())
        .test_text(t)
        .into_any_element()
}

/// The rule between a pane's list and its footer links (egui's `ui.separator()`, after
/// `space::XS`).
fn pane_rule(width: f32, look: &Look) -> Div {
    div()
        .flex_none()
        .w(px(look.pt(width)))
        .mt(px(look.pt(space::XS)))
        .child(components::menu_separator(look))
}

/// A row's fill: the selection, with egui's lapis bar at its left, when picked; the hover
/// colour under the pointer (egui's `row_background`).
fn row_background<E: Styled + ParentElement + InteractiveElement + FluentBuilder>(
    e: E,
    selected: bool,
    look: &Look,
) -> E {
    let ch = look.chrome;
    let e = e.relative().rounded(px(look.pt(radius::M)));
    if selected {
        e.bg(rgba(ch.selection))
            .when(ch.high_contrast, |e| {
                e.border(px(stroke::MEDIUM)).border_color(rgba(ch.rule))
            })
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(look.pt(space::S)))
                    .bottom(px(look.pt(space::S)))
                    .w(px(look.pt(size::DOT)))
                    .rounded(px(look.pt(radius::XS)))
                    .bg(rgba(ch.lapis)),
            )
    } else {
        e.hover(move |s| s.bg(rgba(ch.hover)))
    }
}

/// A row of a pane's list: a button a row tall across the list, named `name`.
fn list_row(id: ElementId, name: &str, selected: bool, look: &Look) -> Button {
    let ch = look.chrome;
    let b = Button::new(id)
        .accessibility_label(name.to_string())
        .h(px(look.pt(ROW)))
        .w_full()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .text_size(px(look.pt(text::BODY)))
        .text_color(rgba(ch.ink))
        .focus_visible(move |s| s.border_color(rgba(ch.lapis)).border(px(stroke::MEDIUM)));
    row_background(b, selected, look)
}

/// A plain row's parts (egui's `plain_row`): the command's icon, its label, and a muted note
/// (a key) at the right.
fn plain_row_parts(
    icon: Option<Icon>,
    label: &str,
    note: &str,
    enabled: bool,
    look: &Look,
) -> Vec<AnyElement> {
    let ch = look.chrome;
    let mut out = Vec::new();
    if let Some(icon) = icon {
        out.push(
            div()
                .ml(px(look.pt(ROW_PAD)))
                .flex_none()
                .child(icon.element(
                    look.pt(size::ICON),
                    rgba(if enabled { ch.lapis } else { ch.muted }),
                ))
                .into_any_element(),
        );
    }
    let label: SharedString = label.to_string().into();
    out.push(
        div()
            .ml(px(look.pt(ROW_PAD)))
            .flex_1()
            .min_w(px(0.0))
            .whitespace_nowrap()
            .overflow_hidden()
            .text_size(px(look.pt(text::BODY)))
            .text_color(rgba(if enabled { ch.ink } else { ch.muted }))
            .child(label.clone())
            .test_text(label)
            .into_any_element(),
    );
    if !note.is_empty() {
        let note: SharedString = note.to_string().into();
        out.push(
            div()
                .mr(px(look.pt(ROW_PAD)))
                .flex_none()
                .text_size(px(look.pt(text::SMALL)))
                .text_color(rgba(ch.muted))
                .child(note.clone())
                .test_text(note)
                .into_any_element(),
        );
    }
    out
}

/// A footer link ("Get Resources…"), in the lapis, picked from the keyboard (egui's
/// `footer_link`).
fn footer_link(id: &str, label: &str, enabled: bool, selected: bool, look: &Look) -> Button {
    let ch = look.chrome;
    let label: SharedString = label.to_string().into();
    let b = Button::new(ElementId::Name(format!("pane-link-{id}").into()))
        .role(Role::Link)
        .accessibility_label(label.clone())
        .disabled(!enabled)
        .flex_none()
        .px(px(look.pt(space::S)))
        .py(px(look.pt(space::XS)))
        .text_size(px(look.pt(text::BODY)))
        .text_color(rgba(if enabled { ch.lapis } else { ch.muted }))
        .focus_visible(move |s| s.border_color(rgba(ch.lapis)).border(px(stroke::MEDIUM)))
        .child(div().child(label.clone()).test_text(label));
    row_background(b, selected, look)
}

/// A small text link inside a Layout card ("Rename", "Delete": egui's `card_action`).
fn card_action(id: impl Into<ElementId>, label: &'static str, look: &Look) -> Button {
    let ch = look.chrome;
    Button::new(id)
        .accessibility_label(label)
        .h(px(look.pt(size::BADGE)))
        .px(px(look.pt(space::M / 2.0)))
        .flex()
        .items_center()
        .rounded(px(look.pt(radius::S)))
        .text_size(px(look.pt(text::SMALL)))
        .text_color(rgba(ch.lapis))
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.border_color(rgba(ch.lapis)).border(px(stroke::MEDIUM)))
        .child(div().child(label).test_text(label))
}

/// A Layout's Panel tiling (egui's `paint_thumbnail`): each Panel a rounded tile with its
/// active Tab's title, topped by its Link set's colour; `dim` greys out a Built-in Layout this
/// library cannot make.
fn thumbnail(t: &LayoutThumbnail, dim: bool, look: &Look) -> Div {
    let ch = look.chrome;
    match t {
        LayoutThumbnail::Panel { title, link, tabs } => {
            let shown: SharedString = if *tabs > 1 {
                format!("{title} +{}", tabs - 1)
            } else {
                title.clone()
            }
            .into();
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .rounded(px(look.pt(radius::S)))
                .border(px(stroke::HAIR))
                .border_color(rgba(ch.rule))
                .bg(rgba(if dim { ch.field } else { ch.surface }))
                .when(link.is_some() && !dim, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w_full()
                            .h(px(look.pt(size::DOT)))
                            .rounded(px(look.pt(radius::XS)))
                            .bg(rgba(components::link_colour(*link, look))),
                    )
                })
                .child(
                    div()
                        .max_w_full()
                        .px(px(look.pt(space::S / 2.0)))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(look.pt(text::CAPTION)))
                        .text_color(rgba(if dim { ch.muted } else { ch.ink }))
                        .child(shown.clone())
                        .test_text(shown),
                )
        }
        LayoutThumbnail::Row(children) | LayoutThumbnail::Column(children) => {
            let across = matches!(t, LayoutThumbnail::Row(_));
            let mut out = div()
                .size_full()
                .flex()
                .gap(px(look.pt(space::XS)))
                .when(across, |d| d.flex_row())
                .when(!across, |d| d.flex_col());
            for (child, share) in children {
                let mut cell = div().flex().min_w(px(0.0)).min_h(px(0.0));
                let style = cell.style();
                style.flex_grow = Some(share.max(0.01));
                style.flex_shrink = Some(1.0);
                style.flex_basis = Some(gpui_kit::Length::Definite(px(0.0).into()));
                out = out.child(cell.child(thumbnail(child, dim, look)));
            }
            out
        }
    }
}

/// The ghost that follows the pointer while a Resource is dragged out of the Library pane
/// (egui's `drag_ghost`).
struct DragGhost {
    abbreviation: SharedString,
    look: Look,
}

impl gpui_kit::Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let look = &self.look;
        let ch = look.chrome;
        div()
            .ml(px(look.pt(space::L)))
            .mt(px(look.pt(space::M)))
            .px(px(look.pt(space::M)))
            .py(px(look.pt(space::XS)))
            .rounded(px(look.pt(radius::M)))
            .border(px(stroke::MEDIUM))
            .border_color(rgba(ch.lapis))
            .bg(rgba(ch.field))
            .text_size(px(look.pt(text::BODY)))
            .text_color(rgba(ch.lapis))
            .child(self.abbreviation.clone())
    }
}

/// Where a Resource let go at `at` over a Panel laid out at `bounds` lands: the part of the
/// Panel it fills, and whether that is a new Panel beside it (its right quarter; egui's
/// `drop_target`).
fn drop_area(bounds: Bounds<Pixels>, at: Point<Pixels>) -> (Bounds<Pixels>, bool) {
    let edge = bounds.right() - bounds.size.width * DROP_EDGE;
    if at.x >= edge {
        let quarter =
            Bounds::from_corners(gpui_kit::point(edge, bounds.top()), bounds.bottom_right());
        (quarter, true)
    } else {
        (bounds, false)
    }
}

/// The Library pane's sections for `query`: search results or Recent and Preferred rows, and
/// Favorites with nothing typed (egui's `library_sections`).
fn library_sections(s: &obs_engine::Session, query: &str) -> Vec<(String, Vec<ResourceRow>)> {
    let mut sections: Vec<(String, Vec<ResourceRow>)> = s
        .library_launcher(query)
        .into_iter()
        .map(|(section, rows)| {
            let heading = section.heading().to_string();
            let rows = rows
                .into_iter()
                .map(|r| ResourceRow {
                    detail: match section {
                        LibraryLauncherSection::Preferred(_) => r.language.clone(),
                        _ => r.detail(),
                    },
                    item: Item::Resource(r.resource_id),
                    abbreviation: r.abbreviation,
                    title: r.title,
                })
                .collect();
            (heading, rows)
        })
        .collect();
    let favorites: Vec<ResourceRow> = if query.trim().is_empty() {
        s.favorites()
            .iter()
            .take(4)
            .map(|f| ResourceRow {
                item: Item::Favorite(f.id),
                abbreviation: String::new(),
                title: f.label.clone(),
                detail: f.folder.clone(),
            })
            .collect()
    } else {
        Vec::new()
    };
    if !favorites.is_empty() {
        let at = usize::from(sections.first().is_some_and(|(h, _)| h == "Recent"));
        sections.insert(at, ("Favorites".into(), favorites));
    }
    sections
}

/// A pane's footer links: the Launcher's commands that are no rows of their own, labelled as
/// the menus label them (egui's `footer`): id, label, enabled.
fn footer(s: &obs_engine::Session, which: Launcher) -> Vec<(&'static str, String, bool)> {
    which
        .items()
        .iter()
        .filter_map(|i| match i {
            MenuItem::Command(id) => Some(*id),
            _ => None,
        })
        .filter_map(|id| {
            let spec = s.commands().get(id)?;
            let label = match id {
                "library.open" => "Open full Library".to_string(),
                "library.get_resources" => match s.resource_updates().updates.len() {
                    0 => spec.label.to_string(),
                    1 => format!("{} (1 update)", spec.label),
                    n => format!("{} ({n} updates)", spec.label),
                },
                _ => spec.label.to_string(),
            };
            Some((id, label, s.is_enabled(id)))
        })
        .collect()
}

/// The Guides: each Guide's command and label.
fn guide_rows(s: &obs_engine::Session) -> Vec<(&'static str, String)> {
    (footer(s, Launcher::Guides).into_iter())
        .map(|(id, label, _)| (id, label))
        .collect()
}

/// The Tools Launcher's commands whose label holds `query`: id, label, the key the user has
/// for it now (#177; none when cleared), enabled (egui's `tool_rows`).
fn tool_rows(
    s: &obs_engine::Session,
    query: &str,
) -> Vec<(&'static str, &'static str, Option<String>, bool)> {
    let needle = query.trim().to_lowercase();
    (footer(s, Launcher::Tools).into_iter())
        .filter_map(|(id, _, enabled)| {
            let spec = s.commands().get(id)?;
            Some((id, spec.label, menus::shortcut_label(s, id), enabled))
        })
        .filter(|(_, label, _, _)| needle.is_empty() || label.to_lowercase().contains(&needle))
        .collect()
}

/// What a Guide's box asks for.
pub fn guide_hint(id: &str) -> &'static str {
    match id {
        "guide.passage_guide" => "Passage, e.g. Jn 3:16",
        "guide.exegetical_guide" => "Passage, e.g. Ps 23",
        "guide.word_study" => "G26, ἀγάπη, agape or love",
        "guide.factbook" => "A person or place, e.g. Abraham",
        "guide.topic_guide" => "A topic, e.g. Forgiveness",
        _ => "",
    }
}

/// The command and parameters that open Guide `id` at `text` (none typed: as its menu item).
fn guide_with(id: &'static str, text: &str) -> (&'static str, Value) {
    if text.is_empty() {
        return (id, json!({}));
    }
    match id {
        "guide.passage_guide" | "guide.exegetical_guide" => (id, json!({ "passage": text })),
        "guide.factbook" => (id, json!({ "name": text })),
        "guide.topic_guide" => (id, json!({ "text": text })),
        _ => (id, json!({})),
    }
}

/// The item above (`down` false) or below `at` in `rows`, rows of item indices as the pane
/// draws them: the same column, or the row's last item when that row is shorter; `at` itself
/// at the top or bottom row (egui's `grid_step`).
fn grid_step(rows: &[Vec<usize>], at: usize, down: bool) -> usize {
    let Some((row, col)) = rows
        .iter()
        .enumerate()
        .find_map(|(r, items)| items.iter().position(|i| *i == at).map(|c| (r, c)))
    else {
        return at;
    };
    let to = if down {
        row.checked_add(1)
    } else {
        row.checked_sub(1)
    };
    to.and_then(|r| rows.get(r))
        .and_then(|items| items.get(col.min(items.len().saturating_sub(1))))
        .copied()
        .unwrap_or(at)
}

/// The Layout cards whose name holds `needle` (lower-case), by index.
fn cards_matching(cards: &[LayoutCard], needle: &str) -> Vec<usize> {
    (0..cards.len())
        .filter(|i| needle.is_empty() || cards[*i].name.to_lowercase().contains(needle))
        .collect()
}

/// The Layouts pane's items in order: the `shown` cards, then the footer links.
fn layout_items(shown: &[usize], footer: &[(&'static str, String, bool)]) -> Vec<Item> {
    (shown.iter().map(|i| Item::Layout(*i)))
        .chain(footer.iter().map(|(id, _, _)| Item::Command(id)))
        .collect()
}

/// The Layouts pane's items as drawn, as rows of item indices: the saved cards, the Built-in
/// cards, then the footer links.
fn layout_grid(cards: &[LayoutCard], shown: &[usize], footer: usize) -> Vec<Vec<usize>> {
    let (saved, builtin): (Vec<usize>, Vec<usize>) =
        (0..shown.len()).partition(|p| !cards[shown[*p]].builtin);
    let mut rows: Vec<Vec<usize>> = (saved.chunks(CARDS_ACROSS))
        .chain(builtin.chunks(CARDS_ACROSS))
        .map(<[usize]>::to_vec)
        .collect();
    if footer > 0 {
        rows.push((shown.len()..shown.len() + footer).collect());
    }
    rows
}
