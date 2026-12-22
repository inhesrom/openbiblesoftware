//! The reading pane on GPUI (#380): a Resource read through `obs-reading`'s [`ReadingView`]
//! (virtualized blocks, the scroll anchor, jumps, the layout workers within
//! [`SYNC_BUDGET`]), painted the way ADR 0004's #372 amendment decides: every glyph our own
//! pipeline laid out is drawn with GPUI's glyph painter (`Window::paint_glyph`), from the same
//! font files registered with GPUI's text system, at our positions.
//!
//! What the egui app's `pane.rs` does, without egui: the Reading column (#209) centred in the
//! pane, scrolling by wheel, trackpad and keyboard at the Scroll speed (#293), keyboard
//! scrolling and jumps easing unless motion is reduced (#225), the scroll bar, and one
//! AccessKit paragraph node per laid block with its Tagged words and references as link
//! children (#19). Highlights, Note markers and Visual filters' matches are drawn with the
//! text (#382, [`crate::marks`]), and the Tab's interlinear lines are laid out under its
//! Tagged words (`ReadingView::set_interlinear`).
//!
//! Selection, copy, Find, the Tagged word under the pointer and the right-click (#381), as the
//! egui pane's `handle_selection` and its overlays: a drag selects, a double-click selects a
//! word and a triple-click a Verse, in `obs-reading`'s document coordinates
//! ([`Selection`]), hit-tested through `obs-layout`'s laid lines ([`ReadingView::pos_at`]), so
//! a selection survives scrolling and works the same in right-to-left Hebrew. The selection
//! and the Find bar's matches ([`crate::find`]) are painted under the glyphs in the Page
//! tone's colours; the Tagged word under the pointer is underlined. The Shell takes what the
//! pane reports (the hovered and clicked word, the right-click) for Word Info's dwell and the
//! context menu ([`crate::context_menu`]).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::base::TestSupportExt;
use gpui_kit::prelude::*;
use gpui_kit::{
    A11ySubtreeBuilder, AnyElement, App, AvailableSpace, Bounds, ClipboardItem, ContentMask,
    Context, DispatchPhase, Element, ElementId, FocusHandle, FontId, Global, GlobalElementId,
    GlyphId, Hsla, InspectorElementId, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollDelta, ScrollEvent, ScrollHandle,
    SharedString, Style, Window, accesskit, div, fill, font, point, px, relative, size,
};
use obs_engine::{NoteDisplay, Session};
use obs_fonts::FaceId;
use obs_layout::{ColorRole, LaidBlock, LaidItem, LaidLine, TextSettings, UnitPos};
use obs_model::SpanKind;
use obs_reading::reading_tokens::{motion, space};
use obs_reading::selection::text_range_rects;
use obs_reading::view::{MARGIN, TextAnchor};
use obs_reading::{
    DocPos, FrameStats, Granularity, Mark, ReadingDoc, ReadingView, SYNC_BUDGET, Selection,
    TonePalette, range_rects, selection_rects,
};
use obs_scripture::Verse;

use crate::drag_drop::WorkspaceDrag;
use crate::filters::{FilterPainter, FilterSource};
use crate::find::FindBar;
use crate::footnotes::FootnoteHit;
use crate::marks::{MarkLayer, NoteMarker};
use crate::tokens::{mark, stroke};

/// How far an arrow key scrolls at a Scroll speed of 1×, in points (the egui pane's
/// `ARROW_STEP`).
pub const ARROW_STEP: f32 = 40.0;

/// How far one wheel line scrolls at a Scroll speed of 1×, in points (egui's
/// `line_scroll_speed` on the desktop, which the egui app scrolls by).
pub const LINE_STEP: f32 = 40.0;

/// The share of the pane's height Page Down, Page Up and Space scroll (the egui pane's).
pub const PAGE_SHARE: f32 = 0.9;

/// The scroll bar's width, and the track the text keeps clear of (the egui pane's
/// `size::SCROLLBAR`).
pub const SCROLLBAR: f32 = 10.0;

/// The thumb's least height, so it can be grabbed in a long Resource.
const THUMB_MIN: f32 = 24.0;

/// How far the pointer moves with the button down before a press is a drag, not a click
/// (egui's `max_click_dist`).
pub const CLICK_SLOP: f32 = 6.0;

/// How far the pointer moves with the button down before GPUI starts a drag (its
/// `DRAG_THRESHOLD`): a press that carries a reference or the selection out of the pane (#216)
/// is no click past it.
const CARRY_SLOP: f32 = 2.0;

/// What a press on the text carries out of the pane when it is dragged (#216; the egui pane's
/// `DragOut`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragOut {
    /// The Scripture reference it went down on: unit and span indexes.
    Reference { unit: usize, span: usize },
    /// The selection it went down inside.
    Selection,
}

/// How long the button may stay down for a press that never moved to be a click (egui's
/// `max_click_duration`): held longer, it does not go to a Scripture reference.
pub const MAX_CLICK_DURATION: std::time::Duration = std::time::Duration::from_millis(800);

/// How fast a selection drag held past the pane's top or bottom edge scrolls: this share of
/// the distance past it, per frame (the egui pane's).
const DRAG_SCROLL: f32 = 0.3;

/// A Tagged word in a pane: its unit and bytes (the egui pane's `WordHit`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordHit {
    pub unit: usize,
    pub range: Range<usize>,
}

impl WordHit {
    /// Its first and last positions, as a document range.
    pub fn span(&self) -> (DocPos, DocPos) {
        (
            DocPos {
                unit: self.unit,
                byte: self.range.start,
            },
            DocPos {
                unit: self.unit,
                byte: self.range.end,
            },
        )
    }
}

/// A move to a place in the text that the engine asked for: a Library search hit's paragraph
/// (`Effect::NavigateText`, #60), a Text-range anchor (`Effect::RevealText`, #64), or where the
/// Tab was scrolled (`Effect::ShowUnit` and a parallel switch's Back, #151 and #176;
/// `Effect::RestoreScroll`, #214). Units are indexes into the document's units. It lands when
/// the pane is next drawn, at its width ([`ReadingPane::jump_later`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextJump {
    /// The line holding `byte` to the top, kept there across relayouts until the user scrolls
    /// (`ReadingView::jump_to_text`).
    Text { unit: usize, byte: usize },
    /// The line holding `byte` to the top (`ReadingView::jump_to_pos`).
    Reveal { unit: usize, byte: usize },
    /// Back to where a view of the document was scrolled, with `verse` its Current location
    /// meanwhile (`ReadingView::restore_text_anchor`).
    Restore {
        at: TextAnchor,
        verse: Option<Verse>,
    },
}

impl TextJump {
    /// The unit and byte it goes to.
    pub fn target(&self) -> (usize, usize) {
        match *self {
            TextJump::Text { unit, byte } | TextJump::Reveal { unit, byte } => (unit, byte),
            TextJump::Restore { at, .. } => (at.unit, at.byte),
        }
    }
}

/// What the jump flash is on (the egui pane's `Flash`).
#[derive(Debug, Clone, PartialEq)]
pub enum Flash {
    /// A Verse's text: where a jump, a Link set's follow, a parallel switch or a revealed
    /// Text-range anchor lands.
    Verse(Verse),
    /// Bytes `range` of unit `unit`: the paragraph a Library search hit goes to
    /// (`Effect::NavigateText`).
    Text { unit: usize, range: Range<usize> },
}

/// The right-click menu asked for on a pane (a right-click, or Shift+F10): what it opens on.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuRequest {
    /// Where it opens, in window points.
    pub at: Point<Pixels>,
    /// The text under the pointer, when it was on the text.
    pub pointer_at: Option<DocPos>,
    /// The Tagged word under the pointer.
    pub word: Option<WordHit>,
    /// The Scripture reference under the pointer: unit and span indexes.
    pub reference: Option<(usize, usize)>,
}

/// The bundled faces `obs-fonts` shapes with, each resolved once to the GPUI font of the same
/// file ([`crate::bundled_fonts`] registers the files): `paint_glyph` then draws the glyph ids
/// our pipeline shaped.
#[derive(Debug, Clone, Default)]
pub struct ReadingFonts(HashMap<FaceId, FontId>);

impl Global for ReadingFonts {}

impl ReadingFonts {
    /// Resolve the bundled faces; the font files must have been added to the text system.
    pub fn resolve(cx: &App) -> Self {
        let faces = FaceId::ALL.iter().map(|&face| {
            let f = match face {
                FaceId::Italic => font("Gentium Plus").italic(),
                FaceId::Bold => font("Gentium Plus").bold(),
                FaceId::BoldItalic => font("Gentium Plus").bold().italic(),
                FaceId::Hebrew => font("Ezra SIL"),
                _ => font("Gentium Plus"),
            };
            (face, cx.text_system().resolve_font(&f))
        });
        Self(faces.collect())
    }

    /// The GPUI font that draws `face`'s glyph ids. `None` for a face loaded from the computer
    /// (#138): its file is not registered with GPUI yet, and another face's glyphs would be the
    /// wrong ones.
    pub fn get(&self, face: FaceId) -> Option<FontId> {
        self.0.get(&face).copied()
    }

    /// A face loaded from the computer is drawn by GPUI font `id`, the one that measures as it
    /// does (View → Fonts, #396: `fonts::gpui_font_for`).
    pub fn insert(&mut self, face: FaceId, id: FontId) {
        self.0.insert(face, id);
    }

    /// A face loaded from the computer was unloaded.
    pub fn remove(&mut self, face: FaceId) {
        if !face.is_bundled() {
            self.0.remove(&face);
        }
    }
}

/// Register the reading fonts' GPUI ids; [`crate::install`] calls it after adding the files.
pub fn install(cx: &mut App) {
    let fonts = ReadingFonts::resolve(cx);
    cx.set_global(fonts);
}

fn hsla(c: obs_engine::Rgb) -> Hsla {
    crate::tokens::rgba(c).into()
}

/// The Page-tone palette the Session's appearance asks for, in a Look whose chrome is dark or
/// not (Auto follows it), as the egui app's `Palette` is chosen.
pub fn palette_for(session: &Session, look: &crate::theme::Look) -> TonePalette {
    let tone = match session.appearance.page_tone {
        obs_engine::PageTone::Auto if look.chrome.dark => obs_engine::PageTone::Dark,
        obs_engine::PageTone::Auto => obs_engine::PageTone::Paper,
        t => t,
    };
    TonePalette::for_theme(tone, look.chrome.high_contrast)
}

/// Resource `resource` of `session`'s library, opened for reading, with its Text settings.
pub fn open_doc(
    session: &Session,
    resource: &str,
) -> Result<(Arc<ReadingDoc>, TextSettings), String> {
    let entry = session
        .library
        .get(resource)
        .ok_or_else(|| format!("{resource} is not in the library"))?;
    #[cfg(feature = "test-support")]
    crate::comparison::count_resource_read();
    let doc = ReadingDoc::open(&entry.path).map_err(|e| format!("{resource}: {e}"))?;
    Ok((Arc::new(doc), session.text_settings_of(resource)))
}

/// One Resource read in a pane.
pub struct ReadingPane {
    resource: String,
    view: ReadingView,
    palette: TonePalette,
    scroll_speed: f32,
    /// The Interface size's zoom (#137): the text, the pane's margins, its scroll bar and a
    /// wheel line's and an arrow key's step are that much larger, as egui's `zoom_factor` draws
    /// its points.
    zoom: f32,
    reduce_motion: bool,
    focus: FocusHandle,
    started: Instant,
    /// The last frame's viewport height, for Page Down.
    height: f32,
    /// The thumb is being dragged: the left button went down in the scroll bar's track and has
    /// not come up, over the pane or outside it.
    dragging: bool,
    /// The pane was drawn since the Shell last asked ([`Self::take_drawn`]): a pane not shown
    /// (a Tab behind another in its Panel) is never asked where it is, so it never lays out
    /// outside a frame's budget.
    drawn: bool,
    /// What [`Self::take_drawn`] last found.
    was_drawn: bool,
    /// The user scrolled the pane (wheel, keys, scroll bar) since the Shell last asked
    /// ([`Self::take_user_moved`]).
    user_moved: bool,
    /// The pane's bounds as last drawn, in window points.
    bounds: Bounds<Pixels>,
    /// What the last frame cost.
    last_frame: Option<FrameStats>,
    /// First paint that emitted reading glyphs, not just the pane's chrome or placeholders.
    #[cfg(feature = "bench")]
    pub(crate) first_text_paint: std::cell::Cell<Option<std::time::Instant>>,
    #[cfg(feature = "bench")]
    observe_body_size: bool,
    #[cfg(feature = "bench")]
    last_body_paint: std::cell::Cell<Option<(f32, std::time::Instant)>>,
    /// A left press on the text that has not come up: where it went down, and whether it has
    /// moved past [`CLICK_SLOP`] (a drag selecting) since, or past [`CARRY_SLOP`] when it
    /// carries something out of the pane (`carry`).
    pressed: Option<(Point<Pixels>, bool)>,
    /// What the left press carries out of the pane when dragged (#216): it went down on a
    /// Scripture reference or inside the selection. The selection stays as it is.
    carry: Option<DragOut>,
    /// The Tab whose text this is: what is dragged out of it comes from it (#216), and the
    /// text is laid out in its Reading layout (#209). None (a pane of no Tab, About's
    /// attribution): the Reading layout in Settings.
    tab: Option<obs_engine::TabId>,
    /// When that press went down, on the executor's clock.
    pressed_at: Option<Instant>,
    /// Where a selection drag's pointer last was, in window points: over the pane or outside
    /// it (the pane follows the pointer outside its bounds while the button is down).
    drag_at: Option<Point<Pixels>>,
    /// The pointer over the pane, in window points.
    pointer: Option<Point<Pixels>>,
    /// The Tagged word under the pointer (underlined; Word Info follows it after its dwell).
    hovered_word: Option<WordHit>,
    /// The Scripture reference under the pointer: unit and span indexes.
    hovered_reference: Option<(usize, usize)>,
    /// The Tagged word clicked since the Shell last asked (Word Info pins it), and whether
    /// Ctrl or Cmd was held.
    clicked_word: Option<(WordHit, bool)>,
    /// The Scripture reference clicked since the Shell last asked (unit and span indexes; the
    /// Shell goes there), and whether Ctrl or Cmd was held.
    clicked_reference: Option<((usize, usize), bool)>,
    /// The right-click menu asked for since the Shell last asked.
    menu_request: Option<MenuRequest>,
    /// The Tab's Find bar, while it is open (#175).
    find: Option<FindBar>,
    /// A move into the text waiting for the pane to be drawn ([`Self::jump_later`]).
    pending_jump: Option<TextJump>,
    /// The jump flash: what a jump, a follow, a parallel switch or a move into the text landed
    /// on, and when it began on the executor's clock. It fades out over [`motion::FLASH`];
    /// with motion reduced it holds, then goes at once (#225).
    flash: Option<(Flash, Instant)>,
    /// Wakes the pane when a held (Reduce motion) flash is over.
    flash_timer: Option<gpui_kit::Task<()>>,
    /// The Tab shows its Footnote markers (`view.footnote_markers`, #208).
    footnote_markers: bool,
    /// The Footnote markers in view as the last frame laid them out, in window points.
    markers: Vec<FootnoteHit>,
    /// Each marker's keyboard focus, by its place: kept while it is in view or has the
    /// keyboard, so Tab reaches the markers in text order, after the pane.
    marker_focus: HashMap<MarkerKey, FocusHandle>,
    /// The Footnote marker under the pointer.
    hovered_footnote: Option<FootnoteHit>,
    /// The Footnote marker clicked (or Enter or Space pressed on it) since the Shell last
    /// asked, and whether the keyboard did it.
    clicked_footnote: Option<(FootnoteHit, bool)>,
    /// The Footnote marker the left button went down on: a click if it comes up on it.
    pressed_marker: Option<FootnoteHit>,
    /// The Highlights and Notes it shows, oldest first (#382), as the Shell last gave them.
    marks: Arc<Vec<Mark>>,
    note_display: NoteDisplay,
    /// The margin column as last drawn; absent in Icons, Hidden and narrow panes.
    note_margin: Option<Bounds<Pixels>>,
    /// Document positions before and after the effective scroll input since the last draw.
    margin_viewport_scroll: std::cell::Cell<Option<(f64, f64)>>,
    /// Only a glide started by the Bible's keyboard scroll handler.
    margin_key_glide: std::cell::Cell<bool>,
    margin_text: Option<Arc<crate::note_margin::CardTexts>>,
    margin_context: Option<crate::note_margin::MarginContext>,
    pub(crate) margin_layouts: std::cell::RefCell<crate::note_margin::CardLayouts>,
    pub(crate) margin_measurement_pending: std::cell::Cell<bool>,
    pub(crate) margin_card_focus: crate::note_margin::MarginFocus,
    pub(crate) margin_placement: std::cell::RefCell<Option<crate::note_margin::MarginPlacement>>,
    /// The margin cards as last drawn, each Note's id and its card clipped, in window points:
    /// a press on one is the card's, not the text's (egui's card body and chevron take the
    /// click).
    margin_cards: Vec<(String, Bounds<Pixels>)>,
    /// The Note editor of the card the margin edits (#513).
    pub(crate) margin_editor: Option<crate::note_margin::MarginEditor>,
    /// The last press on a margin card's text that was on a link, until the next press or
    /// release over the pane: its click is the link's (`notes::card_click`).
    pub(crate) margin_link_press: Option<crate::notes::LinkPress>,
    /// That press, taken by its release over the pane (in the capture phase): the card's text,
    /// or else the pane, follows the link if neither the link's button nor the card's text was
    /// drawn through the click to take it (the text laid out again after the press saved it
    /// from another editor).
    pub(crate) margin_link_click: Option<crate::notes::LinkPress>,
    expanded_margin_notes: HashMap<String, crate::note_margin::ExpandedCard>,
    /// The Tab's Visual filters' matches (#211).
    filters: FilterPainter,
    /// What the last frame drew of the Marks and filters: its Note markers are hovered and
    /// clicked.
    mark_layer: MarkLayer,
    /// The selection toolbar shows over this pane's selection: from a selection made until
    /// the next press, right-click or Esc.
    toolbar: bool,
    /// The Note marker under the pointer (its preview shows).
    hovered_note: Option<NoteMarker>,
    /// The Note marker clicked since the Shell last asked, and whether Ctrl or Cmd was held.
    clicked_note: Option<(String, bool)>,
}

/// What the pointer is on ([`ReadingPane::hover_state`]).
type HoverState = (
    Option<WordHit>,
    Option<(usize, usize)>,
    Option<MarkerKey>,
    Option<String>,
);

/// A Footnote marker's place: its unit, its anchor in the unit, its note.
type MarkerKey = (usize, usize, obs_model::UnitId);

fn marker_key(m: &FootnoteHit) -> MarkerKey {
    (m.unit, m.anchor, m.note.clone())
}

impl ReadingPane {
    /// A pane over `doc`, with `settings`.
    pub fn with_doc(doc: Arc<ReadingDoc>, settings: TextSettings, cx: &mut Context<Self>) -> Self {
        let resource = doc.manifest.resource_id.clone();
        Self {
            resource,
            view: ReadingView::new(doc, settings),
            palette: TonePalette::for_theme(obs_engine::PageTone::Paper, false),
            scroll_speed: 1.0,
            zoom: 1.0,
            reduce_motion: true,
            // Tab reaches the pane, so the keyboard can scroll it without a click.
            focus: cx.focus_handle().tab_stop(true),
            started: Instant::now(),
            height: 0.0,
            dragging: false,
            drawn: false,
            was_drawn: false,
            user_moved: false,
            bounds: Bounds::default(),
            last_frame: None,
            #[cfg(feature = "bench")]
            first_text_paint: std::cell::Cell::new(None),
            #[cfg(feature = "bench")]
            observe_body_size: false,
            #[cfg(feature = "bench")]
            last_body_paint: std::cell::Cell::new(None),
            pressed: None,
            carry: None,
            tab: None,
            pressed_at: None,
            drag_at: None,
            pointer: None,
            hovered_word: None,
            hovered_reference: None,
            clicked_word: None,
            clicked_reference: None,
            menu_request: None,
            find: None,
            pending_jump: None,
            flash: None,
            flash_timer: None,
            footnote_markers: true,
            markers: Vec::new(),
            marker_focus: HashMap::new(),
            hovered_footnote: None,
            clicked_footnote: None,
            pressed_marker: None,
            marks: Arc::new(Vec::new()),
            note_display: NoteDisplay::default(),
            note_margin: None,
            margin_viewport_scroll: Default::default(),
            margin_key_glide: Default::default(),
            margin_text: None,
            margin_context: None,
            margin_layouts: Default::default(),
            margin_measurement_pending: Default::default(),
            margin_card_focus: Default::default(),
            margin_placement: Default::default(),
            margin_cards: Vec::new(),
            margin_editor: None,
            margin_link_press: None,
            margin_link_click: None,
            expanded_margin_notes: Default::default(),
            filters: FilterPainter::default(),
            mark_layer: MarkLayer::default(),
            toolbar: false,
            hovered_note: None,
            clicked_note: None,
        }
    }

    /// Show the Footnote markers or not (the Tab's `view.footnote_markers`); applied with the
    /// next [`Self::sync`].
    pub fn set_footnote_markers(&mut self, on: bool) {
        self.footnote_markers = on;
    }

    /// The Footnote markers in view, as the last frame laid them out (in window points).
    pub fn footnote_markers(&self) -> &[FootnoteHit] {
        &self.markers
    }

    /// The Footnote marker under the pointer.
    pub fn hovered_footnote(&self) -> Option<&FootnoteHit> {
        self.hovered_footnote.as_ref()
    }

    /// The Footnote marker with the keyboard.
    pub fn focused_footnote(&self, window: &Window) -> Option<&FootnoteHit> {
        self.markers.iter().find(|m| {
            self.marker_focus
                .get(&marker_key(m))
                .is_some_and(|h| h.is_focused(window))
        })
    }

    /// The Footnote marker clicked (or activated from the keyboard, `true`) since this was
    /// last asked.
    pub fn take_clicked_footnote(&mut self) -> Option<(FootnoteHit, bool)> {
        self.clicked_footnote.take()
    }

    /// Footnote marker `m`'s keyboard focus, while it is in view.
    pub fn marker_focus(&self, m: &FootnoteHit) -> Option<FocusHandle> {
        self.marker_focus.get(&marker_key(m)).cloned()
    }

    /// Whether window point `p` is on a margin card as last drawn.
    fn on_margin_card(&self, p: Point<Pixels>) -> bool {
        self.margin_cards.iter().any(|(_, b)| b.contains(&p))
    }

    /// The margin cards as last drawn: each Note's id and its card, clipped, in window points.
    pub fn margin_cards(&self) -> &[(String, Bounds<Pixels>)] {
        &self.margin_cards
    }

    /// The Note editor of the card the margin edits, if it is made.
    pub fn margin_editor(&self) -> Option<&gpui_kit::Entity<crate::note_editor::NoteEditor>> {
        self.margin_editor.as_ref().map(|m| &m.editor)
    }

    /// The Footnote marker at window point `p`, with [`mark::HIT_SLOP`] round it.
    fn marker_at(&self, p: Point<Pixels>) -> Option<&FootnoteHit> {
        self.markers
            .iter()
            .find(|m| m.rect.dilate(px(mark::HIT_SLOP)).contains(&p))
    }

    /// Flash `verse` (the Resource's own numbering), from `now` on the executor's clock: where
    /// a jump, a Link set's follow or a parallel switch lands (the egui Shell's `t.flash`).
    pub fn flash(&mut self, verse: Verse, now: Instant) {
        self.flash_on(Flash::Verse(verse), now);
    }

    /// Flash `flash` from `now` on the executor's clock.
    pub fn flash_on(&mut self, flash: Flash, now: Instant) {
        self.flash = Some((flash, now));
        self.flash_timer = None;
    }

    /// The flash goes at once.
    pub fn end_flash(&mut self) {
        self.flash = None;
        self.flash_timer = None;
    }

    /// What the flash is on, while it shows.
    pub fn flashing(&self) -> Option<&Flash> {
        self.flash.as_ref().map(|(f, _)| f)
    }

    /// Show `marks` (the Highlights and Notes in this Resource, oldest first) with the Tab's
    /// Note display (#210): Hidden draws no Notes. The text leaves room for each Note marker
    /// shown (#305).
    pub fn set_marks(&mut self, marks: &Arc<Vec<Mark>>, display: NoteDisplay) {
        let shown = match display {
            NoteDisplay::Hidden if marks.iter().any(|m| m.kind.is_note()) => {
                Arc::new(crate::marks::shown(marks, display))
            }
            _ => Arc::clone(marks),
        };
        self.view.set_note_ends(crate::marks::note_ends(&shown));
        self.marks = shown;
        self.note_display = display;
    }

    pub(crate) fn set_margin_text(
        &mut self,
        text: Option<Arc<crate::note_margin::CardTexts>>,
        context: crate::note_margin::MarginContext,
    ) {
        if let Some(cards) = &text
            && !self
                .margin_text
                .as_ref()
                .is_some_and(|prior| Arc::ptr_eq(prior, cards))
        {
            // The cache holds all margin Notes, not just the ones drawn. Keep the
            // expansion of a scrolled-away Note, but release layouts of deleted Notes.
            self.expanded_margin_notes
                .retain(|id, _| cards.contains_key(id));
            self.margin_layouts.borrow_mut().retain_requests(cards);
        } else if text.is_none() && self.margin_text.is_some() {
            self.suspend_margin_layout();
        }
        self.margin_context = (text.is_some() || context.hovered_link.is_some()).then_some(context);
        self.margin_text = text;
    }

    pub(crate) fn margin_context(&self) -> Option<&crate::note_margin::MarginContext> {
        self.margin_context.as_ref()
    }

    /// Whether the worker has Note margin text still to lay out.
    pub fn margin_layout_pending(&self) -> bool {
        self.margin_measurement_pending.get() || self.margin_layouts.borrow().has_pending()
    }

    pub(crate) fn suspend_margin_layout(&self) {
        self.clear_margin_scroll();
        self.margin_measurement_pending.set(false);
        self.margin_layouts.borrow_mut().suspend();
    }

    pub(crate) fn expanded_margin_note(
        &self,
        id: &str,
    ) -> Option<&crate::note_margin::ExpandedCard> {
        self.expanded_margin_notes.get(id)
    }

    pub(crate) fn margin_note_scroll(&self, id: &str) -> Option<&ScrollHandle> {
        self.expanded_margin_note(id).map(|card| &card.scroll)
    }

    pub(crate) fn toggle_margin_note(&mut self, id: &str) {
        if self.expanded_margin_notes.remove(id).is_some() {
            if let Some(card) = self.margin_text.as_ref().and_then(|cards| cards.get(id)) {
                self.margin_layouts.borrow_mut().collapse(card);
            }
        } else {
            self.expanded_margin_notes
                .insert(id.into(), crate::note_margin::ExpandedCard::default());
        }
    }

    /// The Note margin's bounds, in window points, if the last frame made room for it.
    pub fn note_margin_bounds(&self) -> Option<Bounds<Pixels>> {
        self.note_margin
    }

    fn record_margin_viewport_scroll(&self, before: f64, after: f64) {
        if before != after {
            let start = self
                .margin_viewport_scroll
                .get()
                .map_or(before, |(start, _)| start);
            self.margin_viewport_scroll.set(Some((start, after)));
        }
    }

    /// Consume the net movement attributable to scrolling since the last draw.
    pub(crate) fn take_margin_viewport_scroll(&self) -> bool {
        self.margin_viewport_scroll
            .take()
            .is_some_and(|(start, end)| start != end)
    }

    fn clear_margin_scroll(&self) {
        self.margin_viewport_scroll.set(None);
        self.margin_key_glide.set(false);
    }

    fn advance_view_clock(&mut self, now: f64) {
        let before = self
            .margin_key_glide
            .get()
            .then(|| self.view.shown_position());
        self.view.set_clock(now);
        if let Some(before) = before {
            let after = self.view.shown_position();
            self.record_margin_viewport_scroll(before, after);
            self.margin_key_glide.set(self.view.is_gliding());
        }
    }

    /// The Page tone's palette it draws in.
    pub fn palette(&self) -> TonePalette {
        self.palette
    }

    /// The Marks it shows, oldest first.
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// Match the Tab's Visual filters with `wanted`'s source (none: no filters), when its key
    /// differs from the one matched so far (#211).
    pub fn set_filters(&mut self, wanted: Option<(u64, FilterSource)>) {
        // The matches are for these filters in this document.
        let doc_key = Arc::as_ptr(&self.view.doc) as usize as u64;
        self.filters
            .set(wanted.map(|(key, source)| (key ^ doc_key.rotate_left(17), source)));
    }

    /// The Visual filters' painter.
    pub fn filters(&self) -> &FilterPainter {
        &self.filters
    }

    /// What the last frame drew of the Marks and the Visual filters.
    pub fn mark_layer(&self) -> &MarkLayer {
        &self.mark_layer
    }

    /// Whether the selection toolbar shows over the selection.
    pub fn toolbar(&self) -> bool {
        self.toolbar
            && self
                .view
                .selection
                .is_some_and(|s| has_text(&self.view, &s))
    }

    /// Hide the selection toolbar (an action ran from it, or Esc).
    pub fn hide_toolbar(&mut self) {
        self.toolbar = false;
    }

    /// The Note marker under the pointer.
    pub fn hovered_note(&self) -> Option<&NoteMarker> {
        self.hovered_note.as_ref()
    }

    /// The Note marker clicked since this was last asked, and whether Ctrl or Cmd was held.
    pub fn take_clicked_note(&mut self) -> Option<(String, bool)> {
        self.clicked_note.take()
    }

    /// The selection's rectangles in window points, as the last frame drew them (the
    /// selection toolbar sits above them).
    pub fn selection_bounds(&self) -> Option<Bounds<Pixels>> {
        let sel = self.view.selection.filter(|s| has_text(&self.view, s))?;
        let [ox, oy] = self.view.text_origin;
        let height = f32::from(self.bounds.size.height);
        selection_rects(&self.view, &sel, height)
            .into_iter()
            .map(|[x0, y0, x1, y1]| Bounds {
                origin: point(px(ox + x0), px(oy + y0)),
                size: size(px((x1 - x0).max(0.0)), px((y1 - y0).max(0.0))),
            })
            .reduce(|a, b| a.union(&b))
    }

    /// The selection, if any.
    pub fn selection(&self) -> Option<Selection> {
        self.view.selection
    }

    /// The Tagged word under the pointer.
    pub fn hovered_word(&self) -> Option<&WordHit> {
        self.hovered_word.as_ref()
    }

    /// The Scripture reference under the pointer: unit and span indexes.
    pub fn hovered_reference(&self) -> Option<(usize, usize)> {
        self.hovered_reference
    }

    /// Where the pointer is over the pane, in window points.
    pub fn pointer(&self) -> Option<Point<Pixels>> {
        self.pointer
    }

    /// The Tagged word clicked since this was last asked, and whether Ctrl or Cmd was held.
    pub fn take_clicked_word(&mut self) -> Option<(WordHit, bool)> {
        self.clicked_word.take()
    }

    /// The Scripture reference clicked since this was last asked (unit and span indexes), and
    /// whether Ctrl or Cmd was held.
    pub fn take_clicked_reference(&mut self) -> Option<((usize, usize), bool)> {
        self.clicked_reference.take()
    }

    /// The right-click menu asked for since this was last asked.
    pub fn take_menu_request(&mut self) -> Option<MenuRequest> {
        self.menu_request.take()
    }

    /// The Find bar, while it is open.
    pub fn find(&self) -> Option<&FindBar> {
        self.find.as_ref()
    }

    pub fn find_mut(&mut self) -> Option<&mut FindBar> {
        self.find.as_mut()
    }

    /// Open the Find bar (`tab.find`, Ctrl+F) with `text`, else the selection if it is short and
    /// on one line, else what it had; the keyboard goes into its field.
    pub fn open_find(&mut self, text: Option<String>) {
        let selection = crate::find::selection_text(&self.view);
        let bar = self.find.get_or_insert_with(FindBar::default);
        if let Some(text) = text.or(selection) {
            bar.text = text;
        }
        bar.focus = true;
    }

    /// Step the Find bar to its next match, or its previous one.
    pub fn step_find(&mut self, forward: bool) {
        if let Some(bar) = self.find.as_mut() {
            bar.step = Some(forward);
        }
    }

    /// Close the Find bar; its matches go.
    pub fn close_find(&mut self) {
        self.find = None;
    }

    /// A window point in the text's coordinates: from the text's left edge and the viewport
    /// top.
    fn text_point(&self, p: Point<Pixels>) -> (f32, f32) {
        let [ox, oy] = self.view.text_origin;
        (f32::from(p.x) - ox, f32::from(p.y) - oy)
    }

    /// The document position at window point `p`, its height clamped into the pane (a drag
    /// above or below it selects to the text at its edge).
    fn pos_at(&mut self, p: Point<Pixels>) -> Option<DocPos> {
        let (x, y) = self.text_point(p);
        let height = f32::from(self.bounds.size.height);
        self.view.pos_at(x, y.clamp(0.0, (height - 1.0).max(0.0)))
    }

    /// The Tagged word at window point `p`, when its block is laid out.
    fn word_at(&self, p: Point<Pixels>) -> Option<WordHit> {
        self.word_or_cell_at(p).map(|(w, _)| w)
    }

    /// The Tagged word at window point `p`, on its text or on one of its interlinear lines
    /// (#143: a line stands for its whole word), and whether it is on a line.
    fn word_or_cell_at(&self, p: Point<Pixels>) -> Option<(WordHit, bool)> {
        let (x, y) = self.text_point(p);
        let (unit, pos) = self.view.hit_in_unit_at(x, y)?;
        let (byte, on_cell) = match pos {
            UnitPos::Text(byte) => (byte, false),
            UnitPos::Object {
                anchor,
                object: obs_layout::InlineObject::InterlinearCell { .. },
            } => (anchor, true),
            UnitPos::Object { .. } => return None,
        };
        let (range, _) = self.view.doc.tagged_word_at(unit, byte)?;
        Some((WordHit { unit, range }, on_cell))
    }

    /// The left button went down on the text at `now`, the `count`th click in a row: one
    /// starts a selection there (or, on a Scripture reference or inside the selection, a drag
    /// that carries it out of the pane, #216), two select the word, three the Verse (the egui
    /// pane's `handle_selection`).
    pub fn press(&mut self, p: Point<Pixels>, count: usize, now: Instant) {
        self.drag_at = None;
        self.carry = None;
        self.pressed_at = Some(now);
        // A Footnote marker is a control of its own (#208): a click on it (down and up on it)
        // pins its popover.
        if let Some(m) = self.marker_at(p).cloned() {
            self.pressed = None;
            self.pressed_marker = Some(m);
            return;
        }
        self.toolbar = false;
        let Some(at) = self.pos_at(p) else {
            return;
        };
        if count >= 2 {
            self.pressed = None;
            let sel = Selection {
                anchor: at,
                head: at,
                granularity: if count >= 3 {
                    Granularity::Verse
                } else {
                    Granularity::Word
                },
            };
            self.view.selection = Some(sel);
            self.made_selection();
            return;
        }
        self.carry = self.carry_at(p);
        self.pressed = Some((p, false));
    }

    /// What a press at window point `p` carries out of the pane (the egui pane's
    /// `drag_out_at`): the Scripture reference there, else the selection when the text exactly
    /// under `p` is in it (not the nearest caret: the right half of a selection's last glyph
    /// is in it, the margin beside it is not); `None` selects as usual.
    fn carry_at(&self, p: Point<Pixels>) -> Option<DragOut> {
        if !self.bounds.contains(&p) {
            return None;
        }
        let (x, y) = self.text_point(p);
        if let Some((unit, span)) = self.view.reference_at(x, y) {
            return Some(DragOut::Reference { unit, span });
        }
        let sel = self.view.selection.filter(|s| has_text(&self.view, s))?;
        let (unit, hit) = self.view.hit_in_unit_at(x, y)?;
        let byte = match hit {
            UnitPos::Text(b) => b,
            UnitPos::Object { anchor, .. } => anchor,
        };
        sel.contains(&self.view.doc, DocPos { unit, byte })
            .then_some(DragOut::Selection)
    }

    /// Make this pane Tab `tab`'s text: what is dragged out of it comes from that Tab, and
    /// [`Self::sync`] lays it out in that Tab's Reading layout.
    pub fn set_tab(&mut self, tab: obs_engine::TabId) {
        self.tab = Some(tab);
    }

    /// What the press down now carries out of the pane as it is dragged (#216; the egui
    /// Shell's `text_drag_started`): the reference it went down on, with its first Passage in
    /// the Standard versification, or the selected text, from this pane's Tab. `None` for a
    /// press that selects (or is on the scroll bar), and in a pane of no Tab.
    pub fn carried(&self) -> Option<crate::drag_drop::Dragged> {
        use crate::drag_drop::Dragged;
        self.pressed?;
        let from = self.tab?;
        let doc = &self.view.doc;
        let bible = (doc.manifest.resource_type == obs_model::ResourceType::Bible)
            .then(|| doc.manifest.resource_id.clone());
        match self.carry? {
            DragOut::Reference { unit, span } => Some(Dragged::Reference {
                passage: crate::references::first_target(doc, unit, span).map(|(p, _)| p),
                label: crate::drag_drop::reference_label(doc, unit, span),
                from,
                bible,
            }),
            DragOut::Selection => {
                let sel = self.view.selection?;
                let text = obs_reading::selected_text(doc, &sel);
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                (!text.is_empty()).then_some(Dragged::Text { text, from, bible })
            }
        }
    }

    /// The pointer moved to `p` (over the pane or outside it) with the left button down: past
    /// [`CLICK_SLOP`] the press is a drag, and the selection runs from where it went down to
    /// here. Held past the pane's top or bottom edge, the text scrolls each frame
    /// ([`Self::drag_scroll`]). A press that carries something out of the pane (#216) leaves
    /// the selection as it is.
    pub fn drag(&mut self, p: Point<Pixels>) {
        let Some((from, moved)) = self.pressed else {
            return;
        };
        if self.carry.is_some() {
            let (dx, dy) = (f32::from(p.x - from.x), f32::from(p.y - from.y));
            if !moved && dx.hypot(dy) > CARRY_SLOP {
                self.pressed = Some((from, true));
            }
            return;
        }
        if !moved {
            let (dx, dy) = (f32::from(p.x - from.x), f32::from(p.y - from.y));
            if dx.hypot(dy) < CLICK_SLOP {
                return;
            }
            self.pressed = Some((from, true));
            self.view.selection = self.pos_at(from).map(Selection::caret);
        }
        self.drag_at = Some(p);
        self.follow_drag();
    }

    /// The selection's head goes to the text at the drag's pointer (at the pane's edge when
    /// the pointer is past it).
    fn follow_drag(&mut self) {
        let Some(p) = self.drag_at else {
            return;
        };
        if let (Some(head), Some(sel)) = (self.pos_at(p), self.view.selection.as_mut()) {
            sel.head = head;
        }
    }

    /// A selection drag held past the pane's top or bottom edge scrolls, in proportion to the
    /// distance past it, once a frame (the egui pane's). True when it scrolled.
    fn drag_scroll(&mut self) -> bool {
        let (Some((_, true)), Some(p)) = (self.pressed, self.drag_at) else {
            return false;
        };
        let b = self.bounds;
        let (top, bottom) = (b.origin.y, b.origin.y + b.size.height);
        let past = if p.y < top {
            f32::from(p.y - top)
        } else if p.y > bottom {
            f32::from(p.y - bottom)
        } else {
            0.0
        };
        if past == 0.0 {
            return false;
        }
        self.view.scroll_by(past * DRAG_SCROLL);
        self.user_moved = true;
        true
    }

    /// The left button came up outside the pane: a drag (of the thumb or a selection) ends.
    fn release_outside(&mut self) -> bool {
        self.dragging = false;
        self.pressed_marker = None;
        self.drag_at = None;
        self.carry = None;
        self.pressed.take().is_some()
    }

    /// A selection was made: the selection toolbar shows, when it has text.
    fn made_selection(&mut self) {
        if self
            .view
            .selection
            .is_some_and(|s| has_text(&self.view, &s))
        {
            self.toolbar = true;
        }
    }

    /// The left button came up at `p` at `now`, with Ctrl or Cmd held or not (`command`). A
    /// press that never moved is a click: on a Scripture reference it goes there (Ctrl or Cmd:
    /// a new Tab) unless it was held past [`MAX_CLICK_DURATION`]; it clears the selection; on a
    /// Note marker in the text it opens the Note; on an interlinear line it opens its Tagged
    /// word's right-click menu, acting on the whole word (#143, #142); on a Tagged word it is
    /// that word's click (Word Info pins it). A drag let go makes a selection.
    pub fn release(&mut self, p: Point<Pixels>, command: bool, now: Instant) {
        self.drag_at = None;
        let held = self
            .pressed_at
            .take()
            .map(|at| now.saturating_duration_since(at));
        if let Some(m) = self.pressed_marker.take() {
            if self
                .marker_at(p)
                .is_some_and(|at| marker_key(at) == marker_key(&m))
            {
                self.clicked_footnote = Some((m, false));
            }
            return;
        }
        let Some((_, moved)) = self.pressed.take() else {
            return;
        };
        // A drag that carried a reference or the selection out of the pane (#216) leaves it.
        if self.carry.take().is_some() && moved {
            return;
        }
        if moved {
            self.made_selection();
            return;
        }
        // A click on a Scripture reference goes there (the egui pane's `reference_clicked`),
        // whatever else is under it.
        let (x, y) = self.text_point(p);
        if let Some(span) = self.view.reference_at(x, y)
            && held.is_none_or(|h| h <= MAX_CLICK_DURATION)
        {
            self.clicked_reference = Some((span, command));
        }
        // A marker beside a verse number (a Note made in another Resource) only previews, as
        // in egui.
        if let Some(note) = self.mark_layer.note_at(p).filter(|n| !n.at_verse_number) {
            self.view.selection = None;
            self.clicked_note = Some((note.id.clone(), command));
            return;
        }
        match self.word_or_cell_at(p) {
            Some((word, true)) => {
                select_tagged_word_for_menu(&mut self.view, word.span());
                self.menu_request = Some(MenuRequest {
                    at: p,
                    pointer_at: Some(word.span().0),
                    word: Some(word),
                    reference: None,
                });
            }
            hit => {
                self.view.selection = None;
                self.clicked_word = hit.map(|(w, _)| (w, command));
            }
        }
    }

    /// The pointer is at `p` over the pane: the Tagged word and the Scripture reference under
    /// it, from the layout already in view (hover never lays a block out).
    pub fn hover(&mut self, p: Point<Pixels>) {
        self.pointer = Some(p);
        if !self.bounds.contains(&p) {
            self.leave();
            return;
        }
        self.hovered_word = self.word_at(p);
        let (x, y) = self.text_point(p);
        self.hovered_reference = self.view.reference_at(x, y);
        self.hovered_footnote = self.marker_at(p).cloned();
        self.hovered_note = self.mark_layer.note_at(p).cloned();
    }

    /// What the pointer is on: the Tagged word, the reference, the Footnote marker (#208) and
    /// the Note marker (#382).
    fn hover_state(&self) -> HoverState {
        (
            self.hovered_word.clone(),
            self.hovered_reference,
            self.hovered_footnote.as_ref().map(marker_key),
            self.hovered_note.as_ref().map(|n| n.id.clone()),
        )
    }

    /// The pointer left the pane.
    pub fn leave(&mut self) {
        self.pointer = None;
        self.hovered_word = None;
        self.hovered_reference = None;
        self.hovered_footnote = None;
        self.hovered_note = None;
    }

    /// A right-click at `p`: the menu acts on the selection under it, else on the word there
    /// (which becomes the selection), with the Verse and Tagged word there. As in the egui
    /// pane, the position is the text nearest the pointer (`pos_at`), so a click below the
    /// text acts on its last Verse.
    pub fn context_click(&mut self, p: Point<Pixels>) {
        self.toolbar = false;
        self.hover(p);
        let pointer_at = self.pos_at(p);
        if let Some(at) = pointer_at {
            select_for_menu(&mut self.view, at);
        }
        self.menu_request = Some(MenuRequest {
            at: p,
            pointer_at,
            word: self.hovered_word.clone(),
            reference: self.hovered_reference,
        });
    }

    /// Shift+F10: the menu from the keyboard, at the word under the pointer, else on the
    /// selection; with neither, on the Verse at the top of the view, selected so it shows what
    /// the menu is for (the egui Shell's `reading_menu`).
    pub fn keyboard_menu(&mut self) {
        self.toolbar = false;
        if let Some(p) = self.pointer
            && self.word_at(p).is_some()
        {
            self.context_click(p);
            return;
        }
        if !self
            .view
            .selection
            .is_some_and(|s| has_text(&self.view, &s))
        {
            let doc = Arc::clone(&self.view.doc);
            if let Some(verse) = self.view.current_location() {
                self.view.selection = verse_selection(&doc, verse);
            }
        }
        let b = self.bounds;
        let at = point(b.origin.x + px(space::XXXL), b.origin.y + px(space::XXXL));
        self.menu_request = Some(MenuRequest {
            at,
            pointer_at: None,
            word: None,
            reference: None,
        });
    }

    /// What Copy puts on the clipboard: the selection with its reference and the Resource's
    /// abbreviation (`obs-reading`'s `copy_text`); `None` with nothing selected.
    pub fn copy_text(&self) -> Option<String> {
        let sel = self
            .view
            .selection
            .filter(|s| !s.is_empty() || s.granularity != Granularity::Grapheme)?;
        Some(self.view.copy_text(&sel))
    }

    pub fn resource(&self) -> &str {
        &self.resource
    }

    pub fn view(&self) -> &ReadingView {
        &self.view
    }

    pub fn view_mut(&mut self) -> &mut ReadingView {
        &mut self.view
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Opt into recording actual glyph sizes for the text-size benchmark.
    #[cfg(feature = "bench")]
    pub fn observe_body_size(&mut self) {
        self.observe_body_size = true;
    }

    /// Size and draw time of the first visible body glyph in the pane's last paint.
    /// This is the laid glyph's size, not the current Text size setting.
    #[cfg(feature = "bench")]
    pub fn last_body_paint(&self) -> Option<(f32, std::time::Instant)> {
        self.last_body_paint.get()
    }

    /// What the last frame cost: its synchronous layout, and the blocks still placeholders.
    pub fn last_frame(&self) -> Option<&FrameStats> {
        self.last_frame.as_ref()
    }

    /// The pane's bounds as last drawn, in window points.
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    /// Whether the pane was drawn since the Shell last asked ([`Self::take_drawn`]).
    pub(crate) fn drawn(&self) -> bool {
        self.drawn
    }

    /// Whether the pane was drawn since this was last asked.
    pub(crate) fn take_drawn(&mut self) -> bool {
        self.was_drawn = std::mem::take(&mut self.drawn);
        self.was_drawn
    }

    /// Whether the pane was drawn in the frame before this one (as [`Self::take_drawn`] last
    /// found): a pane not shown (a Tab behind another) shows no Footnote popover.
    pub fn was_drawn(&self) -> bool {
        self.was_drawn
    }

    /// Whether the user scrolled the pane since this was last asked.
    pub(crate) fn take_user_moved(&mut self) -> bool {
        std::mem::take(&mut self.user_moved)
    }

    /// The Session's state the pane draws with, each frame: the Resource's Text settings (the
    /// Text size and its own Resource text size) at the Interface size's `zoom`, its Tab's
    /// Reading layout (the egui Shell's `session.reading_layout(tab)`, #209), the Page tone's
    /// palette, the Scroll speed and whether motion is reduced. New settings lay the text out
    /// again with the Current location kept ([`ReadingView::set_settings`]).
    pub fn sync(
        &mut self,
        session: &Session,
        palette: TonePalette,
        reduce_motion: bool,
        zoom: f32,
    ) {
        let mut settings = session.text_settings_of(&self.resource);
        settings.size *= zoom;
        if let Some(tab) = self.tab {
            settings.layout = session.reading_layout(tab);
        }
        self.zoom = zoom;
        settings.footnote_markers = self.footnote_markers;
        self.view.set_settings(settings);
        self.palette = palette;
        self.scroll_speed = session.appearance.scroll_speed;
        self.reduce_motion = reduce_motion;
    }

    /// The scroll bar's width at the Interface size.
    fn scroll_bar_width(&self) -> f32 {
        SCROLLBAR * self.zoom
    }

    /// Set the Scroll speed and motion directly (a pane drawn without a Session).
    pub fn set_motion(&mut self, scroll_speed: f32, reduce_motion: bool) {
        self.scroll_speed = scroll_speed;
        self.reduce_motion = reduce_motion;
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Jump to `verse` (the Resource's own numbering): its line goes to the top and stays the
    /// Current location until the user scrolls; the block it lands in is laid out at once. It
    /// eases into place unless motion is reduced, as the egui app's jumps do.
    pub fn jump_to(&mut self, verse: Verse) -> bool {
        self.pending_jump = None;
        let now = self.now();
        self.advance_view_clock(now);
        let from = self.view.shown_position();
        let jumped = self.view.jump_to(verse);
        if jumped {
            self.clear_margin_scroll();
            if !self.reduce_motion {
                self.view.glide_from(from, motion::JUMP, motion::ease_out);
            }
        }
        jumped
    }

    /// Follow the rest of the Tab's Link set to `verse` (#19 rule 3), as the egui Shell's
    /// `Effect::Follow`: without laying out on the UI thread. A block not laid out yet shows as
    /// a placeholder, and the follow lands when a worker delivers it, at once; a block laid out
    /// already eases into place unless motion is reduced.
    pub fn follow(&mut self, verse: Verse) -> bool {
        self.pending_jump = None;
        let now = self.now();
        self.advance_view_clock(now);
        let from = self.view.shown_position();
        let followed = self.view.follow(verse);
        if followed {
            self.clear_margin_scroll();
            if !self.reduce_motion && !self.view.is_following() {
                self.view.glide_from(from, motion::JUMP, motion::ease_out);
            }
        }
        followed
    }

    /// Jump to entry `key` of a Lexicon or Dictionary (`ReadingView::jump_to_entry`).
    pub fn jump_to_entry(&mut self, key: &obs_model::Key) -> bool {
        self.pending_jump = None;
        let jumped = self.view.jump_to_entry(key);
        if jumped {
            self.clear_margin_scroll();
        }
        jumped
    }

    /// Jump to a Verse without easing (`ReadingView::jump_to`): the Key a Text range falls back
    /// on.
    pub fn jump_to_now(&mut self, verse: Verse) -> bool {
        self.pending_jump = None;
        let jumped = self.view.jump_to(verse);
        if jumped {
            self.clear_margin_scroll();
        }
        jumped
    }

    /// Move to a place in the text when the pane is next drawn: in its prepaint, at its width,
    /// before the frame is laid out. A pane not shown (a Tab behind another) waits until it is.
    /// It replaces a move still waiting; a later jump, follow or scroll drops it. The block it
    /// lands in is laid out then, at once, as any jump's is (ADR 0004, #19). Returns whether
    /// the place is in the document; if not, nothing waits.
    pub fn jump_later(&mut self, jump: TextJump) -> bool {
        let (unit, byte) = jump.target();
        let found = self.view.doc.block_at(unit, byte).is_some();
        self.pending_jump = found.then_some(jump);
        found
    }

    /// The move into the text waiting for the pane to be drawn.
    pub fn pending_jump(&self) -> Option<TextJump> {
        self.pending_jump
    }

    /// Land the move waiting for this frame. Returns whether one did.
    fn land_pending_jump(&mut self) -> bool {
        let Some(jump) = self.pending_jump.take() else {
            return false;
        };
        let landed = match jump {
            TextJump::Text { unit, byte } => self.view.jump_to_text(unit, byte),
            TextJump::Reveal { unit, byte } => self.view.jump_to_pos(unit, byte),
            TextJump::Restore { at, verse } => self.view.restore_text_anchor(at, verse),
        };
        if landed {
            self.clear_margin_scroll();
        }
        true
    }

    /// Go to a Bible reference typed for this Resource, read in its own Versification.
    pub fn go(&mut self, text: &str) -> Result<Verse, String> {
        let doc = Arc::clone(&self.view.doc);
        let context = self.view.current_location();
        let list = obs_scripture::parse_reference(text, &doc.versification, context)
            .map_err(|e| e.kind.to_string())?;
        let verse = list
            .passages()
            .first()
            .map(|p| p.start())
            .ok_or_else(|| format!("no reference in {text:?}"))?;
        if self.jump_to(verse) {
            Ok(verse)
        } else {
            Err(format!("No section or Verse for {verse} in this Resource"))
        }
    }

    /// Scroll by `dy` points (positive: down the text). An eased scroll (a key with
    /// motion) glides from where the text is drawn.
    fn scroll(&mut self, dy: f32, eased: bool) {
        self.pending_jump = None;
        let now = self.now();
        self.advance_view_clock(now);
        let shown = self.view.shown_position();
        self.view.scroll_by(dy);
        self.user_moved = true;
        if eased && !self.reduce_motion {
            self.view
                .glide_from(shown, motion::SCROLL, motion::ease_in_out);
        }
        self.margin_key_glide.set(self.view.is_gliding());
        let drawn = self.view.shown_position();
        self.record_margin_viewport_scroll(shown, drawn);
    }

    /// A wheel or trackpad scroll event: trackpad points and wheel lines alike at the Scroll
    /// speed (#293). The command key (Ctrl; Cmd on macOS) with the wheel is a zoom, never a
    /// scroll.
    pub fn wheel(&mut self, ev: &ScrollEvent) -> bool {
        self.wheel_distance(ev)
            .is_some_and(|dy| self.scroll_wheel_distance(dy))
    }

    pub(crate) fn scroll_speed(&self) -> f32 {
        self.scroll_speed
    }

    /// Distance after applying Scroll speed, or `None` for command-wheel zoom.
    pub(crate) fn wheel_distance(&self, ev: &ScrollEvent) -> Option<f32> {
        if crate::workspace::command_held(&ev.modifiers) {
            return None;
        }
        let dy = match ev.delta {
            ScrollDelta::Pixels(d) => -f32::from(d.y),
            // A wheel line is points, drawn at the Interface size as egui's are.
            ScrollDelta::Lines(d) => -d.y * LINE_STEP * self.zoom,
        };
        Some(dy * self.scroll_speed)
    }

    /// Apply an already scaled wheel distance, possibly the remainder from a Note card.
    pub(crate) fn scroll_wheel_distance(&mut self, dy: f32) -> bool {
        if dy == 0.0 {
            return false;
        }
        self.scroll(dy, false);
        true
    }

    /// A key: Page Down, Space and Page Up move a page; the arrows a step at the Scroll speed.
    /// They ease unless motion is reduced. With Ctrl, Alt or Cmd held a key is a shortcut
    /// (Ctrl+Page Down is the next chapter, Alt+← is Back, #215), never a scroll.
    pub fn key_with(&mut self, key: &str, modifiers: &gpui_kit::Modifiers) -> bool {
        if modifiers.control || modifiers.alt || modifiers.platform {
            return false;
        }
        self.key(key)
    }

    /// [`Self::key_with`], with no modifier held.
    pub fn key(&mut self, key: &str) -> bool {
        let page = self.height * PAGE_SHARE;
        let arrow = ARROW_STEP * self.zoom * self.scroll_speed;
        let dy = match key {
            "pagedown" | "space" => page,
            "pageup" => -page,
            "down" => arrow,
            "up" => -arrow,
            _ => return false,
        };
        self.scroll(dy, true);
        true
    }

    /// The scroll bar's track and thumb, in pane coordinates (x, y, w, h); `None` when the text
    /// fits.
    fn thumb(&mut self, height: f32, width: f32) -> Option<([f32; 4], f64)> {
        let (pos, total) = self.view.position();
        let height64 = f64::from(height);
        if total <= height64 + 0.5 {
            return None;
        }
        let share = (height64 / total).clamp(0.0, 1.0) as f32;
        let h = (height * share).max(THUMB_MIN * self.zoom).min(height);
        let travel = (height - h).max(0.0);
        let at = (pos / (total - height64).max(1.0)).clamp(0.0, 1.0) as f32;
        let bar = self.scroll_bar_width();
        Some(([width - bar, travel * at, bar, h], total))
    }

    /// Drag the thumb to window point `y`: the position the track's fraction asks for.
    fn drag_to(&mut self, y: Pixels) {
        let bounds = self.bounds;
        let height = f32::from(bounds.size.height);
        if height <= 0.0 {
            return;
        }
        let frac = ((f32::from(y - bounds.origin.y)) / height).clamp(0.0, 1.0);
        let (_, total) = self.view.position();
        self.pending_jump = None;
        let shown = self.view.shown_position();
        self.view.scroll_to_position(f64::from(frac) * total);
        self.margin_key_glide.set(false);
        let target = self.view.position().0;
        self.record_margin_viewport_scroll(shown, target);
        self.user_moved = true;
    }
}

impl ReadingPane {
    /// The Footnote markers in this frame's view, in window points (the pane at `bounds`,
    /// `height` tall), each with its keyboard focus and its note's text. A marker's focus is
    /// kept while it is in view or has the keyboard.
    fn lay_markers(
        &mut self,
        bounds: Bounds<Pixels>,
        height: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<(FootnoteHit, FocusHandle, Option<String>)> {
        let [ox, oy] = self.view.text_origin;
        let resource = self.resource.clone();
        self.markers = (self.view.footnote_markers(height).into_iter())
            .filter_map(|m| {
                let [x0, y0, x1, y1] = m.rect;
                let rect = Bounds::from_corners(
                    point(px(ox + x0), px(oy + y0)),
                    point(px(ox + x1), px(oy + y1)),
                );
                bounds.intersects(&rect).then(|| FootnoteHit {
                    resource: resource.clone(),
                    unit: m.unit,
                    anchor: m.anchor,
                    note: m.note,
                    kind: m.kind,
                    label: m.label,
                    rect,
                })
            })
            .collect();
        let keys: Vec<MarkerKey> = self.markers.iter().map(marker_key).collect();
        self.marker_focus
            .retain(|k, h| keys.contains(k) || h.is_focused(window));
        let doc = Arc::clone(&self.view.doc);
        (self.markers.iter())
            .map(|m| {
                let focus = self
                    .marker_focus
                    .entry(marker_key(m))
                    .or_insert_with(|| cx.focus_handle().tab_stop(true))
                    .clone();
                let note = doc.footnote(&m.note).map(|u| u.text.clone());
                (m.clone(), focus, note)
            })
            .collect()
    }

    /// How strong the jump flash is at `now` (1 at its start), or `None` once it is over. It
    /// fades out unless motion is reduced; then it holds, and a timer wakes the pane when it
    /// goes.
    fn flash_strength(&mut self, now: Instant, cx: &mut Context<Self>) -> Option<f32> {
        let (_, start) = self.flash.as_ref()?;
        let start = *start;
        let age = now.saturating_duration_since(start).as_secs_f64();
        if age >= motion::FLASH {
            self.flash = None;
            self.flash_timer = None;
            return None;
        }
        if !self.reduce_motion {
            return Some(motion::remaining(age, 0.0, motion::FLASH));
        }
        if self.flash_timer.is_none() {
            let left = std::time::Duration::from_secs_f64(motion::FLASH - age);
            self.flash_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }));
        }
        Some(1.0)
    }

    /// The jump flash, the Highlights and Visual filters (into [`Self::mark_layer`]), the Find
    /// matches, the selection and the hovered word's underline in the blocks laid out in a
    /// viewport `height` tall, in window points; `origin` is the text's left edge and the
    /// viewport top.
    fn overlay(&mut self, [ox, oy]: [f32; 2], height: f32, flash: Option<f32>) -> Overlay {
        let to_window = |[x0, y0, x1, y1]: [f32; 4]| Bounds {
            origin: point(px(ox + x0), px(oy + y0)),
            size: size(px((x1 - x0).max(0.0)), px((y1 - y0).max(0.0))),
        };
        let p = &self.palette;
        let mut out = Overlay {
            colors: OverlayColors {
                find_match: hsla(p.find_match),
                search_hit: hsla(p.search_hit),
                find_current: hsla(p.find_current),
                selection: hsla(p.selection),
                underline: hsla(p.underline),
                flash: hsla(p.flash).opacity(flash.unwrap_or(0.0)),
            },
            page: hsla(p.page),
            note_marker: hsla(p.note_marker),
            ..Overlay::default()
        };
        if let (Some((on, _)), Some(_)) = (&self.flash, flash) {
            out.flash = flash_rects(&self.view, on, height)
                .into_iter()
                .map(to_window)
                .collect();
        }
        let text_size = self.view.settings().size;
        // Highlights, Note markers and the Visual filters' matches (#382).
        // No repaint callback: the pane asks for frames while matches are pending.
        let filtered = self.filters.rects(&self.view, height, None);
        let b = self.bounds;
        self.mark_layer = crate::marks::layer(
            &self.view,
            &self.marks,
            &filtered,
            p,
            crate::marks::Room {
                origin: [ox, oy],
                height,
                pane_left: f32::from(b.origin.x),
                track_left: f32::from(b.origin.x + b.size.width) - self.scroll_bar_width(),
            },
        );
        out.marks = self.mark_layer.clone();
        out.grounds = out.marks.backgrounds.clone();
        if let Some(bar) = &self.find {
            for (k, rects) in found_rects(&self.view, bar, height) {
                let current = bar.current == Some(k);
                for r in rects {
                    let r = to_window(text_band(r, text_size));
                    out.found.push((r, current));
                    out.grounds
                        .push((r, if current { p.search_hit } else { p.find_match }));
                }
            }
        }
        if let Some(sel) = self.view.selection {
            out.selection = selection_rects(&self.view, &sel, height)
                .into_iter()
                .map(to_window)
                .collect();
            out.grounds
                .extend(out.selection.iter().map(|r| (*r, p.selection)));
        }
        if let Some(w) = &self.hovered_word {
            // A hairline just above the line's bottom, as the egui pane draws it.
            for [x0, _, x1, y1] in range_rects(&self.view, &[w.span()], height)
                .into_iter()
                .flatten()
            {
                let y = y1 - mark::LINE_MIN;
                out.underline.push(to_window([x0, y, x1, y + stroke::HAIR]));
            }
        }
        out
    }
}

/// Each Footnote marker in view (#208) is a control of its own over the text, so the keyboard
/// reaches it (Tab to it; Enter or Space pins its popover) and a screen reader names it ("Footnote
/// a", "Cross-reference note") and reads its note, as the egui pane's `footnote_markers`. The
/// pointer's hover and click on it are the pane's own ([`ReadingPane::hover`],
/// [`ReadingPane::press`]).
fn marker_elements(
    pane: &gpui_kit::Entity<ReadingPane>,
    markers: Vec<(FootnoteHit, FocusHandle, Option<String>)>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let look = crate::theme::look(cx);
    let ring = crate::tokens::rgba(look.chrome.lapis);
    let ring_width = look.focus_width();
    let mut out = Vec::new();
    for (i, (hit, focus, note)) in markers.into_iter().enumerate() {
        let r = hit.rect.dilate(px(mark::HIT_SLOP)).intersect(&bounds);
        let pane = pane.clone();
        let name = SharedString::from(hit.name());
        let activate = move |cx: &mut App| {
            pane.update(cx, |p, cx| {
                p.clicked_footnote = Some((hit.clone(), true));
                cx.notify();
            });
        };
        let mut el = marker_control(i, name, note, &focus, activate)
            .w(r.size.width)
            .h(r.size.height)
            .cursor_pointer()
            .rounded(px(crate::tokens::radius::XS))
            .focus_visible(move |s| s.border(px(ring_width)).border_color(ring))
            .into_any_element();
        el.prepaint_as_root(
            r.origin,
            size(
                AvailableSpace::Definite(r.size.width),
                AvailableSpace::Definite(r.size.height),
            ),
            window,
            cx,
        );
        out.push(el);
    }
    out
}

/// One Footnote marker's control: a Button named for its Footnote, its note as its
/// description, that `activate`s (pins its popover, the keyboard going into it) on Enter or
/// Space and on a screen reader's click (AccessKit `Click`, VoiceOver's VO+Space), as egui
/// takes "a screen reader's click" as Enter. It has no click listener of its own: the
/// pointer's press and release are the pane's ([`ReadingPane::press`]), and a click listener
/// would fire with them. A listener for `Click` also keeps GPUI from turning the screen
/// reader's click into a pointer press on the marker.
fn marker_control(
    i: usize,
    name: SharedString,
    note: Option<String>,
    focus: &FocusHandle,
    activate: impl Fn(&mut App) + Clone + 'static,
) -> gpui_kit::base::ObservedElement<gpui_kit::Stateful<gpui_kit::Div>> {
    let on_key = activate.clone();
    div()
        .id(ElementId::NamedInteger("footnote-marker".into(), i as u64))
        .role(Role::Button)
        .aria_label(name)
        .when_some(note, |d, note| d.aria_description(SharedString::from(note)))
        .test_support()
        .track_focus(focus)
        .on_key_down(move |ev: &KeyDownEvent, _, cx| {
            let m = &ev.keystroke.modifiers;
            let activates = matches!(ev.keystroke.key.as_str(), "enter" | "space")
                && !(m.control || m.alt || m.platform || m.shift);
            if activates {
                // Its own key: the pane under it does not page on Space.
                cx.stop_propagation();
                on_key(cx);
            }
        })
        .on_a11y_action(accesskit::Action::Click, move |_, _, cx| activate(cx))
}

/// The rectangles of the jump flash on `on` in the blocks laid out in a viewport `height`
/// tall: a Verse's text or a range of a unit, as a selection of it would cover (the egui
/// pane's `Flash`).
fn flash_rects(view: &ReadingView, on: &Flash, height: f32) -> Vec<[f32; 4]> {
    let (unit, range) = match on {
        Flash::Verse(verse) => {
            let Some((unit, byte)) = view.doc.verse_position(*verse) else {
                return Vec::new();
            };
            let Some(range) = view.doc.verse_range_at(unit, byte) else {
                return Vec::new();
            };
            (unit, range)
        }
        Flash::Text { unit, range } => (*unit, range.clone()),
    };
    let sel = Selection {
        anchor: DocPos {
            unit,
            byte: range.start,
        },
        head: DocPos {
            unit,
            byte: range.end,
        },
        granularity: Granularity::Grapheme,
    };
    selection_rects(view, &sel, height)
}

/// The Find matches (#175) in the blocks laid out in a viewport `height` tall, by index, with
/// their rectangles (letters only: never a verse number before them). Only the matches
/// reaching into those blocks are looked at, however many the Resource has (the egui pane's
/// `found_rects`).
fn found_rects(view: &ReadingView, bar: &FindBar, height: f32) -> Vec<(usize, Vec<[f32; 4]>)> {
    if bar.matches().is_empty() {
        return Vec::new();
    }
    let mut shown: Vec<usize> = Vec::new();
    for (index, _, _) in view.laid_in_view(height) {
        let Some(block) = view.doc.blocks.get(index) else {
            continue;
        };
        shown.extend(bar.within(block.unit, block.source.range.clone()));
    }
    shown.sort_unstable();
    shown.dedup();
    let matches = bar.matches();
    let ranges: Vec<(DocPos, DocPos)> = shown
        .iter()
        .filter_map(|&k| matches.get(k).map(|m| (m.start(), m.end())))
        .collect();
    shown
        .into_iter()
        .zip(text_range_rects(view, &ranges, height))
        .collect()
}

/// A match's band: [`mark::BAND_EMS`] tall round the line's middle, not the line spacing
/// around it (the egui pane's `text_band`).
fn text_band([x0, y0, x1, y1]: [f32; 4], size: f32) -> [f32; 4] {
    let inset = ((y1 - y0 - size * mark::BAND_EMS) / 2.0).max(0.0);
    [x0, y0 + inset, x1, y1 - inset]
}

/// The right-click menu acts on the selection under `at`, else on the word there (which
/// becomes the selection; none when `at` is not on a word), as the egui pane's
/// `select_for_menu`.
pub fn select_for_menu(view: &mut ReadingView, at: DocPos) {
    if view
        .selection
        .is_some_and(|s| has_text(view, &s) && s.contains(&view.doc, at))
    {
        return;
    }
    let word = Selection {
        anchor: at,
        head: at,
        granularity: Granularity::Word,
    };
    view.selection = has_text(view, &word).then_some(word);
}

/// The menu of an interlinear line acts on the selection when it covers the line's whole
/// Tagged word `word`, else on that word's full range (which becomes the selection), as the
/// egui pane's `select_tagged_word_for_menu`.
fn select_tagged_word_for_menu(view: &mut ReadingView, word: (DocPos, DocPos)) {
    if view.selection.is_some_and(|s| {
        let (a, b) = s.range(&view.doc);
        has_text(view, &s) && a <= word.0 && word.1 <= b
    }) {
        return;
    }
    let sel = Selection {
        anchor: word.0,
        head: word.1,
        granularity: Granularity::Grapheme,
    };
    view.selection = has_text(view, &sel).then_some(sel);
}

/// Whether a selection covers any text other than white space (stopping at the first such
/// character), as the egui pane's `has_text`.
pub fn has_text(view: &ReadingView, sel: &Selection) -> bool {
    let (a, b) = sel.range(&view.doc);
    a < b
        && (a.unit..=b.unit).any(|u| {
            let Some(text) = view.doc.units.get(u).map(|u| u.text.as_str()) else {
                return false;
            };
            let start = if u == a.unit { a.byte } else { 0 };
            let end = if u == b.unit { b.byte } else { text.len() };
            text.get(start.min(end)..end.min(text.len()))
                .is_some_and(|t| t.chars().any(|c| !c.is_whitespace()))
        })
}

/// A whole Verse of a Bible as a selection.
pub fn verse_selection(doc: &ReadingDoc, verse: Verse) -> Option<Selection> {
    let (unit, byte) = doc.verse_position(verse)?;
    let range = doc.verse_range_at(unit, byte)?;
    Some(Selection {
        anchor: DocPos {
            unit,
            byte: range.start,
        },
        head: DocPos {
            unit,
            byte: range.end,
        },
        granularity: Granularity::Grapheme,
    })
}

impl Render for ReadingPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::note_margin::sync_editor(self, window, cx);
        let page = hsla(self.palette.page);
        let pane = cx.entity();
        // The pane is one document named by its Resource's title, as the egui pane publishes
        // it (`a11y::publish`); its paragraphs are its blocks' nodes.
        let title = SharedString::from(self.view.doc.manifest.title.clone());
        div()
            .id("reading-pane")
            .role(Role::Document)
            .aria_label(title)
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(page)
            .on_key_down(cx.listener(|pane, ev: &KeyDownEvent, window, cx| {
                // A margin card's Note editor keeps its keys (Space, Copy, Shift+F10…).
                if (pane.margin_editor.as_ref())
                    .is_some_and(|m| m.editor.read(cx).has_keyboard(window, cx))
                {
                    return;
                }
                let ks = &ev.keystroke;
                let command = crate::workspace::command_held(&ks.modifiers);
                if command && ks.key == "c" {
                    // Copy: the selection with its reference.
                    if let Some(text) = pane.copy_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        cx.stop_propagation();
                    }
                    return;
                }
                // Esc puts the selection toolbar away; the key goes on to the Tab (#382).
                if ks.key == "escape" && pane.toolbar {
                    pane.toolbar = false;
                    cx.notify();
                }
                if ks.key == "f10" && ks.modifiers.shift {
                    pane.keyboard_menu();
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                // A modifier (Ctrl, Alt, Cmd) leaves the key to the Shell: Alt+arrows go Back and
                // Forward, Ctrl+Page keys move by chapter (#386).
                // Margin controls own their scroll keys. Other descendants (e.g. Footnote
                // markers) still bubble unhandled scroll keys to the Bible.
                if (pane.focus.is_focused(window)
                    || !crate::note_margin::has_focus(&pane.margin_card_focus, window))
                    && pane.key_with(ks.key.as_str(), &ks.modifiers)
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|pane, ev: &ScrollEvent, _, cx| {
                if pane.wheel(ev) {
                    cx.notify();
                }
            }))
            // A press on a Scripture reference or inside the selection, dragged, carries it out
            // of the pane (#216): GPUI starts a drag on every press dragged, and one that
            // carries nothing (a press that selects) is stopped as it starts.
            .on_drag(WorkspaceDrag::default(), {
                let pane = pane.downgrade();
                move |drag: &WorkspaceDrag, offset, window, cx| {
                    let what = pane.upgrade().and_then(|p| p.read(cx).carried());
                    if what.is_none() {
                        window.defer(cx, |window, cx| {
                            cx.stop_active_drag(window);
                        });
                    }
                    drag.fill(what);
                    crate::drag_drop::started(drag, offset, cx)
                }
            })
            // A press on a margin card's link lasts until the next press or release here.
            .capture_any_mouse_down(cx.listener(|pane, _: &MouseDownEvent, _, _| {
                pane.margin_link_press = None;
            }))
            .capture_any_mouse_up(cx.listener(|pane, _: &MouseUpEvent, _, _| {
                pane.margin_link_click = pane.margin_link_press.take();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|pane, ev: &MouseDownEvent, window, cx| {
                    // A margin card's controls keep the press and the keyboard.
                    if pane.on_margin_card(ev.position) {
                        return;
                    }
                    window.focus(&pane.focus, cx);
                    let b = pane.bounds;
                    let track = f32::from(b.origin.x + b.size.width) - pane.scroll_bar_width();
                    let in_track = f32::from(ev.position.x) >= track - space::XS;
                    pane.dragging = in_track;
                    if in_track {
                        pane.drag_to(ev.position.y);
                    } else {
                        pane.press(ev.position, ev.click_count, cx.background_executor().now());
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|pane, ev: &MouseDownEvent, window, cx| {
                    if pane.on_margin_card(ev.position) {
                        return;
                    }
                    window.focus(&pane.focus, cx);
                    pane.context_click(ev.position);
                    cx.notify();
                }),
            )
            // A drag (the thumb's or a selection's) follows the pointer through the window's
            // own listener (`PaneElement::paint`), over the pane and outside it.
            // A change of what is hovered draws a frame (GPUI draws none for a hit-test
            // change): the Footnote marker's too, so its dwell starts in untagged text.
            .on_mouse_move(cx.listener(|pane, ev: &MouseMoveEvent, _, cx| {
                let before = pane.hover_state();
                pane.hover(ev.position);
                if before != pane.hover_state() {
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|pane, hovered: &bool, _, cx| {
                if !*hovered {
                    pane.leave();
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|pane, ev: &MouseUpEvent, _, cx| {
                    pane.dragging = false;
                    let m = ev.modifiers;
                    // A click on a margin card's link whose button and card were both laid
                    // out again between the press and the release (egui follows it).
                    if let Some((_, at, target)) = pane.margin_link_click.take()
                        && let crate::notes::CardClick::Link(target) =
                            crate::notes::link_released(at, ev.position, target)
                        && let Some(context) = &pane.margin_context
                    {
                        crate::notes::NotesView::follow_note_link(&context.shell, &target, &m, cx);
                    }
                    let now = cx.background_executor().now();
                    pane.release(ev.position, crate::workspace::command_held(&m), now);
                    cx.notify();
                }),
            )
            // A drag let go outside the pane ends too, so the thumb does not stick to the
            // pointer and the selection stops following it.
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|pane, _: &MouseUpEvent, _, cx| {
                    if pane.release_outside() {
                        cx.notify();
                    }
                }),
            )
            .child(PaneElement { pane })
    }
}

/// The text area of a [`ReadingPane`]: lays the frame out in prepaint, where the pane's size is
/// known, and paints the visible blocks.
struct PaneElement {
    pane: gpui_kit::Entity<ReadingPane>,
}

#[derive(Default)]
struct PanePrepaint {
    paras: Vec<AnyElement>,
    /// The Footnote markers' controls, over the text (#208).
    markers: Vec<AnyElement>,
    note_cards: Vec<crate::note_margin::PaintedCard>,
    placeholders: Vec<Bounds<Pixels>>,
    thumb: Option<Bounds<Pixels>>,
    placeholder_color: Option<Hsla>,
    thumb_color: Option<Hsla>,
    overlay: Overlay,
    /// The pane's own hitbox: the pointer is a hand over a Scripture reference, as egui's.
    hitbox: Option<gpui_kit::Hitbox>,
}

/// What a pane paints with its text, in window points: the Find bar's matches and the
/// selection under the glyphs, the hovered Tagged word's underline over them.
#[derive(Default, Clone)]
pub(crate) struct Overlay {
    /// Each match's rectangles, and whether it is the current match.
    pub found: Vec<(Bounds<Pixels>, bool)>,
    pub selection: Vec<Bounds<Pixels>>,
    pub underline: Vec<Bounds<Pixels>>,
    /// The jump flash's rectangles, in `colors.flash`.
    pub flash: Vec<Bounds<Pixels>>,
    pub colors: OverlayColors,
    /// The Highlights, Note markers and Visual filters' matches (#382).
    pub marks: MarkLayer,
    /// Everything painted under the glyphs above the page, in paint order, with its colour:
    /// a recoloured glyph must read on the last one under it.
    pub grounds: Vec<(Bounds<Pixels>, obs_engine::Rgb)>,
    /// The page and the Note markers' colour.
    pub page: Hsla,
    pub note_marker: Hsla,
}

/// What a text-colour Highlight does to the glyphs under it (#181): its rectangles, and what
/// is painted under the glyphs, in window points.
#[derive(Default)]
pub(crate) struct GlyphColors {
    pub recolour: Vec<(Bounds<Pixels>, obs_engine::Rgb)>,
    pub grounds: Vec<(Bounds<Pixels>, obs_engine::Rgb)>,
}

#[derive(Default, Clone, Copy)]
pub(crate) struct OverlayColors {
    pub find_match: Hsla,
    pub search_hit: Hsla,
    pub find_current: Hsla,
    pub selection: Hsla,
    pub underline: Hsla,
    pub flash: Hsla,
}

impl IntoElement for PaneElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

/// One laid block to draw.
struct DrawBlock {
    index: usize,
    top: f32,
    height: f32,
    laid: Option<Arc<LaidBlock>>,
}

impl Element for PaneElement {
    type RequestLayoutState = ();
    type PrepaintState = PanePrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _rl: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> PanePrepaint {
        #[cfg(feature = "test-support")]
        observed::begin();
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let fonts = cx.try_global::<ReadingFonts>().cloned().unwrap_or_default();
        let clock = cx.background_executor().now();
        let (doc, palette, left, measure, blocks, thumb, animating, overlay, markers) =
            self.pane.update(cx, |pane, cx| {
                pane.bounds = bounds;
                pane.height = height;
                pane.drawn = true;
                let now = pane.now();
                pane.advance_view_clock(now);
                // The Reading column (#209), centred in wide panes, as the egui pane does.
                let margin = MARGIN * pane.zoom;
                let room = (width - 2.0 * margin - pane.scroll_bar_width())
                    .max(obs_reading::reading_tokens::size::TEXT_MIN * pane.zoom);
                let settings = *pane.view.settings();
                let split = if pane.note_display == NoteDisplay::Margin {
                    // Split in points, then drawn at the Interface size, as egui's zoom does.
                    let z = pane.zoom;
                    obs_reading::note_margin::split(
                        room / z,
                        settings.size / z,
                        pane.margin_context
                            .as_ref()
                            .map_or(settings.layout.column, |margin| margin.column),
                        pane.view.doc.direction() == obs_model::Direction::Rtl,
                    )
                    .map(|s| obs_reading::note_margin::MarginSplit {
                        text_left: s.text_left * z,
                        measure: s.measure * z,
                        margin_left: s.margin_left * z,
                        margin: s.margin * z,
                    })
                } else {
                    None
                };
                let (left, measure) = if let Some(s) = split {
                    (margin + s.text_left, s.measure)
                } else {
                    let measure = settings
                        .layout
                        .column
                        .ems()
                        .map_or(room, |ems| room.min(settings.size * ems));
                    (margin + ((room - measure) / 2.0).floor(), measure)
                };
                pane.note_margin = split.map(|s| {
                    Bounds::new(
                        point(
                            bounds.origin.x + px(margin + s.margin_left),
                            bounds.origin.y,
                        ),
                        size(px(s.margin), bounds.size.height),
                    )
                });
                pane.view.set_width(measure);
                // A move into the text lands here, after the Shell asked where the pane is:
                // the next frame tells the engine where it now is.
                let landed = pane.land_pending_jump();
                pane.view.text_origin = [
                    f32::from(bounds.origin.x) + left,
                    f32::from(bounds.origin.y),
                ];
                pane.view.pane_rect = [
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.y),
                    f32::from(bounds.origin.x) + width,
                    f32::from(bounds.origin.y) + height,
                ];
                // The Find bar finds (on its worker) and steps before the frame, so a match it
                // scrolls to is drawn in this frame. The Tab drew the bar's count before this
                // pane: when it changes, another frame shows it.
                let mut finding = false;
                let mut find_changed = false;
                if let Some(bar) = pane.find.as_mut() {
                    let update = bar.update(&mut pane.view, height);
                    if update.scrolled {
                        pane.user_moved = true;
                    }
                    find_changed = update.changed;
                    finding = bar.is_finding();
                }
                let drag_scrolled = pane.drag_scroll();
                let frame = pane.view.frame(height, Some(sync_budget()));
                #[cfg(feature = "bench")]
                {
                    bench_budget::spend(frame.stats.sync_layout);
                    bench_tally::laid_out(frame.stats.sync_layout);
                }
                if drag_scrolled {
                    pane.follow_drag();
                }
                let markers = pane.lay_markers(bounds, height, window, cx);
                // The text may have moved under a pointer that did not (the wheel, a key, a
                // Find step, a drag past the edge): what it is on is hit-tested again each
                // frame, as the egui pane does with `hover_pos`. The Shell read the hover
                // before this pane was drawn: when it changes, another frame shows it.
                let hovered = pane.hover_state();
                if let Some(p) = pane.pointer {
                    pane.hover(p);
                }
                let hover_changed = hovered != pane.hover_state();
                pane.last_frame = Some(frame.stats);
                let blocks: Vec<DrawBlock> = frame
                    .blocks
                    .into_iter()
                    .map(|b| DrawBlock {
                        index: b.index,
                        top: b.top,
                        height: b.height,
                        laid: b.laid,
                    })
                    .collect();
                let thumb = pane.thumb(height, width).map(|(r, _)| r);
                let flash = pane.flash_strength(clock, cx);
                let fading = flash.is_some() && !pane.reduce_motion;
                // A Visual filter's matches still being found on its worker (#211) show in a
                // later frame.
                let animating = landed
                    || fading
                    || pane.view.is_gliding()
                    || pane.view.has_pending()
                    || finding
                    || find_changed
                    || drag_scrolled
                    || hover_changed
                    || pane.filters.is_pending();
                let origin = [
                    f32::from(bounds.origin.x) + left,
                    f32::from(bounds.origin.y),
                ];
                let overlay = pane.overlay(origin, height, flash);
                (
                    Arc::clone(&pane.view.doc),
                    pane.palette,
                    left,
                    pane.view.width(),
                    blocks,
                    thumb,
                    animating,
                    overlay,
                    markers,
                )
            });
        let fonts = Arc::new(fonts);
        let palette = Arc::new(palette);
        let colors = Arc::new(GlyphColors {
            recolour: overlay.marks.recolour.clone(),
            grounds: overlay.grounds.clone(),
        });
        let mut out = PanePrepaint {
            placeholder_color: Some(hsla(palette.ink).opacity(0.06)),
            thumb_color: Some(hsla(palette.ink).opacity(0.25)),
            overlay,
            ..PanePrepaint::default()
        };
        // Under the paragraphs and markers laid out next, which keep their own pointer.
        out.hitbox = Some(window.insert_hitbox(bounds, gpui_kit::HitboxBehavior::Normal));
        for b in blocks {
            let origin = point(bounds.origin.x + px(left), bounds.origin.y + px(b.top));
            match b.laid {
                Some(laid) => {
                    let Some(block) = doc.blocks.get(b.index) else {
                        continue;
                    };
                    let visible = (-b.top, height - b.top);
                    let mut el = ParaElement {
                        id: ElementId::NamedInteger("reading-block".into(), b.index as u64),
                        size: (measure, b.height),
                        laid,
                        fonts: Arc::clone(&fonts),
                        palette: Arc::clone(&palette),
                        visible,
                        doc: Arc::clone(&doc),
                        unit: block.unit,
                        unit_range: block.source.range.clone(),
                        colors: Arc::clone(&colors),
                    }
                    .into_any_element();
                    el.prepaint_as_root(
                        origin,
                        size(
                            AvailableSpace::Definite(px(measure)),
                            AvailableSpace::Definite(px(b.height)),
                        ),
                        window,
                        cx,
                    );
                    out.paras.push(el);
                }
                // Not laid out yet (a worker has it): a faint bar where its text will be.
                None => out.placeholders.push(Bounds {
                    origin,
                    size: size(px(measure), px(b.height.max(1.0))),
                }),
            }
        }
        out.markers = marker_elements(&self.pane, markers, bounds, window, cx);
        let margin = {
            let pane = self.pane.read(cx);
            pane.note_margin.zip(pane.margin_text.clone())
        };
        if let Some((column, cards)) = margin {
            out.note_cards = crate::note_margin::card_elements(
                &self.pane,
                &out.overlay.marks.notes,
                column,
                doc.direction() == obs_model::Direction::Rtl,
                &cards,
                window,
                cx,
            );
        } else {
            self.pane.read(cx).suspend_margin_layout();
            crate::note_margin::clear_focus(&self.pane, window, cx);
        }
        let cards = out
            .note_cards
            .iter()
            .filter_map(crate::note_margin::PaintedCard::drawn)
            .collect();
        self.pane.update(cx, |pane, _| pane.margin_cards = cards);
        if !out.note_cards.iter().any(|card| card.hovered_link_visible)
            && let Some(context) = self.pane.read(cx).margin_context()
            && let Some(hover) = context.hovered_link.clone()
        {
            let shell = context.shell.clone();
            window.defer(cx, move |window, cx| {
                if let Some(shell) = shell.upgrade() {
                    shell.update(cx, |s, cx| s.clear_stale_margin_link(hover, window, cx));
                }
            });
        }
        out.thumb = thumb.map(|[x, y, w, h]| Bounds {
            origin: point(bounds.origin.x + px(x), bounds.origin.y + px(y)),
            size: size(px(w), px(h)),
        });
        if animating {
            window.request_animation_frame();
        }
        out
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _rl: &mut (),
        pp: &mut PanePrepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        // While the left button is down after a press in the pane, the pane follows the
        // pointer wherever it is: the element's own mouse-move handler only hears it over the
        // pane, and a selection dragged past its top or bottom edge scrolls it.
        let pane = self.pane.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || ev.pressed_button != Some(MouseButton::Left) {
                return;
            }
            pane.update(cx, |p, cx| {
                if p.dragging {
                    p.drag_to(ev.position.y);
                    cx.notify();
                } else if p.pressed.is_some() {
                    p.drag(ev.position);
                    cx.notify();
                }
            });
        });
        // A Scripture reference under the pointer: the pointing hand (the egui pane's).
        let pointing_hand = pp.hitbox.is_some() && self.pane.read(cx).hovered_reference.is_some();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(color) = pp.placeholder_color {
                for b in &pp.placeholders {
                    window.paint_quad(fill(*b, color));
                }
            }
            let o = &pp.overlay;
            #[cfg(feature = "test-support")]
            observed::record_overlay(observed::Overlay {
                found: o.found.clone(),
                selection: o.selection.clone(),
                underline: o.underline.clone(),
                flash: o.flash.clone(),
                flash_alpha: o.colors.flash.a,
                marks: o.marks.clone(),
                pane: bounds,
                pointing_hand,
            });
            // The jump flash under everything else over the page, as the egui pane paints it.
            for r in &o.flash {
                window.paint_quad(
                    fill(*r, o.colors.flash).corner_radii(px(crate::tokens::radius::XS)),
                );
            }
            // Highlights' and Visual filters' backgrounds (#382), under the Find matches.
            for (r, c) in &o.marks.backgrounds {
                window.paint_quad(fill(*r, hsla(*c)).corner_radii(px(mark::RADIUS)));
            }
            // Find matches (#175) under the selection: the current one in the search-hit
            // colour with an outline, the others in the paler find-match colour.
            for (r, current) in &o.found {
                if *current {
                    let w = px(stroke::MEDIUM);
                    let outer = r.dilate(w);
                    window.paint_quad(
                        fill(outer, o.colors.search_hit)
                            .corner_radii(px(crate::tokens::radius::XS))
                            .border_widths(w)
                            .border_color(o.colors.find_current),
                    );
                } else {
                    window.paint_quad(
                        fill(*r, o.colors.find_match).corner_radii(px(crate::tokens::radius::XS)),
                    );
                }
            }
            for r in &o.selection {
                window.paint_quad(fill(*r, o.colors.selection));
            }
            #[cfg(feature = "bench")]
            let before = {
                bench_tally::begin_body_size(self.pane.read(cx).observe_body_size);
                bench_tally::glyphs()
            };
            for el in &mut pp.paras {
                el.paint(window, cx);
            }
            #[cfg(feature = "bench")]
            {
                let pane = self.pane.read(cx);
                if bench_tally::glyphs() > before && pane.first_text_paint.get().is_none() {
                    pane.first_text_paint.set(Some(std::time::Instant::now()));
                }
                if pane.observe_body_size {
                    pane.last_body_paint.set(
                        bench_tally::take_body_size().map(|size| (size, std::time::Instant::now())),
                    );
                }
            }
            for r in &o.underline {
                window.paint_quad(fill(*r, o.colors.underline));
            }
            paint_marks(&o.marks, o.page, o.note_marker, window);
            for card in &mut pp.note_cards {
                card.paint(o.note_marker, window, cx);
            }
            // The Footnote markers' controls over the marks, as the egui pane draws them last.
            for el in &mut pp.markers {
                el.paint(window, cx);
            }
            if let (Some(thumb), Some(color)) = (pp.thumb, pp.thumb_color) {
                window.paint_quad(fill(thumb, color).corner_radii(thumb.size.width / 2.0));
            }
        });
        if let Some(hitbox) = &pp.hitbox
            && pointing_hand
        {
            window.set_cursor_style(gpui_kit::CursorStyle::PointingHand, hitbox);
        }
    }
}

/// One laid-out block: its glyphs painted with `paint_glyph`, and its accessibility node (a
/// paragraph with its text, and its Tagged words and references as link children).
pub struct ParaElement {
    id: ElementId,
    size: (f32, f32),
    laid: Arc<LaidBlock>,
    fonts: Arc<ReadingFonts>,
    palette: Arc<TonePalette>,
    /// The part of the block in view, in block coordinates (top, bottom).
    visible: (f32, f32),
    doc: Arc<ReadingDoc>,
    unit: usize,
    unit_range: Range<usize>,
    /// What text-colour Highlights do to its glyphs.
    colors: Arc<GlyphColors>,
}

pub struct ParaPrepaint {
    bounds: Bounds<Pixels>,
    scale: f32,
}

impl IntoElement for ParaElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

/// A link child of a paragraph node: its label and bounds in block points (x0, y0, x1, y1).
#[derive(Debug, Clone, PartialEq)]
pub struct LinkNode {
    pub label: String,
    pub description: Option<String>,
    pub rect: (f32, f32, f32, f32),
    /// Index of the source span, unique even when several markers share a byte.
    span: usize,
}

/// The most link children one paragraph node carries.
const MAX_LINKS: usize = 200;

impl ParaElement {
    /// The block's Tagged words and references, in text order.
    pub fn links(&self) -> Vec<LinkNode> {
        let Some(unit) = self.doc.units.get(self.unit) else {
            return Vec::new();
        };
        use obs_layout::{InlineObject, UnitPos};
        use obs_scripture::{RefStyle, Standard, format_passage_list};

        let mut markers = std::collections::BTreeMap::<usize, _>::new();
        for line in &self.laid.lines {
            for item in &line.items {
                let Some(UnitPos::Object {
                    object: InlineObject::ScriptureReference { span },
                    ..
                }) = self.laid.to_unit(item.bytes.start)
                else {
                    continue;
                };
                let entry = markers.entry(span).or_insert((
                    item.bytes.start,
                    (f32::INFINITY, line.top, f32::NEG_INFINITY, line.bottom),
                ));
                if entry.1.1 == line.top {
                    entry.0 = entry.0.min(item.bytes.start);
                    for (_, x0, x1) in item.clusters() {
                        entry.1.0 = entry.1.0.min(x0);
                        entry.1.2 = entry.1.2.max(x1);
                    }
                }
            }
        }
        let mut out = Vec::new();
        for (index, span) in unit.spans.iter().enumerate() {
            if out.len() >= MAX_LINKS {
                break;
            }
            // A reference says where it goes; a Tagged word its Strong's numbers (egui's
            // `a11y::links`).
            let (targets, strongs) = match &span.kind {
                SpanKind::ScriptureRef { targets } | SpanKind::Xref { targets } => {
                    (Some(targets), None)
                }
                SpanKind::TaggedWord { parts } => {
                    let numbers: Vec<String> =
                        parts.iter().map(|p| p.strongs.to_string()).collect();
                    (None, Some(format!("Strong's {}", numbers.join(", "))))
                }
                _ => continue,
            };
            let (us, ue) = (span.start as usize, span.end as usize);
            let (start, rect, shown) = if let Some((start, rect)) = markers.remove(&index) {
                if rect.0 >= rect.2 {
                    continue;
                }
                (start, rect, "")
            } else {
                if us >= ue || us >= self.unit_range.end || ue <= self.unit_range.start {
                    continue;
                }
                let Some(ls) = self.laid.from_unit(us.max(self.unit_range.start)) else {
                    continue;
                };
                let le = self
                    .laid
                    .from_unit(ue.min(self.unit_range.end))
                    .unwrap_or(self.laid.text.len());
                let Some(rect) = word_rect(&self.laid, ls..le) else {
                    continue;
                };
                (ls, rect, unit.text.get(us..ue).unwrap_or_default().trim())
            };
            let refs = targets.map(|t| format_passage_list(t, &Standard, RefStyle::Long));
            out.push((
                start,
                LinkNode {
                    label: if shown.is_empty() {
                        refs.clone().unwrap_or_default()
                    } else {
                        shown.to_string()
                    },
                    description: refs.map(|refs| format!("Go to {refs}")).or(strongs),
                    rect,
                    span: index,
                },
            ));
        }
        out.sort_by_key(|(start, _)| *start);
        out.into_iter().map(|(_, link)| link).collect()
    }
}

impl Element for ParaElement {
    type RequestLayoutState = ();
    type PrepaintState = ParaPrepaint;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = px(self.size.0).into();
        style.size.height = px(self.size.1).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _rl: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) -> ParaPrepaint {
        ParaPrepaint {
            bounds,
            scale: window.scale_factor(),
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _rl: &mut (),
        _pp: &mut ParaPrepaint,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let painted = paint_laid(
            self.laid.glyphs(),
            bounds.origin,
            self.visible,
            &self.fonts,
            &self.palette,
            Some(&self.colors),
            window,
        );
        #[cfg(feature = "bench")]
        bench_tally::painted(painted.len());
        #[cfg(feature = "test-support")]
        if observed::recording_paragraphs() {
            observed::record(observed::Paragraph {
                role: Role::Paragraph,
                value: self.laid.text.clone(),
                rtl: self.laid.rtl,
                links: self.links(),
                link_nodes: self.link_nodes(bounds.origin, window.scale_factor()),
                bounds,
                glyphs: painted.len(),
                glyph_colors: painted,
            });
        }
        let _ = painted;
    }

    fn a11y_role(&self) -> Option<Role> {
        Some(Role::Paragraph)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        node.set_value(self.laid.text.clone());
        if self.laid.rtl {
            node.set_text_direction(accesskit::TextDirection::RightToLeft);
        }
    }

    fn a11y_synthetic_children(&mut self, pp: &mut ParaPrepaint, builder: &mut A11ySubtreeBuilder) {
        for (key, node) in self.link_nodes(pp.bounds.origin, pp.scale) {
            let id = builder.synthetic_node_id(key);
            builder.push_child(id, node);
        }
    }
}

impl ParaElement {
    /// The block's `Role::Link` nodes, drawn at `origin` (window points) at `scale`, each with
    /// the key its synthetic node id is made from: its span's index, unique in the block.
    fn link_nodes(&self, origin: Point<Pixels>, scale: f32) -> Vec<(usize, accesskit::Node)> {
        // Bounds as GPUI gives its own element nodes: relative to the window's content, in
        // device pixels (ADR 0004, #372 amendment).
        let ox = f32::from(origin.x);
        let oy = f32::from(origin.y);
        let s = scale;
        (self.links().into_iter())
            .map(|link| {
                let mut node = accesskit::Node::new(Role::Link);
                node.set_label(link.label);
                if let Some(description) = link.description {
                    node.set_description(description);
                }
                let (x0, y0, x1, y1) = link.rect;
                node.set_bounds(accesskit::Rect {
                    x0: f64::from((ox + x0) * s),
                    y0: f64::from((oy + y0) * s),
                    x1: f64::from((ox + x1) * s),
                    y1: f64::from((oy + y1) * s),
                });
                (link.span, node)
            })
            .collect()
    }
}

/// What a pane may lay out on the UI thread this frame: [`SYNC_BUDGET`], or what is left of
/// the headless bench's shared budget ([`bench_budget`]).
fn sync_budget() -> std::time::Duration {
    #[cfg(feature = "bench")]
    if let Some(left) = bench_budget::left() {
        return left;
    }
    SYNC_BUDGET
}

/// The headless bench's frame budget (#384): one [`SYNC_BUDGET`] a frame shared by every pane,
/// as the egui bench shares it between its panes, so the two benches measure alike. The app
/// gives each pane its own. Only built with the `bench` feature, and only in effect within
/// [`shared`]: what is left of it never reaches a later frame drawn outside, such as the
/// Shell-driven scenarios', which lay out as the app does.
#[cfg(feature = "bench")]
pub mod bench_budget {
    use std::cell::Cell;
    use std::time::Duration;

    thread_local! {
        static LEFT: Cell<Option<Duration>> = const { Cell::new(None) };
    }

    /// Run `frame` (one frame's input and draw) with `budget` shared by every pane drawn in
    /// it; after it, each pane has its own [`super::SYNC_BUDGET`] again, as in the app.
    pub fn shared<R>(budget: Duration, frame: impl FnOnce() -> R) -> R {
        struct Unshare;
        impl Drop for Unshare {
            fn drop(&mut self) {
                LEFT.set(None);
            }
        }
        LEFT.set(Some(budget));
        let _unshare = Unshare;
        frame()
    }

    pub(super) fn left() -> Option<Duration> {
        LEFT.get()
    }

    pub(super) fn spend(spent: Duration) {
        if let Some(left) = LEFT.get() {
            LEFT.set(Some(left.saturating_sub(spent)));
        }
    }
}

/// The windowed bench's tally (#384): what every reading pane laid out on the UI thread and
/// the glyphs they painted since the bench last [`take`]s it (it takes it at each frame's
/// start, so one frame's, all panes together: the app's real UI-thread layout a frame, each
/// pane with its own budget, and the frame's text load). Only built with the `bench` feature.
#[cfg(feature = "bench")]
pub mod bench_tally {
    use std::cell::Cell;
    use std::time::Duration;

    /// One frame's, every reading pane's together.
    #[derive(Debug, Clone, Copy, Default, PartialEq)]
    pub struct Tally {
        /// Laid out on the UI thread.
        pub sync_layout: Duration,
        /// Glyphs painted.
        pub glyphs: usize,
    }

    #[derive(Clone, Copy)]
    enum BodySize {
        Off,
        Waiting,
        Drawn(f32),
    }

    thread_local! {
        static BODY_SIZE: Cell<BodySize> = const { Cell::new(BodySize::Off) };
        static TALLY: Cell<Tally> = const {
            Cell::new(Tally { sync_layout: Duration::ZERO, glyphs: 0 })
        };
    }

    pub(super) fn laid_out(spent: Duration) {
        let mut t = TALLY.get();
        t.sync_layout += spent;
        TALLY.set(t);
    }

    pub(super) fn painted(glyphs: usize) {
        let mut t = TALLY.get();
        t.glyphs += glyphs;
        TALLY.set(t);
    }

    pub(super) fn glyphs() -> usize {
        TALLY.get().glyphs
    }

    pub(super) fn begin_body_size(observe: bool) {
        BODY_SIZE.set(if observe {
            BodySize::Waiting
        } else {
            BodySize::Off
        });
    }

    pub(super) fn needs_body_size() -> bool {
        matches!(BODY_SIZE.get(), BodySize::Waiting)
    }

    pub(super) fn set_body_size(size: f32) {
        BODY_SIZE.set(BodySize::Drawn(size));
    }

    pub(super) fn take_body_size() -> Option<f32> {
        match BODY_SIZE.replace(BodySize::Off) {
            BodySize::Drawn(size) => Some(size),
            _ => None,
        }
    }

    /// Every pane's since the last take; the tally starts again.
    pub fn take() -> Tally {
        TALLY.take()
    }
}

/// Opt-in observation of tool snippets, scoped to a single pane's paint pass.
#[cfg(feature = "bench")]
#[derive(Default)]
pub struct SnippetPaintProbe {
    enabled: bool,
    last: std::cell::Cell<Option<(f32, Instant)>>,
}

#[cfg(feature = "bench")]
impl SnippetPaintProbe {
    pub fn enable(&mut self) {
        self.enabled = true;
    }

    /// Size and time of a visible body glyph in the last complete paint.
    pub fn last(&self) -> Option<(f32, Instant)> {
        self.last.get()
    }

    pub(crate) fn begin(&self) {
        if self.enabled {
            bench_tally::begin_body_size(true);
        }
    }

    pub(crate) fn finish(&self, complete: bool) {
        if self.enabled {
            let size = bench_tally::take_body_size();
            self.last
                .set(size.filter(|_| complete).map(|size| (size, Instant::now())));
        }
    }
}

/// Paint `laid`'s glyphs with its top left at `origin`, the lines reaching into `visible`
/// (top, bottom, in block points) only, each in its role's colour unless a text-colour
/// Highlight in `colors` holds it (#181). Returns where each painted glyph is (just inside
/// its start, a third of an em over its baseline) and its colour.
fn paint_laid<'a>(
    glyphs: impl Iterator<Item = (&'a LaidLine, &'a LaidItem, f32, f32, u32)>,
    origin: Point<Pixels>,
    (top, bottom): (f32, f32),
    fonts: &ReadingFonts,
    palette: &TonePalette,
    colors: Option<&GlyphColors>,
    window: &mut Window,
) -> Vec<(Point<Pixels>, obs_engine::Rgb)> {
    let ox = f32::from(origin.x);
    let oy = f32::from(origin.y);
    let mut painted = Vec::new();
    #[cfg(feature = "bench")]
    let mut body_mask = bench_tally::needs_body_size().then(|| window.content_mask().bounds);
    for (line, item, x, y, glyph) in glyphs {
        let size = item.style.size;
        // A line's ink can reach past its box (marks, descenders): a text size of slack.
        if line.bottom + size < top || line.top - size > bottom {
            continue;
        }
        let Some(font_id) = fonts.get(item.style.face) else {
            continue;
        };
        // Just inside the glyph's start, a third of an em over its baseline: inside the band
        // a Highlight covers, on a line of text or of an interlinear line alike.
        let at = point(px(ox + x + 1.0), px(oy + y - size * 0.3));
        let rgb = match colors {
            Some(c) if !c.recolour.is_empty() => {
                crate::marks::glyph_color(palette, item.style.role, at, &c.recolour, &c.grounds)
            }
            _ => palette.color(item.style.role),
        };
        if window
            .paint_glyph(
                point(px(ox + x), px(oy + y)),
                font_id,
                GlyphId(glyph),
                px(size),
                hsla(rgb),
            )
            .is_ok()
        {
            painted.push((at, rgb));
            #[cfg(feature = "bench")]
            if item.style.role == ColorRole::Ink
                && item.style.raise == 0.0
                && body_mask.is_some_and(|mask| mask.contains(&at))
            {
                bench_tally::set_body_size(size);
                body_mask = None;
            }
        }
    }
    painted
}

/// Over the glyphs: the Highlights' and Visual filters' underlines and boxes, the margin marks
/// beside verse numbers, and the Note markers (a small card with two ruled lines in the page
/// colour), as the egui pane draws them.
fn paint_marks(layer: &MarkLayer, page: Hsla, note: Hsla, window: &mut Window) {
    for (r, c) in &layer.underlines {
        window.paint_quad(fill(*r, hsla(*c)));
    }
    for (r, c, w) in &layer.boxes {
        window.paint_quad(gpui_kit::quad(
            *r,
            px(crate::tokens::radius::XS),
            gpui_kit::transparent_black(),
            px(*w),
            hsla(*c),
            gpui_kit::BorderStyle::Solid,
        ));
    }
    for (r, c, round) in &layer.margins {
        window.paint_quad(fill(*r, hsla(*c)).corner_radii(px(*round)));
    }
    for n in &layer.notes {
        let r = n.bounds;
        window.paint_quad(fill(r, note).corner_radii(px(mark::RADIUS)));
        for f in mark::NOTE_RULES {
            let y = r.origin.y + r.size.height * f;
            window.paint_quad(fill(
                Bounds {
                    origin: point(r.origin.x + px(space::XXS), y - px(stroke::HAIR / 2.0)),
                    size: size(r.size.width - px(2.0 * space::XXS), px(stroke::HAIR)),
                },
                page,
            ));
        }
    }
}

/// Resource text outside a reading pane (a reference's preview): one paragraph laid out by our
/// pipeline on the layout workers (ADR 0004: hover popups too, through
/// `obs_reading::SnippetCache`) and painted with `paint_glyph`, cut to a height in whole lines
/// ([`Self::within`]).
pub struct SnippetElement {
    laid: Arc<LaidBlock>,
    fonts: Arc<ReadingFonts>,
    palette: Arc<TonePalette>,
    /// How much of the laid text shows, from its top.
    height: f32,
    clip_rows: bool,
    /// Rectangles painted under the glyphs (a search's hits, #394), in block points.
    tints: Vec<[f32; 4]>,
    tint: Hsla,
}

impl SnippetElement {
    /// A snippet a layout worker has laid out, painted in `palette`'s colours, all of it.
    pub fn from_laid(laid: Arc<LaidBlock>, palette: TonePalette, cx: &App) -> Self {
        Self {
            height: laid.height,
            clip_rows: false,
            laid,
            fonts: Arc::new(cx.try_global::<ReadingFonts>().cloned().unwrap_or_default()),
            palette: Arc::new(palette),
            tints: Vec::new(),
            tint: Hsla::default(),
        }
    }

    /// Mark the text bytes in `ranges` in the Page tone's search-hit colour under the glyphs,
    /// as the egui Search list marks a search's hits (#394): one band per stretch of a line.
    pub fn with_hits(mut self, ranges: &[Range<usize>]) -> Self {
        self.tint = hsla(self.palette.search_hit);
        self.tints = ranges
            .iter()
            .flat_map(|r| laid_range_rects(&self.laid, r))
            .collect();
        self
    }

    /// Show only the whole lines that fit in `max` points (at least the first), as the egui
    /// preview's `whole_lines_height` (#308).
    pub fn within(mut self, max: f32) -> Self {
        self.height = crate::references::whole_lines_height(
            self.laid.height,
            self.laid.lines.iter().map(|line| line.bottom),
            max,
        );
        self
    }

    /// A scrollable plain-text snippet visits only wrapped rows in the paint mask.
    pub(crate) fn clip_wrapped_rows(mut self) -> Self {
        self.clip_rows = true;
        self
    }

    /// Whether lines are left out.
    pub fn is_cut(&self) -> bool {
        self.laid.height > self.height
    }

    /// The text it lays out.
    pub fn text(&self) -> &str {
        &self.laid.text
    }
}

impl IntoElement for SnippetElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for SnippetElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = px(self.laid.width).into();
        style.size.height = px(self.height).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _rl: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _rl: &mut (),
        _pp: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) {
        // Out of its scrolled page's view (a Guide's rows past the viewport) nothing of it
        // would show: its glyphs are not painted (#499).
        if !window.content_mask().bounds.intersects(&bounds) {
            #[cfg(feature = "test-support")]
            observed::record_snippet(self.laid.text.clone(), bounds);
            return;
        }
        // The lines left out are not drawn below it: only its bounds are painted in.
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for [x0, y0, x1, y1] in &self.tints {
                let r = Bounds {
                    origin: point(bounds.origin.x + px(*x0), bounds.origin.y + px(*y0)),
                    size: size(px(x1 - x0), px(y1 - y0)),
                };
                window.paint_quad(fill(r, self.tint).corner_radii(px(crate::tokens::radius::XS)));
                #[cfg(feature = "test-support")]
                observed::record_tint(r);
            }
            let painted = if self.clip_rows && self.laid.cells.is_empty() {
                let mask = window.content_mask().bounds;
                let top = f32::from(mask.top() - bounds.top());
                let bottom = f32::from(mask.bottom() - bounds.top());
                let rows = visible_laid_rows(&self.laid, top, bottom);
                #[cfg(feature = "test-support")]
                observed::record_inline_cue(&self.laid, rows.clone(), bounds, mask);
                // Include adjacent rows for ink that overhangs a line box.
                let start = rows.start.saturating_sub(1);
                let end = (rows.end + 1).min(self.laid.lines.len());
                let glyphs = self.laid.lines[start..end].iter().flat_map(|line| {
                    line.items.iter().flat_map(move |item| {
                        item.shaped.glyphs.iter().map(move |g| {
                            (
                                line,
                                item,
                                item.x + g.x,
                                line.baseline - item.style.raise - g.y,
                                g.id,
                            )
                        })
                    })
                });
                paint_laid(
                    glyphs,
                    bounds.origin,
                    (top, bottom),
                    &self.fonts,
                    &self.palette,
                    None,
                    window,
                )
            } else {
                paint_laid(
                    self.laid.glyphs(),
                    bounds.origin,
                    (0.0, self.height),
                    &self.fonts,
                    &self.palette,
                    None,
                    window,
                )
            };
            #[cfg(feature = "test-support")]
            {
                let shown = window.content_mask().bounds;
                let painted = painted.into_iter().filter(|(p, _)| shown.contains(p));
                observed::record_snippet_glyphs(self.laid.text.clone(), painted.collect());
            }
            let _ = painted;
        });
        #[cfg(feature = "test-support")]
        observed::record_snippet(self.laid.text.clone(), bounds);
    }
}

/// The box of laid bytes `range` on the first line it reaches, in block points.
/// Highlight rectangles `[x0, y0, x1, y1]` of the clusters of `laid` whose text bytes reach
/// into `range` (all of a ligature when the range starts or ends inside it), merged along each
/// line: one rectangle per stretch of a line, not per word, so a band has no notches where
/// words meet (#305; the egui `compare_view::range_rects`).
pub fn laid_range_rects(laid: &LaidBlock, range: &Range<usize>) -> Vec<[f32; 4]> {
    laid_range_rects_in(laid, range, &laid.lines)
}

/// The wrapped rows that intersect a clip in laid-block coordinates.
pub(crate) fn visible_laid_rows(laid: &LaidBlock, top: f32, bottom: f32) -> Range<usize> {
    let start = laid.lines.partition_point(|line| line.bottom <= top);
    let end = start + laid.lines[start..].partition_point(|line| line.top < bottom);
    start..end
}

pub(crate) fn laid_range_rects_in(
    laid: &LaidBlock,
    range: &Range<usize>,
    rows: &[LaidLine],
) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    if range.is_empty() {
        return out;
    }
    for line in rows {
        let mut run: Option<[f32; 4]> = None;
        for item in &line.items {
            for (bytes, x0, x1) in item.clusters() {
                let inside = matches!(laid.to_unit(bytes.start),
                    Some(obs_layout::UnitPos::Text(b)) if b < range.end && range.start < b + bytes.len());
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

fn word_rect(laid: &LaidBlock, range: Range<usize>) -> Option<(f32, f32, f32, f32)> {
    for line in &laid.lines {
        if line.bytes.end <= range.start || line.bytes.start >= range.end {
            continue;
        }
        let (mut x0, mut x1) = (f32::INFINITY, f32::NEG_INFINITY);
        for item in &line.items {
            // `from_unit` may point before inline objects sharing the range's first byte.
            // Only source text, not those separately accessible markers, belongs here.
            if !matches!(
                laid.to_unit(item.bytes.start),
                Some(obs_layout::UnitPos::Text(_))
            ) {
                continue;
            }
            for (b, a, z) in item.clusters() {
                if b.start < range.end && b.end > range.start {
                    x0 = x0.min(a);
                    x1 = x1.max(z);
                }
            }
        }
        if x0 < x1 {
            return Some((x0, line.top, x1, line.bottom));
        }
    }
    None
}

/// What the colour roles of laid text are painted in (the egui `Palette`'s roles).
pub fn role_color(palette: &TonePalette, role: ColorRole) -> Hsla {
    hsla(palette.color(role))
}

/// Tests (#380): the paragraph nodes the last frame painted. GPUI's test windows never turn
/// accessibility on (#374), so the node each block would give AccessKit is recorded here, as
/// its element writes it.
#[cfg(feature = "test-support")]
pub mod observed {
    use std::cell::{Cell, RefCell};

    use super::LinkNode;
    use gpui_kit::{Bounds, Pixels, Role};

    /// A paragraph node, as the block's element writes it.
    #[derive(Debug, Clone)]
    pub struct Paragraph {
        pub role: Role,
        pub value: String,
        pub rtl: bool,
        pub links: Vec<LinkNode>,
        /// The AccessKit nodes of `links` as `a11y_synthetic_children` hands them to GPUI,
        /// each with the key its synthetic node id is made from. (GPUI's test windows never
        /// turn AccessKit on, and its subtree builder is GPUI's own, so the tree itself is
        /// not read.)
        pub link_nodes: Vec<(usize, gpui_kit::accesskit::Node)>,
        pub bounds: Bounds<Pixels>,
        /// Glyphs painted.
        pub glyphs: usize,
        /// Where each glyph painted is (just inside its start, a third of an em over its
        /// baseline), in window points, and its colour (#382: text-colour Highlights recolour
        /// glyphs).
        pub glyph_colors: Vec<(gpui_kit::Point<Pixels>, obs_engine::Rgb)>,
    }

    /// What a pane painted with its text (#381), in window points.
    #[derive(Debug, Clone, Default)]
    pub struct Overlay {
        /// Each Find match's rectangles, and whether it is the current match.
        pub found: Vec<(Bounds<Pixels>, bool)>,
        pub selection: Vec<Bounds<Pixels>>,
        /// The hovered Tagged word's underline.
        pub underline: Vec<Bounds<Pixels>>,
        /// The jump flash's rectangles, and its colour's alpha (it fades out).
        pub flash: Vec<Bounds<Pixels>>,
        pub flash_alpha: f32,
        /// The Highlights, Note markers and Visual filters' matches (#382).
        pub marks: crate::marks::MarkLayer,
        /// The pane's bounds, in window points: which pane painted it.
        pub pane: Bounds<Pixels>,
        /// The pane asked for the pointing-hand cursor over itself (a Scripture reference is
        /// under the pointer).
        pub pointing_hand: bool,
    }

    thread_local! {
        static FRAME: RefCell<Vec<Paragraph>> = const { RefCell::new(Vec::new()) };
        static OVERLAYS: RefCell<Vec<Overlay>> = const { RefCell::new(Vec::new()) };
        static SNIPPETS: RefCell<Vec<(String, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
        static TINTS: RefCell<Vec<Bounds<Pixels>>> = const { RefCell::new(Vec::new()) };
        static SNIPPET_GLYPHS: RefCell<Vec<(String, Glyphs)>> =
            const { RefCell::new(Vec::new()) };
        static INLINE_CUES: RefCell<Vec<Bounds<Pixels>>> = const { RefCell::new(Vec::new()) };
        static RECORDING_PARAGRAPHS: Cell<bool> = const { Cell::new(true) };
    }

    /// Whether the blocks painted on this thread record themselves for [`paragraphs`] (on
    /// unless turned off). The headless bench (#384) turns it off: the app records nothing,
    /// and a block's record (its links and their AccessKit nodes, made each frame) costs
    /// many times the paint it describes.
    pub fn record_paragraphs(on: bool) {
        RECORDING_PARAGRAPHS.set(on);
    }

    pub(super) fn recording_paragraphs() -> bool {
        RECORDING_PARAGRAPHS.get()
    }

    /// Glyphs painted, each where it is (as [`Paragraph::glyph_colors`]) and in its colour.
    pub type Glyphs = Vec<(gpui_kit::Point<Pixels>, obs_engine::Rgb)>;

    pub(super) fn begin() {
        FRAME.with(|f| f.borrow_mut().clear());
        OVERLAYS.with(|f| f.borrow_mut().clear());
        SNIPPETS.with(|f| f.borrow_mut().clear());
        TINTS.with(|f| f.borrow_mut().clear());
        SNIPPET_GLYPHS.with(|f| f.borrow_mut().clear());
        INLINE_CUES.with(|f| f.borrow_mut().clear());
    }

    pub(super) fn record_snippet_glyphs(text: String, glyphs: Glyphs) {
        SNIPPET_GLYPHS.with(|f| f.borrow_mut().push((text, glyphs)));
    }

    /// The glyphs of each snippet the last frame painted that show (inside what clips them),
    /// by the snippet's text.
    pub fn snippet_glyphs() -> Vec<(String, Glyphs)> {
        SNIPPET_GLYPHS.with(|f| f.borrow().clone())
    }

    /// Start a new frame's record: the reading panes' prepaint does it, and so does the Shell
    /// for frames with no pane (a Search Tab alone, #394).
    pub fn begin_frame() {
        begin();
    }

    pub(super) fn record_tint(bounds: Bounds<Pixels>) {
        TINTS.with(|f| f.borrow_mut().push(bounds));
    }

    /// The search-hit bands the last frame painted under snippets' glyphs (#394), in window
    /// points.
    pub fn tints() -> Vec<Bounds<Pixels>> {
        TINTS.with(|f| f.borrow().clone())
    }

    pub(super) fn record_snippet(text: String, bounds: Bounds<Pixels>) {
        SNIPPETS.with(|f| f.borrow_mut().push((text, bounds)));
    }

    /// The text of the snippets (a reference's preview) the last frame painted.
    pub fn snippets() -> Vec<String> {
        SNIPPETS.with(|f| f.borrow().iter().map(|(t, _)| t.clone()).collect())
    }

    /// Where the snippets the last frame painted were, in window points: what of their text
    /// shows.
    pub fn snippet_bounds() -> Vec<Bounds<Pixels>> {
        SNIPPETS.with(|f| f.borrow().iter().map(|(_, b)| *b).collect())
    }

    pub(super) fn record_inline_cue(
        laid: &obs_layout::LaidBlock,
        rows: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        clip: Bounds<Pixels>,
    ) {
        let Some(prefix) = laid.text.strip_suffix('…') else {
            return;
        };
        let Some(last) = laid
            .lines
            .last()
            .filter(|line| line.bytes.contains(&prefix.len()))
        else {
            return;
        };
        if !rows.contains(&(laid.lines.len() - 1)) {
            return;
        }
        for (bytes, x0, x1) in last.items.iter().flat_map(|item| item.clusters()) {
            if bytes.contains(&prefix.len()) {
                let rect = Bounds::new(
                    bounds.origin + gpui_kit::point(gpui_kit::px(x0), gpui_kit::px(last.top)),
                    gpui_kit::size(gpui_kit::px(x1 - x0), gpui_kit::px(last.bottom - last.top)),
                )
                .intersect(&clip);
                if rect.size.width > gpui_kit::px(0.0) && rect.size.height > gpui_kit::px(0.0) {
                    INLINE_CUES.with(|f| f.borrow_mut().push(rect));
                }
            }
        }
    }

    /// Trailing ellipsis clusters in clipped snippets painted in the last frame.
    pub fn inline_cue_bounds() -> Vec<Bounds<Pixels>> {
        INLINE_CUES.with(|f| f.borrow().clone())
    }

    pub(super) fn record_overlay(o: Overlay) {
        OVERLAYS.with(|f| f.borrow_mut().push(o));
    }

    /// What the last frame's reading panes painted with their text, one per pane.
    pub fn overlays() -> Vec<Overlay> {
        OVERLAYS.with(|f| f.borrow().clone())
    }

    pub(super) fn record(p: Paragraph) {
        FRAME.with(|f| f.borrow_mut().push(p));
    }

    /// The paragraphs the last frame's reading panes painted, top to bottom.
    pub fn paragraphs() -> Vec<Paragraph> {
        FRAME.with(|f| f.borrow().clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A screen reader can press a Footnote marker: its node offers AccessKit `Click` (GPUI
    /// offers it only for an element with a click listener or a `Click` listener), and
    /// `Focus`. Headless windows build no AccessKit tree (#374), so the node is read from the
    /// element itself, as GPUI writes it.
    #[gpui_kit::test]
    fn a_footnote_marker_offers_a_screen_reader_click(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            let focus = cx.focus_handle();
            let el = marker_control(0, "Footnote a".into(), None, &focus, |_| {});
            let mut node = accesskit::Node::new(Role::Button);
            el.write_a11y_info(&mut node);
            assert_eq!(node.label(), Some("Footnote a"));
            assert!(node.supports_action(accesskit::Action::Click));
            assert!(node.supports_action(accesskit::Action::Focus));
        });
    }

    /// The headless bench's shared budget ends with its frame (#384 review, B-498-1): a pane
    /// drawn after it, as the Shell-driven scenarios' panes are, lays out within its own
    /// [`SYNC_BUDGET`], not what the last reading frame left.
    #[cfg(feature = "bench")]
    #[test]
    fn the_bench_shared_budget_does_not_outlast_its_frame() {
        assert_eq!(sync_budget(), SYNC_BUDGET);
        bench_budget::shared(SYNC_BUDGET, || {
            bench_budget::spend(SYNC_BUDGET - std::time::Duration::from_micros(500));
            assert_eq!(sync_budget(), std::time::Duration::from_micros(500));
            bench_budget::spend(SYNC_BUDGET);
            assert_eq!(sync_budget(), std::time::Duration::ZERO);
        });
        assert_eq!(sync_budget(), SYNC_BUDGET);
    }
}
