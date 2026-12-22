//! Guide Tabs' page (#53, #390): the Guide's Key (a Word Study's header), then its sections in
//! the Guide arrangement's order, as the egui Shell's `guide_page` (`shell/guide_tab.rs`).
//! Sections come from the engine as pure data computed on the job queue
//! ([`obs_engine::Session::guide_section`]); one still computing shows its loading state (#223)
//! and the frame goes on; one that failed shows its error state, with Retry and Details.
//!
//! Section headers collapse on click (or Enter) and reorder by dragging; their × hides them;
//! the arrangement is the engine's, per kind of Guide, so every Word Study shows the same one.
//! The Tab's ⋯ menu shows or hides each section and resets the arrangement.
//!
//! Resource text (a Lemma, a Lexicon entry, an Occurrences preview) is laid out by our
//! pipeline on the layout workers (`obs_reading::SnippetCache`) at the page's width, measured
//! in the frame before, and painted with `paint_glyph` ([`crate::reading::SnippetElement`]): a
//! faint bar shows where it goes until a worker has laid it out (ADR 0004).
//!
//! The Word Study's sections are drawn by [`crate::word_study`] (#390); the Passage Guide's and
//! the Exegetical Guide's by [`crate::passage_guide`] and [`crate::exegetical_guide`], the Topic
//! Guide's by [`crate::topic_guide`] (#391), the Factbook's by [`crate::factbook`] (#392).
//! A filterable section (Commentaries, #153) has its Collection chooser over its rows once the
//! user has Collections.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, ElementId, FocusHandle, Pixels, Point,
    Render, Role, ScrollHandle, SharedString, Size, Stateful, WeakFocusHandle, Window, canvas, div,
    point, px,
};
use obs_engine::{
    ArticleLink, CommentaryRow, Guide, GuideSection, MissingResource, SectionData, SectionStatus,
    TabId, TabKind, Tool,
};
use obs_layout::{ColorRole, LaidBlock, TextSettings, UnitPos};
use obs_model::Key;
use obs_reading::TonePalette;
use obs_scripture::{Passage, StrongsNumber, Verse};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, FocusKeeper, LightButton, WithTip as _};
use crate::icons::Icon;
use crate::reading::{SnippetElement, palette_for};
use crate::theme::Look;
use crate::tokens::{Chrome, inset, radius, rgba, scale, size, space, stroke, text, with_alpha};
use crate::workspace::{RETRY, command_held};

/// The line "Every section is hidden." of a Guide whose sections are all hidden.
pub const ALL_HIDDEN: &str = "Every section is hidden.";
/// A filterable section's choice of no Collection (#153).
pub const EVERY_RESOURCE: &str = "Every Resource";
/// The button that takes a section's Collection filter off.
pub const SHOW_EVERY_RESOURCE: &str = "Show every Resource";
/// The ⋯ menu's item that puts a Guide's sections back as at first.
pub const RESET_ARRANGEMENT: &str = "Reset arrangement";
/// Its tooltip (the egui `guide_menu`'s).
pub const RESET_ARRANGEMENT_TIP: &str =
    "The default order, every section shown and expanded or collapsed as at first";
/// The caption over a Guide Tab's ⋯ menu's sections (the egui `guide_menu`'s).
pub const SECTIONS: &str = "Sections";

/// The room kept around a control scrolled into view ([`PageScroll::follow`]), in points.
const FOCUS_ROOM: f32 = space::M;

/// Where each visible section of a Guide's page was laid out in the last frame.
pub(crate) type SectionPlaces = Rc<RefCell<Vec<(GuideSection, Bounds<Pixels>)>>>;

/// What a Word Info, Guide or Home Tab's page keeps between frames (the egui Shell's per-Tab
/// `lexicon_open`, `occurrence_form`, `renderings_all` and `guide_drag`).
#[derive(Default)]
pub struct TabPage {
    /// The page's content width, measured in the last frame's prepaint: the width its Resource
    /// text is laid out at.
    pub(crate) width: Rc<Cell<f32>>,
    /// Where each visible section was laid out in the last frame, for a dragged header's drop.
    pub(crate) sections: SectionPlaces,
    #[cfg(feature = "bench")]
    pub(crate) scale_paint: Rc<RefCell<Option<crate::windowed_bench::GuidePaint>>>,
    /// The section whose header is being dragged.
    pub(crate) dragging: Rc<Cell<Option<GuideSection>>>,
    /// The Strong's number the entries' and filters' state below is for: another number
    /// starts them again.
    pub(crate) lexicon_entries_for: Option<StrongsNumber>,
    /// Lexicon entries expanded (true) or collapsed by the user, by `LexiconEntry::id`.
    pub(crate) lexicon_open: HashMap<String, bool>,
    /// The form Occurrences is filtered to.
    pub(crate) occurrence_form: Option<String>,
    /// Translated as shows every rendering.
    pub(crate) renderings_all: bool,
    /// The error states whose Details are shown, by their message.
    pub(crate) details: BTreeSet<String>,
    /// The page's scrolled content: the Guide's sections, or Word Info's page.
    pub(crate) scroll: PageScroll,
    /// The English-word chooser's list, or the Topic Guide's.
    pub(crate) chooser: PageScroll,
    /// The Passage or topic the state below is for (the egui `reference_at`,
    /// `topic_previews_for`): another starts it again.
    pub(crate) key_for: Option<Key>,
    /// The sections showing every row (Show all; the egui `guide_expanded`).
    pub(crate) expanded: BTreeSet<GuideSection>,
    /// The Cross-reference groups showing every target, by source Verse (the egui
    /// `expanded_references`).
    pub(crate) expanded_references: BTreeSet<Verse>,
    /// The Cross-references Tool's list's place by Passage.
    pub(crate) passage_scroll: PassageScroll,
    /// The Topic Guide's subtopics whose Passages show inline (the egui `topic_previews`).
    pub(crate) topic_previews: BTreeSet<crate::topic_guide::SubtopicId>,
    /// Where the Topic Guide's subtopic rows were laid out (the egui `topic_rows`).
    pub(crate) topic_rows: RowPlaces<crate::topic_guide::SubtopicId>,
    /// The control the pointer is on whose hover popup shows (a Commentary row, a Passage
    /// link), and where the pointer came onto it.
    pub(crate) hover: Option<(SharedString, Point<Pixels>)>,
    /// The filterable section whose Collection chooser is open (#153).
    pub(crate) collection_menu: Option<GuideSection>,
    /// The open chooser's items' focus handles.
    pub(crate) collection_items: Vec<FocusHandle>,
    /// A press went down on the open chooser's button: the press outside the list toggles it
    /// shut with the button's click, not shut and open again.
    pub(crate) collection_pressed: bool,
    /// Where each Verse's word rows of the Exegetical Guide's Word by word began in the last
    /// frame (in the page's content, 0 at its top; NaN before it is drawn): only the rows near
    /// the viewport are drawn (#183).
    pub(crate) word_rows: Rc<RefCell<Vec<f32>>>,
    /// Where each one-line Passage preview was drawn in the last frame (window coordinates),
    /// by its id: only those near the viewport are read (the egui `preview_body`'s).
    pub(crate) preview_tops: Rc<RefCell<HashMap<SharedString, f32>>>,
    /// Home's Verse of the day card's content width, measured in the last frame's prepaint:
    /// the width its preview is laid out at.
    pub(crate) verse_of_the_day_width: Rc<Cell<f32>>,
    /// The Factbook's Map (#150, #392): what it drew, the marker the pointer is on.
    pub(crate) map: crate::map::SharedMap,
}

/// A list's scroll place by the Passage it shows: egui salts the list's scroll area with the
/// Passage (the Cross-references Tool's `("cross-references", tab, passage)`, the Atlas's
/// `("atlas-places", tab, passage)`), so each Passage keeps its place for the session. Leaving
/// a Passage keeps where its list was; back there, it is there again; another starts at its
/// top. Kept with the Tab's state, so a Workspace rebuilt forgets it.
#[derive(Default)]
pub(crate) struct PassageScroll {
    offsets: HashMap<Passage, Point<Pixels>>,
    /// The place being given back, while the list is still shorter than it (its rows'
    /// previews still being read and laid out), and whether it has been laid out since.
    restoring: Option<(Point<Pixels>, bool)>,
}

impl PassageScroll {
    /// The list of `handle` shows `shown` now, `left` before.
    pub(crate) fn shows(&mut self, left: Option<Passage>, shown: Passage, handle: &ScrollHandle) {
        if let Some(left) = left {
            let at = (self.restoring.take()).map_or_else(|| handle.offset(), |(at, _)| at);
            self.offsets.insert(left, at);
        }
        let at = self.offsets.get(&shown).copied();
        self.restoring = at.filter(|at| at.y < px(0.0)).map(|at| (at, false));
        handle.set_offset(at.unwrap_or(point(px(0.0), px(0.0))));
    }

    /// Each frame the list is drawn: give it back its place ([`Self::shows`]) once the last
    /// frame's rows reach it; until then it stays at their end, unless scrolled from there.
    /// The first frame only asks for it: the scroll's size is still the last Passage's.
    pub(crate) fn restore(&mut self, handle: &ScrollHandle) {
        let Some((at, laid)) = self.restoring else {
            return;
        };
        let (offset, max) = (handle.offset().y, handle.max_offset().y);
        if !laid {
            handle.set_offset(at);
            self.restoring = Some((at, true));
        } else if max >= -at.y {
            // The last frame's rows reached the place, so that frame laid the list out there;
            // the offset now is that or the user's scroll since, which stays.
            self.restoring = None;
        } else if offset > -max + px(0.5) {
            self.restoring = None;
        } else {
            handle.set_offset(at);
        }
    }
}

impl TabPage {
    /// Start the per-Key state again when the page shows another Key.
    pub(crate) fn show_key(&mut self, key: &Key) {
        if self.key_for.as_ref() != Some(key) {
            self.key_for = Some(key.clone());
            self.expanded.clear();
            self.expanded_references.clear();
            self.topic_previews.clear();
            self.topic_rows.clear();
            self.hover = None;
            self.collection_menu = None;
            self.word_rows.borrow_mut().clear();
            self.preview_tops.borrow_mut().clear();
        }
    }

    /// [`Self::show_key`] for the Factbook: Show all stays from one person or place to the
    /// next, as egui's Factbook never clears `guide_expanded` (only the Passage-keyed Guides
    /// and the Topic Guide do); the other per-Key state starts again.
    pub(crate) fn show_entity(&mut self, key: &Key) {
        let expanded = std::mem::take(&mut self.expanded);
        self.show_key(key);
        self.expanded = expanded;
    }
}

/// What a row's height was measured with: the page's width, the interface font and size (a
/// row of chrome text wraps by them) and the focus ring's width (a link's box is that much
/// more each side: heavier in High contrast).
#[derive(Clone, PartialEq)]
struct RowMeasure {
    width: f32,
    zoom: f32,
    family: String,
    weight: f32,
    focus_width: f32,
}

/// Where each row of a long list on a Guide's page was laid out, in the page's content
/// (0 at its top, so a scroll does not move it), and how tall it was: a row out of view keeps
/// that height without being built (#183, #499; the egui Topic Guide's `topic_rows`, which
/// leaves a row out of view as the space it took when last drawn at this width). A row not
/// measured yet is built.
pub(crate) struct RowPlaces<K> {
    rows: Rc<RefCell<HashMap<K, (f32, f32)>>>,
    /// What the rows were measured with: another width, interface font or size, or focus ring
    /// measures them again (egui's `forget_topic_row_heights`).
    measure: Option<RowMeasure>,
    /// The viewport's size and the scroll offset this frame chose its rows by: GPUI clamps the
    /// offset into shorter content while laying it out, and a viewport can change its height
    /// alone, either of which can bring rows chosen as out of view into it.
    chosen: Rc<Cell<(Size<Pixels>, Pixels)>>,
}

impl<K> Default for RowPlaces<K> {
    fn default() -> Self {
        Self {
            rows: Rc::default(),
            measure: None,
            chosen: Rc::default(),
        }
    }
}

impl<K> Clone for RowPlaces<K> {
    fn clone(&self) -> Self {
        Self {
            rows: Rc::clone(&self.rows),
            measure: self.measure.clone(),
            chosen: Rc::clone(&self.chosen),
        }
    }
}

impl<K: std::hash::Hash + Eq + Clone + 'static> RowPlaces<K> {
    /// Start a frame of the list in `scroll`'s content at `width` in `look`; rows measured
    /// otherwise are forgotten.
    pub(crate) fn begin(&mut self, scroll: &ScrollHandle, width: f32, look: &Look) {
        let measure = RowMeasure {
            width,
            zoom: look.zoom,
            family: look.interface_family.clone(),
            weight: look.interface_weight.0,
            focus_width: look.focus_width(),
        };
        if self.measure.as_ref() != Some(&measure) {
            self.rows.borrow_mut().clear();
            self.measure = Some(measure);
        }
        self.chosen.set((scroll.bounds().size, laid_offset(scroll)));
    }

    /// Forget every row (the list shows another Key).
    pub(crate) fn clear(&mut self) {
        self.rows.borrow_mut().clear();
    }

    /// The height row `key` keeps when it is out of `scroll`'s viewport (and `margin` more
    /// either side), or `None` when it is to be built: near the viewport, or not measured.
    pub(crate) fn skipped(&self, key: &K, scroll: &ScrollHandle, margin: f32) -> Option<f32> {
        let (top, height) = *self.rows.borrow().get(key)?;
        let view = scroll.bounds();
        let y = view.top().as_f32() + laid_offset(scroll).as_f32() + top;
        let near =
            y + height >= view.top().as_f32() - margin && y <= view.bottom().as_f32() + margin;
        (!near).then_some(height)
    }

    /// An empty canvas the size of its parent, row `key` of `scroll`'s content: notes where it
    /// is laid out and how tall it is, a frame more when that changed, or when the viewport's
    /// size or the offset differ from those the rows were chosen by (the rows to build were
    /// decided by the old ones).
    pub(crate) fn record(&self, key: K, scroll: &ScrollHandle) -> impl IntoElement + use<K> {
        let rows = Rc::clone(&self.rows);
        let chosen = Rc::clone(&self.chosen);
        let scroll = scroll.clone();
        canvas(
            move |b, window, _| {
                let view = scroll.bounds();
                let offset = scroll.offset().y;
                let top = b.top().as_f32() - view.top().as_f32() - offset.as_f32();
                let height = b.size.height.as_f32();
                let mut rows = rows.borrow_mut();
                let was = rows.insert(key, (top, height));
                let (size, by) = chosen.get();
                if was.is_none_or(|(t, h)| (t - top).abs() > 0.5 || (h - height).abs() > 0.5) {
                    window.request_animation_frame();
                } else if view.size != size || (offset - by).abs().as_f32() > 0.5 {
                    #[cfg(feature = "test-support")]
                    observed::note_rechoose();
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// `scroll`'s offset as its next layout will have it: within the content as the last layout
/// measured it (a wheel past either end moves the offset there, and GPUI clamps it back only
/// while laying out). Rows chosen by it need no frame more at the ends.
pub(crate) fn laid_offset(scroll: &ScrollHandle) -> Pixels {
    let max = scroll.max_offset().y;
    scroll.offset().y.clamp(-max, px(0.0))
}

/// How far beyond a page's viewport the rows of its long lists are still built
/// ([`RowPlaces`]): a row's worth (`size::ROW_TRIPLE`), so Tab usually finds the next row's
/// control built just out of view. The next row further down than that (past a row's open
/// previews) is not built, and Tab goes past it, as in egui, which builds no row out of view.
pub(crate) fn row_margin(look: &Look) -> f32 {
    look.pt(size::ROW_TRIPLE)
}

/// A focused control's element id and where it was drawn.
type FocusedControl = (SharedString, Bounds<Pixels>);

/// A control in a page's scrolled content, whose focus handle the page keeps
/// ([`PageScroll::keep`]).
pub(crate) trait PageControl: Styled + ParentElement + Sized {
    fn take_focus(self, focus: &FocusHandle) -> Self;
}

impl PageControl for Button {
    fn take_focus(self, focus: &FocusHandle) -> Self {
        self.track_focus(focus)
    }
}

impl PageControl for LightButton {
    fn take_focus(self, focus: &FocusHandle) -> Self {
        self.track_focus(focus)
    }
}

/// A page's scrolled content, which the keyboard scrolls and which keeps the focused control
/// in view (#390 review B2; the egui Shell's `scroll_focus_into_view`, #182). GPUI's div scrolls
/// only by wheel and never brings a focused child into view, so each control in the content
/// takes its focus handle from here ([`Self::keep`]) and notes where it is drawn while
/// focused; after the content is laid out ([`Self::follow`]), a control newly focused outside
/// the viewport is scrolled into it.
#[derive(Clone, Default)]
pub(crate) struct PageScroll {
    pub(crate) handle: ScrollHandle,
    /// The content's own focus: a click on the content takes the keyboard there, so the page
    /// keys reach it, and it tells the content's controls from those above it.
    content: Rc<RefCell<Option<FocusHandle>>>,
    /// The focus handles of the content's controls drawn this frame and the last.
    controls: FocusKeeper,
    /// The focused control and where it was drawn this frame (window coordinates).
    focused: Rc<RefCell<Option<FocusedControl>>>,
    /// The focused control last brought into view: it is not brought back after a scroll.
    shown: Rc<RefCell<Option<SharedString>>>,
    /// What had the keyboard as the frame began: only that control notes where it is drawn
    /// ([`Self::keep`]), not every control on the page (#499). Weak: a hidden Tab's page
    /// begins no frame, and would keep another view's control alive (#502).
    keyboard: Rc<RefCell<Option<WeakFocusHandle>>>,
    /// The page's scroll bar ([`Self::bar`]).
    bar: Rc<RefCell<crate::scroll_bar::BarState>>,
}

impl PageScroll {
    /// Start a frame: the controls not drawn in it let their focus handles go.
    pub(crate) fn begin(&self, window: &Window, cx: &App) {
        self.controls.begin();
        self.focused.borrow_mut().take();
        *self.keyboard.borrow_mut() = window.focused(cx).map(|f| f.downgrade());
    }

    /// The focus handle of control `id`, drawn this frame or the last.
    pub(crate) fn focus_of(&self, id: &str) -> Option<FocusHandle> {
        self.controls.get(id)
    }

    /// The content's focus handle, made on first use.
    pub(crate) fn content(&self, cx: &mut App) -> FocusHandle {
        self.content
            .borrow_mut()
            .get_or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// `button`, the content's control `id`, with its focus handle kept here and, while it has
    /// the keyboard, a note of where it is drawn.
    pub(crate) fn keep<B: PageControl>(
        &self,
        id: impl Into<SharedString>,
        button: B,
        cx: &mut App,
    ) -> B {
        let id: SharedString = id.into();
        let focus = self.handle_for(&id, cx);
        let button = button.take_focus(&focus).relative();
        if self.keyboard.borrow().as_ref().is_some_and(|k| *k == focus) {
            button.child(self.note(id, focus))
        } else {
            button
        }
    }

    /// A [`link`] in the content, control `id`, [kept](Self::keep): drawn as gpui-base's Button
    /// draws it, without its weight ([`LightButton`]), as a page can have hundreds (#499).
    pub(crate) fn link(
        &self,
        id: impl Into<SharedString>,
        t: impl Into<SharedString>,
        look: &Look,
        cx: &mut App,
    ) -> LightButton {
        let id: SharedString = id.into();
        let t: SharedString = t.into();
        let button = LightButton::new(id.clone())
            .role(Role::Link)
            .accessibility_label(t.clone());
        self.keep(id, link_look(button, t, look), cx)
    }

    /// The focus handle of the content's control `id`, kept here (made on first use).
    pub(crate) fn handle_for(&self, id: &SharedString, cx: &mut App) -> FocusHandle {
        self.controls.handle_for(id, cx)
    }

    /// A canvas the size of its parent noting where control `id` is drawn while `focus` has
    /// the keyboard, for [`Self::follow`] ([`Self::keep`]'s, for a control not a Button).
    pub(crate) fn note(&self, id: SharedString, focus: FocusHandle) -> impl IntoElement {
        let at = Rc::clone(&self.focused);
        canvas(
            move |bounds, window, _| {
                if focus.is_focused(window) {
                    *at.borrow_mut() = Some((id.clone(), bounds));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The last child of the scrolled content: once the content is laid out, a control newly
    /// focused in it but outside the viewport is scrolled in, the least distance.
    pub(crate) fn follow(&self) -> impl IntoElement {
        let this = self.clone();
        canvas(
            move |_, window, cx| {
                let focused = this.focused.borrow_mut().take();
                let inside = this
                    .content
                    .borrow()
                    .as_ref()
                    .is_some_and(|c| c.contains_focused(window, cx));
                let Some((id, b)) = focused.filter(|_| inside) else {
                    this.shown.borrow_mut().take();
                    return;
                };
                if this.shown.borrow().as_ref() == Some(&id) {
                    return;
                }
                *this.shown.borrow_mut() = Some(id);
                // The control's border and focus ring lie outside the place noted, and a
                // little room around it shows what is next.
                let b = b.dilate(px(FOCUS_ROOM));
                let view = this.handle.bounds();
                let dy = if b.top() < view.top() || b.size.height > view.size.height {
                    view.top() - b.top()
                } else if b.bottom() > view.bottom() {
                    view.bottom() - b.bottom()
                } else {
                    return;
                };
                if this.scroll_to(this.handle.offset().y + dy) {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_0()
    }

    /// The page's scroll bar, as egui's `ScrollArea` draws it (#504): a child of the scrolled
    /// content after the rest, so it is drawn and takes the pointer over it.
    pub(crate) fn bar(
        &self,
        id: impl Into<ElementId>,
        look: &Look,
    ) -> crate::scroll_bar::ScrollBar {
        crate::scroll_bar::ScrollBar::new(id, &self.handle, &self.bar, look)
    }

    /// A page key (as the reading pane's, docs/dev/ui-gpui.md): Page Down and Page Up move 0.9
    /// of the viewport, the arrows `step` points, Home and End to the top and the bottom. With
    /// Ctrl, Alt or Cmd held, or in a text field, a key is not the page's.
    pub(crate) fn key(&self, e: &gpui_kit::KeyDownEvent, step: f32, window: &Window) -> bool {
        let m = &e.keystroke.modifiers;
        if m.control || m.alt || m.platform || crate::keyboard::typing(window) {
            return false;
        }
        let y = self.handle.offset().y;
        let page = self.handle.bounds().size.height * crate::reading::PAGE_SHARE;
        let to = match e.keystroke.key.as_str() {
            "pagedown" => y - page,
            "pageup" => y + page,
            "down" => y - px(step),
            "up" => y + px(step),
            "home" => px(0.0),
            "end" => -self.handle.max_offset().y,
            _ => return false,
        };
        self.scroll_to(to);
        true
    }

    /// Scroll to offset `y` (0 at the top, more negative further down), within the content;
    /// whether it moved.
    fn scroll_to(&self, y: Pixels) -> bool {
        let offset = self.handle.offset();
        let y = y.clamp(-self.handle.max_offset().y, px(0.0));
        if y == offset.y {
            return false;
        }
        self.handle.set_offset(gpui_kit::point(offset.x, y));
        true
    }
}

impl Shell {
    /// A div for a page's scrolled content, `scroll`'s: it scrolls by wheel and by the page
    /// keys ([`PageScroll::key`]); end it with [`PageScroll::follow`]. Tests find it by `id`.
    pub(crate) fn page_scroll(
        &self,
        id: impl Into<ElementId>,
        scroll: &PageScroll,
        cx: &mut Context<Self>,
    ) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
        let keys = scroll.clone();
        div()
            .id(id)
            .test_support()
            .track_focus(&scroll.content(cx))
            .track_scroll(&scroll.handle)
            .overflow_y_scroll()
            .on_key_down(
                cx.listener(move |this, e: &gpui_kit::KeyDownEvent, window, cx| {
                    let step = crate::reading::ARROW_STEP * this.session.appearance.scroll_speed;
                    if keys.key(e, step, window) {
                        window.refresh();
                        cx.stop_propagation();
                    }
                }),
            )
    }
}

/// What the user did on a Guide's page (the egui `guide_tab::Action`, with its `WordsAction`
/// and `TopicAction`).
#[derive(Debug, Clone)]
pub(crate) enum Action {
    Toggle(GuideSection),
    Hide(GuideSection),
    Show(GuideSection),
    Move(GuideSection, usize),
    /// Open a Strong's number's Word Study (a new Tab when Ctrl/Cmd is held).
    WordStudy(StrongsNumber, bool),
    /// A chooser row: a plain click moves this Word Study, Ctrl/Cmd-click opens a new one.
    Choose(StrongsNumber, bool),
    /// Close the English-word chooser.
    StopChoosing,
    /// An error state's Retry (#223): load what failed again.
    Retry,
    /// Expand (true) or collapse one Lexicon entry, by `LexiconEntry::id`.
    ToggleEntry(String, bool),
    /// Open a Lexicon at an entry.
    OpenLexicon(Box<obs_engine::LexiconEntry>, bool),
    /// Hand a query to the Search Tool; `bibles` are resource ids, comma-separated.
    Search {
        text: String,
        bibles: String,
        new_tab: bool,
    },
    /// Filter Occurrences by a form (`None`: every form).
    FilterForm(Option<String>),
    /// Translated as shows every rendering (true) or the first few.
    ShowAllRenderings(bool),
    /// Open an Occurrences Verse in a Bible (its own numbering).
    OpenVerse {
        bible: String,
        verse: obs_scripture::Verse,
        new_tab: bool,
    },
    /// Go to a Passage (a Cross-reference, a Key Passage, a topic's Passage): the Link set
    /// goes there (the egui `reference_navigate`).
    Passage(Passage, bool),
    /// Open a Commentary at a row's section.
    Commentary(Box<CommentaryRow>, bool),
    /// Compare a Parallel passage in Text Comparison (#212).
    CompareParallel(Passage, bool),
    /// A Key word's or a word's Word Study: the open Word Study moves there (Ctrl/Cmd: a new
    /// one; the egui `open_word_study`).
    StudyWord(StrongsNumber, bool),
    /// A Dictionary (or topical index) at an article.
    Article(ArticleLink, bool),
    /// A person or place's Factbook (#149), by People & places id.
    Factbook(String, bool),
    /// A section shows every row (true) or the first few.
    ShowAll(GuideSection, bool),
    /// A Cross-reference group shows every target (true) or the top few.
    ShowAllReferences(Verse, bool),
    /// Topic Guide (#148): another topic (a chooser row or a `See` link).
    Topic(String, bool),
    /// Topic Guide: show or hide a subtopic's Passages inline.
    TogglePreview(crate::topic_guide::SubtopicId),
    /// Topic Guide: hand the topic to the Search Tool.
    SearchTopic(String, bool),
    /// Topic Guide: close the chooser.
    StopChoosingTopic,
    /// Factbook (#149): another person or place, by People & places id: a plain click moves
    /// this Factbook there, Ctrl/Cmd-click opens a new one (the egui `FactbookAction::Entity`).
    FactbookEntity(String, bool),
    /// Factbook: close the chooser.
    StopChoosingFactbook,
    /// Run a command: the Collection chooser's choice, Show every Resource.
    Command(&'static str, Value),
}

/// A section header being dragged to another place.
#[derive(Debug, Clone)]
pub(crate) struct DraggedSection {
    tab: TabId,
    section: GuideSection,
}

/// What follows the pointer while a header is dragged: the section's title.
struct DragGhost {
    title: SharedString,
}

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = crate::theme::look(cx);
        let ch = look.chrome;
        div()
            .px(px(look.pt(space::M)))
            .py(px(look.pt(space::XS)))
            .rounded(px(look.pt(radius::S)))
            .bg(rgba(ch.selection))
            .border(px(stroke::HAIR))
            .border_color(rgba(ch.rule))
            .text_color(rgba(ch.ink))
            .text_size(px(look.pt(text::BODY)))
            .child(self.title.clone())
    }
}

/// Resource text to draw on a page (the egui Shell's `snippet`, `guide_snippet` and
/// `highlighted_snippet`).
pub(crate) struct SnippetAsk<'a> {
    pub id: ElementId,
    pub text: &'a str,
    pub role: ColorRole,
    pub rtl: bool,
    pub width: f32,
    pub settings: TextSettings,
    /// At most this many lines (every line when `None`).
    pub lines: Option<usize>,
    /// Ranges painted in the Page tone's search-hit colour under the glyphs.
    pub highlights: &'a [Range<usize>],
    /// In the Page tone's colours, on its page (a Guide's Resource text); otherwise in the
    /// chrome's ink (Word Info, a Word Study's Lemma).
    pub on_page: bool,
}

impl<'a> SnippetAsk<'a> {
    /// `text` in the Page tone's ink, on its page, every line.
    pub fn page(id: impl Into<ElementId>, text: &'a str, rtl: bool, width: f32) -> Self {
        Self {
            id: id.into(),
            text,
            role: ColorRole::Ink,
            rtl,
            width,
            settings: TextSettings::default(),
            lines: None,
            highlights: &[],
            on_page: true,
        }
    }
}

/// Whether every text colour of `ch` reads on `ground` (the egui `theme::text_reads_on`): a
/// Guide's page is the Page tone only when it does (#306).
pub fn text_reads_on(ch: &Chrome, ground: obs_engine::Rgb) -> bool {
    let needed = if ch.high_contrast {
        obs_reading::palette::AAA_TEXT_CONTRAST
    } else {
        obs_reading::palette::TEXT_CONTRAST
    };
    [ch.ink, ch.muted, ch.lapis, ch.verdigris, ch.warn]
        .into_iter()
        .all(|c| obs_reading::contrast(c, ground) >= needed)
}

/// Whether `palette`'s text, drawn on the chrome's surface (a page laid out as a Note's text
/// is, the User guide's), reads there: its ink, links, accent and verse numbers at AA (AAA in
/// High contrast). Where it does
/// not (a Page tone that is not the Theme's), the text is drawn on its own page (#398).
pub fn text_reads_on_page(palette: &obs_reading::TonePalette, look: &Look) -> bool {
    let needed = if look.chrome.high_contrast {
        obs_reading::palette::AAA_TEXT_CONTRAST
    } else {
        obs_reading::palette::TEXT_CONTRAST
    };
    [
        palette.ink,
        palette.link,
        palette.accent,
        palette.verse_number,
    ]
    .into_iter()
    .all(|c| obs_reading::contrast(c, look.chrome.surface) >= needed)
}

/// The rectangles over the clusters of bytes `range` in a laid snippet, one per line run, as
/// `[x0, top, x1, bottom]` (the egui `compare_view::range_rects`).
pub fn laid_range_rects(laid: &LaidBlock, range: &Range<usize>) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    if range.is_empty() {
        return out;
    }
    for line in &laid.lines {
        let mut run: Option<[f32; 4]> = None;
        for item in &line.items {
            for (bytes, x0, x1) in item.clusters() {
                let inside = matches!(laid.to_unit(bytes.start),
                    Some(UnitPos::Text(b)) if b < range.end && range.start < b + bytes.len());
                match (&mut run, inside) {
                    (Some(r), true) if (r[2] - x0).abs() < 0.5 || (r[0] - x1).abs() < 0.5 => {
                        r[0] = r[0].min(x0);
                        r[2] = r[2].max(x1);
                    }
                    (_, true) => {
                        out.extend(run.take());
                        run = Some([x0, line.top, x1, line.bottom]);
                    }
                    (_, false) => out.extend(run.take()),
                }
            }
        }
        out.extend(run);
    }
    out
}

/// Plain text in `color` at `size`, findable by tests.
pub(crate) fn label(t: impl Into<SharedString>, color: obs_engine::Rgb, size: f32) -> Div {
    let t: SharedString = t.into();
    div()
        .text_color(rgba(color))
        .text_size(px(size))
        .child(div().child(t.clone()).test_text(t))
}

/// A hint: muted, small (the egui `hint_text`).
pub(crate) fn hint(t: impl Into<SharedString>, look: &Look) -> Div {
    label(t, look.chrome.muted, look.pt(text::SMALL))
}

/// `line`, content text drawn with [`label`] or [`hint`], as a Label for screen readers named
/// `t`, as egui exposes every `ui.label`. An AccessKit node needs an element id, so each line
/// gets one, distinct in its Tab ("No Lexicon entry" can show twice in one Word Info). Text
/// inside a control that is named already stays a plain [`label`].
pub(crate) fn labelled(
    id: impl Into<ElementId>,
    t: impl Into<SharedString>,
    line: impl IntoElement,
) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(t.into())
        .child(line)
        .test_support()
}

/// [`label`] as a Label for screen readers ([`labelled`]).
pub(crate) fn label_for(
    id: impl Into<ElementId>,
    t: impl Into<SharedString>,
    color: obs_engine::Rgb,
    size: f32,
) -> impl IntoElement {
    let t: SharedString = t.into();
    labelled(id, t.clone(), label(t, color, size))
}

/// [`hint`] as a Label for screen readers ([`labelled`]).
pub(crate) fn hint_for(
    id: impl Into<ElementId>,
    t: impl Into<SharedString>,
    look: &Look,
) -> impl IntoElement {
    let t: SharedString = t.into();
    labelled(id, t.clone(), hint(t, look))
}

/// A link: lapis text, a Link for screen readers, underlined while the pointer is on it (and
/// at rest in High contrast, [`components::link_underline`]).
pub(crate) fn link(id: impl Into<ElementId>, t: impl Into<SharedString>, look: &Look) -> Button {
    let t: SharedString = t.into();
    link_look(
        Button::new(id)
            .role(Role::Link)
            .accessibility_label(t.clone()),
        t,
        look,
    )
}

/// A [`link`]'s padding, colours, focus ring and underlines, and its text.
fn link_look<E: Styled + InteractiveElement + ParentElement>(
    e: E,
    t: SharedString,
    look: &Look,
) -> E {
    let ch = look.chrome;
    let ring = rgba(ch.lapis);
    components::link_underline(e, look)
        .px(px(look.pt(space::XXS)))
        .rounded(px(look.pt(radius::S)))
        .text_color(rgba(ch.lapis))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .hover(|s| s.underline())
        .focus_visible(move |s| s.border_color(ring))
        // The text itself, with no box of its own: a Topic Guide row has dozens (#499).
        .child(t.clone().test_text(t))
}

/// How far a [`link`]'s text is inside its box: its padding and its focus ring's room. egui's
/// link has neither, so a link meant to be flush with the text above it is drawn this far left.
pub(crate) fn link_inset(look: &Look) -> f32 {
    look.pt(space::XXS) + look.focus_width()
}

/// A small button (the egui `small_button`): a button a little lower and tighter.
pub(crate) fn small_button(
    id: impl Into<ElementId>,
    t: impl Into<SharedString>,
    look: &Look,
) -> Button {
    let t: SharedString = t.into();
    small_button_look(Button::new(id).accessibility_label(t.clone()), t, look)
}

/// A [`small_button`]'s frame, size and label `t`.
pub(crate) fn small_button_look<E: Styled + InteractiveElement + ParentElement>(
    e: E,
    t: SharedString,
    look: &Look,
) -> E {
    components::button_frame(e, look)
        .h(px(look.pt(size::CONTROL_COMPACT)))
        .px(px(look.pt(space::S)))
        .text_size(px(look.pt(text::LABEL)))
        .child(div().child(t.clone()).test_text(t))
}

/// A row of controls that wraps in a narrow Panel (the egui `horizontal_wrapped`).
pub(crate) fn wrapped(look: &Look) -> Div {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(look.pt(space::S)))
}

/// Whether the command modifier is held in `e` (Ctrl/Cmd-click: a new Tab).
pub(crate) fn new_tab(e: &ClickEvent) -> bool {
    command_held(&e.modifiers())
}

/// A canvas the size of its parent that notes the parent's width in `width` as it is laid
/// out, and asks for another frame when it changed (the snippets are laid out at it).
pub(crate) fn measure(width: Rc<Cell<f32>>) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let w = bounds.size.width.as_f32();
            if (width.get() - w).abs() > 0.5 {
                width.set(w);
                window.request_animation_frame();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// What `section` is computing, as its loading state says it.
fn loading_text(section: GuideSection) -> String {
    format!("Loading {}…", section.title())
}

impl Shell {
    /// The page of a Tab whose content the Shell draws with its Session at hand: Word Info and
    /// the Word Study (#390), the Passage, Exegetical and Topic Guides (#391), the Factbook,
    /// the Atlas and the Timeline (#392), the Cross-references Tool (#468). `None` for every
    /// other kind of Tab. The jobs they ask for are
    /// applied, and their frames asked for, by the one poll a tick ([`Shell::poll_jobs`] in a
    /// main window frame, else a floating window's deferred poll): a second poll before the
    /// Tabs ask again would cancel them.
    pub(crate) fn tool_content(
        &mut self,
        tab: TabId,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ws = &self.session.workspace;
        self.tab_pages.retain(|t, _| ws.tab(*t).is_some());
        self.maps.retain(|t, _| ws.tab(*t).is_some());
        self.timelines.retain(|t, _| ws.tab(*t).is_some());
        let kind = ws.tab(tab)?.kind.clone();
        match kind {
            TabKind::Tool(Tool::WordInfo) => Some(self.word_info_content(tab, look, window, cx)),
            TabKind::Guide(Guide::WordStudy) => {
                Some(self.word_study_content(tab, look, window, cx))
            }
            TabKind::Guide(g @ (Guide::PassageGuide | Guide::ExegeticalGuide)) => {
                Some(self.passage_guide_content(tab, g, look, window, cx))
            }
            TabKind::Guide(Guide::TopicGuide) => {
                Some(self.topic_guide_content(tab, look, window, cx))
            }
            TabKind::Guide(Guide::Factbook) => Some(self.factbook_content(tab, look, window, cx)),
            TabKind::Tool(Tool::Atlas) => Some(self.atlas_content(tab, look, window, cx)),
            TabKind::Tool(Tool::Timeline) => Some(self.timeline_content(tab, look, window, cx)),
            TabKind::Tool(Tool::CrossReferences) => {
                Some(self.cross_references_content(tab, look, window, cx))
            }
            TabKind::Home => Some(self.home_content(tab, look, window, cx)),
            _ => None,
        }
    }

    /// The Guide page's viewport and scroll offset for the Shell benchmark.
    #[cfg(feature = "bench")]
    pub fn bench_guide_viewport(&self, tab: TabId) -> Option<(Bounds<Pixels>, Pixels)> {
        let scroll = &self.tab_pages.get(&tab)?.scroll.handle;
        Some((scroll.bounds(), scroll.offset().y))
    }

    /// `tab`'s page state, made on first use.
    pub(crate) fn tab_page(&mut self, tab: TabId) -> &mut TabPage {
        self.tab_pages.entry(tab).or_default()
    }

    #[cfg(feature = "bench")]
    pub(crate) fn scale_guide_paint(
        &self,
        tab: TabId,
    ) -> Option<crate::windowed_bench::GuidePaint> {
        self.tab_pages.get(&tab)?.scale_paint.borrow().clone()
    }

    #[cfg(feature = "bench")]
    pub(crate) fn scale_guide_viewport(&self, tab: TabId) -> Option<Bounds<Pixels>> {
        Some(self.tab_pages.get(&tab)?.scroll.handle.bounds())
    }

    /// The width `tab`'s page was laid out at in the last frame (0 before its first).
    pub(crate) fn page_width(&mut self, tab: TabId) -> f32 {
        self.tab_page(tab).width.get()
    }

    /// The page of a Guide Tab, on the Page tone as its Resource text is (#306), else on the
    /// field (the egui `guide_page_frame`).
    pub(crate) fn guide_frame(&self, look: &Look) -> Div {
        let ch = look.chrome;
        let page = palette_for(&self.session, look).page;
        let fill = if text_reads_on(&ch, page) {
            page
        } else {
            ch.field
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .size_full()
            .px(px(look.pt(inset::PAGE.0)))
            .py(px(look.pt(inset::PAGE.1)))
            .bg(rgba(fill))
            .text_color(rgba(ch.ink))
            .text_size(px(look.pt(text::BODY)))
    }

    /// Resource text laid out by the workers at `ask.width`: painted once laid out, a faint bar
    /// (and another frame asked for) until then. A Label for screen readers, named by its text.
    pub(crate) fn snippet(
        &mut self,
        ask: SnippetAsk<'_>,
        look: &Look,
        window: &mut Window,
        cx: &App,
    ) -> AnyElement {
        let settings = ask.settings;
        let width = ask.width.max(look.pt(size::TEXT_MIN));
        let laid = (ask.width > 0.0)
            .then(|| {
                self.snippets
                    .get(ask.text, ask.role, ask.rtl, width, &settings)
            })
            .flatten();
        let Some(laid) = laid else {
            window.request_animation_frame();
            return placeholder_line(width, &settings, look);
        };
        let height = ask
            .lines
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| laid.lines.get(i))
            .map_or(laid.height, |l| l.bottom)
            .min(laid.height);
        let palette = palette_for(&self.session, look);
        let paint = if ask.on_page {
            palette
        } else {
            TonePalette {
                ink: look.chrome.ink,
                ..palette
            }
        };
        let highlights: Vec<[f32; 4]> = ask
            .highlights
            .iter()
            .flat_map(|r| laid_range_rects(&laid, r))
            .filter(|r| r[1] < height)
            .collect();
        let hit = with_alpha(palette.search_hit, 1.0);
        let text: SharedString = ask.text.to_string().into();
        div()
            .id(ask.id)
            .role(Role::Label)
            .aria_label(text.clone())
            .relative()
            .flex_none()
            .w(px(laid.width))
            .h(px(height))
            .when(ask.on_page, |d| d.bg(rgba(palette.page)))
            .children(highlights.into_iter().map(|[x0, y0, x1, y1]| {
                div()
                    .absolute()
                    .left(px(x0))
                    .top(px(y0))
                    .w(px(x1 - x0))
                    .h(px(y1 - y0))
                    .rounded(px(look.pt(radius::XS)))
                    .bg(hit)
            }))
            .child(SnippetElement::from_laid(Arc::clone(&laid), paint, cx).within(height))
            .test_support()
            .test_text(text)
            .into_any_element()
    }

    /// A Guide's page: `head` (the Guide's Key), then its sections in the Guide arrangement's
    /// order, each computed on the job queue. Headers collapse on click, move by dragging and
    /// hide with their ×, for every Guide of the kind.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn guide_page(
        &mut self,
        tab: TabId,
        guide: Guide,
        key: &Key,
        head: AnyElement,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let arrangement = self.session.guides.arrangement(guide);
        let page = self.tab_page(tab);
        let width = Rc::clone(&page.width);
        let drawn = Rc::clone(&page.sections);
        let scroll = page.scroll.clone();
        #[cfg(feature = "bench")]
        let mut paint = match key {
            Key::Passage(passage) if guide == Guide::PassageGuide => Some((
                Rc::clone(&page.scale_paint),
                crate::windowed_bench::GuidePaint::new(*passage),
            )),
            _ => None,
        };
        drawn.borrow_mut().clear();
        let mut body = self
            .page_scroll(("guide-scroll", tab.0), &scroll, cx)
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col();
        let mut any = false;
        for place in arrangement.visible() {
            any = true;
            let section = place.section;
            // Asked even when collapsed, so the header can show a count.
            let status = self.session.guide_section(key, section);
            #[cfg(feature = "bench")]
            if let Some((_, paint)) = &mut paint {
                paint.section(&status);
            }
            let header =
                self.section_header(tab, guide, section, place.collapsed, &status, look, cx);
            let content = (!place.collapsed)
                .then(|| self.section_body(tab, section, &status, key, look, window, cx));
            let record = Rc::clone(&drawn);
            body = body.child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(look.pt(space::XS)))
                    .pb(px(look.pt(space::L)))
                    .child(header)
                    .children(content)
                    .child(
                        canvas(
                            move |bounds, _, _| record.borrow_mut().push((section, bounds)),
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    ),
            );
        }
        if !any {
            body = body.child(label_for(
                ("all-hidden", tab.0),
                ALL_HIDDEN,
                look.chrome.muted,
                look.pt(text::BODY),
            ));
        }
        let hidden: Vec<GuideSection> = arrangement
            .sections
            .iter()
            .filter(|p| p.hidden)
            .map(|p| p.section)
            .collect();
        if !hidden.is_empty() {
            let mut row = wrapped(look).child(hint_for(("hidden", tab.0), "Hidden:", look));
            for s in hidden {
                let id = SharedString::from(format!("show-{}-{}", tab.0, s.id()));
                let show = small_button(id.clone(), format!("Show {}", s.title()), look)
                    .with_tip("Show this section again")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.guide_act(tab, guide, Action::Show(s), cx);
                    }));
                row = row.child(scroll.keep(id, show, cx));
            }
            body = body.child(row);
        }
        body = body
            .child(scroll.follow())
            .child(scroll.bar(("guide-bar", tab.0), look));
        // Dragging a header: a line marks where it would land (the egui guide page's).
        let line = self.drop_line(tab, look, window, cx);
        let order: Vec<GuideSection> = arrangement.sections.iter().map(|p| p.section).collect();
        let on_drop = {
            let drawn = Rc::clone(&drawn);
            cx.listener(move |this, d: &DraggedSection, window, cx| {
                if d.tab != tab {
                    return;
                }
                let y = window.mouse_position().y;
                let to = drop_index(&drawn.borrow(), &order, d.section, y);
                this.tab_page(tab).dragging.set(None);
                this.guide_act(tab, guide, Action::Move(d.section, to), cx);
            })
        };
        #[cfg(feature = "bench")]
        let paint_probe = paint.map(|(seen, mut paint)| {
            let viewport = scroll.handle.clone();
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let clip = bounds
                        .intersect(&window.content_mask().bounds)
                        .intersect(&viewport.bounds());
                    if clip.size.width > px(0.0) && clip.size.height > px(0.0) {
                        paint.at = std::time::Instant::now();
                        let mut seen = seen.borrow_mut();
                        if seen.as_ref().is_none_or(|prior| !paint.same_state(prior)) {
                            *seen = Some(paint);
                        }
                    }
                },
            )
            .absolute()
            .inset_0()
        });
        let page = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .gap(px(look.pt(space::XS)))
            .child(head)
            .child(body)
            .child(measure(width));
        // Observe after the sections paint, from outside their scrolled content. An
        // absolute observer inside that content can scroll out of the visible viewport.
        #[cfg(feature = "bench")]
        let page = page.children(paint_probe);
        self.guide_frame(look)
            .relative()
            .on_drag_move::<DraggedSection>(|_, window, _| window.refresh())
            .on_drop::<DraggedSection>(on_drop)
            // Esc cancels a header's drag (the keyboard is on the header pressed).
            .on_key_down(|e: &gpui_kit::KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && cx.has_active_drag() {
                    cx.stop_active_drag(window);
                    cx.stop_propagation();
                }
            })
            .child(page)
            .children(line)
            .into_any_element()
    }

    /// The line where a dragged header of this Tab's Guide would land, from the sections'
    /// places in the last frame and the pointer (window coordinates).
    fn drop_line(
        &mut self,
        tab: TabId,
        look: &Look,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let page = self.tab_page(tab);
        if !cx.has_active_drag() {
            page.dragging.set(None);
            return None;
        }
        let dragging = page.dragging.get()?;
        let drawn = page.sections.borrow().clone();
        let y = window.mouse_position().y;
        let others: Vec<&(GuideSection, Bounds<Pixels>)> =
            drawn.iter().filter(|(s, _)| *s != dragging).collect();
        let slot = others.iter().filter(|(_, b)| b.center().y < y).count();
        let (left, right) = drawn.first().map(|(_, b)| (b.left(), b.right()))?;
        let at = match (
            others.get(slot),
            slot.checked_sub(1).and_then(|i| others.get(i)),
        ) {
            (Some((_, b)), _) => b.top(),
            (None, Some((_, b))) => b.bottom(),
            (None, None) => drawn.first()?.1.top(),
        } - px(look.pt(space::XS));
        let line = div()
            .w(right - left)
            .h(px(stroke::THICK))
            .bg(rgba(look.chrome.lapis));
        Some(
            gpui_kit::deferred(
                gpui_kit::anchored()
                    .position(gpui_kit::point(left, at))
                    .child(line),
            )
            .into_any_element(),
        )
    }

    /// A section header: grip, chevron, the section's icon, its title and count (click or
    /// Enter: collapse or expand; drag: move), and its × (hide), for every Guide of the kind.
    #[allow(clippy::too_many_arguments)]
    fn section_header(
        &mut self,
        tab: TabId,
        guide: Guide,
        section: GuideSection,
        collapsed: bool,
        status: &SectionStatus,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let title = section.title();
        let count = match status {
            SectionStatus::Ready(d) if !d.is_empty() && section.counted() => Some(d.count()),
            _ => None,
        };
        let name = format!(
            "{title} section, {}",
            if collapsed { "collapsed" } else { "expanded" }
        );
        let ring = rgba(ch.lapis);
        let page = self.tab_page(tab);
        let dragging = Rc::clone(&page.dragging);
        let scroll = page.scroll.clone();
        let icon = |i: Icon, s: f32, c| i.element(look.pt(s), rgba(c));
        let toggle_id = SharedString::from(format!("section-{}-{}", tab.0, section.id()));
        let hide_id = SharedString::from(format!("hide-{}-{}", tab.0, section.id()));
        let toggle = Button::new(toggle_id.clone())
            .accessibility_label(name)
            .aria_expanded(!collapsed)
            .flex_1()
            .justify_start()
            .gap(px(look.pt(space::XS)))
            .h_full()
            .pl(px(look.pt(space::S)))
            .rounded(px(look.pt(radius::S)))
            .border(px(look.focus_width()))
            .border_color(gpui_kit::transparent_black())
            .focus_visible(move |s| s.border_color(ring))
            .cursor_grab()
            .with_tip(format!(
                "Click to collapse or expand · drag to move (every {})",
                guide.title()
            ))
            .child(icon(Icon::Grip, size::ICON_SMALL, ch.muted))
            .child(icon(
                if collapsed {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                },
                size::ICON,
                ch.ink,
            ))
            .child(icon(
                crate::icons::for_section(section),
                size::ICON,
                ch.lapis,
            ))
            .child(label(title, ch.ink, look.pt(text::BODY)).ml(px(look.pt(space::XS))))
            .children(count.map(|n| {
                label(n.to_string(), ch.muted, look.pt(text::SMALL)).ml(px(look.pt(space::S)))
            }))
            .on_drag(DraggedSection { tab, section }, move |d, _, _, cx| {
                dragging.set(Some(d.section));
                cx.new(|_| DragGhost {
                    title: d.section.title().into(),
                })
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.guide_act(tab, guide, Action::Toggle(section), cx);
            }));
        let toggle = scroll.keep(toggle_id, toggle, cx);
        let hide = components::icon_button_with_tip(
            hide_id.clone(),
            Icon::Close,
            format!("Hide {title}"),
            format!("Hide this section in every {}", guide.title()),
            look,
        )
        .h(px(look.pt(size::CONTROL_COMPACT)))
        .w(px(look.pt(size::CONTROL_COMPACT)))
        .bg(gpui_kit::transparent_black())
        .border_color(gpui_kit::transparent_black())
        .on_click(cx.listener(move |this, _, _, cx| {
            this.guide_act(tab, guide, Action::Hide(section), cx);
        }));
        let hide = scroll.keep(hide_id, hide, cx);
        div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(look.pt(size::ROW)))
            .pr(px(look.pt(space::S)))
            .rounded(px(look.pt(radius::S)))
            .bg(rgba(ch.surface))
            .hover(move |s| s.bg(rgba(ch.hover)))
            .drag_over::<DraggedSection>(move |s, _, _, _| s.bg(rgba(ch.selection)))
            .child(toggle)
            .child(hide)
            .into_any_element()
    }

    /// A section's content: loading, failed, its empty state with the buttons that would fill
    /// it (#135), or its rows.
    #[allow(clippy::too_many_arguments)]
    fn section_body(
        &mut self,
        tab: TabId,
        section: GuideSection,
        status: &SectionStatus,
        key: &Key,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let data = match status {
            SectionStatus::Loading => return loading(loading_text(section), look),
            SectionStatus::Failed(e) => {
                let message = format!("{} could not be loaded.", section.title());
                return self.error_state(tab, &message, e, look, cx);
            }
            SectionStatus::Ready(data) => Arc::clone(data),
        };
        // A section filtered to a Collection (#153): its chooser, and its own empty state.
        let guide = Guide::ALL
            .into_iter()
            .find(|g| g.sections().contains(&section));
        let mut filter = None;
        let mut chooser = None;
        if section.filterable()
            && let Some(guide) = guide
        {
            filter = self.session.guide_filter(guide, section);
            chooser = self.collection_filter(tab, guide, section, filter.as_deref(), look, cx);
        }
        let body = if data.is_empty() {
            match (filter, guide) {
                (Some(name), Some(guide)) => {
                    self.filtered_empty(tab, guide, section, &name, look, cx)
                }
                _ => {
                    let empty = self.session.guide_empty_state(key, section);
                    // Named by its section too: the Factbook's sections can share a message.
                    let id = format!("missing-{}-{}-{}", tab.0, section.id(), empty.message);
                    self.missing_resource_as(tab, id, empty.message, &empty.missing, look, cx)
                }
            }
        } else {
            self.section_rows(tab, &data, key, look, window, cx)
        };
        match chooser {
            Some(chooser) => div()
                .flex()
                .flex_col()
                .gap(px(look.pt(space::S)))
                .child(chooser)
                .child(body)
                .into_any_element(),
            None => body,
        }
    }

    /// A section's rows, by what it found.
    #[allow(clippy::too_many_arguments)]
    fn section_rows(
        &mut self,
        tab: TabId,
        data: &SectionData,
        key: &Key,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match (data, key) {
            (SectionData::LexiconEntries(entries), _) => {
                self.lexicon_entries(tab, entries, look, window, cx)
            }
            (SectionData::TranslatedAs(t), Key::StrongsNumber(n)) => {
                self.translated_as_section(tab, t, *n, look, cx)
            }
            (SectionData::Occurrences(o), Key::StrongsNumber(n)) => {
                self.occurrences_section(tab, o, *n, look, window, cx)
            }
            (SectionData::Forms(f), _) => self.forms_section(tab, f, look, cx),
            (SectionData::Commentaries(rows), _) => {
                self.commentaries_section(tab, rows, look, window, cx)
            }
            (SectionData::CrossReferences(groups), _) => {
                self.reference_groups(tab, groups, look, window, cx)
            }
            // Parallel passages and People & places are Passage Guide sections: their Key is a
            // Passage.
            (SectionData::ParallelPassages(found), Key::Passage(passage)) => {
                self.parallel_passages_section(tab, found, *passage, look, window, cx)
            }
            (SectionData::KeyWords(k), _) => self.key_words_section(tab, k, look, window, cx),
            (SectionData::PeopleAndPlaces(rows), Key::Passage(passage)) => {
                self.people_section(tab, rows, *passage, look, cx)
            }
            (SectionData::WordByWord(w), _) => self.word_by_word_section(tab, w, look, window, cx),
            (SectionData::LexiconSummaries(rows), _) => {
                self.lexicon_summaries_section(tab, rows, look, window, cx)
            }
            (SectionData::GrammaticalNotes(notes), _) => {
                self.grammatical_notes_section(tab, notes, look, window, cx)
            }
            (SectionData::TopicalEntries(entries), _) => {
                self.topical_entries_section(tab, entries, look, window, cx)
            }
            (SectionData::DictionaryArticles(articles), _) => {
                self.dictionary_articles_section(tab, articles, look, window, cx)
            }
            (SectionData::TopicPassages(passages), _) => {
                self.topic_passages_section(tab, passages, look, window, cx)
            }
            (SectionData::TopicSearch(query), _) => self.topic_search_section(tab, query, look, cx),
            // The Factbook's (#149, #392).
            (SectionData::FactbookSummary(sum), _) => {
                self.factbook_summary_section(tab, sum, look, cx)
            }
            (SectionData::KeyPassages(passages), _) => {
                self.key_passages_section(tab, passages, look, cx)
            }
            (SectionData::Related(rows), _) => self.related_section(tab, rows, look, cx),
            // A Factbook's Key is its entity's id.
            (SectionData::Map(places), Key::Headword(subject)) => {
                self.factbook_map_section(tab, places, subject, look, cx)
            }
            // Data under a Key of another kind than its Guide's, which the engine never makes.
            // Each kind is named, so a new kind of section does not compile until it is drawn.
            (
                SectionData::TranslatedAs(_)
                | SectionData::Occurrences(_)
                | SectionData::ParallelPassages(_)
                | SectionData::PeopleAndPlaces(_)
                | SectionData::Map(_),
                _,
            ) => div().into_any_element(),
        }
    }

    /// A filterable section's empty state when it is filtered to Collection `name` (#153):
    /// Show every Resource takes the filter off, in every Guide of the kind.
    fn filtered_empty(
        &mut self,
        tab: TabId,
        guide: Guide,
        section: GuideSection,
        name: &str,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let message = format!("Nothing in the Collection “{name}” covers this.");
        let id = SharedString::from(format!("show-every-{}-{}", tab.0, section.id()));
        let scroll = self.tab_page(tab).scroll.clone();
        let button = components::button(id.clone(), SHOW_EVERY_RESOURCE, look)
            .with_tip("Show this section from your whole library")
            .on_click(cx.listener(move |this, _, _, cx| {
                let params =
                    json!({ "guide": guide.id(), "section": section.id(), "collection": "" });
                this.guide_act(
                    tab,
                    guide,
                    Action::Command("guide.filter_section", params),
                    cx,
                );
            }));
        let button = scroll.keep(id, button, cx);
        components::empty_state(message.clone(), button, look)
            .test_text(message)
            .into_any_element()
    }

    /// A filterable section's Collection chooser (#153), shown once the user has Collections
    /// (the egui `collection_filter`): "Every Resource" or one Collection, for every Guide of
    /// the kind. Its button opens the list under it, the keyboard on its first item (Up and
    /// Down move, Esc or a press outside closes it).
    #[allow(clippy::too_many_arguments)]
    fn collection_filter(
        &mut self,
        tab: TabId,
        guide: Guide,
        section: GuideSection,
        chosen: Option<&str>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let names: Vec<String> = (self.session.library.collections().iter())
            .map(|c| c.name.clone())
            .collect();
        if names.is_empty() {
            return None;
        }
        let ch = look.chrome;
        let n = names.len() + 1;
        let page = self.tab_page(tab);
        while page.collection_items.len() < n {
            page.collection_items.push(cx.focus_handle());
        }
        let items = page.collection_items[..n].to_vec();
        let open = page.collection_menu == Some(section);
        let scroll = page.scroll.clone();
        let opener_id = SharedString::from(format!("collection-{}-{}", tab.0, section.id()));
        let shown: SharedString = chosen.unwrap_or(EVERY_RESOURCE).to_string().into();
        let first = items[0].clone();
        let opener = components::button(opener_id.clone(), shown.clone(), look)
            .role(Role::ComboBox)
            .accessibility_label(shown)
            .aria_expanded(open)
            .gap(px(look.pt(space::XS)))
            .with_tip("Show only the Resources of one Collection, in every Guide of this kind")
            .child(Icon::ChevronDown.element(look.pt(size::ICON_SMALL), rgba(ch.muted)))
            .on_click(cx.listener(move |this, _, window, cx| {
                let page = this.tab_page(tab);
                if page.collection_menu == Some(section) {
                    page.collection_menu = None;
                } else {
                    page.collection_menu = Some(section);
                    window.focus(&first, cx);
                }
                cx.notify();
            }));
        let opener = scroll.keep(opener_id.clone(), opener, cx);
        let menu = open.then(|| {
            let mut m = components::menu("Collection", look);
            let choices = std::iter::once(None).chain(names.into_iter().map(Some));
            for (i, choice) in choices.enumerate() {
                let on = choice.as_deref() == chosen;
                let label = choice.clone().unwrap_or_else(|| EVERY_RESOURCE.to_string());
                let opener_id = opener_id.clone();
                let item = components::menu_item(
                    SharedString::from(format!("collection-{}-{}-{i}", tab.0, section.id())),
                    label,
                    None,
                    look,
                )
                .track_focus(&items[i])
                .aria_selected(on)
                .when(on, |b| b.bg(rgba(ch.selection)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let page = this.tab_page(tab);
                    page.collection_menu = None;
                    if let Some(f) = page.scroll.focus_of(&opener_id) {
                        window.focus(&f, cx);
                    }
                    if !on {
                        let params = json!({
                            "guide": guide.id(),
                            "section": section.id(),
                            "collection": choice.clone().unwrap_or_default(),
                        });
                        let action = Action::Command("guide.filter_section", params);
                        this.guide_act(tab, guide, action, cx);
                    }
                    cx.notify();
                }));
                m = m.child(item);
            }
            let keys_items = items.clone();
            let keys_opener = opener_id.clone();
            let m = m
                .occlude()
                .on_key_down(
                    cx.listener(move |this, e: &gpui_kit::KeyDownEvent, window, cx| {
                        let at = keys_items.iter().position(|f| f.is_focused(window));
                        let n = keys_items.len();
                        let next = match (e.keystroke.key.as_str(), at) {
                            ("escape", _) => {
                                let page = this.tab_page(tab);
                                page.collection_menu = None;
                                if let Some(f) = page.scroll.focus_of(&keys_opener) {
                                    window.focus(&f, cx);
                                }
                                cx.stop_propagation();
                                cx.notify();
                                return;
                            }
                            ("down", Some(i)) => (i + 1) % n,
                            ("down", None) => 0,
                            ("up", Some(i)) => (i + n - 1) % n,
                            ("up", None) => n - 1,
                            _ => return,
                        };
                        window.focus(&keys_items[next], cx);
                        cx.stop_propagation();
                    }),
                )
                .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                    let page = this.tab_page(tab);
                    if !std::mem::take(&mut page.collection_pressed)
                        && page.collection_menu == Some(section)
                    {
                        page.collection_menu = None;
                        cx.notify();
                    }
                }));
            gpui_kit::deferred(
                gpui_kit::anchored()
                    .position_mode(gpui_kit::AnchoredPositionMode::Local)
                    .position(gpui_kit::point(px(0.0), px(look.pt(space::XXS))))
                    .snap_to_window()
                    .child(m),
            )
            .with_priority(1)
        });
        Some(
            wrapped(look)
                .child(hint_for(
                    SharedString::from(format!("collection-label-{}-{}", tab.0, section.id())),
                    "Collection",
                    look,
                ))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .capture_any_mouse_down(cx.listener(move |this, _, _, _| {
                            let page = this.tab_page(tab);
                            page.collection_pressed = page.collection_menu == Some(section);
                        }))
                        .child(opener)
                        .children(menu),
                )
                .into_any_element(),
        )
    }

    /// The error state (#223): what failed in plain words, Retry, and Details, which shows
    /// the error itself (the egui `error_state`).
    pub(crate) fn error_state(
        &mut self,
        tab: TabId,
        message: &str,
        error: &str,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.tab_page(tab);
        let shown = page.details.contains(message);
        let scroll = page.scroll.clone();
        let key = message.to_string();
        let id = |what: &str| SharedString::from(format!("{what}-{}-{message}", tab.0));
        let retry = components::button(id("retry"), RETRY, look).on_click(cx.listener(
            move |this, _, _, cx| {
                this.guide_act(tab, Guide::WordStudy, Action::Retry, cx);
            },
        ));
        let retry = scroll.keep(id("retry"), retry, cx);
        let details = link(
            id("details"),
            if shown {
                crate::workspace::HIDE_DETAILS
            } else {
                crate::workspace::DETAILS
            },
            look,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            let details = &mut this.tab_page(tab).details;
            if !details.remove(&key) {
                details.insert(key.clone());
            }
            cx.notify();
        }));
        let details = scroll.keep(id("details"), details, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::S)))
            .child(components::error_state(message.to_string(), "", look).test_support())
            .when(shown, |d| {
                d.child(
                    div()
                        .id(id("error-details"))
                        .role(Role::Label)
                        .aria_label(SharedString::from(error.to_string()))
                        .child(hint(error.to_string(), look))
                        .test_support(),
                )
            })
            .child(wrapped(look).child(retry).child(details))
            .into_any_element()
    }

    /// `message` and the buttons that would fill it (#135, `crate::missing`'s state), each
    /// button kept in view while focused by the Tab's page scroll.
    pub(crate) fn missing_resource(
        &mut self,
        tab: TabId,
        message: &str,
        missing: &MissingResource,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = format!("missing-{}-{message}", tab.0);
        self.missing_resource_as(tab, id, message, missing, look, cx)
    }

    /// [`Self::missing_resource`] whose controls' ids start with `id`.
    pub(crate) fn missing_resource_as(
        &mut self,
        tab: TabId,
        id: String,
        message: &str,
        missing: &MissingResource,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scroll = self.tab_page(tab).scroll.clone();
        let this = cx.weak_entity();
        let offers = crate::missing::offer_buttons(&id, missing, &self.session, &this, tab, look);
        let offers: Vec<Button> = offers
            .into_iter()
            .map(|(control, button)| scroll.keep(control, button, cx))
            .collect();
        crate::missing::missing_state(&id, message, offers, look)
    }

    /// Apply what the user did on a Guide's page, as the egui guide page does after drawing.
    pub(crate) fn guide_act(
        &mut self,
        tab: TabId,
        guide: Guide,
        action: Action,
        cx: &mut Context<Self>,
    ) {
        self.session.workspace.user_focused(tab);
        let id = guide.id();
        match action {
            Action::Toggle(s) => {
                self.run(
                    "guide.collapse_section",
                    &json!({ "guide": id, "section": s.id() }),
                );
            }
            Action::Hide(s) | Action::Show(s) => {
                let hidden = matches!(action, Action::Hide(_));
                self.run(
                    "guide.hide_section",
                    &json!({ "guide": id, "section": s.id(), "hidden": hidden }),
                );
            }
            Action::Move(s, to) => {
                self.run(
                    "guide.move_section",
                    &json!({ "guide": id, "section": s.id(), "to": to }),
                );
            }
            Action::Retry => {
                self.session.retry_failed();
                self.passage_previews.forget_failures();
                self.tool_queries.forget_failures();
            }
            action @ (Action::Passage(..)
            | Action::Commentary(..)
            | Action::CompareParallel(..)
            | Action::StudyWord(..)
            | Action::Article(..)
            | Action::Factbook(..)
            | Action::ShowAll(..)
            | Action::ShowAllReferences(..)
            | Action::Command(..)) => self.passage_guide_act(tab, action, cx),
            action @ (Action::Topic(..)
            | Action::TogglePreview(_)
            | Action::SearchTopic(..)
            | Action::StopChoosingTopic) => self.topic_act(tab, action),
            action @ (Action::FactbookEntity(..) | Action::StopChoosingFactbook) => {
                self.factbook_act(tab, action);
            }
            action => self.word_study_act(tab, action),
        }
        cx.notify();
    }
}

/// Where a section dropped at window height `y` goes: its index in the arrangement without it,
/// before the first section (of those drawn, `drawn`) whose middle is below `y` (the egui
/// guide page's).
fn drop_index(
    drawn: &[(GuideSection, Bounds<Pixels>)],
    order: &[GuideSection],
    section: GuideSection,
    y: Pixels,
) -> usize {
    let others: Vec<&(GuideSection, Bounds<Pixels>)> =
        drawn.iter().filter(|(s, _)| *s != section).collect();
    let slot = others.iter().filter(|(_, b)| b.center().y < y).count();
    let order: Vec<GuideSection> = order.iter().copied().filter(|s| *s != section).collect();
    match others.get(slot) {
        Some((s, _)) => order.iter().position(|o| o == s),
        None => others
            .last()
            .and_then(|(s, _)| order.iter().position(|o| o == s))
            .map(|i| i + 1),
    }
    .unwrap_or(0)
}

/// The loading state (#223): what is loading, in a hint, over faint bars of the text to come
/// (the egui `loading_state`).
pub(crate) fn loading(what: String, look: &Look) -> AnyElement {
    let ch = look.chrome;
    let line = look.pt(text::LABEL_LINE);
    let width = look.pt(size::PROSE);
    let mut bars = div().flex().flex_col();
    for share in [0.92, 0.78, 0.6] {
        bars = bars.child(
            div().h(px(line)).flex().items_center().child(
                div()
                    .w(px(width * share))
                    .h(px(line * 0.5))
                    .rounded(px(look.pt(radius::S)))
                    .bg(with_alpha(ch.rule, 0.6)),
            ),
        );
    }
    components::loading_state(what.clone(), None, look)
        .text_size(px(look.pt(text::SMALL)))
        .test_support()
        .test_text(what)
        .child(bars)
        .into_any_element()
}

/// One line's placeholder while Resource text is laid out (the egui `text_placeholder`).
pub(crate) fn placeholder_line(width: f32, settings: &TextSettings, look: &Look) -> AnyElement {
    let line = settings.size * settings.line_spacing;
    div()
        .w(px(width))
        .h(px(line))
        .flex()
        .items_center()
        .child(
            div()
                .w(px(width.min(settings.size * scale::PLACEHOLDER_EMS)))
                .h(px(line * 0.5))
                .rounded(px(look.pt(radius::S)))
                .bg(rgba(look.chrome.rule)),
        )
        .into_any_element()
}

/// A Guide with no Key yet: what to type, and a Button that shows an example (#223), on the
/// Guide's page.
pub(crate) fn hint_page(
    shell: &Shell,
    tab: TabId,
    text_: &str,
    action: &str,
    run: (&'static str, Value),
    look: &Look,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let button = components::button(
        SharedString::from(format!("hint-{}", tab.0)),
        action.to_string(),
        look,
    )
    .on_click(cx.listener(move |this, _, _, cx| {
        this.session_mut().workspace.user_focused(tab);
        this.run_in(cx, run.0, &run.1);
    }));
    shell
        .guide_frame(look)
        .child(
            components::empty_state(text_.to_string(), button, look).test_text(text_.to_string()),
        )
        .into_any_element()
}

/// The ⋯ menu's Guide part of a Guide Tab (the egui `guide_menu`): each section shown or
/// hidden, then Reset arrangement; both apply to every Guide of the kind. Each item: its
/// label, whether it is checked (`None`: an action), and the command it runs.
pub fn guide_menu_items(
    session: &obs_engine::Session,
    guide: Guide,
) -> Vec<(String, Option<bool>, &'static str, Value)> {
    let arrangement = session.guides.arrangement(guide);
    let mut items: Vec<(String, Option<bool>, &'static str, Value)> = arrangement
        .sections
        .iter()
        .map(|p| {
            (
                p.section.title().to_string(),
                Some(!p.hidden),
                "guide.hide_section",
                json!({ "guide": guide.id(), "section": p.section.id(), "hidden": !p.hidden }),
            )
        })
        .collect();
    items.push((
        RESET_ARRANGEMENT.to_string(),
        None,
        "guide.reset_arrangement",
        json!({ "guide": guide.id() }),
    ));
    items
}

/// Tests (#499's review): how often a long list's rows were chosen again because the viewport's
/// size or the scroll offset was not the one they had been chosen by ([`RowPlaces::record`],
/// Word by word's own check).
#[cfg(feature = "test-support")]
pub mod observed {
    use std::cell::Cell;

    thread_local! {
        static RECHOSEN: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn note_rechoose() {
        RECHOSEN.set(RECHOSEN.get() + 1);
    }

    /// The frames asked for since the last call, each because a list's rows were chosen by
    /// another viewport size or offset than the one laid out.
    pub fn take_rechosen() -> usize {
        RECHOSEN.replace(0)
    }
}

#[cfg(test)]
mod tests {
    use obs_reading::TonePalette;

    use super::*;
    use crate::tokens::{DARK, HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, LIGHT};

    /// Set one colour of a palette.
    type Fade = fn(&mut TonePalette, obs_engine::Rgb);

    /// A page's text reads on the chrome's surface only when every colour it is drawn in does:
    /// its ink, its links, its accent and its verse numbers (#398 review N12). Each Theme's own
    /// Page tone reads there, so its User guide keeps the chrome's surface.
    #[test]
    fn a_pages_text_reads_on_the_chrome_only_in_every_colour() {
        for ch in [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK] {
            let look = Look {
                chrome: ch,
                ..Look::default()
            };
            let tone = if ch.dark {
                obs_engine::PageTone::Dark
            } else {
                obs_engine::PageTone::Paper
            };
            let own = TonePalette::for_theme(tone, ch.high_contrast);
            assert!(text_reads_on_page(&own, &look), "{tone:?} on its Theme");
            let faint = look.chrome.surface;
            let fades: [(&str, Fade); 3] = [
                ("link", |p, c| p.link = c),
                ("accent", |p, c| p.accent = c),
                ("verse number", |p, c| p.verse_number = c),
            ];
            for (what, fade) in fades {
                let mut palette = own;
                fade(&mut palette, faint);
                assert!(!text_reads_on_page(&palette, &look), "{what} unread");
            }
        }
    }

    /// A list of `rows` rows 50 points tall in a scroll area 200 points tall, its place kept
    /// by Passage, as the Cross-references Tool's.
    struct ScrolledList {
        rows: Rc<Cell<usize>>,
        handle: ScrollHandle,
        scroll: Rc<RefCell<PassageScroll>>,
    }

    impl Render for ScrolledList {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.scroll.borrow_mut().restore(&self.handle);
            div().size_full().child(
                div()
                    .id("list")
                    .h(px(200.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.handle)
                    .children((0..self.rows.get()).map(|_| div().h(px(50.0)))),
            )
        }
    }

    /// The #468 fix review's P2: once a Passage's list has its place back, the user's next
    /// scroll is kept. The rows reach the place in the last frame drawn (nothing asks for
    /// another); the user scrolls with no frame between, and the frame that scroll draws does
    /// not set the list back to the place given back.
    #[gpui_kit::test]
    fn a_scroll_right_after_the_place_is_given_back_is_kept(cx: &mut gpui_kit::TestAppContext) {
        let john = Passage::verse(Verse::new(obs_scripture::Book::John, 3, 16));
        let genesis = Passage::verse(Verse::new(obs_scripture::Book::Genesis, 1, 1));
        let rows = Rc::new(Cell::new(20));
        let handle = ScrollHandle::new();
        let scroll = Rc::new(RefCell::new(PassageScroll::default()));
        let (list, cx) = cx.add_window_view(|_, _| ScrolledList {
            rows: Rc::clone(&rows),
            handle: handle.clone(),
            scroll: Rc::clone(&scroll),
        });
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| list.update(cx, |_, cx| cx.notify()));
            cx.run_until_parked();
        };
        draw(cx);
        // John 3:16's list scrolled 600 points down, then Genesis 1:1's shown.
        scroll.borrow_mut().shows(None, john, &handle);
        handle.set_offset(point(px(0.0), px(-600.0)));
        draw(cx);
        scroll.borrow_mut().shows(Some(john), genesis, &handle);
        draw(cx);
        // Back at John 3:16, its rows first shorter than its place (their previews not laid
        // out yet), then all of them.
        rows.set(5);
        scroll.borrow_mut().shows(Some(genesis), john, &handle);
        draw(cx);
        rows.set(20);
        draw(cx);
        assert_eq!(
            handle.offset().y,
            px(-600.0),
            "the place was not given back"
        );
        // The user scrolls up 40 points (the wheel writes the scroll's offset).
        handle.set_offset(point(px(0.0), px(-560.0)));
        draw(cx);
        assert_eq!(handle.offset().y, px(-560.0), "the scroll was undone");
    }

    /// The #501 review's P2 (#502): a page notes what had the keyboard as its frame began
    /// without keeping it. A control of another view that had it, let go by its view, is gone:
    /// the window reports nothing focused, not a control no longer drawn, though the page (a
    /// hidden Tab's) begins no other frame.
    #[gpui_kit::test]
    fn a_page_does_not_keep_the_focus_handle_of_what_had_the_keyboard(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let cx = cx.add_empty_window();
        cx.update(|window, cx| {
            let other = cx.focus_handle();
            window.focus(&other, cx);
            let page = PageScroll::default();
            page.begin(window, cx);
            assert_eq!(window.focused(cx).as_ref(), Some(&other));
            let gone = other.downgrade();
            drop(other);
            assert!(gone.upgrade().is_none(), "the page kept its focus handle");
            assert!(window.focused(cx).is_none());
        });
    }
}
