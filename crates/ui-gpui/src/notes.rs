//! The Notes Tool on GPUI (#64, #395): the egui app's `shell/notes_tab.rs`, a Notebook column
//! beside a card list, drawn from the same engine data and commands (`notes.*`,
//! `notebook.*`, `annotation.*`).
//!
//! - **Column**: All, Needs attention (only when there are Orphaned annotations, or while it is
//!   chosen), each Notebook (its eye Show-in-text toggle, its count; double-click, or Rename…
//!   on its right-click menu, renames it in place; Delete… asks what happens to its
//!   Annotations: moved to the default Notebook, pre-selected, or deleted; either way undo
//!   brings everything back), + New notebook, and Export… (Markdown, HTML, Print / Save as
//!   PDF, #154).
//! - **Cards**, in Bible order or by last change, narrowed by the header's Filter box. A Note
//!   card shows its reference (a click follows its anchor; Ctrl/Cmd: a new Tab), quote and
//!   text (Note formatting, laid out by the layout workers and painted with `paint_glyph`,
//!   its links and Bible references buttons over their text); a Highlight card its style's
//!   swatch. Its … button and its right-click menu: Go to text, Move to Notebook, Move to
//!   selected text… (the Move Note box), Highlight style, Delete. An Orphaned card offers
//!   Re-attach here, Keep without anchor and Delete. Only the cards in view are made (GPUI's
//!   `list`).
//! - **Editing in place**: a click on a Note's text (or Enter on it) edits it with the Note
//!   editor (`note_editor.rs`). It saves a moment after the last keystroke
//!   ([`AUTOSAVE_SECS`]; the saves of one pass are one undo step), and when the keyboard
//!   leaves it, a press outside it, Esc or Ctrl+Enter end the pass. A save the database
//!   refuses keeps the text and the error, tries again a moment later, and offers Discard
//!   changes. While a card is edited the list keeps its order and members. The editing pass
//!   ends, saved, as soon as the Notes Tab is not shown (another Tab covers it, or it
//!   closed), before a restore replaces the User database, when the main window closes and
//!   when the app quits or restarts: a Note that cannot be saved keeps the window open,
//!   showing its card. A Note card in a reading pane's Note margin (#210, #513,
//!   `note_margin.rs`) is edited through the same [`CardEdit`], at [`EditPlace::Margin`]: one
//!   Note is edited at a time, wherever it is, and its text typed so far moves with it.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::base::{Button, FocusTrapElement as _, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnchoredPositionMode, AnyElement, AnyWindowHandle, App, Bounds, ClickEvent, Context, Div,
    ElementId, Entity, FocusHandle, Focusable as _, KeyDownEvent, ListAlignment, ListState,
    MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Render, Role, SharedString, Stateful,
    Subscription, WeakEntity, Window, anchored, canvas, deferred, div, list, point, px,
};
use obs_engine::{
    Card, CardOrder, Content, NoteBodyLine, Notebook, NotesFilter, NotesFormat, TabId, note_body,
};
use obs_layout::{ColorRole, LaidBlock, SnippetStyle};
use obs_model::{NoteLineKind, NoteMarkKind};
use obs_reading::{SnippetCache, TonePalette};
use obs_scripture::{RefStyle, Standard, format_passage};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::drag_drop::{Dragged, WorkspaceDrag};
use crate::icons::Icon;
use crate::menu_state::MenuState;
use crate::note_editor::{NoteEditor, NoteEditorEvent};
use crate::reading::{CLICK_SLOP, SnippetElement, laid_range_rects, palette_for, role_color};
use crate::theme::{self, Look};
use crate::tokens::{alpha, radius, rgba, scale, share, size, space, stroke, text};
use crate::user_guide::{LinkTarget, link_targets};
use crate::workspace::command_held;

/// A card being edited saves this long after the last keystroke.
pub const AUTOSAVE_SECS: f64 = 1.0;

/// The column's rows and buttons.
pub const ALL: &str = "All";
pub const NEEDS_ATTENTION: &str = "Needs attention";
pub const NEW_NOTEBOOK: &str = "+ New notebook";
/// The rename and New notebook fields' name.
pub const NOTEBOOK_NAME: &str = "Notebook name";
pub const EXPORT: &str = "Export…";
pub const RENAME: &str = "Rename…";
pub const DELETE: &str = "Delete…";
/// A card's … button.
pub const NOTE_MENU: &str = "Note menu";
/// A Note card's grip (its Note icon), dragged onto a Resource's text to move the Note there
/// (#216): its name and tooltip.
pub const NOTE_GRIP: &str = "Drag to move this Note";
pub const NOTE_GRIP_TIP: &str = "Drag onto a Resource's text to move this Note there";
/// What a Note with no text says.
pub const EMPTY_NOTE: &str = "Empty Note. Click to write.";
pub const DISCARD_CHANGES: &str = "Discard changes";
/// The card menu's items.
pub const GO_TO_TEXT: &str = "Go to text";
pub const GO_TO_TEXT_NEW_TAB: &str = "Go to text in a new Tab";
pub const MOVE_TO_NOTEBOOK: &str = "Move to Notebook";
pub const MOVE_TO_SELECTED: &str = "Move to selected text…";
pub const HIGHLIGHT_STYLE: &str = "Highlight style";
/// The Export menu's items.
pub const EXPORT_ITEMS: [(NotesFormat, &str); 3] = [
    (NotesFormat::Markdown, "Export as Markdown…"),
    (NotesFormat::Html, "Export as HTML…"),
    (NotesFormat::Print, "Print / Save as PDF…"),
];
/// The Export button's tooltip.
pub const EXPORT_HINT: &str = "Export these Annotations with their Passages and quoted text";

/// The line under the editor.
pub fn saves_hint() -> String {
    format!(
        "Saves as you type, and when you click away, press Esc or {}.",
        crate::workspace::key_label("Ctrl+Enter")
    )
}

/// The eye's name and tooltip.
pub fn eye_label(shown: bool) -> &'static str {
    if shown {
        "Shown in the text. Click to hide this Notebook's Highlights and Notes."
    } else {
        "Hidden in the text. Click to show this Notebook's Highlights and Notes."
    }
}

/// Where a Note card is edited in place: the Notes Tool, or a reading pane's Note margin
/// (#210, #513). One Note is edited at a time, wherever it is (the egui `EditPlace`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditPlace {
    NotesTool,
    Margin(TabId),
}

/// A Note card being edited in place.
#[derive(Debug, Clone)]
pub struct CardEdit {
    pub id: String,
    pub place: EditPlace,
    /// The text as typed.
    pub text: String,
    /// The text as last saved.
    saved: String,
    /// Saved at least once in this editing pass: later saves join its undo step.
    saved_once: bool,
    /// The last keystroke (or the last failed save), on the executor's clock.
    changed_at: Instant,
    /// The editor takes the keyboard when it is next made.
    pub(crate) focus: bool,
    /// Which arrival at `place` this is (`NotesUi::arrivals`): an editor made for an earlier
    /// one is made again from `text`.
    pub(crate) arrival: u64,
    /// Why the last save failed: the editor keeps the text and shows this; the save is tried
    /// again a moment later.
    pub error: Option<String>,
}

/// The Delete Notebook dialog.
#[derive(Debug, Clone)]
pub struct DeleteNotebook {
    pub id: String,
    pub name: String,
    pub count: u64,
    /// Delete the Annotations rather than moving them to the default Notebook.
    pub delete: bool,
}

/// The Move Note box (#216): Note `id`, anchored at `from`, onto the text of Tab `tab` that
/// `params` select (`to`).
#[derive(Debug, Clone)]
pub struct Reanchor {
    pub id: String,
    pub tab: TabId,
    params: Value,
    pub from: String,
    pub to: String,
}

/// The piece of a Bible reference under the pointer in a Note card, the Note margin or a User
/// guide page (#504) that owns its preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NoteLinkOwner {
    pub(crate) tab: TabId,
    /// Which reference of the Tab.
    pub(crate) key: usize,
    /// Which of its pieces, one a line it wraps over.
    pub(crate) fragment: ElementId,
    pub(crate) window: AnyWindowHandle,
}

/// The exact hover observed by a frame. A deferred exit may only clear this observation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HoveredLink {
    owner: NoteLinkOwner,
    /// Where the pointer is.
    at: gpui_kit::Point<Pixels>,
}

impl HoveredLink {
    pub(crate) fn is_over_link(&self, key: usize, window: &Window) -> bool {
        self.owner.key == key && self.owner.window == window.window_handle()
    }
}

#[derive(Debug, Clone)]
struct NoteLinkHover {
    observed: HoveredLink,
    targets: Vec<obs_scripture::PassageList>,
}
/// The Shell's part of the Notes Tool: the card being edited (one at a time, wherever its
/// Tab is), the Move Note box, and the autosave's timer.
#[derive(Default)]
pub struct NotesUi {
    pub(crate) editing: Option<CardEdit>,
    /// Edits started or moved to another place so far, which numbers `CardEdit::arrival`.
    arrivals: u64,
    /// The Notes Tab's view (it has one Tab at most).
    pub(crate) view: Option<WeakEntity<NotesView>>,
    /// The Move Note box.
    pub(crate) reanchor: Option<Reanchor>,
    reanchor_focus: Option<FocusHandle>,
    /// When the armed autosave or retry timer fires, on the executor's clock.
    timer: Option<Instant>,
    /// The executor's clock at the last tick (a save made outside a frame dates its failure
    /// by it).
    now: Option<Instant>,
    /// Messages for the user from a save made without a context, shown at the next tick.
    toasts: Vec<String>,
    /// The Bible reference under the pointer in a Note card, the Note margin or a User guide
    /// page (#504).
    link: Option<NoteLinkHover>,
    /// The panes whose selection a saved popup Note was on: they lose it once drawn again.
    pub(crate) cleared_selection: Vec<Entity<crate::reading::ReadingPane>>,
    /// How many times a restore made the Notes Tab forget what it was in the middle of: the
    /// Notes view forgets its own Notebook actions when it sees the count move on.
    drafts_forgotten: u64,
}

/// Where a card was laid out in the last frame (window points), for tests.
#[derive(Debug, Clone)]
pub struct DrawnCard {
    pub id: String,
    pub bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// The page colour it is filled with (the Page tone's).
    pub page: obs_engine::Rgb,
}

/// A line of a Note's text as laid out in the last frame, for tests.
#[derive(Debug, Clone)]
pub struct DrawnLine {
    pub kind: NoteLineKind,
    /// Its text's place in the window (after any bullet, number or quote rule).
    pub text_rect: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// The bullet or number before it.
    pub marker: Option<String>,
    pub laid: Arc<LaidBlock>,
}

/// What the cards were loaded for.
#[derive(Debug, Clone, PartialEq)]
struct Loaded {
    revision: u64,
    filter: NotesFilter,
    order: CardOrder,
    text: String,
    library: u64,
    /// Loaded while a card was edited: the order and members were kept.
    pinned: bool,
}

impl Loaded {
    fn same_view(&self, other: &Loaded) -> bool {
        self.filter == other.filter && self.order == other.order && self.text == other.text
    }
}

/// A hash of what card labels and "not in the library" read from the library.
fn library_key(library: &obs_engine::Library) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for e in library.entries() {
        (
            &e.manifest.resource_id,
            &e.manifest.abbreviation,
            e.manifest.revision,
        )
            .hash(&mut h);
    }
    h.finish()
}

/// A Note's lines as shown, each with its Bible references, and each line's links.
/// A text field and the window it was made in (`favorites::field_in`).
type WindowField = (AnyWindowHandle, Entity<InputState>);

type BodyLines = Arc<Vec<(NoteBodyLine, Vec<(Range<usize>, LinkTarget)>)>>;
/// Where a card's links are drawn, in window points, as of its last frame, and where each goes.
type LinkRects = Rc<RefCell<Vec<(Bounds<Pixels>, LinkTarget)>>>;
/// A press on a link in a Note card's text: the card, where it went down, and the link.
pub(crate) type LinkPress = (String, gpui_kit::Point<Pixels>, LinkTarget);

/// What a click on a Note card's text is, given the last press on one of its links.
pub(crate) enum CardClick {
    /// Not begun on a link: it edits the Note.
    Text,
    /// Begun on this link, and released within [`CLICK_SLOP`] of the press: it follows the
    /// link, even if the link's button was not drawn for a frame in between (the text laid
    /// out again after the press saved it from another editor).
    Link(LinkTarget),
    /// Begun on a link and released past [`CLICK_SLOP`]: a drag, which clicks nothing
    /// (egui's `max_click_dist`).
    Dragged,
}

/// The click `e` on the text of the Note `card`, after `press` (taken: one click each).
pub(crate) fn card_click(press: Option<LinkPress>, card: &str, e: &ClickEvent) -> CardClick {
    match (e, press) {
        (ClickEvent::Mouse(m), Some((pressed, at, target)))
            if pressed == card && at == m.down.position =>
        {
            link_released(at, m.up.position, target)
        }
        _ => CardClick::Text,
    }
}

/// A press on the link to `target` at `at`, released at `up`: a click on it, or a drag.
pub(crate) fn link_released(
    at: gpui_kit::Point<Pixels>,
    up: gpui_kit::Point<Pixels>,
    target: LinkTarget,
) -> CardClick {
    let moved = up - at;
    if f32::from(moved.x).hypot(f32::from(moved.y)) < CLICK_SLOP {
        CardClick::Link(target)
    } else {
        CardClick::Dragged
    }
}

/// The Notes Tool's editor of the card being edited, made in `window` for one arrival of the
/// edit (`CardEdit::arrival`).
struct ToolEditor {
    window: AnyWindowHandle,
    id: String,
    arrival: u64,
    editor: Entity<NoteEditor>,
    _changes: Subscription,
}

/// Which menu of the Notes Tab is open.
#[derive(Debug, Clone, PartialEq, Eq)]
enum NotesMenu {
    /// A Notebook's right-click menu.
    Notebook(String),
    /// A card's … or right-click menu.
    Card(String),
    /// A card's Move to Notebook submenu.
    MoveTo(String),
    /// A Highlight card's Highlight style submenu.
    Style(String),
    Export,
}

/// The Notes Tab's page.
pub struct NotesView {
    shell: WeakEntity<Shell>,
    tab: TabId,
    loaded: Option<Loaded>,
    cards: Arc<Vec<Card>>,
    notebooks: Vec<Notebook>,
    counts: BTreeMap<String, u64>,
    hidden: BTreeSet<String>,
    attention: usize,
    /// The Highlight styles, for Highlight cards' swatches and their style menu.
    styles: crate::annotate::StyleBook,
    list: ListState,
    snippets: SnippetCache,
    /// Each Note's lines as shown, by id, with the text they were read from.
    refs: HashMap<String, (String, BodyLines)>,
    /// How many texts were read for formatting and references (tests check the cache).
    ref_parses: usize,
    menu: MenuState<NotesMenu>,
    /// A Notebook being renamed, and its field.
    renaming: Option<(String, Option<WindowField>)>,
    /// The New notebook field, while it shows.
    creating: Option<Option<WindowField>>,
    /// The Delete Notebook dialog.
    deleting: Option<DeleteNotebook>,
    delete_focus: FocusHandle,
    /// The Shell's `drafts_forgotten` this view last forgot its Notebook actions at.
    drafts_forgotten: u64,
    /// The editor of the card being edited, made in the window that shows the Tab.
    editor: Option<ToolEditor>,
    /// Each card's body and … button, each Notebook row, by id.
    focus: HashMap<String, FocusHandle>,
    /// The width the cards were laid out at in the last frame.
    width: Rc<std::cell::Cell<f32>>,
    drawn: Vec<DrawnCard>,
    drawn_lines: Vec<DrawnLine>,
    /// Text still waiting for a layout worker.
    pending: bool,
    /// The last press on a card's text that was on a link: its click is the link's
    /// ([`card_click`]).
    link_press: Option<LinkPress>,
}

impl NotesView {
    pub fn new(shell: WeakEntity<Shell>, tab: TabId, cx: &mut Context<Self>) -> Self {
        Self {
            shell,
            tab,
            loaded: None,
            cards: Arc::new(Vec::new()),
            notebooks: Vec::new(),
            counts: BTreeMap::new(),
            hidden: BTreeSet::new(),
            attention: 0,
            styles: Default::default(),
            list: ListState::new(0, ListAlignment::Top, px(200.0)),
            snippets: SnippetCache::default(),
            refs: HashMap::new(),
            ref_parses: 0,
            menu: MenuState::default(),
            renaming: None,
            creating: None,
            deleting: None,
            delete_focus: cx.focus_handle(),
            drafts_forgotten: 0,
            editor: None,
            focus: HashMap::new(),
            width: Rc::new(std::cell::Cell::new(0.0)),
            drawn: Vec::new(),
            drawn_lines: Vec::new(),
            link_press: None,
            pending: false,
        }
    }

    /// The cards listed (all, not only those in view).
    pub fn cards(&self) -> &[Card] {
        &self.cards
    }

    /// The cards laid out in the last frame, in order.
    pub fn drawn(&self) -> &[DrawnCard] {
        &self.drawn
    }

    /// The lines of Notes' text laid out in the last frame.
    pub fn drawn_lines(&self) -> &[DrawnLine] {
        &self.drawn_lines
    }

    /// How many Note texts were read for formatting and references.
    pub fn ref_parses(&self) -> usize {
        self.ref_parses
    }

    /// The Delete Notebook dialog, while it asks.
    pub fn deleting(&self) -> Option<&DeleteNotebook> {
        self.deleting.as_ref()
    }

    /// Whether text is still waiting for a layout worker.
    pub fn has_pending(&self) -> bool {
        self.pending || self.snippets.has_pending()
    }

    /// The editor of the card being edited, if it is made.
    pub fn editor(&self) -> Option<&Entity<NoteEditor>> {
        self.editor.as_ref().map(|e| &e.editor)
    }

    fn focus_of(&mut self, key: String, cx: &mut App) -> FocusHandle {
        self.focus
            .entry(key)
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// Run command `id` in the Shell after this event.
    fn run(&self, cx: &mut App, id: &'static str, params: Value) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    s.run_toasting(id, &params, cx);
                });
            }
        });
    }

    /// A Note's lines as shown, with their references and links, read once per text.
    fn body_lines(&mut self, id: &str, body: &str) -> BodyLines {
        if let Some((seen, lines)) = self.refs.get(id)
            && seen == body
        {
            return Arc::clone(lines);
        }
        self.ref_parses += 1;
        let lines: BodyLines = Arc::new(
            note_body(body)
                .into_iter()
                .map(|l| {
                    let links = link_targets(&l);
                    (l, links)
                })
                .collect(),
        );
        self.refs
            .insert(id.to_string(), (body.to_string(), Arc::clone(&lines)));
        lines
    }

    /// Load the cards and Notebooks again when anything they show changed (the egui
    /// `refresh_notes`): while a card is edited the list keeps its order and members.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let want = {
            let s = shell.read(cx);
            let session = s.session();
            Loaded {
                revision: session.annotations_revision(),
                filter: session.notes.filter.clone(),
                order: session.notes.order,
                text: s.tab_filter(self.tab).to_string(),
                library: library_key(&session.library),
                pinned: s.notes.editing.is_some(),
            }
        };
        if self.loaded.as_ref() == Some(&want) {
            return;
        }
        self.styles = shell.update(cx, |s, _| s.highlight_styles().clone());
        let s = shell.read(cx);
        let session = s.session();
        let keep_order = want.pinned && self.loaded.as_ref().is_some_and(|l| l.same_view(&want));
        let mut toast = None;
        let fresh = match session.note_cards(&want.text) {
            Ok(c) => c,
            Err(e) => {
                toast = Some(e);
                Vec::new()
            }
        };
        let cards = if keep_order {
            let unfiltered = if want.text.trim().is_empty() {
                fresh.clone()
            } else {
                session.note_cards("").unwrap_or_default()
            };
            let mut all: HashMap<String, Card> = unfiltered
                .into_iter()
                .map(|c| (c.annotation.id.clone(), c))
                .collect();
            let kept: BTreeSet<&str> = self
                .cards
                .iter()
                .map(|c| c.annotation.id.as_str())
                .collect();
            let mut cards: Vec<Card> = self
                .cards
                .iter()
                .filter_map(|c| all.remove(&c.annotation.id))
                .collect();
            cards.extend(
                fresh
                    .into_iter()
                    .filter(|c| !kept.contains(c.annotation.id.as_str())),
            );
            cards
        } else {
            fresh
        };
        let notebooks = session.notebooks().unwrap_or_default();
        let counts = session
            .notebook_counts()
            .unwrap_or_default()
            .into_iter()
            .collect();
        let hidden = session.hidden_in_text();
        let attention = session.orphaned_annotations().map_or(0, |a| a.len());
        // The same cards keep their measured heights and the list its place.
        let same = self.cards.len() == cards.len()
            && self
                .cards
                .iter()
                .zip(&cards)
                .all(|(a, b)| a.annotation.id == b.annotation.id);
        if !same {
            let top = self.list.logical_scroll_top();
            self.list.reset(cards.len());
            if top.item_ix < cards.len() {
                self.list.scroll_to(top);
            }
        }
        let ids: BTreeSet<&str> = cards.iter().map(|c| c.annotation.id.as_str()).collect();
        self.refs.retain(|id, _| ids.contains(id.as_str()));
        self.cards = Arc::new(cards);
        self.notebooks = notebooks;
        self.counts = counts;
        self.hidden = hidden;
        self.attention = attention;
        self.loaded = Some(want);
        if let Some(e) = toast {
            let shell = self.shell.clone();
            cx.defer(move |cx| {
                if let Some(shell) = shell.upgrade() {
                    shell.update(cx, |s, cx| s.show_message(e, cx));
                }
            });
        }
    }

    /// `notes.open` asked for a card: scroll to it and, for a Note, start editing it.
    fn reveal_card(&mut self, cx: &mut Context<Self>) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let Some((id, edit)) = shell.read(cx).session().notes.reveal.clone() else {
            return;
        };
        let Some(i) = self.cards.iter().position(|c| c.annotation.id == id) else {
            // Hidden by the filter: clear it and look again next frame.
            let filtered = !shell.read(cx).tab_filter(self.tab).is_empty();
            let tab = self.tab;
            shell.update(cx, |s, cx| {
                if filtered {
                    s.set_tab_filter(tab, "");
                    cx.notify();
                } else {
                    s.session_mut().notes.reveal = None;
                }
            });
            return;
        };
        shell.update(cx, |s, _| s.session_mut().notes.reveal = None);
        // At the top of the list, as egui scrolls to it.
        self.list.scroll_to(gpui_kit::ListOffset {
            item_ix: i,
            offset_in_item: px(0.0),
        });
        let card = &self.cards[i].annotation;
        if edit && card.is_note() {
            let (id, body) = (card.id.clone(), card.body().to_string());
            shell.update(cx, |s, cx| {
                s.start_card_edit(&id, &body, EditPlace::NotesTool, cx);
            });
        }
    }
}

impl Shell {
    /// Run a command as egui's `run` does: its failure is said in a toast.
    pub(crate) fn run_toasting(
        &mut self,
        id: &str,
        params: &Value,
        cx: &mut Context<Self>,
    ) -> Option<Value> {
        let out = match self.session.run(id, params) {
            Ok(v) => Some(v),
            Err(e) => {
                self.show_toast(e.to_string(), cx);
                None
            }
        };
        cx.notify();
        out
    }

    /// The Notes Tab's view, made with the Tab's other views (`tool_views`).
    pub fn notes_view(&self) -> Option<Entity<NotesView>> {
        self.notes.view.as_ref()?.upgrade()
    }

    /// The card being edited, if any.
    pub fn card_edit(&self) -> Option<&CardEdit> {
        self.notes.editing.as_ref()
    }

    /// Whether a card is being edited at `place`.
    pub(crate) fn editing_at(&self, place: EditPlace) -> bool {
        self.notes
            .editing
            .as_ref()
            .is_some_and(|e| e.place == place)
    }

    /// A press on Note `id`'s card at `place` while the same Note is edited elsewhere: the
    /// edit moves here with its text, before the editor it leaves hears the press (its
    /// giving up the keys then no longer ends the edit, as in egui, where each place's editor
    /// is its own widget).
    pub(crate) fn move_card_edit(&mut self, id: &str, place: EditPlace, cx: &mut Context<Self>) {
        if self
            .notes
            .editing
            .as_ref()
            .is_some_and(|e| e.id == id && e.place != place)
        {
            self.start_card_edit(id, "", place, cx);
        }
    }

    fn notes_now(&mut self, cx: &App) -> Instant {
        let now = cx.background_executor().now();
        self.notes.now = Some(now);
        now
    }

    /// Start editing Note `id` in place at `place`; a Note edited elsewhere saves first.
    /// `body` is the caller's copy of its text, which may be a frame old: the text edited is
    /// the Note's as saved, and the same Note being edited elsewhere moves here with the text
    /// typed so far, saved or not.
    pub fn start_card_edit(
        &mut self,
        id: &str,
        body: &str,
        place: EditPlace,
        cx: &mut Context<Self>,
    ) {
        if let Some(ed) = self.notes.editing.as_mut().filter(|e| e.id == id) {
            if ed.place != place {
                ed.place = place;
                ed.focus = true;
                self.notes.arrivals += 1;
                ed.arrival = self.notes.arrivals;
                self.notify_notes(cx);
            }
            return;
        }
        self.save_card_edit(true);
        self.flush_note_toasts(cx);
        // The card being edited did not save: keep it (and its error) rather than lose it.
        if self.notes.editing.is_some() {
            return;
        }
        let saved = self.session.annotation(id).ok();
        let body = saved.as_ref().map_or(body, |a| a.body());
        let now = self.notes_now(cx);
        self.notes.arrivals += 1;
        self.notes.editing = Some(CardEdit {
            id: id.to_string(),
            place,
            text: body.to_string(),
            saved: body.to_string(),
            saved_once: false,
            changed_at: now,
            focus: true,
            arrival: self.notes.arrivals,
            error: None,
        });
        self.notify_notes(cx);
    }

    /// The editor of Note `id`'s card at `place` has the keyboard it asked for (the edit may
    /// have moved on since).
    pub(crate) fn card_edit_focused(&mut self, id: &str, place: EditPlace) {
        if let Some(ed) = (self.notes.editing.as_mut()).filter(|e| e.id == id && e.place == place) {
            ed.focus = false;
        }
    }

    /// The text of the card being edited changed (a keystroke, a toolbar button, undo).
    pub(crate) fn card_typed(&mut self, text: String, cx: &mut Context<Self>) {
        let now = self.notes_now(cx);
        let Some(ed) = self.notes.editing.as_mut() else {
            return;
        };
        if ed.text == text {
            return;
        }
        ed.text = text;
        ed.changed_at = now;
        self.arm_notes_timer(Duration::from_secs_f64(AUTOSAVE_SECS), cx);
    }

    /// End the editing pass of the card being edited, saving it (Esc, Ctrl+Enter, the
    /// keyboard or a press leaving its editor).
    pub(crate) fn finish_card_edit(&mut self, cx: &mut Context<Self>) {
        self.save_card_edit(true);
        self.flush_note_toasts(cx);
        self.arm_retry(cx);
        self.notify_notes(cx);
    }

    /// Discard changes: put back the text last saved.
    pub(crate) fn discard_card_edit(&mut self, cx: &mut Context<Self>) {
        self.notes.editing = None;
        self.notify_notes(cx);
    }

    /// After a restore replaced the User database: forget what the Notes Tab was in the
    /// middle of, all of it about the data before.
    pub(crate) fn forget_notes_drafts(&mut self) {
        self.notes.editing = None;
        self.notes.reanchor = None;
        self.note_editor = None;
        // The Notes view's Notebook rename, new name and Delete Notebook dialog: it forgets
        // them when next drawn (`NotesView::forget_notebook_drafts`).
        self.notes.drafts_forgotten += 1;
    }

    /// Save the card being edited if its text changed; `finished` ends the editing pass. A
    /// save the database refuses keeps the editor open, with its text and the error, whatever
    /// `finished` says.
    pub(crate) fn save_card_edit(&mut self, finished: bool) {
        let Some(mut ed) = self.notes.editing.take() else {
            return;
        };
        if ed.text != ed.saved {
            let params = json!({ "id": ed.id, "body": ed.text, "continue": ed.saved_once });
            match self.session.run("annotation.edit", &params) {
                Ok(_) => {
                    ed.saved = ed.text.clone();
                    ed.saved_once = true;
                    ed.error = None;
                }
                Err(e) if self.card_gone(&ed.id) => {
                    // Gone underneath (an undo removed it): nothing left to save into.
                    self.notes.toasts.push(e.to_string());
                    return;
                }
                Err(e) => {
                    // Said once, since the card (and its message) may be covered.
                    if ed.error.is_none() {
                        self.notes
                            .toasts
                            .push(format!("The Note was not saved: {e}"));
                    }
                    ed.error = Some(e.to_string());
                    // Tried again a moment from now, not at once.
                    if let Some(now) = self.notes.now {
                        ed.changed_at = now;
                    }
                    self.notes.editing = Some(ed);
                    return;
                }
            }
        }
        if !finished {
            self.notes.editing = Some(ed);
        }
    }

    /// The Note being edited no longer exists (an undo removed it, or the User database
    /// closed), as opposed to the database refusing the write.
    fn card_gone(&self, id: &str) -> bool {
        self.session
            .user
            .as_deref()
            .is_none_or(|u| matches!(u.annotation(id), Ok(None)))
    }

    /// Show the messages a save left.
    pub(crate) fn flush_note_toasts(&mut self, cx: &mut Context<Self>) {
        for m in std::mem::take(&mut self.notes.toasts) {
            self.show_toast(m, cx);
        }
    }

    /// Whether the Notes Tab is shown in a window: the shown Tab of its dock group, or on its
    /// way into a floating window's dock (#388).
    fn notes_tab(&self) -> Option<TabId> {
        self.session
            .workspace
            .tabs()
            .find(|t| t.kind == obs_engine::TabKind::Tool(obs_engine::Tool::Notes))
            .map(|t| t.id)
    }

    fn notes_tab_shown(&self, cx: &App) -> bool {
        let Some(tab) = self.notes_tab() else {
            return false;
        };
        // The shown Tab of its dock group; or on its way into a floating window, or docked
        // back, where its new window's dock shows it a frame or two later: the active Tab of
        // its Panel, as the engine has it (#388).
        let ws = &self.session.workspace;
        self.dock_shown_tabs(cx).is_none_or(|s| s.contains(&tab))
            || self.floating_insert_pending(tab)
            || ws.panel_of(tab).and_then(|p| ws.active_in(p)) == Some(tab)
    }

    /// Whether Note `id`'s card in Tab `tab`'s Note margin is shown: the Tab is drawn (as
    /// [`Self::notes_tab_shown`] has it) in Margin mode and its pane drew the card in its
    /// last frame (the egui `margin_shown`: a card scrolled out of the pane, or a Tab too
    /// narrow for the margin, has none).
    fn margin_card_shown(&self, tab: TabId, id: &str, cx: &App) -> bool {
        let ws = &self.session.workspace;
        let margin = ws
            .tab(tab)
            .is_some_and(|t| t.note_display == obs_engine::NoteDisplay::Margin);
        let drawn = self.dock_shown_tabs(cx).is_none_or(|s| s.contains(&tab))
            || self.floating_insert_pending(tab)
            || ws.panel_of(tab).and_then(|p| ws.active_in(p)) == Some(tab);
        margin
            && drawn
            && self
                .pane(tab)
                .is_some_and(|p| p.read(cx).margin_cards().iter().any(|(c, _)| c == id))
    }

    /// After each frame and each autosave tick (the egui `notes_after_frame`): save the card
    /// being edited a moment after the last keystroke, or at once, ending the editing pass,
    /// when the Notes Tab (or the margin card) editing it is not shown. A failed save is
    /// retried on the autosave's clock even while the Tab is hidden.
    pub(crate) fn notes_after_frame(&mut self, cx: &mut Context<Self>) {
        let now = self.notes_now(cx);
        if self.notes.editing.is_none() {
            self.flush_note_toasts(cx);
            return;
        }
        let shown = match self.notes.editing.as_ref().map(|e| (e.place, e.id.clone())) {
            Some((EditPlace::Margin(tab), id)) => self.margin_card_shown(tab, &id, cx),
            _ => self.notes_tab_shown(cx),
        };
        let failed = self
            .notes
            .editing
            .as_ref()
            .is_some_and(|e| e.error.is_some());
        if shown || failed {
            self.autosave_card(now, cx);
        }
        let unsaved = self
            .notes
            .editing
            .as_ref()
            .is_some_and(|e| e.error.is_some());
        let before = self.notes.editing.is_some();
        if !shown && !unsaved {
            self.save_card_edit(true);
        }
        self.flush_note_toasts(cx);
        self.arm_retry(cx);
        if before && self.notes.editing.is_none() {
            self.notify_notes(cx);
        }
    }

    /// Save as the user types: a moment after the last keystroke.
    fn autosave_card(&mut self, now: Instant, cx: &mut Context<Self>) {
        let Some(ed) = &self.notes.editing else {
            return;
        };
        if ed.text == ed.saved {
            return;
        }
        let since = now.saturating_duration_since(ed.changed_at);
        let autosave = Duration::from_secs_f64(AUTOSAVE_SECS);
        if since >= autosave {
            let had_error = ed.error.is_some();
            self.save_card_edit(false);
            let has_error = self
                .notes
                .editing
                .as_ref()
                .is_some_and(|e| e.error.is_some());
            if had_error != has_error {
                self.notify_notes(cx);
            }
        } else {
            self.arm_notes_timer(autosave - since, cx);
        }
    }

    /// A try that failed left the card unsaved: the next is timed, since a covered Tab and an
    /// idle window would otherwise never come back to it.
    fn arm_retry(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = &self.notes.editing else {
            return;
        };
        if ed.error.is_none() || ed.text == ed.saved {
            return;
        }
        let now = self.notes.now.unwrap_or(ed.changed_at);
        let autosave = Duration::from_secs_f64(AUTOSAVE_SECS);
        let wait = autosave.saturating_sub(now.saturating_duration_since(ed.changed_at));
        self.arm_notes_timer(wait, cx);
    }

    /// Run [`Self::notes_after_frame`] in `wait` (sooner if already armed sooner).
    fn arm_notes_timer(&mut self, wait: Duration, cx: &mut Context<Self>) {
        let at = cx.background_executor().now() + wait;
        if self.notes.timer.is_some_and(|t| t <= at) {
            return;
        }
        self.notes.timer = Some(at);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |s, cx| {
                if s.notes.timer == Some(at) {
                    s.notes.timer = None;
                    s.notes_after_frame(cx);
                }
            });
        })
        .detach();
    }

    /// Draw the Notes Tab again (it may be in another window than the one drawing).
    pub(crate) fn notify_notes(&mut self, cx: &mut Context<Self>) {
        // By id: the view may be the one drawing now.
        if let Some(v) = self.notes_view() {
            let id = v.entity_id();
            App::notify(cx, id);
        }
        cx.notify();
    }

    /// Before the app quits, the main window closes, a restart or a restore: save the Note
    /// being written and the card being edited, as egui's closing does. False when one
    /// cannot be saved: its card is shown (`notes.open`), and the caller holds back.
    pub(crate) fn settle_note_editors(&mut self) -> bool {
        self.save_popup_note();
        self.save_card_edit(true);
        if let Some(id) = self.notes.editing.as_ref().map(|e| e.id.clone()) {
            if let Some(ed) = self.notes.editing.as_mut() {
                ed.focus = true;
            }
            let _ = self.session.run("notes.open", &json!({ "id": id }));
        }
        self.note_editor.is_none() && self.notes.editing.is_none()
    }

    /// The pointer on piece `owner.fragment` (one a line) of Bible reference `owner.key`, in a
    /// Note card, the Note margin or a User guide page (whose lines are drawn as a Note's): its
    /// preview, as a reference in the text shows one (the egui `note_link`). `None`: the
    /// pointer left that piece, which hides the preview only if no other piece took the pointer
    /// first (GPUI tells the piece painted last first, so a move straight onto the next line's
    /// piece enters it before it leaves this one).
    pub(crate) fn note_link_hovered(
        &mut self,
        owner: NoteLinkOwner,
        hovered: Option<(Vec<obs_scripture::PassageList>, gpui_kit::Point<Pixels>)>,
    ) {
        match hovered {
            Some((targets, at)) => {
                self.notes.link = Some(NoteLinkHover {
                    observed: HoveredLink { owner, at },
                    targets,
                });
            }
            None => {
                if self
                    .notes
                    .link
                    .as_ref()
                    .is_some_and(|hover| hover.observed.owner == owner)
                {
                    self.clear_note_link(owner.tab, owner.key);
                }
            }
        }
    }

    /// The margin preview from this Tab, to check against the links still visible after layout.
    pub(crate) fn hovered_margin_link(&self, tab: TabId) -> Option<HoveredLink> {
        let hover = &self.notes.link.as_ref()?.observed;
        (hover.owner.tab == tab).then(|| hover.clone())
    }

    /// Drop only the observed hover: prepaint may have been followed by another hover event.
    pub(crate) fn clear_stale_margin_link(
        &mut self,
        hover: HoveredLink,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let tab = hover.owner.tab;
        let owner = match self.window_showing(tab) {
            Some(id) => self.floating_window(id),
            None => self.main_window,
        };
        if owner == Some(window.window_handle())
            && hover.owner.window == window.window_handle()
            && self
                .notes
                .link
                .as_ref()
                .is_some_and(|link| link.observed == hover)
        {
            self.clear_note_link(tab, hover.owner.key);
            cx.notify();
        }
    }

    fn clear_note_link(&mut self, tab: TabId, key: usize) {
        self.notes.link = None;
        if self
            .reference_preview
            .as_ref()
            .is_some_and(|p| p.tab == tab && p.span == crate::references::note_link_span(key))
        {
            self.reference_preview = None;
        }
    }

    /// The Move Note box, asked for: Note `id` (anchored at `from`) onto the text of Tab `tab`
    /// that `params` select (`to`).
    pub fn confirm_reanchor(
        &mut self,
        id: String,
        from: String,
        tab: TabId,
        params: Value,
        to: String,
    ) {
        self.notes.reanchor = Some(Reanchor {
            id,
            tab,
            params,
            from,
            to,
        });
    }

    /// The Move Note box, while it asks.
    pub fn reanchor(&self) -> Option<&Reanchor> {
        self.notes.reanchor.as_ref()
    }

    /// The reading pane whose selection Re-attach here and Move to selected text… use: the
    /// most recently used Tab with text selected, and the selection as command params, with
    /// where it is ("Genesis 1:3 (TB)").
    pub(crate) fn reattach_target(&self, cx: &App) -> Option<(TabId, Value, String)> {
        let tab = self
            .session
            .workspace
            .most_recent(|t| self.has_selection(t.id, cx))?;
        let pane = self.pane(tab)?;
        let view = pane.read(cx).view();
        let sel = view.selection?;
        let params = crate::annotate::selection_params(&view.doc, &sel)?;
        let label = obs_reading::copy_text(&view.doc, &sel)
            .lines()
            .last()
            .unwrap_or_default()
            .to_string();
        Some((tab, params, label))
    }

    /// Run a Re-attach clicked on a card: on success the selection goes, so the moved
    /// Highlight or Note marker shows at once.
    pub(crate) fn run_reattach(
        &mut self,
        id: &str,
        tab: TabId,
        mut params: Value,
        cx: &mut Context<Self>,
    ) {
        params["id"] = json!(id);
        if self
            .run_toasting("annotation.reattach", &params, cx)
            .is_some()
        {
            if let Some(p) = self.pane(tab).cloned() {
                p.update(cx, |p, cx| {
                    p.view_mut().selection = None;
                    cx.notify();
                });
            }
            let undo = crate::highlight_styles::undo_hint(&self.session, "brings it back");
            self.show_toast(format!("Re-attached. {undo}."), cx);
        }
    }

    /// The Move Note box, drawn by the window showing its Tab (`in_window`; none: the main
    /// one): Move re-anchors it (undo moves it back); Cancel and Esc leave it.
    pub(crate) fn reanchor_prompt(
        &mut self,
        in_window: Option<obs_engine::WindowId>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let r = self.notes.reanchor.clone()?;
        if self.window_showing(r.tab) != in_window {
            return None;
        }
        let focus = self
            .notes
            .reanchor_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        self.dialog_keyboard
            .take("move-note", in_window, &focus, window, cx);
        let question = format!("Move this Note from {} to {}?", r.from, r.to);
        let ch = look.chrome;
        let dialog = components::dialog("Move Note", look)
            .track_focus(&focus)
            .occlude()
            .on_key_down(cx.listener(|s, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    s.close_reanchor(cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .max_w(px(look.pt(size::PROSE)))
                    .child(question.clone())
                    .test_text(question),
            )
            .child(
                div()
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.muted))
                    .child("It keeps its text and Notebook.")
                    .test_text("It keeps its text and Notebook."),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(look.pt(space::S)))
                    .child(
                        components::button("reanchor-move", "Move", look)
                            .on_click(cx.listener(|s, _, _, cx| s.move_note(cx))),
                    )
                    .child(
                        components::button("reanchor-cancel", "Cancel", look)
                            .on_click(cx.listener(|s, _, _, cx| s.close_reanchor(cx))),
                    ),
            )
            .test_support()
            .focus_trap("reanchor-trap", &focus);
        Some(
            div()
                .id("reanchor-prompt")
                .absolute()
                .size_full()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .child(dialog)
                .into_any_element(),
        )
    }

    /// The Move Note box closes: the keyboard goes back to its Tab's text.
    fn close_reanchor(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = self.notes.reanchor.take() {
            self.keyboard_back_to(r.tab, cx);
        }
        cx.notify();
    }

    /// The keyboard back to Tab `tab`'s pane (in its window), else to the main window.
    fn keyboard_back_to(&mut self, tab: TabId, cx: &mut Context<Self>) {
        match self.pane(tab).map(|p| p.read(cx).focus_handle().clone()) {
            Some(focus) => self.focus_after_in(tab, focus),
            None => self.focus_after = self.root_focus.clone(),
        }
    }

    /// The Move Note box's Move.
    fn move_note(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.notes.reanchor.take() else {
            return;
        };
        self.keyboard_back_to(r.tab, cx);
        let mut params = r.params.clone();
        params["id"] = json!(r.id);
        if self
            .run_toasting("annotation.reattach", &params, cx)
            .is_some()
        {
            if let Some(p) = self.pane(r.tab).cloned() {
                p.update(cx, |p, cx| {
                    p.view_mut().selection = None;
                    cx.notify();
                });
            }
            let undo = crate::highlight_styles::undo_hint(&self.session, "moves it back");
            self.show_toast(format!("Moved the Note to {}. {undo}.", r.to), cx);
        }
    }
}

/// A muted line of small chrome text.
fn muted_line(t: impl Into<SharedString>, look: &Look) -> Div {
    let t: SharedString = t.into();
    div()
        .text_size(px(look.pt(text::SMALL)))
        .text_color(rgba(look.chrome.muted))
        .child(div().child(t.clone()).test_text(t))
}

/// A row's flat button in the column (a Notebook, All, Needs attention), selected when chosen.
fn row_button(id: impl Into<ElementId>, label: &str, selected: bool, look: &Look) -> Button {
    let ch = look.chrome;
    let label: SharedString = label.to_string().into();
    let ring = rgba(ch.lapis);
    Button::new(id)
        .accessibility_label(label.clone())
        .selected(selected)
        .aria_selected(selected)
        .flex_1()
        .min_w(px(0.0))
        .justify_start()
        .h(px(look.pt(size::CONTROL_COMPACT)))
        .px(px(look.pt(space::XS)))
        .rounded(px(look.pt(radius::S)))
        .text_color(rgba(ch.ink))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .when(selected, |b| b.bg(rgba(ch.selection)))
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.border_color(ring))
        .child(
            div()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(label.clone())
                .test_text(label),
        )
}

/// A link in lapis (a card's reference, egui's `components::link` with strong text).
fn link_button(id: impl Into<ElementId>, label: &str, look: &Look) -> Button {
    let ch = look.chrome;
    let label: SharedString = label.to_string().into();
    let ring = rgba(ch.lapis);
    Button::new(id)
        .role(Role::Link)
        .accessibility_label(label.clone())
        .px(px(look.pt(space::XXS)))
        .rounded(px(look.pt(radius::S)))
        .text_color(rgba(ch.lapis))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.underline())
        .focus_visible(move |s| s.border_color(ring))
        .child(
            crate::components::link_underline(div(), look)
                .child(label.clone())
                .test_text(label),
        )
}

/// A flat button with a label (+ New notebook, the card's actions).
fn flat_button(id: impl Into<ElementId>, label: &str, look: &Look) -> Button {
    let ch = look.chrome;
    let label: SharedString = label.to_string().into();
    let ring = rgba(ch.lapis);
    Button::new(id)
        .accessibility_label(label.clone())
        .justify_start()
        .h(px(look.pt(size::CONTROL_COMPACT)))
        .px(px(look.pt(space::XS)))
        .rounded(px(look.pt(radius::S)))
        .text_color(rgba(ch.ink))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.bg(rgba(ch.hover)))
        .focus_visible(move |s| s.border_color(ring))
        .child(div().child(label.clone()).test_text(label))
}

impl NotesView {
    /// The Notebook column: All, Needs attention, the Notebooks, + New notebook and Export….
    fn column(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let ch = look.chrome;
        let Some(shell) = self.shell.upgrade() else {
            return div().id("notes-column");
        };
        let filter = shell.read(cx).session().notes.filter.clone();
        let total: u64 = self.counts.values().sum();
        let count = |n: u64| {
            div()
                .flex_none()
                .text_size(px(look.pt(text::SMALL)))
                .text_color(rgba(ch.muted))
                .child(n.to_string())
        };
        let mut col = div()
            .id(("notes-column", self.tab.0))
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XXS)))
            .size_full()
            .overflow_y_scroll()
            .child(muted_line("Notebooks", look));
        // All, after the eyes' room.
        let all_focus = self.focus_of("notes-all".into(), cx);
        let all = row_button(
            ("notes-all", self.tab.0),
            ALL,
            filter == NotesFilter::All,
            look,
        )
        .track_focus(&all_focus)
        .on_click(cx.listener(|v, _, _, cx| {
            v.run(cx, "notes.notebook", json!({ "value": "all" }));
        }));
        col = col.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .child(div().flex_none().w(px(look.pt(size::CONTROL_COMPACT))))
                .child(all)
                .child(count(total)),
        );
        // Orphaned annotations (#17 rule 12): only when there are some.
        let attention = filter == NotesFilter::NeedsAttention;
        if self.attention > 0 || attention {
            let row = row_button(
                ("notes-attention", self.tab.0),
                NEEDS_ATTENTION,
                attention,
                look,
            )
            .with_tip("Annotations whose text was not found after their Resource changed")
            .on_click(cx.listener(|v, _, _, cx| {
                v.run(cx, "notes.notebook", json!({ "value": "attention" }));
            }));
            col = col.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::XS)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(look.pt(size::CONTROL_COMPACT)))
                            .flex()
                            .justify_center()
                            .child(Icon::Warning.element(look.pt(size::ICON), rgba(ch.warn))),
                    )
                    .child(row)
                    .child(count(self.attention as u64)),
            );
        }
        for nb in self.notebooks.clone() {
            col = col.child(self.notebook_row(&nb, &filter, look, window, cx));
        }
        col = col.child(div().h(px(look.pt(space::XS))));
        col = col.child(self.new_notebook(look, window, cx));
        col = col.child(div().h(px(look.pt(space::M))));
        let shown = match &filter {
            NotesFilter::Notebook(id) => self.counts.get(id).copied().unwrap_or(0),
            NotesFilter::All | NotesFilter::NeedsAttention => total,
        };
        col.child(self.export_menu(shown > 0, look, cx))
    }

    /// A Notebook's row: its eye, its name (or the rename field) and its count.
    fn notebook_row(
        &mut self,
        nb: &Notebook,
        filter: &NotesFilter,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let id = nb.id.clone();
        let shown = !self.hidden.contains(&nb.id);
        let tip = eye_label(shown);
        let ring = rgba(ch.lapis);
        let eye_id = id.clone();
        let eye = Button::new(ElementId::Name(format!("notes-eye-{id}").into()))
            .accessibility_label(tip)
            .flex_none()
            .size(px(look.pt(size::CONTROL_COMPACT)))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(look.pt(radius::S)))
            .border(px(look.focus_width()))
            .border_color(gpui_kit::transparent_black())
            .hover(move |s| s.bg(rgba(ch.hover)))
            .focus_visible(move |s| s.border_color(ring))
            .with_tip(tip)
            .child(if shown {
                Icon::Shown
                    .element_with_alt(look.pt(size::ICON), rgba(ch.ink))
                    .into_any_element()
            } else {
                Icon::Hidden
                    .element_with_alt(look.pt(size::ICON), rgba(ch.muted))
                    .into_any_element()
            })
            .on_click(cx.listener(move |v, _, _, cx| {
                v.run(
                    cx,
                    "notebook.show_in_text",
                    json!({ "id": eye_id, "show": !shown }),
                );
            }));
        let mut row = div()
            .relative()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::XS)))
            .child(eye);
        if self.renaming.as_ref().is_some_and(|(r, _)| *r == id) {
            let field = self.rename_field(&nb.name, window, cx);
            let esc_id = id.clone();
            return row
                // Esc leaves the name as it was.
                .capture_key_down(cx.listener(move |v, ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        v.end_rename(&esc_id, None, window, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(components::text_field_filling(
                            ElementId::Name(format!("notebook-rename-{id}").into()),
                            &field,
                            NOTEBOOK_NAME,
                            look,
                            window,
                            cx,
                        )),
                )
                .into_any_element();
        }
        let selected = *filter == NotesFilter::Notebook(id.clone());
        let focus = self.focus_of(format!("notebook-{id}"), cx);
        let menu_open = self.menu.is_open(&NotesMenu::Notebook(id.clone()));
        let click_id = id.clone();
        let menu_id = id.clone();
        let mut b = row_button(
            ElementId::Name(format!("notebook-{id}").into()),
            &nb.name,
            selected,
            look,
        )
        .track_focus(&focus)
        .aria_expanded(menu_open)
        .on_click(cx.listener(move |v, e: &ClickEvent, window, cx| {
            if e.click_count() >= 2 {
                v.start_rename(&click_id, window, cx);
            } else {
                v.run(cx, "notes.notebook", json!({ "value": click_id }));
            }
        }))
        .on_mouse_up(
            MouseButton::Right,
            cx.listener(move |v, _: &MouseUpEvent, window, cx| {
                v.toggle_menu(NotesMenu::Notebook(menu_id.clone()), window, cx);
            }),
        );
        if nb.is_default {
            b = b.with_tip("The default Notebook");
        }
        let count = self.counts.get(&id).copied().unwrap_or(0);
        row = row.child(b).child(
            div()
                .flex_none()
                .text_size(px(look.pt(text::SMALL)))
                .text_color(rgba(ch.muted))
                .child(count.to_string()),
        );
        if menu_open {
            row = row.child(self.notebook_menu(nb, count, look, cx));
        }
        row.into_any_element()
    }

    /// A Notebook's right-click menu: Rename…, Delete… (not for the default Notebook).
    fn notebook_menu(
        &mut self,
        nb: &Notebook,
        count: u64,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = nb.id.clone();
        self.menu.set_len(2);
        let rename_id = id.clone();
        let rename = components::menu_item(
            ElementId::Name(format!("notebook-menu-rename-{id}").into()),
            RENAME,
            None,
            look,
        )
        .track_focus(&self.menu.item(0, cx))
        .on_click(cx.listener(move |v, _, window, cx| {
            v.menu.close(window, cx);
            v.start_rename(&rename_id, window, cx);
        }));
        let (del_id, name) = (id.clone(), nb.name.clone());
        let mut delete = components::menu_item(
            ElementId::Name(format!("notebook-menu-delete-{id}").into()),
            DELETE,
            None,
            look,
        )
        .track_focus(&self.menu.item(1, cx))
        .disabled(nb.is_default)
        .on_click(cx.listener(move |v, _, window, cx| {
            v.menu.close(window, cx);
            v.deleting = Some(DeleteNotebook {
                id: del_id.clone(),
                name: name.clone(),
                count,
                delete: false,
            });
            cx.notify();
        }));
        if nb.is_default {
            delete = delete
                .opacity(0.4)
                .with_tip("The default Notebook cannot be deleted; it can be renamed");
        }
        let menu = self.menu_keys(
            components::menu("Notebook", look)
                .child(rename)
                .child(delete),
            cx,
        );
        self.menu_popup(("notebook-menus", 0), menu, look, cx)
    }

    /// A menu (with any submenu beside it) under its opener; a press outside closes it.
    fn menu_popup(
        &mut self,
        id: (&'static str, usize),
        menus: impl IntoElement,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        deferred(
            anchored()
                .position_mode(AnchoredPositionMode::Local)
                .position(point(px(look.pt(space::L)), px(look.pt(size::ROW_COMPACT))))
                .snap_to_window()
                .child(
                    div()
                        .id(id)
                        .track_focus(&self.menu.container(cx))
                        .occlude()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(look.pt(space::XXS)))
                        .on_mouse_down_out(cx.listener(|v, _, window, cx| {
                            if v.menu.clicked_away(window, cx) {
                                cx.notify();
                            }
                        }))
                        .child(menus),
                ),
        )
        .with_priority(1)
        .into_any_element()
    }

    /// A menu's keys: Esc closes it, Up and Down move between its items.
    fn menu_keys(&self, menu: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        menu.on_key_down(cx.listener(|v, ev: &KeyDownEvent, window, cx| {
            if v.menu.key_down(ev, window, cx) {
                cx.stop_propagation();
                cx.notify();
            }
        }))
    }

    /// Open `menu` (or close it when it is open), the keyboard back on its opener after.
    fn toggle_menu(&mut self, menu: NotesMenu, window: &mut Window, cx: &mut Context<Self>) {
        let key = match &menu {
            NotesMenu::Notebook(id) => format!("notebook-{id}"),
            NotesMenu::Card(id) | NotesMenu::MoveTo(id) | NotesMenu::Style(id) => {
                format!("card-menu-{id}")
            }
            NotesMenu::Export => "export".to_string(),
        };
        let opener = self.focus_of(key, cx);
        self.menu.toggle(menu, opener, window, cx);
        cx.notify();
    }

    /// Shift+F10: the menu of the Notebook row or card that has the keyboard. Whether one
    /// opened.
    fn menu_from_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let focused = self
            .focus
            .iter()
            .find(|(_, f)| f.is_focused(window))
            .map(|(k, _)| k.clone());
        let menu = match focused.as_deref() {
            Some(k) if k.starts_with("notebook-") => {
                NotesMenu::Notebook(k["notebook-".len()..].to_string())
            }
            Some(k) if k.starts_with("card-body-") => {
                NotesMenu::Card(k["card-body-".len()..].to_string())
            }
            Some(k) if k.starts_with("card-menu-") => {
                NotesMenu::Card(k["card-menu-".len()..].to_string())
            }
            _ => return false,
        };
        self.toggle_menu(menu, window, cx);
        true
    }

    fn start_rename(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.renaming = Some((id.to_string(), None));
        let name = self
            .notebooks
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.name.clone())
            .unwrap_or_default();
        let field = self.rename_field(&name, window, cx);
        field.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        cx.notify();
    }

    /// The rename field, made in `window` (again in another window, keeping its text).
    fn rename_field(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let Some((id, slot)) = self.renaming.as_mut() else {
            return cx.new(|cx| InputState::new(window, cx));
        };
        let id = id.clone();
        let fresh = slot.is_none();
        let (field, made) = crate::favorites::field_in(slot, NOTEBOOK_NAME, window, cx);
        if fresh {
            field.update(cx, |s, cx| s.set_value(name.to_string(), window, cx));
        }
        if made {
            let focus = field.read(cx).focus_handle(cx);
            cx.subscribe_in(&field, window, move |v, f, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = f.read(cx).value().trim().to_string();
                    v.end_rename(&id, Some(text), window, cx);
                }
            })
            .detach();
            cx.on_focus_out(&focus, window, {
                let focus = focus.downgrade();
                move |v, _, window, cx| {
                    // Leaving the field keeps a changed name (egui's `lost_focus`). The field no
                    // longer drawn here (its Tab moved to another window, where it is made again
                    // with its text) still has the keyboard: that is not leaving it.
                    if focus.upgrade().is_some_and(|f| f.is_focused(window)) {
                        return;
                    }
                    let Some((id, Some((_, f)))) = v.renaming.clone() else {
                        return;
                    };
                    let text = f.read(cx).value().trim().to_string();
                    v.end_rename(&id, Some(text), window, cx);
                }
            })
            .detach();
        }
        field
    }

    /// The rename ends: with the name typed (renamed when it changed), or `None` (Esc).
    fn end_rename(
        &mut self,
        id: &str,
        name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.renaming.as_ref().is_none_or(|(r, _)| r != id) {
            return;
        }
        self.renaming = None;
        let old = self
            .notebooks
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.name.clone());
        if let Some(name) = name
            && !name.is_empty()
            && Some(&name) != old.as_ref()
        {
            self.run(cx, "notebook.rename", json!({ "id": id, "name": name }));
        }
        let focus = self.focus_of(format!("notebook-{id}"), cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// + New notebook, or its name field while it shows.
    fn new_notebook(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(slot) = self.creating.as_mut() else {
            let focus = self.focus_of("new-notebook".into(), cx);
            return flat_button(("notes-new-notebook", self.tab.0), NEW_NOTEBOOK, look)
                .track_focus(&focus)
                .on_click(cx.listener(|v, _, window, cx| {
                    v.creating = Some(None);
                    let field = v.creating_field(window, cx);
                    field.update(cx, |s, cx| s.focus(window, cx));
                    cx.notify();
                }))
                .into_any_element();
        };
        let _ = slot;
        let field = self.creating_field(window, cx);
        div()
            // Esc creates nothing.
            .capture_key_down(cx.listener(|v, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    v.end_creating(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(components::text_field_filling(
                ("notebook-new", self.tab.0),
                &field,
                NOTEBOOK_NAME,
                look,
                window,
                cx,
            ))
            .into_any_element()
    }

    fn creating_field(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let Some(slot) = self.creating.as_mut() else {
            return cx.new(|cx| InputState::new(window, cx));
        };
        let (field, made) = crate::favorites::field_in(slot, NOTEBOOK_NAME, window, cx);
        if made {
            let focus = field.read(cx).focus_handle(cx);
            cx.subscribe_in(&field, window, |v, f, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let name = f.read(cx).value().trim().to_string();
                    if !name.is_empty() {
                        v.run(cx, "notebook.create", json!({ "name": name }));
                    }
                    v.end_creating(window, cx);
                }
            })
            .detach();
            cx.on_focus_out(&focus, window, {
                let focus = focus.downgrade();
                move |v, _, window, cx| {
                    // Clicking away leaves the name unused (egui creates only on Enter); the
                    // field no longer drawn here (its Tab moved to another window, where it is
                    // made again with its text) still has the keyboard, which is not leaving.
                    if !focus.upgrade().is_some_and(|f| f.is_focused(window)) {
                        v.end_creating(window, cx);
                    }
                }
            })
            .detach();
        }
        field
    }

    fn end_creating(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.creating.take().is_none() {
            return;
        }
        let focus = self.focus_of("new-notebook".into(), cx);
        if !self.menu.open_menu().is_some() {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// The Export menu (#154): Markdown, HTML, or Print / Save as PDF, of the Notebook shown
    /// (All and Needs attention: every Notebook).
    fn export_menu(&mut self, enabled: bool, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.focus_of("export".into(), cx);
        let open = self.menu.is_open(&NotesMenu::Export);
        let button = components::button(("notes-export", self.tab.0), EXPORT, look)
            .track_focus(&focus)
            .disabled(!enabled)
            .when(!enabled, |b| b.opacity(0.4))
            .aria_expanded(open)
            .with_tip(EXPORT_HINT)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, _, _| v.menu.pressed_opener(NotesMenu::Export)),
            )
            .on_click(cx.listener(|v, _, window, cx| {
                v.toggle_menu(NotesMenu::Export, window, cx);
            }));
        let mut out = div().relative().child(button);
        if open {
            self.menu.set_len(EXPORT_ITEMS.len());
            let mut m = components::menu(EXPORT, look);
            for (i, (format, label)) in EXPORT_ITEMS.into_iter().enumerate() {
                m = m.child(
                    components::menu_item(("notes-export-item", i), label, None, look)
                        .track_focus(&self.menu.item(i, cx))
                        .on_click(cx.listener(move |v, _, window, cx| {
                            v.menu.close(window, cx);
                            v.export(format, cx);
                            cx.notify();
                        })),
                );
            }
            let m = self.menu_keys(m, cx);
            out = out.child(self.menu_popup(("notes-export-menu", 0), m, look, cx));
        }
        out.into_any_element()
    }

    fn export(&self, format: NotesFormat, cx: &mut App) {
        let shell = self.shell.clone();
        let window = None::<()>;
        let _ = window;
        cx.defer(move |cx| {
            let Some(shell) = shell.upgrade() else {
                return;
            };
            shell.update(cx, |s, cx| {
                // The Notebook shown; All and Needs attention export every Notebook.
                let notebook = match &s.session().notes.filter {
                    NotesFilter::Notebook(id) => id.clone(),
                    NotesFilter::All | NotesFilter::NeedsAttention => "all".to_string(),
                };
                s.export_or_print_later(json!({ "notebook": notebook }), format, cx);
            });
        });
    }
}

impl NotesView {
    /// The order switch and the count, then the cards (only those in view are made).
    fn card_list(&mut self, look: &Look, cx: &mut Context<Self>) -> Div {
        let ch = look.chrome;
        let Some(shell) = self.shell.upgrade() else {
            return div();
        };
        let (order, filter, filtered) = {
            let s = shell.read(cx);
            (
                s.session().notes.order,
                s.session().notes.filter.clone(),
                !s.tab_filter(self.tab).trim().is_empty(),
            )
        };
        let ring = rgba(ch.lapis);
        let mut switch = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::XS)));
        for o in [CardOrder::Bible, CardOrder::Modified] {
            let on = order == o;
            switch = switch.child(
                Button::new(SharedString::from(format!("notes-order-{}", o.id())))
                    .accessibility_label(o.label())
                    .selected(on)
                    .aria_selected(on)
                    .h(px(look.pt(size::CONTROL_COMPACT)))
                    .px(px(look.pt(space::S)))
                    .rounded(px(look.pt(radius::S)))
                    .text_color(rgba(ch.ink))
                    .border(px(look.focus_width()))
                    .border_color(gpui_kit::transparent_black())
                    .when(on, |b| b.bg(rgba(ch.selection)))
                    .hover(move |s| s.bg(rgba(ch.hover)))
                    .focus_visible(move |s| s.border_color(ring))
                    .child(div().child(o.label()).test_text(o.label()))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if !on {
                            v.run(cx, "notes.order", json!({ "value": o.id() }));
                        }
                    })),
            );
        }
        let n = self.cards.len();
        let what = if n == 1 {
            "1 Annotation".to_string()
        } else {
            format!("{n} Annotations")
        };
        let head = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(look.pt(space::S)))
            .child(switch)
            .child(muted_line(what, look));
        let out = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .gap(px(look.pt(space::XS)))
            .child(head);
        if self.cards.is_empty() {
            let every = "Show every Notebook";
            let (message, button) = if filtered {
                ("Nothing matches the filter.", "Clear the filter")
            } else if filter == NotesFilter::NeedsAttention {
                (
                    "Nothing needs attention: every Annotation is anchored to its text.",
                    every,
                )
            } else if filter != NotesFilter::All {
                ("This Notebook is empty.", every)
            } else {
                (
                    "No Notes or Highlights yet. Select text in a Bible, then pick a colour, or \
                     Note to write one.",
                    "Open the Library",
                )
            };
            let tab = self.tab;
            let b = components::button(("notes-empty", tab.0), button, look).on_click(cx.listener(
                move |v, _, _, cx| {
                    if filtered {
                        let shell = v.shell.clone();
                        cx.defer(move |cx| {
                            if let Some(shell) = shell.upgrade() {
                                shell.update(cx, |s, cx| {
                                    s.set_tab_filter(tab, "");
                                    cx.notify();
                                });
                            }
                        });
                    } else if button == every {
                        v.run(cx, "notes.notebook", json!({ "value": "all" }));
                    } else {
                        v.run(cx, "library.open", json!({}));
                    }
                },
            ));
            // `space::XXXL` above it, as egui's `notes_tab.rs` adds before its empty state.
            return out.child(
                div()
                    .pt(px(look.pt(space::XXXL)))
                    .child(components::empty_state(message, b, look)),
            );
        }
        let width = self.width.clone();
        // The list lays its cards out after `render` (in its layout), so a card whose lines
        // still wait for a layout worker asks for the frame that takes them in itself (egui
        // asks for a repaint wherever a line is missing).
        let cards = list(
            self.list.clone(),
            cx.processor(|v, ix: usize, window, cx| {
                let card = v.card(ix, window, cx);
                if v.pending {
                    window.request_animation_frame();
                }
                card
            }),
        )
        .size_full();
        out.child(
            div()
                .id(("notes-cards", self.tab.0))
                .role(Role::List)
                .aria_label("Notes and Highlights")
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .child(
                    canvas(
                        move |bounds, window, _| {
                            let w = f32::from(bounds.size.width);
                            if width.replace(w) != w {
                                window.request_animation_frame();
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(0.0)),
                )
                .child(cards),
        )
    }

    /// Card `ix` of the list.
    fn card(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(card) = self.cards.get(ix).cloned() else {
            return div().into_any_element();
        };
        let look = theme::look(cx);
        let ch = look.chrome;
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let (palette, settings) = {
            let s = shell.read(cx);
            (palette_for(s.session(), &look), look.text(s.session().text))
        };
        let a = &card.annotation;
        let id = a.id.clone();
        let bounds = Rc::new(RefCell::new(None));
        self.drawn.push(DrawnCard {
            id: id.clone(),
            bounds: Rc::clone(&bounds),
            page: palette.page,
        });
        // The card's width, inside its padding.
        let pad = look.pt(space::M);
        let width = (self.width.get() - 2.0 * pad - 2.0 * stroke::HAIR).max(size::TEXT_MIN);
        // The head: swatch or Note icon, reference; the … menu and the Notebook at the end.
        let lead: AnyElement = match &a.content {
            Content::Highlight { style } => {
                let (look_of, label) = (
                    self.styles.get(style).map(|s| s.appearance),
                    self.styles.label(style),
                );
                match look_of {
                    Some(appearance) => div()
                        .id(ElementId::Name(format!("card-swatch-{id}").into()))
                        .role(Role::Image)
                        .aria_label(SharedString::from(label.clone()))
                        .with_tip(label)
                        .child(crate::annotate::swatch(
                            &appearance,
                            &palette,
                            (look.pt(size::ICON), look.pt(size::ICON)),
                            &look,
                        ))
                        .test_support()
                        .into_any_element(),
                    None => div().into_any_element(),
                }
            }
            // The grip a Note is dragged by onto a Resource's text, to move it there (#216). It
            // is a Tab stop, as egui's (`Sense::drag` is focusable), and no key moves the Note
            // there either: it senses no click, so Enter and Space do nothing. Its focus ring
            // is drawn outside its room, so focus moves nothing.
            Content::Note { .. } => div()
                .id(ElementId::Name(format!("card-grip-{id}").into()))
                .role(Role::Image)
                .aria_label(SharedString::from(NOTE_GRIP))
                .m(px(-look.focus_width()))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .rounded(px(look.pt(radius::S)))
                .focus_visible({
                    let ring = rgba(ch.lapis);
                    move |s| s.border_color(ring)
                })
                .cursor_grab()
                .with_tip(NOTE_GRIP_TIP)
                .on_drag(
                    WorkspaceDrag::new(Dragged::Note {
                        id: id.clone(),
                        reference: card.reference.clone(),
                    }),
                    |drag: &WorkspaceDrag, offset, _, cx| {
                        crate::drag_drop::started(drag, offset, cx)
                    },
                )
                .child(Icon::Note.element(
                    look.pt(size::ICON),
                    role_color(&palette, ColorRole::VerseNumber),
                ))
                .test_support()
                .track_focus(
                    &self
                        .focus_of(format!("card-grip-{id}"), cx)
                        .tab_index(0)
                        .tab_stop(true),
                )
                .into_any_element(),
        };
        let reference: AnyElement = if card.followable() {
            let follow = id.clone();
            link_button(
                ElementId::Name(format!("card-ref-{id}").into()),
                &card.reference,
                &look,
            )
            .with_tip("Go to the text (Ctrl/Cmd-click: in a new Tab)")
            .on_click(cx.listener(move |v, e: &ClickEvent, _, cx| {
                let split = command_held(&e.modifiers());
                v.run(cx, "notes.follow", json!({ "id": follow, "split": split }));
            }))
            .into_any_element()
        } else {
            div()
                .text_color(rgba(ch.lapis))
                .child(card.reference.clone())
                .test_text(card.reference.clone())
                .into_any_element()
        };
        let menu_focus = self.focus_of(format!("card-menu-{id}"), cx);
        let menu_open = [
            NotesMenu::Card(id.clone()),
            NotesMenu::MoveTo(id.clone()),
            NotesMenu::Style(id.clone()),
        ]
        .iter()
        .any(|m| self.menu.is_open(m));
        let menu_id = id.clone();
        let more = flat_button(
            ElementId::Name(format!("card-more-{id}").into()),
            "…",
            &look,
        )
        .accessibility_label(NOTE_MENU)
        .track_focus(&menu_focus)
        .aria_expanded(menu_open)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener({
                let id = id.clone();
                move |v, _, _, _| v.menu.pressed_opener(NotesMenu::Card(id.clone()))
            }),
        )
        .on_click(cx.listener(move |v, _, window, cx| {
            v.toggle_menu(NotesMenu::Card(menu_id.clone()), window, cx);
        }));
        let head = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(look.pt(space::XS)))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::XS)))
                    .child(lead)
                    .child(reference),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::XS)))
                    .min_w(px(0.0))
                    .child(more)
                    .child(muted_line(card.notebook.clone(), &look).overflow_hidden()),
            );
        let mut body = div()
            .id(ElementId::Name(format!("card-{id}").into()))
            .role(Role::Group)
            .aria_label(SharedString::from(card.reference.clone()))
            .relative()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XS)))
            .p(px(pad))
            .mb(px(look.pt(space::M)))
            .rounded(px(look.pt(radius::M)))
            .border(px(stroke::HAIR))
            .border_color(rgba(ch.rule))
            .bg(rgba(palette.page))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener({
                    let id = id.clone();
                    move |v, _: &MouseUpEvent, window, cx| {
                        v.toggle_menu(NotesMenu::Card(id.clone()), window, cx);
                    }
                }),
            )
            .child(
                canvas(
                    move |b, _, _| {
                        *bounds.borrow_mut() = Some(b);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(head);
        if let Some(m) = &card.missing {
            body = body.child(
                div()
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.warn))
                    .child(m.clone())
                    .test_text(m.clone()),
            );
        }
        if let Some(m) = &card.attention {
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(look.pt(space::XS)))
                    .child(Icon::Warning.element(look.pt(size::ICON_SMALL), rgba(ch.warn)))
                    .child(
                        // Wraps in the card's width.
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(look.pt(text::SMALL)))
                            .text_color(rgba(ch.warn))
                            .child(m.clone())
                            .test_text(m.clone()),
                    ),
            );
        }
        if let Some(q) = &card.quote {
            let quote = format!("“{q}”");
            body = body.child(self.pipeline_text(&quote, width, &settings, &palette, cx));
        }
        if card.needs_attention() {
            body = body.child(self.attention_actions(&card, &look, cx));
        }
        if a.is_note() {
            body = body.child(self.card_body(&card, width, &settings, &palette, &look, window, cx));
        }
        if menu_open {
            body = body.child(self.card_menu(&card, &look, cx));
        }
        body.into_any_element()
    }

    /// Text drawn with the text pipeline (a card's quote), `width` wide; a faint bar until a
    /// layout worker has it.
    fn pipeline_text(
        &mut self,
        t: &str,
        width: f32,
        settings: &obs_layout::TextSettings,
        palette: &TonePalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self
            .snippets
            .get_styled(t, ColorRole::VerseNumber, &[], false, width, settings)
        {
            Some(laid) => div()
                .id(SharedString::from(format!("quote-{}", t.len())))
                .role(Role::Label)
                .aria_label(SharedString::from(t.to_string()))
                .h(px(laid.height))
                .child(SnippetElement::from_laid(laid, *palette, cx))
                .test_support()
                .into_any_element(),
            None => {
                self.pending = true;
                faint_bar(width, settings, 1.0, palette).into_any_element()
            }
        }
    }

    /// An Orphaned card's actions (#17 rule 12): Re-attach here, Keep without anchor (Notes
    /// only), Delete.
    fn attention_actions(&mut self, card: &Card, look: &Look, cx: &mut Context<Self>) -> Div {
        let a = &card.annotation;
        let id = a.id.clone();
        let target = self
            .shell
            .upgrade()
            .and_then(|s| s.read(cx).reattach_target(cx));
        let hint = match &target {
            Some((_, _, at)) => format!("Anchor it on the text selected in {at}"),
            None => "Select the text in a reading pane first".to_string(),
        };
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(look.pt(space::S)));
        let reattach_id = id.clone();
        row = row.child(
            components::button(
                ElementId::Name(format!("card-reattach-{id}").into()),
                "Re-attach here",
                look,
            )
            .disabled(target.is_none())
            .when(target.is_none(), |b| b.opacity(0.4))
            .with_tip(hint)
            .on_click(cx.listener(move |v, _, _, cx| {
                let shell = v.shell.clone();
                let id = reattach_id.clone();
                cx.defer(move |cx| {
                    if let Some(shell) = shell.upgrade() {
                        shell.update(cx, |s, cx| {
                            if let Some((tab, params, _)) = s.reattach_target(cx) {
                                s.run_reattach(&id, tab, params, cx);
                            }
                        });
                    }
                });
            })),
        );
        if a.is_note() {
            let keep = id.clone();
            row = row.child(
                components::button(
                    ElementId::Name(format!("card-detach-{id}").into()),
                    "Keep without anchor",
                    look,
                )
                .with_tip("Keep the Note in its Notebook, not tied to any text")
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.run(cx, "annotation.detach", json!({ "id": keep }));
                })),
            );
        }
        let del = id.clone();
        row.child(
            components::button(
                ElementId::Name(format!("card-delete-{id}").into()),
                "Delete",
                look,
            )
            .on_click(cx.listener(move |v, _, _, cx| v.delete_card(&del, cx))),
        )
    }

    fn delete_card(&mut self, id: &str, cx: &mut Context<Self>) {
        let shell = self.shell.clone();
        let id = id.to_string();
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    if s.notes.editing.as_ref().is_some_and(|e| e.id == id) {
                        s.notes.editing = None;
                    }
                    s.run_toasting("annotation.delete", &json!({ "id": id }), cx);
                    s.notify_notes(cx);
                });
            }
        });
    }

    /// A Note card's body: its editor while editing, else its text by the pipeline (links and
    /// Bible references buttons over it); a click on it, or Enter, starts editing.
    #[allow(clippy::too_many_arguments)]
    fn card_body(
        &mut self,
        card: &Card,
        width: f32,
        settings: &obs_layout::TextSettings,
        palette: &TonePalette,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let a = &card.annotation;
        let id = a.id.clone();
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let editing = shell.read(cx).notes.editing.clone();
        if let Some(ed) = editing
            .clone()
            .filter(|e| e.id == id && e.place == EditPlace::NotesTool)
        {
            let editor = self.editor_for(&ed, window, cx);
            let mut out = div()
                .flex()
                .flex_col()
                .gap(px(look.pt(space::XS)))
                .child(editor)
                .child(muted_line(saves_hint(), look));
            if let Some(e) = &ed.error {
                let shown = format!("Not saved: {e}. Trying again…");
                out = out
                    .child(
                        div()
                            .id(ElementId::Name(format!("card-error-{id}").into()))
                            .role(Role::Alert)
                            .aria_label(SharedString::from(shown.clone()))
                            .text_size(px(look.pt(text::SMALL)))
                            .text_color(rgba(ch.warn))
                            .child(shown.clone())
                            .test_text(shown)
                            .test_support(),
                    )
                    .child(
                        div().flex().flex_row().child(
                            components::button(
                                ElementId::Name(format!("card-discard-{id}").into()),
                                DISCARD_CHANGES,
                                look,
                            )
                            .with_tip("Put back the text last saved")
                            .on_click(cx.listener(|v, _, _, cx| {
                                let shell = v.shell.clone();
                                cx.defer(move |cx| {
                                    if let Some(shell) = shell.upgrade() {
                                        shell.update(cx, |s, cx| s.discard_card_edit(cx));
                                    }
                                });
                            })),
                        ),
                    );
            }
            return out.into_any_element();
        }
        let focus = self.focus_of(format!("card-body-{id}"), cx);
        let ring = rgba(ch.lapis);
        let edit_id = id.clone();
        let body_text = a.body().to_string();
        // The same Note edited in a margin moves here with its text on the press, before its
        // editor there hears the press leave it (`move_card_edit`); a press on a link in the
        // text is the link's (egui `notes_tab.rs`: `r.clicked() && !link_hit`).
        let elsewhere = editing.is_some_and(|e| e.id == id);
        let move_id = id.clone();
        let link_rects: LinkRects = Rc::default();
        let pressed_links = Rc::clone(&link_rects);
        let mut b = Button::new(ElementId::Name(format!("card-body-{id}").into()))
            .accessibility_label(format!("Edit the Note on {}", card.reference))
            .track_focus(&focus)
            .w_full()
            .flex()
            .flex_col()
            .items_start()
            .cursor_text()
            .rounded(px(look.pt(radius::S)))
            .border(px(look.focus_width()))
            .border_color(gpui_kit::transparent_black())
            .focus_visible(move |s| s.border_color(ring))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, event: &MouseDownEvent, _, cx| {
                    // A press on a link is the link's (its click follows it): it moves no edit.
                    v.link_press = (pressed_links.borrow().iter())
                        .find(|(r, _)| r.contains(&event.position))
                        .map(|(_, target)| (move_id.clone(), event.position, target.clone()));
                    if v.link_press.is_some() || !elsewhere {
                        return;
                    }
                    if let Some(shell) = v.shell.upgrade() {
                        shell.update(cx, |s, cx| {
                            s.move_card_edit(&move_id, EditPlace::NotesTool, cx);
                        });
                    }
                }),
            )
            .on_click(cx.listener(move |v, e: &ClickEvent, _, cx| {
                // A click begun on a link is the link's, never an edit (egui: `!link_hit`):
                // followed here when its button was gone by the release.
                match card_click(v.link_press.take(), &edit_id, e) {
                    CardClick::Text => {}
                    CardClick::Link(target) => {
                        Self::follow_note_link(&v.shell, &target, &e.modifiers(), cx);
                        return;
                    }
                    CardClick::Dragged => return,
                }
                let shell = v.shell.clone();
                let (id, body) = (edit_id.clone(), body_text.clone());
                cx.defer(move |cx| {
                    if let Some(shell) = shell.upgrade() {
                        shell.update(cx, |s, cx| {
                            s.start_card_edit(&id, &body, EditPlace::NotesTool, cx);
                        });
                    }
                });
            }));
        if a.body().trim().is_empty() {
            b = b.child(
                div()
                    .italic()
                    .text_color(rgba(ch.muted))
                    .child(EMPTY_NOTE)
                    .test_text(EMPTY_NOTE),
            );
        } else {
            let lines = self.body_lines(&id, a.body());
            for (i, (line, links)) in lines.iter().enumerate() {
                b = b.child(self.body_line(
                    &id,
                    i,
                    line,
                    links,
                    &link_rects,
                    width,
                    settings,
                    palette,
                    look,
                    cx,
                ));
            }
        }
        b.into_any_element()
    }

    /// The editor of the card being edited, made in `window` (again when the Tab moved to
    /// another window, keeping the text typed, and for each arrival of the edit here, so an
    /// editor left from an earlier one never brings its text back).
    fn editor_for(
        &mut self,
        ed: &CardEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<NoteEditor> {
        let here = window.window_handle();
        if let Some(kept) = &self.editor
            && kept.window == here
            && kept.id == ed.id
            && kept.arrival == ed.arrival
        {
            let editor = kept.editor.clone();
            self.focus_editor_once(ed, &editor, window, cx);
            return editor;
        }
        let editor = cx.new(|cx| NoteEditor::new(&ed.text, 3, window, cx));
        let sub = cx.subscribe_in(&editor, window, |v, e, event, window, cx| {
            let shell = v.shell.clone();
            match event {
                NoteEditorEvent::Changed => {
                    let text = e.read(cx).text(cx);
                    if let Some(shell) = shell.upgrade() {
                        shell.update(cx, |s, cx| {
                            if s.editing_at(EditPlace::NotesTool) {
                                s.card_typed(text, cx);
                            }
                        });
                    }
                }
                NoteEditorEvent::Finished | NoteEditorEvent::Left => {
                    let finished = *event == NoteEditorEvent::Finished;
                    let id = v.editor.as_ref().map(|e| e.id.clone());
                    // The edit moved to a margin: this editor giving up the keys does not
                    // end it there.
                    if let Some(shell) = shell.upgrade() {
                        shell.update(cx, |s, cx| {
                            if s.editing_at(EditPlace::NotesTool) {
                                s.finish_card_edit(cx);
                            }
                        });
                    }
                    // Esc or Ctrl+Enter leave the keyboard on the card's text.
                    if finished && let Some(id) = id {
                        let focus = v.focus_of(format!("card-body-{id}"), cx);
                        window.focus(&focus, cx);
                    }
                    cx.notify();
                }
            }
        });
        self.focus_editor_once(ed, &editor, window, cx);
        self.editor = Some(ToolEditor {
            window: here,
            id: ed.id.clone(),
            arrival: ed.arrival,
            editor: editor.clone(),
            _changes: sub,
        });
        editor
    }

    /// The card asked for the keyboard (`notes.open`, a click on its text): it goes to the
    /// editor, once it has it. A card the list only measured this frame (one being scrolled
    /// to) is not drawn, so the keyboard is given again in the frame that draws it. While the
    /// Delete Notebook dialog holds the keyboard it waits for the answer (else the two would
    /// take it from each other every frame).
    fn focus_editor_once(
        &self,
        ed: &CardEdit,
        editor: &Entity<NoteEditor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !ed.focus || self.deleting.is_some() {
            return;
        }
        if editor.read(cx).has_keyboard(window, cx) {
            self.clear_focus_flag(cx);
        } else {
            editor.update(cx, |e, cx| e.focus(window, cx));
            window.request_animation_frame();
        }
    }

    fn clear_focus_flag(&self, cx: &mut Context<Self>) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, _| {
                    if let Some(ed) = s.notes.editing.as_mut() {
                        ed.focus = false;
                    }
                });
            }
        });
    }

    /// One line of a Note's text, formatted (#186), as the User guide draws its lines: a gap
    /// for a blank line; a heading larger, bold and in the heading colour; a list item after
    /// its bullet or number, indented by its level; a quote line beside a rule; bold, italic,
    /// links and Bible references in the text, each link a button over its text.
    #[allow(clippy::too_many_arguments)]
    fn body_line(
        &mut self,
        id: &str,
        at: usize,
        body: &NoteBodyLine,
        links: &[(Range<usize>, LinkTarget)],
        link_rects: &LinkRects,
        width: f32,
        settings: &obs_layout::TextSettings,
        palette: &TonePalette,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let line = &body.line;
        let tsize = settings.size;
        let level = space::XL;
        let (factor, base, marker, gutter, above) = match line.kind {
            NoteLineKind::Blank => {
                return div().h(px(tsize * scale::BLANK_LINE)).into_any_element();
            }
            NoteLineKind::Text => (1.0, ColorRole::Ink, None, 0.0, 0.0),
            NoteLineKind::Heading(n) => {
                let f = *scale::HEADINGS.get(usize::from(n) - 1).unwrap_or(&1.0);
                (
                    f,
                    ColorRole::Accent,
                    None,
                    0.0,
                    tsize * scale::HEADING_SPACE,
                )
            }
            NoteLineKind::Bullet { level: l } => {
                let bullet = ['•', '○', '–'][usize::from(l) % 3];
                let x = f32::from(l) * level;
                (
                    1.0,
                    ColorRole::Ink,
                    Some((bullet.to_string(), x)),
                    x + level,
                    0.0,
                )
            }
            NoteLineKind::Numbered { level: l, number } => {
                let x = f32::from(l) * level;
                let w = space::L + space::M * number.to_string().len() as f32;
                (
                    1.0,
                    ColorRole::Ink,
                    Some((format!("{number}."), x)),
                    x + w,
                    0.0,
                )
            }
            NoteLineKind::Quote => (1.0, ColorRole::Ink, None, space::L, 0.0),
        };
        let mut styled: Vec<(Range<usize>, SnippetStyle)> = Vec::new();
        if let NoteLineKind::Heading(_) = line.kind {
            styled.push((
                0..line.text.len(),
                SnippetStyle {
                    bold: true,
                    ..SnippetStyle::default()
                },
            ));
        }
        let link = SnippetStyle {
            role: Some(ColorRole::Link),
            ..SnippetStyle::default()
        };
        for m in &line.marks {
            let style = match m.kind {
                NoteMarkKind::Bold => SnippetStyle {
                    bold: true,
                    ..SnippetStyle::default()
                },
                NoteMarkKind::Italic => SnippetStyle {
                    italic: true,
                    ..SnippetStyle::default()
                },
                NoteMarkKind::Link(_) => link,
            };
            styled.push((m.range.clone(), style));
        }
        styled.extend(body.references.iter().map(|(r, _)| (r.clone(), link)));
        let text_w = (width - gutter).max(size::TEXT_MIN);
        let laid = self
            .snippets
            .get_formatted(&line.text, base, &styled, factor, text_w, settings);
        let marker = marker.and_then(|(m, x)| {
            let laid = self.snippets.get_formatted(
                &m,
                ColorRole::VerseNumber,
                &[],
                factor,
                gutter.max(size::TEXT_MIN),
                settings,
            );
            self.pending |= laid.is_none();
            Some((laid?, x))
        });
        let Some(laid) = laid else {
            self.pending = true;
            return div()
                .mt(px(above))
                .child(faint_bar(text_w, settings, factor, palette))
                .into_any_element();
        };
        let label = match &marker {
            Some((m, _)) => format!("{} {}", m.text, line.text),
            None => line.text.clone(),
        };
        let text_rect = Rc::new(RefCell::new(None));
        let link_pieces: Vec<([f32; 4], LinkTarget)> = links
            .iter()
            .flat_map(|(range, target)| {
                laid_range_rects(&laid, range)
                    .into_iter()
                    .map(move |piece| (piece, target.clone()))
            })
            .collect();
        let line_links = Rc::clone(link_rects);
        self.drawn_lines.push(DrawnLine {
            kind: line.kind,
            text_rect: Rc::clone(&text_rect),
            marker: marker.as_ref().map(|(m, _)| m.text.clone()),
            laid: Arc::clone(&laid),
        });
        let mut row = div()
            .id(ElementId::Name(format!("note-line-{id}-{at}").into()))
            .role(Role::Label)
            .aria_label(SharedString::from(label))
            .relative()
            .mt(px(above))
            .w(px(width))
            .h(px(laid.height))
            .child(
                div()
                    .absolute()
                    .left(px(gutter))
                    .top_0()
                    .w(px(text_w))
                    .h(px(laid.height))
                    .child(
                        canvas(
                            move |b: Bounds<Pixels>, _, _| {
                                *text_rect.borrow_mut() = Some(b);
                                line_links.borrow_mut().extend(link_pieces.into_iter().map(
                                    |([x0, y0, x1, y1], target)| {
                                        let piece = Bounds::from_corners(
                                            point(b.origin.x + px(x0), b.origin.y + px(y0)),
                                            point(b.origin.x + px(x1), b.origin.y + px(y1)),
                                        );
                                        (piece, target)
                                    },
                                ));
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(SnippetElement::from_laid(Arc::clone(&laid), *palette, cx)),
            );
        if let Some((m, x)) = marker {
            row = row.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top_0()
                    .child(SnippetElement::from_laid(m, *palette, cx)),
            );
        }
        if line.kind == NoteLineKind::Quote {
            row = row.child(
                div()
                    .absolute()
                    .left(px(space::XXS))
                    .top(px(space::PX))
                    .w(px(size::DOT))
                    .h(px((laid.height - 2.0 * space::PX).max(0.0)))
                    .rounded(px(size::DOT / 2.0))
                    .bg(rgba(look.chrome.rule)),
            );
        }
        for (k, (range, target)) in links.iter().enumerate() {
            let name = line.text.get(range.clone()).unwrap_or_default().to_string();
            for (j, [x0, y0, x1, y1]) in laid_range_rects(&laid, range).into_iter().enumerate() {
                let bid = ElementId::Name(format!("note-link-{id}-{at}-{k}-{j}").into());
                let underline = role_color(palette, ColorRole::Link).opacity(alpha::SOFT);
                let button = Self::note_link_button(
                    self.tab,
                    &self.shell,
                    bid,
                    &name,
                    at * 1000 + k,
                    target,
                )
                .focus_visible({
                    let ring = rgba(look.chrome.lapis);
                    move |s| s.border(px(stroke::MEDIUM)).border_color(ring)
                })
                .absolute()
                .left(px(gutter + x0))
                .top(px(y0))
                .w(px(x1 - x0))
                .h(px(y1 - y0))
                .border_b(px(stroke::HAIR))
                .border_color(underline);
                let button = if j == 0 {
                    button
                } else {
                    button
                        .tab_index(-1)
                        .role(gpui_kit::base::RoleOverride::Presentational)
                };
                row = row.child(button);
            }
        }
        row.test_support().into_any_element()
    }

    /// A transparent button over a link's text (the egui `note_link`): the pointer on a Bible
    /// reference previews it, a click shows the Passage (`notes.show_passage`; Ctrl/Cmd: a new
    /// Tab), a web address opens in the browser, a User guide page shows it. A click on it is
    /// not an edit.
    pub(crate) fn note_link_button(
        tab: TabId,
        shell: &WeakEntity<Shell>,
        id: ElementId,
        name: &str,
        key: usize,
        target: &LinkTarget,
    ) -> Button {
        let tip = match target {
            LinkTarget::Passages(list) => list
                .passages()
                .first()
                .map(|p| format_passage(*p, &Standard, RefStyle::Long))
                .unwrap_or_default(),
            LinkTarget::Url(url) => format!("{url}\nClick to open it in the browser"),
            LinkTarget::GuidePage(page) => format!("User guide: {}", page.title),
            LinkTarget::Other(to) => format!("“{to}” is not a Bible reference or a web address"),
        };
        let passages = match target {
            LinkTarget::Passages(list) => Some(list.clone()),
            _ => None,
        };
        let hover_shell = shell.clone();
        let click_shell = shell.clone();
        let target = target.clone();
        let fragment = id.clone();
        let mut b = Button::new(id)
            .role(Role::Link)
            .accessibility_label(name.to_string())
            .cursor_pointer()
            .rounded(px(crate::tokens::radius::XS));
        // A reference's tooltip is its preview (set on hover); the others say where they go.
        b = match passages {
            Some(list) => b.on_hover(move |hovered, window, cx| {
                let owner = NoteLinkOwner {
                    tab,
                    key,
                    fragment: fragment.clone(),
                    window: window.window_handle(),
                };
                if let Some(shell) = hover_shell.upgrade() {
                    shell.update(cx, |s, cx| {
                        s.note_link_hovered(
                            owner,
                            hovered.then(|| (vec![list.clone()], window.mouse_position())),
                        );
                        cx.notify();
                    });
                }
            }),
            None => b.with_tip(tip),
        };
        b.on_click(move |e: &ClickEvent, _, cx| {
            cx.stop_propagation();
            Self::follow_note_link(&click_shell, &target, &e.modifiers(), cx);
        })
    }

    /// Where a click on a Note's link goes: a reference shows its Passage
    /// (`notes.show_passage`; Ctrl/Cmd held: in a new Tab), a web address opens in the
    /// browser, a User guide page shows it.
    pub(crate) fn follow_note_link(
        shell: &WeakEntity<Shell>,
        target: &LinkTarget,
        modifiers: &gpui_kit::Modifiers,
        cx: &mut App,
    ) {
        let (command, params) = match target {
            LinkTarget::Passages(list) => {
                let Some(p) = list.passages().first() else {
                    return;
                };
                let passage = format_passage(*p, &Standard, RefStyle::Short);
                let split = command_held(modifiers);
                (
                    "notes.show_passage",
                    json!({ "passage": passage, "split": split }),
                )
            }
            LinkTarget::Url(url) => {
                cx.open_url(url);
                return;
            }
            LinkTarget::GuidePage(page) => ("help.user_guide", json!({ "page": page.id })),
            LinkTarget::Other(_) => return,
        };
        let shell = shell.clone();
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    s.run_toasting(command, &params, cx);
                });
            }
        });
    }

    /// A card's … and right-click menu: go to the text, move, restyle, delete.
    fn card_menu(&mut self, card: &Card, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let a = &card.annotation;
        let id = a.id.clone();
        let sub = if self.menu.is_open(&NotesMenu::MoveTo(id.clone())) {
            Some(NotesMenu::MoveTo(id.clone()))
        } else if self.menu.is_open(&NotesMenu::Style(id.clone())) {
            Some(NotesMenu::Style(id.clone()))
        } else {
            None
        };
        // Items: (label, action), separators as None.
        enum Act {
            Follow(bool),
            MoveTo,
            MoveToSelected,
            Style,
            Delete,
        }
        let target = self
            .shell
            .upgrade()
            .and_then(|s| s.read(cx).reattach_target(cx));
        let mut items: Vec<Option<(String, Act, bool)>> = Vec::new();
        if card.followable() {
            items.push(Some((GO_TO_TEXT.into(), Act::Follow(false), true)));
            items.push(Some((GO_TO_TEXT_NEW_TAB.into(), Act::Follow(true), true)));
            items.push(None);
        }
        items.push(Some((MOVE_TO_NOTEBOOK.into(), Act::MoveTo, true)));
        if a.is_note() {
            items.push(Some((
                MOVE_TO_SELECTED.into(),
                Act::MoveToSelected,
                target.is_some(),
            )));
        }
        if matches!(a.content, Content::Highlight { .. }) {
            items.push(Some((HIGHLIGHT_STYLE.into(), Act::Style, true)));
        }
        items.push(None);
        let delete = if a.is_note() {
            "Delete Note"
        } else {
            "Delete Highlight"
        };
        items.push(Some((delete.into(), Act::Delete, true)));
        let n = items.iter().flatten().count();
        if sub.is_none() {
            self.menu.set_len(n);
        }
        let mut m = components::menu(NOTE_MENU, look);
        let mut i = 0;
        for item in items {
            let Some((label, act, enabled)) = item else {
                m = m.child(components::menu_separator(look));
                continue;
            };
            let mut b = components::menu_item(
                ElementId::Name(format!("card-menu-{id}-{i}").into()),
                label,
                None,
                look,
            )
            .disabled(!enabled)
            .when(!enabled, |b| b.opacity(0.4));
            if sub.is_none() {
                b = b.track_focus(&self.menu.item(i, cx));
            }
            let id2 = id.clone();
            let reference = card.reference.clone();
            b = match act {
                Act::Follow(split) => b.on_click(cx.listener(move |v, _, window, cx| {
                    v.menu.close(window, cx);
                    v.run(cx, "notes.follow", json!({ "id": id2, "split": split }));
                    cx.notify();
                })),
                Act::MoveTo => b
                    .aria_expanded(sub == Some(NotesMenu::MoveTo(id.clone())))
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.open_sub(NotesMenu::MoveTo(id2.clone()), window, cx);
                    })),
                Act::Style => b
                    .aria_expanded(sub == Some(NotesMenu::Style(id.clone())))
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.open_sub(NotesMenu::Style(id2.clone()), window, cx);
                    })),
                Act::MoveToSelected => {
                    let hint = match &target {
                        Some((_, _, at)) => format!("Anchor it on the text selected in {at}"),
                        None => "Select the text in a reading pane first".to_string(),
                    };
                    b.with_tip(hint)
                        .on_click(cx.listener(move |v, _, window, cx| {
                            v.menu.close(window, cx);
                            let shell = v.shell.clone();
                            let (id, reference) = (id2.clone(), reference.clone());
                            cx.defer(move |cx| {
                                if let Some(shell) = shell.upgrade() {
                                    shell.update(cx, |s, cx| {
                                        if let Some((tab, params, to)) = s.reattach_target(cx) {
                                            s.confirm_reanchor(id, reference, tab, params, to);
                                            cx.notify();
                                        }
                                    });
                                }
                            });
                            cx.notify();
                        }))
                }
                Act::Delete => b.on_click(cx.listener(move |v, _, window, cx| {
                    v.menu.close(window, cx);
                    v.delete_card(&id2, cx);
                    cx.notify();
                })),
            };
            m = m.child(b);
            i += 1;
        }
        let m = self.menu_keys(m, cx);
        let side = sub.map(|s| self.card_submenu(card, &s, look, cx));
        let menus = div()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(look.pt(space::XXS)))
            .child(m)
            .children(side);
        self.menu_popup(("card-menus", 0), menus, look, cx)
    }

    /// Open a card menu's submenu beside it, the keyboard on its first item.
    fn open_sub(&mut self, sub: NotesMenu, window: &mut Window, cx: &mut Context<Self>) {
        let id = match &sub {
            NotesMenu::MoveTo(id) | NotesMenu::Style(id) => id.clone(),
            _ => return,
        };
        let opener = self.focus_of(format!("card-menu-{id}"), cx);
        self.menu.close(window, cx);
        self.menu.toggle(sub, opener, window, cx);
        cx.notify();
    }

    /// Move to Notebook (the other Notebooks) or Highlight style (the active palette's).
    fn card_submenu(
        &mut self,
        card: &Card,
        sub: &NotesMenu,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let a = &card.annotation;
        let id = a.id.clone();
        let ch = look.chrome;
        match sub {
            NotesMenu::MoveTo(_) => {
                let others: Vec<Notebook> = self
                    .notebooks
                    .iter()
                    .filter(|n| n.id != a.notebook_id)
                    .cloned()
                    .collect();
                self.menu.set_len(others.len());
                let mut m = components::menu(MOVE_TO_NOTEBOOK, look);
                for (i, nb) in others.iter().enumerate() {
                    let (aid, nid) = (id.clone(), nb.id.clone());
                    m = m.child(
                        components::menu_item(
                            ElementId::Name(format!("card-move-{id}-{i}").into()),
                            nb.name.clone(),
                            None,
                            look,
                        )
                        .track_focus(&self.menu.item(i, cx))
                        .on_click(cx.listener(move |v, _, window, cx| {
                            v.menu.close(window, cx);
                            v.run(cx, "annotation.move", json!({ "id": aid, "notebook": nid }));
                            cx.notify();
                        })),
                    );
                }
                if self.notebooks.len() < 2 {
                    m = m.child(
                        div()
                            .px(px(look.pt(space::M)))
                            .text_color(rgba(ch.muted))
                            .child("No other Notebook")
                            .test_text("No other Notebook"),
                    );
                }
                self.menu_keys(m, cx)
            }
            _ => {
                let Content::Highlight { style } = &a.content else {
                    return div().id("no-sub");
                };
                let book = &self.styles;
                let styles: Vec<(String, String, obs_engine::StyleAppearance)> = book
                    .active_styles()
                    .iter()
                    .map(|st| (st.id.clone(), book.label(&st.id), st.appearance))
                    .collect();
                self.menu.set_len(styles.len());
                let mut m = components::menu(HIGHLIGHT_STYLE, look);
                for (i, (sid, label, appearance)) in styles.into_iter().enumerate() {
                    let current = sid == *style;
                    let aid = id.clone();
                    m = m.child(
                        crate::annotate::style_menu_item(
                            ElementId::Name(format!("card-style-{id}-{i}").into()),
                            &label,
                            &appearance,
                            "",
                            look,
                        )
                        .track_focus(&self.menu.item(i, cx))
                        .disabled(current)
                        .when(current, |b| b.opacity(0.4))
                        .on_click(cx.listener(move |v, _, window, cx| {
                            v.menu.close(window, cx);
                            v.run(cx, "annotation.style", json!({ "id": aid, "style": sid }));
                            cx.notify();
                        })),
                    );
                }
                self.menu_keys(m, cx)
            }
        }
    }

    /// Ask what happens to a deleted Notebook's Annotations (#17 rule 19), in the middle of
    /// the window showing the Tab; it keeps the keyboard until it is answered.
    fn delete_dialog(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let d = self.deleting.clone()?;
        let shell = self.shell.upgrade()?;
        let (default, undo) = {
            let s = shell.read(cx);
            (
                self.notebooks
                    .iter()
                    .find(|n| n.is_default)
                    .map_or_else(String::new, |n| n.name.clone()),
                crate::highlight_styles::undo_hint(s.session(), "brings it all back"),
            )
        };
        let focus = self.delete_focus.clone();
        if !focus.contains_focused(window, cx) {
            window.focus(&focus, cx);
        }
        let what = match d.count {
            0 => "It is empty.".to_string(),
            1 => "It holds 1 Annotation.".to_string(),
            n => format!("It holds {n} Annotations."),
        };
        let question = format!("Delete the Notebook “{}”? {what}", d.name);
        let mut dialog = components::dialog("Delete Notebook", look)
            .track_focus(&focus)
            .occlude()
            .max_w(px(look.pt(size::POPOVER) + 2.0 * look.pt(space::XXL)))
            .on_key_down(cx.listener(|v, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    v.close_delete_dialog(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(div().child(question.clone()).test_text(question));
        if d.count > 0 {
            let to = format!("Move them to “{default}”");
            dialog = dialog
                .child(components::radio("delete-move", !d.delete, to, look, {
                    let v = cx.weak_entity();
                    move |_, _, _, cx| {
                        let _ = v.update(cx, |v, cx| {
                            if let Some(d) = v.deleting.as_mut() {
                                d.delete = false;
                            }
                            cx.notify();
                        });
                    }
                }))
                .child(components::radio(
                    "delete-them",
                    d.delete,
                    "Delete them",
                    look,
                    {
                        let v = cx.weak_entity();
                        move |_, _, _, cx| {
                            let _ = v.update(cx, |v, cx| {
                                if let Some(d) = v.deleting.as_mut() {
                                    d.delete = true;
                                }
                                cx.notify();
                            });
                        }
                    },
                ));
        }
        dialog = dialog.child(muted_line(format!("{undo}."), look)).child(
            div()
                .flex()
                .flex_row()
                .gap(px(look.pt(space::S)))
                .child(
                    components::button("delete-notebook", "Delete", look)
                        .on_click(cx.listener(|v, _, window, cx| v.delete_notebook(window, cx))),
                )
                .child(
                    components::button("delete-notebook-cancel", "Cancel", look).on_click(
                        cx.listener(|v, _, window, cx| v.close_delete_dialog(window, cx)),
                    ),
                ),
        );
        let dialog = dialog
            .test_support()
            .focus_trap("delete-notebook-trap", &focus);
        Some(
            deferred(
                div()
                    .id("delete-notebook-modal")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(dialog),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    /// After a restore (the Shell's `drafts_forgotten` moved on): forget the Notebook being
    /// renamed, the new Notebook's name and the Delete Notebook dialog, all of them about the
    /// data before (egui's `forget_notes_drafts`). The keyboard, if in one of them, goes to the
    /// column's All.
    fn forget_notebook_drafts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field_focused = |f: &Option<WindowField>, window: &Window, cx: &App| {
            f.as_ref()
                .is_some_and(|(_, f)| f.read(cx).focus_handle(cx).is_focused(window))
        };
        let had_keys = self
            .renaming
            .as_ref()
            .is_some_and(|(_, f)| field_focused(f, window, cx))
            || self
                .creating
                .as_ref()
                .is_some_and(|f| field_focused(f, window, cx))
            || (self.deleting.is_some() && self.delete_focus.contains_focused(window, cx));
        self.renaming = None;
        self.creating = None;
        self.deleting = None;
        if had_keys {
            let all = self.focus_of("notes-all".into(), cx);
            window.focus(&all, cx);
        }
    }

    /// The Delete Notebook dialog closes: the keyboard goes back to the Notebook's row (or the
    /// column's All, once the Notebook is gone).
    fn close_delete_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.deleting.take() {
            let row = self.focus_of(format!("notebook-{}", d.id), cx);
            window.focus(&row, cx);
        }
        cx.notify();
    }

    fn delete_notebook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.deleting.take() else {
            return;
        };
        let all = self.focus_of("notes-all".into(), cx);
        window.focus(&all, cx);
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            let Some(shell) = shell.upgrade() else {
                return;
            };
            shell.update(cx, |s, cx| {
                let annotations = if d.delete { "delete" } else { "move" };
                s.run_toasting(
                    "notebook.delete",
                    &json!({ "id": d.id, "annotations": annotations }),
                    cx,
                );
                let undo = crate::highlight_styles::undo_hint(s.session(), "brings it back");
                s.show_toast(format!("Deleted the Notebook “{}”. {undo}.", d.name), cx);
            });
        });
        cx.notify();
    }
}

/// A faint bar where text waits for a layout worker.
fn faint_bar(
    width: f32,
    settings: &obs_layout::TextSettings,
    factor: f32,
    palette: &TonePalette,
) -> Div {
    let h = settings.size * settings.line_spacing * factor;
    div().w(px(width)).h(px(h)).child(
        div()
            .mt(px(h * 0.3))
            .h(px(h * 0.35))
            .w(px(width.min(settings.size * 8.0)))
            .bg(role_color(palette, ColorRole::Ink).opacity(0.06)),
    )
}

impl Render for NotesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        let ch = look.chrome;
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        if shell.read(cx).session().user.is_none() {
            let t = "Notes are kept in the User database, which is not open";
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgba(ch.muted))
                .child(t)
                .test_text(t)
                .into_any_element();
        }
        // The card being edited ended, or moved to a margin: its editor goes.
        let editing = (shell.read(cx).notes.editing.as_ref())
            .filter(|e| e.place == EditPlace::NotesTool)
            .map(|e| e.id.clone());
        if self
            .editor
            .as_ref()
            .is_some_and(|e| Some(&e.id) != editing.as_ref())
        {
            self.editor = None;
        }
        let forgotten = shell.read(cx).notes.drafts_forgotten;
        if self.drafts_forgotten != forgotten {
            self.drafts_forgotten = forgotten;
            self.forget_notebook_drafts(window, cx);
        }
        self.refresh(cx);
        self.reveal_card(cx);
        self.drawn.clear();
        self.drawn_lines.clear();
        self.pending = false;
        // Layouts a worker finished for lines no longer drawn are taken in too, so nothing
        // waits on them (an empty list asks the cache for nothing).
        self.snippets.drain();
        let width = self.width.get();
        let tab_w = if width > 0.0 {
            width
        } else {
            look.pt(size::SIDE_LIST) * 3.0
        };
        let column_w = look.pt(size::SIDE_LIST).min(tab_w * share::SIDE_PANE);
        let column = self.column(&look, window, cx);
        let cards = self.card_list(&look, cx);
        if self.has_pending() {
            window.request_animation_frame();
        }
        let dialog = self.delete_dialog(&look, window, cx);
        div()
            .id(("notes", self.tab.0))
            .relative()
            .size_full()
            // Shift+F10 opens the menu of the Notebook or card with the keyboard, as a right
            // click does (before the row's button sees the key).
            .capture_key_down(cx.listener(|v, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if k.key == "f10" && k.modifiers.shift && v.menu_from_keyboard(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_row()
            .bg(rgba(ch.surface))
            .text_color(rgba(ch.ink))
            .child(
                div()
                    .flex_none()
                    .w(px(column_w))
                    .h_full()
                    .px(px(look.pt(space::M)))
                    .py(px(look.pt(space::S)))
                    .bg(rgba(ch.surface))
                    .border_r(px(stroke::HAIR))
                    .border_color(rgba(ch.rule))
                    .child(column),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .px(px(look.pt(space::L)))
                    .py(px(look.pt(space::S)))
                    .child(cards),
            )
            .children(dialog)
            .into_any_element()
    }
}

impl Shell {
    /// Each frame of a window (`in_window`; none: the main one), after its panes have said
    /// what the pointer is on: the preview of a Note card's or a User guide page's Bible
    /// reference under the pointer (it replaces the panes' none), and the selections saved
    /// Notes were on cleared.
    pub(crate) fn notes_frame(
        &mut self,
        in_window: Option<obs_engine::WindowId>,
        cx: &mut Context<Self>,
    ) {
        self.clear_saved_selections(cx);
        let Some(NoteLinkHover {
            observed: HoveredLink { owner, at },
            targets,
        }) = self.notes.link.clone()
        else {
            return;
        };
        let NoteLinkOwner {
            tab, key, window, ..
        } = owner;
        if self.window_showing(tab) != in_window {
            return;
        }
        let current_window = match in_window {
            Some(id) => self.floating_window(id),
            None => self.main_window,
        };
        if current_window != Some(window) {
            self.clear_note_link(tab, key);
            return;
        }
        let is_margin = self.pane(tab).is_some();
        if self.session.workspace.tab(tab).is_none()
            || (is_margin
                && self.session.workspace.tab(tab).is_some_and(|t| {
                    t.note_display != obs_engine::NoteDisplay::Margin
                        || self
                            .dock_shown_tabs(cx)
                            .is_some_and(|shown| !shown.contains(&tab))
                }))
        {
            self.clear_note_link(tab, key);
            return;
        }
        let span = crate::references::note_link_span(key);
        match self.reference_preview.as_mut() {
            Some(p) if p.tab == tab && p.span == span => p.at = at,
            _ => {
                self.reference_preview = Some(crate::references::ReferencePreview::of_targets(
                    tab, span, at, &targets,
                ));
            }
        }
    }

    /// The Notes surfaces over window `in_window` (none: the main one): the popup Note
    /// editor and the Move Note box of its Tabs; in the main window, Copy verses.
    pub(crate) fn note_overlays(
        &mut self,
        in_window: Option<obs_engine::WindowId>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if in_window.is_none() {
            out.extend(crate::copy_verses::overlay(self));
        }
        out.extend(self.popup_note_overlay(in_window, look, window, cx));
        out.extend(self.reanchor_prompt(in_window, look, window, cx));
        out
    }
}

/// Whether command `id` replaces the User database (a restore or its undo, #217): the Notes
/// being written are saved first (the egui `backups_tab::replaces_user_data`).
pub fn replaces_user_data(id: &str) -> bool {
    matches!(id, "data.restore" | "data.undo_restore")
}

impl Shell {
    /// A `command_box.run` that runs a restore or its undo (#226): its params with the
    /// command pinned, so the one found before the Notes were saved is the one run (saving
    /// them makes an Undo, which the suggestions found again would put first). `None` for
    /// any other.
    pub(crate) fn command_box_replacing_user_data(&mut self, params: &Value) -> Option<Value> {
        if let Some(command) = params["command"].as_str() {
            return replaces_user_data(command).then(|| params.clone());
        }
        let text = params["text"].as_str().unwrap_or_default();
        let choice = (params["choice"].as_u64())
            .and_then(|c| usize::try_from(c).ok())
            .unwrap_or(0);
        let (kept, action) = self.session.command_box_choice(text, choice)?;
        match action {
            obs_engine::CommandBoxAction::Command(command) if replaces_user_data(command) => {
                Some(json!({
                    "text": kept,
                    "command": command,
                    "new_tab": params["new_tab"].as_bool().unwrap_or(false),
                }))
            }
            _ => None,
        }
    }

    /// A message for the user from where no context is at hand: shown at the next tick.
    pub(crate) fn notes_toast(&mut self, m: String) {
        self.notes.toasts.push(m);
    }
}

impl Shell {
    /// The main window is asked to close (or Quit, or Restart now): the Note being written and
    /// the card being edited are saved first. False when one cannot be saved: it stays, shown
    /// with why, until it is saved or discarded.
    pub(crate) fn may_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.settle_note_editors() {
            return true;
        }
        self.flush_note_toasts(cx);
        self.notify_notes(cx);
        false
    }
}

impl Shell {
    /// The card being edited is in a Tab this window no longer shows (another Tab covers it):
    /// its editor is not drawn, so it gives the keyboard back to the window (as egui drops the
    /// focus of a field it does not draw), never holding it where Tab cannot move it.
    pub(crate) fn release_hidden_card_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.release_hidden_margin_editors(window, cx);
        if self.notes.editing.is_none() {
            return;
        }
        // Not drawn by any dock now (covered, or moving between windows).
        let drawn = self
            .notes_tab()
            .is_some_and(|tab| self.dock_shown_tabs(cx).is_none_or(|s| s.contains(&tab)));
        if drawn {
            return;
        }
        let Some(editor) = self.notes_view().and_then(|v| v.read(cx).editor().cloned()) else {
            return;
        };
        if editor.read(cx).has_keyboard(window, cx) {
            window.blur(cx);
        }
    }
}
