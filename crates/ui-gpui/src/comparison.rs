//! Text Comparison on GPUI (#393; the egui `compare_view.rs` and the Shell's `comparison_body`
//! and `comparison_chips`, #18 rules 11–14).
//!
//! - **The Bible chips** under the Tab's header: one per Bible compared, its ☆ making it the ★
//!   base Bible the others are marked against and its × removing it; + Bible (a menu of the
//!   library's other Bibles); the Differences switch; and a typed range's removable chip
//!   ("Show the whole chapter").
//! - **The Verse blocks**: the engine's [`verse_blocks`], one block per Standard Verse with a
//!   row per Bible, virtualized like a reading pane (a [`HeightIndex`] of estimates until each
//!   block is laid out). Each row's text is laid out by our text pipeline on the layout
//!   workers ([`SnippetCache`]; Hebrew rows right to left) and painted with `paint_glyph`
//!   ([`SnippetElement`]); a faint bar shows, and another frame is asked for, until it is.
//! - **The marks**: the words that differ from the ★ base tinted in the search-hit colour, ‸
//!   under where base words are missing; "not compared" beside a row in another language; the
//!   Bible's own number where it differs; "— not in this Bible —" for an Absent verse; a
//!   merged Verse's "31:55 is shown at 32:1".
//! - **Its states**: with no blocks, what to do; a Bible that cannot be opened keeps its row
//!   with a plain message, and the error state above the blocks (Retry, Details, #223).
//! - **The Find bar** (#175): Ctrl+F finds in every row on a worker ([`FindBar`]); the current
//!   match is scrolled into view, within a block taller than the view too.
//!
//! The view follows its Tab's location (moved by its Link set or the reference box); scrolling
//! it moves the Link set, through each Bible's Verse map. The Shell keeps each Text Comparison
//! Tab's [`ComparisonPane`] from the Tab's opening to its closing ([`Shell::comparison`]),
//! gives it what it compares before the Tabs draw ([`Shell::sync_comparisons`]) and takes
//! what the user did in it in the next frame ([`Shell::comparison_reports`]). It has no text
//! fields of its own (the Find bar's field is its Tab view's, made in the window showing it),
//! so one pane serves the Tab in whichever window shows it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::{Button, TestSupportExt, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnchoredPositionMode, AnyElement, App, AvailableSpace, Bounds, ContentMask, Context,
    DispatchPhase, Element, ElementId, Entity, FocusHandle, GlobalElementId, Hsla,
    InspectorElementId, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    PathBuilder, Pixels, Point, Render, Role, ScrollDelta, ScrollEvent, SharedString, Style,
    WeakEntity, Window, anchored, deferred, div, fill, point, px, relative, size,
};
use obs_engine::resource_text_size::ResourceTextSizes;
use obs_engine::{Cell, ComparedBible, Marks, TabId, TabKind, Tool, VerseBlock, verse_blocks};
use obs_layout::{ColorRole, LaidBlock, TextSettings, UnitPos};
use obs_model::{Direction, ResourceType};
use obs_reading::{HeightIndex, ReadingDoc, SnippetCache, TonePalette};
use obs_scripture::{Passage, RefStyle, Standard, Verse, VerseMap, format_passage};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip};
use crate::context_menu::VerseCopy;
use crate::find::{FindBar, FindHost};
use crate::icons::Icon;
use crate::reading::{SnippetElement, laid_range_rects};
use crate::theme::Look;
use crate::tokens::{alpha, inset, mark, radius, rgba, scale, size, space, stroke, text};

/// The abbreviation column's width.
pub const LABEL_WIDTH: f32 = size::LABEL_COLUMN + space::XL;
/// A Verse block's reference line.
const BLOCK_HEAD: f32 = size::ROW_COMPACT;
/// Space below each row and below each block.
const ROW_GAP: f32 = space::S;
const BLOCK_GAP: f32 = space::L;
const MARGIN: f32 = space::L;
const SCROLLBAR: f32 = size::SCROLLBAR;
/// What an Absent verse's row says (#10 rule 8).
pub const ABSENT: &str = "— not in this Bible —";
/// What a row in another language than the base says (#18 rule 14).
pub const NOT_COMPARED: &str = "not compared";
/// What a Text Comparison with no Verse blocks says.
pub const NOTHING_TO_COMPARE: &str = "Go to a passage, or link this Tab to a Bible";
/// A row whose Bible could not be opened (#223): the base's, and another's.
pub const BASE_UNAVAILABLE: &str =
    "Base Bible unavailable: it could not be opened, so differences are not shown.";
pub const UNAVAILABLE: &str = "Bible unavailable: it could not be opened.";
/// The Verse blocks' accessible name (a Document, as the egui pane publishes it).
pub const PANE_LABEL: &str = "Text Comparison";
/// The + Bible menu's accessible name, and what it says when every Bible is compared.
pub const ADD_BIBLE: &str = "+ Bible";
pub const ADD_BIBLE_MENU: &str = "Add a Bible";
pub const EVERY_BIBLE_SHOWN: &str = "Every Bible is shown";
/// The Differences switch.
pub const DIFFERENCES: &str = "Differences";
/// A chip's ☆ and a typed range's chip, as the egui tooltips say.
pub const BASE_TIP: &str = "Compare the others with this Bible";
pub const WHOLE_CHAPTER_TIP: &str = "Show the whole chapter";

/// A selected Bible keeps its row even when its Resource cannot be opened.
pub struct ComparisonBible {
    pub id: String,
    pub abbreviation: String,
    pub language: String,
    pub doc: Result<Arc<ReadingDoc>, String>,
}

impl ComparedBible for ComparisonBible {
    fn language(&self) -> &str {
        &self.language
    }

    fn verse_map(&self) -> Option<&VerseMap> {
        self.doc
            .as_ref()
            .ok()
            .and_then(|d| ComparedBible::verse_map(d.as_ref()))
    }

    fn verse_at(&self, native: Verse) -> Option<(Verse, u16)> {
        self.doc
            .as_ref()
            .ok()
            .and_then(|d| ComparedBible::verse_at(d.as_ref(), native))
    }

    fn verse_text(&self, native: Verse) -> Option<String> {
        self.doc
            .as_ref()
            .ok()
            .and_then(|d| ComparedBible::verse_text(d.as_ref(), native))
    }
}

impl From<Arc<ReadingDoc>> for ComparisonBible {
    fn from(doc: Arc<ReadingDoc>) -> Self {
        Self {
            id: doc.manifest.resource_id.clone(),
            abbreviation: doc.manifest.abbreviation.clone(),
            language: doc.manifest.language.clone(),
            doc: Ok(doc),
        }
    }
}

/// What the view compares; a change makes the Verse blocks again.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    bibles: Vec<(String, Option<String>)>,
    base: Option<usize>,
    differences: bool,
    extent: Vec<Verse>,
}

/// One Text Comparison Tab's view (the egui `ComparisonView`): its Verse blocks, their heights
/// and where it is scrolled.
pub struct ComparisonView {
    docs: Vec<ComparisonBible>,
    key: Option<Key>,
    blocks: Vec<VerseBlock>,
    heights: HeightIndex,
    width: f32,
    /// The height the blocks were drawn in last frame.
    viewport_height: f32,
    settings: TextSettings,
    /// The Bibles with their own Text size (#292): each row is drawn at its Bible's.
    own_sizes: ResourceTextSizes,
    /// The Interface size's zoom (#137): the rows' text and the view's points are that much
    /// larger, as egui's `zoom_factor` draws them.
    zoom: f32,
    /// The top of the view: a block, and how far into it.
    anchor: (usize, f32),
    /// The location last taken from or reported to the engine.
    pub synced: Option<Verse>,
    snippets: SnippetCache,
    /// Bumped whenever the Verse blocks are made again (a Find bar searches them anew, #175).
    generation: u64,
    /// The Find bar's current match is to be scrolled into view once drawn (#175).
    revealing: bool,
    /// Rows in view the last frame drew as placeholders, waiting for their layout (`None`:
    /// not drawn since its text settings changed).
    placeholders: Option<usize>,
}

impl ComparisonView {
    pub fn new(settings: TextSettings) -> Self {
        Self {
            docs: Vec::new(),
            key: None,
            blocks: Vec::new(),
            heights: HeightIndex::new(Vec::new()),
            width: 400.0,
            viewport_height: 400.0,
            settings,
            own_sizes: ResourceTextSizes::default(),
            zoom: 1.0,
            anchor: (0, 0.0),
            synced: None,
            snippets: SnippetCache::default(),
            generation: 0,
            revealing: false,
            placeholders: None,
        }
    }

    /// Compare `docs` (row order) over `extent`, marked against the row `base`. Makes the
    /// blocks again only when something changed (true then); the view stays on the same
    /// Standard Verse.
    pub fn set(
        &mut self,
        docs: Vec<ComparisonBible>,
        base: Option<usize>,
        differences: bool,
        extent: Vec<Verse>,
    ) -> bool {
        let key = Key {
            bibles: docs
                .iter()
                .map(|d| (d.id.clone(), d.doc.as_ref().err().cloned()))
                .collect(),
            base,
            differences,
            extent,
        };
        if self.key.as_ref() == Some(&key) {
            return false;
        }
        let at = self.current_location();
        let bibles: Vec<&dyn ComparedBible> =
            docs.iter().map(|d| d as &dyn ComparedBible).collect();
        let base_available = base
            .and_then(|i| docs.get(i))
            .is_some_and(|d| d.doc.is_ok());
        self.blocks = verse_blocks(&key.extent, &bibles, base, differences && base_available);
        self.generation += 1;
        self.docs = docs;
        self.key = Some(key);
        self.reset_heights();
        self.anchor = (0, 0.0);
        if let Some(v) = at {
            self.jump_to(v);
        }
        true
    }

    pub fn set_settings(&mut self, settings: TextSettings) -> bool {
        if settings == self.settings {
            return false;
        }
        self.settings = settings;
        self.text_size_changed();
        true
    }

    /// The Bibles with their own Text size (#292); a change lays the rows out again at their
    /// new sizes, on the same Verse block.
    pub fn set_own_sizes(&mut self, own: &ResourceTextSizes) -> bool {
        if *own == self.own_sizes {
            return false;
        }
        self.own_sizes = own.clone();
        self.text_size_changed();
        true
    }

    /// The Interface size's zoom (#137): a change lays the rows out again at the new size, on
    /// the same Verse block.
    pub fn set_zoom(&mut self, zoom: f32) -> bool {
        if (zoom - self.zoom).abs() <= f32::EPSILON {
            return false;
        }
        self.zoom = zoom;
        self.text_size_changed();
        true
    }

    /// `v` points at the Interface size.
    fn pt(&self, v: f32) -> f32 {
        v * self.zoom
    }

    fn text_size_changed(&mut self) {
        // Rows queued for layout at the old settings are not wanted any more (#299).
        self.snippets.forget_pending();
        self.placeholders = None;
        self.reset_heights();
    }

    pub fn settings(&self) -> &TextSettings {
        &self.settings
    }

    /// The Text settings row `row` is drawn with: its Bible's own size, else the global one,
    /// at the Interface size.
    pub fn row_settings(&self, row: usize) -> TextSettings {
        let own = (self.docs.get(row)).and_then(|d| self.own_sizes.get(&d.id));
        TextSettings {
            size: self.pt(own.unwrap_or(self.settings.size)),
            ..self.settings
        }
    }

    /// Whether a frame has drawn every row in view since the text settings last changed,
    /// none as a placeholder (the Text size bench's "change shown", #299).
    pub fn drew_all_text(&self) -> bool {
        self.placeholders == Some(0)
    }

    fn set_width(&mut self, width: f32) {
        if (width - self.width).abs() > 0.5 {
            self.width = width;
            self.reset_heights();
        }
    }

    fn reset_heights(&mut self) {
        let estimates = (0..self.blocks.len()).map(|i| self.estimate(i)).collect();
        self.heights = HeightIndex::new(estimates);
        self.anchor.1 = 0.0;
    }

    /// The height of one line of row `row`'s text.
    fn line_height(&self, row: usize) -> f32 {
        let settings = self.row_settings(row);
        settings.size * settings.line_spacing * scale::ROW_LINE
    }

    fn text_width(&self) -> f32 {
        (self.width - self.pt(LABEL_WIDTH)).max(self.pt(size::TEXT_MIN))
    }

    fn estimate(&self, i: usize) -> f32 {
        let Some(b) = self.blocks.get(i) else {
            return 0.0;
        };
        let rows: f32 = (b.cells.iter().enumerate())
            .map(|(row, c)| {
                let size = self.row_settings(row).size;
                let per_line = (self.text_width() / (size * 0.5)).max(10.0);
                let lines = match &c.cell {
                    Cell::Text { text, .. } => (text.chars().count() as f32 / per_line).ceil(),
                    _ => 1.0,
                };
                lines.max(1.0) * self.line_height(row) + self.pt(ROW_GAP)
            })
            .sum();
        self.pt(BLOCK_HEAD) + rows + self.pt(BLOCK_GAP)
    }

    /// Move so `verse`'s block is at the top (or the nearest block before it).
    pub fn jump_to(&mut self, verse: Verse) {
        let i = self.blocks.partition_point(|b| b.verse <= verse);
        self.anchor = (i.saturating_sub(1), 0.0);
    }

    /// The Verse blocks, in order.
    pub fn blocks(&self) -> &[VerseBlock] {
        &self.blocks
    }

    /// Which version of its Verse blocks it shows: it changes whenever they are made again.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The text of every row with text, as (Verse block, row, text), for its Find bar.
    pub fn find_rows(&self) -> Vec<(usize, usize, String)> {
        let mut rows = Vec::new();
        for (b, block) in self.blocks.iter().enumerate() {
            for (r, c) in block.cells.iter().enumerate() {
                if let Cell::Text { text, .. } = &c.cell
                    && !text.is_empty()
                {
                    rows.push((b, r, text.clone()));
                }
            }
        }
        rows
    }

    /// The height the blocks were drawn in last frame.
    pub fn viewport_height(&self) -> f32 {
        self.viewport_height
    }

    /// Verse block `i`'s height (measured once drawn, else estimated).
    pub fn block_height(&self, i: usize) -> f32 {
        self.heights.height(i)
    }

    /// Whether Verse block `i` has been laid out and measured.
    pub fn is_measured(&self, i: usize) -> bool {
        self.heights.is_measured(i)
    }

    /// The Verse block at the top of the view, and how far into it the view is scrolled.
    pub fn anchor(&self) -> (usize, f32) {
        self.anchor
    }

    /// The Verse block at the top of the view.
    pub fn top_block(&self) -> usize {
        self.anchor.0
    }

    /// Show the Find bar's current match, in Verse block `i` (#175): bring the block to the
    /// top unless the pane draws it from where the view is, then let the pane scroll within
    /// the block until the match's line is in view (a block can be taller than the view).
    /// True when the view moved.
    pub fn reveal_match(&mut self, i: usize) -> bool {
        if i >= self.blocks.len() {
            return false;
        }
        self.revealing = true;
        let top = self.heights.offset(i)
            - (self.heights.offset(self.anchor.0) + f64::from(self.anchor.1));
        if i == self.anchor.0 || (i > self.anchor.0 && top < f64::from(self.viewport_height)) {
            return false;
        }
        self.anchor = (i, 0.0);
        true
    }

    /// After a frame drew the current Find match of Verse block `block` at `at` (the block's
    /// top, the match's top and bottom, from the top of the view), or did not draw it
    /// (`pending`: its row is still being laid out): scroll so it is in view. True when the
    /// view moved.
    fn reveal_drawn(&mut self, block: usize, at: Option<(f32, f32, f32)>, pending: bool) -> bool {
        let to = match at {
            Some((_, top, bottom)) if top >= 0.0 && bottom <= self.viewport_height => None,
            // Its line at the top, below a block heading's worth of context.
            Some((block_top, top, _)) => {
                Some((block, (top - block_top - self.pt(BLOCK_HEAD)).max(0.0)))
            }
            // Not laid out yet: try again next frame.
            None if pending => return false,
            None => Some((block, 0.0)),
        };
        match to {
            Some(to) if to != self.anchor => {
                self.anchor = to;
                true
            }
            _ => {
                self.revealing = false;
                false
            }
        }
    }

    /// The Standard Verse whose block is at the top of the view.
    pub fn current_location(&self) -> Option<Verse> {
        self.blocks.get(self.anchor.0).map(|b| b.verse)
    }

    /// Scroll by `dy` points; the last block can reach the top, then expose its overflow.
    pub fn scroll_by(&mut self, dy: f32) {
        if self.blocks.is_empty() {
            return;
        }
        let max = self.max_scroll();
        let y = (self.heights.offset(self.anchor.0) + f64::from(self.anchor.1) + f64::from(dy))
            .clamp(0.0, max);
        self.anchor = self.heights.at(y);
    }

    fn max_scroll(&mut self) -> f64 {
        self.heights
            .offset(self.blocks.len().saturating_sub(1))
            .max(self.heights.total() - f64::from(self.viewport_height))
            .max(0.0)
    }

    /// The scroll position and total height, for the scroll bar.
    fn position(&mut self) -> (f64, f64) {
        (
            self.heights.offset(self.anchor.0) + f64::from(self.anchor.1),
            self.heights.total(),
        )
    }

    fn rtl(&self, row: usize) -> bool {
        self.docs
            .get(row)
            .and_then(|d| d.doc.as_ref().ok())
            .is_some_and(|d| d.direction() == Direction::Rtl)
    }

    fn abbreviation(&self, row: usize) -> &str {
        self.docs.get(row).map_or("", |d| d.abbreviation.as_str())
    }

    /// Layouts still being made.
    pub fn has_pending(&self) -> bool {
        self.snippets.has_pending()
    }
}

/// Where a ‸ goes for text byte `at`: before the word starting there, or after the last
/// word. Returns `[x, top, bottom]`.
pub fn caret_at(laid: &LaidBlock, at: usize) -> Option<[f32; 3]> {
    let mut before: Option<(usize, [f32; 3])> = None;
    let mut last: Option<(usize, [f32; 3])> = None;
    for line in &laid.lines {
        for item in &line.items {
            for (bytes, x0, x1) in item.clusters() {
                let Some(UnitPos::Text(b)) = laid.to_unit(bytes.start) else {
                    continue;
                };
                let (start, end) = if item.rtl { (x1, x0) } else { (x0, x1) };
                if b >= at && before.is_none_or(|(p, _)| b < p) {
                    before = Some((b, [start, line.top, line.bottom]));
                }
                if last.is_none_or(|(p, _)| b > p) {
                    last = Some((b, [end, line.top, line.bottom]));
                }
            }
        }
    }
    before.or(last).map(|(_, c)| c)
}

/// The highlight rectangles `[x0, y0, x1, y1]` of the clusters of `laid` whose bytes reach
/// into `range` (the egui `compare_view::range_rects`, shared with the reading pane).
pub fn range_rects(laid: &LaidBlock, range: &Range<usize>) -> Vec<[f32; 4]> {
    laid_range_rects(laid, range)
}

/// The chips' state: each Bible compared (id and abbreviation), which is the ★ base, the
/// Differences switch, a typed range's chip, and the library's other Bibles for + Bible.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chips {
    pub bibles: Vec<(String, String)>,
    pub base: Option<usize>,
    pub differences: bool,
    pub range: Option<String>,
    pub others: Vec<(String, String)>,
}

/// Where a Verse block was drawn last frame, and its rows, from the top of the view.
#[derive(Debug, Clone)]
struct BlockSpot {
    index: usize,
    top: f32,
    bottom: f32,
    /// Each row's index, top and bottom (its gap below included).
    rows: Vec<(usize, f32, f32)>,
}

/// A right-click on a Verse block: its Standard Verse, the row's Verses (a row with text),
/// and where, in window points.
#[derive(Debug, Clone)]
pub struct ComparisonMenuRequest {
    pub verse: Verse,
    pub copy: Option<VerseCopy>,
    pub at: Point<Pixels>,
}

/// One Text Comparison Tab's pane: its chips, its error state and its Verse blocks.
pub struct ComparisonPane {
    shell: WeakEntity<Shell>,
    tab: TabId,
    view: ComparisonView,
    /// Text size measured from the actual painted snippets (#459).
    #[cfg(feature = "bench")]
    pub bench_text_paint: crate::reading::SnippetPaintProbe,
    chips: Chips,
    /// The Bibles that could not be opened, with why, kept until Retry (the egui Tab's
    /// `comparison_errors`): a failed read is not tried again each frame.
    errors: BTreeMap<String, String>,
    /// The error state's message and details (the errors, shown on Details).
    error_state: Option<(String, String)>,
    /// The messages whose Details is open, kept while another shows (egui keeps it in its
    /// memory, keyed by the message).
    details_open: HashSet<String>,
    palette: TonePalette,
    scroll_speed: f32,
    find: Option<FindBar>,
    focus: FocusHandle,
    /// + Bible and its menu's items: the keyboard goes to the first when it opens.
    add_button: FocusHandle,
    add_items: Vec<FocusHandle>,
    add_open: bool,
    /// The press that toggles the open menu was on + Bible itself.
    add_pressed: bool,
    /// The pane's bounds as last drawn, in window points.
    bounds: Bounds<Pixels>,
    spots: Vec<BlockSpot>,
    /// The left button went down in the scroll bar's track: once the press is a drag, the
    /// thumb follows the pointer.
    dragging: bool,
    /// Where the left button went down, and the Bible whose row was beside it as the pane was
    /// drawn then, until the button comes up or the pointer moves past
    /// [`crate::reading::CLICK_SLOP`] (a drag): a click (egui's `clicked()`).
    click_from: Option<(Point<Pixels>, Option<String>)>,
    /// What the user did since the Shell last asked ([`Shell::comparison_reports`]).
    user_moved: bool,
    clicked_into: Option<String>,
    menu_request: Option<ComparisonMenuRequest>,
}

impl ComparisonPane {
    pub fn new(shell: WeakEntity<Shell>, tab: TabId, settings: TextSettings, cx: &App) -> Self {
        Self {
            shell,
            tab,
            view: ComparisonView::new(settings),
            #[cfg(feature = "bench")]
            bench_text_paint: Default::default(),
            chips: Chips::default(),
            errors: BTreeMap::new(),
            error_state: None,
            details_open: HashSet::new(),
            palette: TonePalette::for_theme(obs_engine::PageTone::Paper, false),
            scroll_speed: 1.0,
            find: None,
            focus: cx.focus_handle().tab_stop(true),
            add_button: cx.focus_handle(),
            add_items: Vec::new(),
            add_open: false,
            add_pressed: false,
            bounds: Bounds::default(),
            spots: Vec::new(),
            dragging: false,
            click_from: None,
            user_moved: false,
            clicked_into: None,
            menu_request: None,
        }
    }

    pub fn view(&self) -> &ComparisonView {
        &self.view
    }

    pub fn view_mut(&mut self) -> &mut ComparisonView {
        &mut self.view
    }

    /// The Bibles that could not be opened, with why.
    pub fn errors(&self) -> &BTreeMap<String, String> {
        &self.errors
    }

    /// The Page tone's palette it draws in.
    pub fn palette(&self) -> TonePalette {
        self.palette
    }

    /// The chips as last given.
    pub fn chips(&self) -> &Chips {
        &self.chips
    }

    /// Where the Verse blocks were drawn last frame, in window points.
    pub fn bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    /// Where each row of the blocks in view was drawn last frame, in window points: its Verse
    /// block, its row and its bounds (the label column and the text).
    pub fn row_bounds(&self) -> Vec<(usize, usize, Bounds<Pixels>)> {
        let b = self.bounds;
        (self.spots.iter())
            .flat_map(|s| {
                s.rows.iter().map(move |&(row, top, bottom)| {
                    (
                        s.index,
                        row,
                        Bounds {
                            origin: point(b.origin.x, b.origin.y + px(top)),
                            size: size(b.size.width, px(bottom - top)),
                        },
                    )
                })
            })
            .collect()
    }

    /// The Verse blocks' keyboard focus.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The Tab's Find bar, while it is open.
    pub fn find(&self) -> Option<&FindBar> {
        self.find.as_ref()
    }

    /// Open the Find bar (Ctrl+F) with `text`, or as it was; the keyboard goes into its field.
    pub fn open_find(&mut self, text: Option<String>) {
        let bar = self.find.get_or_insert_with(FindBar::default);
        if let Some(text) = text {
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
        self.view.revealing = false;
    }

    /// Whether the user scrolled the blocks (or a Find step did) since the last ask.
    pub fn take_user_moved(&mut self) -> bool {
        std::mem::take(&mut self.user_moved)
    }

    /// The Bible whose row was clicked or right-clicked since the last ask: the one the Tab's
    /// Text size controls change (#292).
    pub fn take_clicked_into(&mut self) -> Option<String> {
        self.clicked_into.take()
    }

    pub fn take_menu_request(&mut self) -> Option<ComparisonMenuRequest> {
        self.menu_request.take()
    }

    /// What it compares this frame (the egui `comparison_body` before it draws), at the
    /// Interface size's `zoom`. True when anything it shows changed.
    #[allow(clippy::too_many_arguments)]
    fn sync(
        &mut self,
        docs: Vec<ComparisonBible>,
        errors: BTreeMap<String, String>,
        chips: Chips,
        extent: Vec<Verse>,
        location: Option<Verse>,
        session: &obs_engine::Session,
        palette: TonePalette,
        zoom: f32,
    ) -> bool {
        let mut changed = false;
        let error_state = error_state_of(&docs);
        if self.error_state != error_state {
            self.error_state = error_state;
            changed = true;
        }
        if self.errors != errors {
            self.errors = errors;
            changed = true;
        }
        if self.chips != chips {
            self.chips = chips;
            changed = true;
        }
        if self.palette != palette {
            self.palette = palette;
            changed = true;
        }
        self.scroll_speed = session.appearance.scroll_speed;
        let base = self.chips.base;
        let differences = self.chips.differences;
        changed |= self.view.set_settings(session.text);
        changed |= self.view.set_own_sizes(session.resource_text_sizes());
        changed |= self.view.set_zoom(zoom);
        changed |= self.view.set(docs, base, differences, extent);
        if location != self.view.synced {
            if let Some(v) = location {
                self.view.jump_to(v);
            }
            self.view.synced = location;
            changed = true;
        }
        changed
    }

    /// Run engine command `id` in the Shell, after this event.
    fn run(&self, cx: &mut App, id: &'static str, params: Value) {
        let shell = self.shell.clone();
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    s.run_in(cx, id, &params);
                });
            }
        });
    }

    fn add_item(&mut self, i: usize, cx: &mut Context<Self>) -> FocusHandle {
        while self.add_items.len() <= i {
            self.add_items.push(cx.focus_handle());
        }
        self.add_items[i].clone()
    }

    fn toggle_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.add_open {
            self.close_add(window, cx);
            return;
        }
        self.add_open = true;
        self.add_pressed = false;
        // The keyboard goes to the first item; with every Bible shown there is none, and it
        // stays on + Bible (whose Esc closes the menu).
        let to = if self.chips.others.is_empty() {
            self.add_button.clone()
        } else {
            self.add_item(0, cx)
        };
        window.focus(&to, cx);
        cx.notify();
    }

    /// Close + Bible's menu; the keyboard goes back to + Bible if it was in it.
    fn close_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_open = false;
        if self.add_items.iter().any(|f| f.is_focused(window)) {
            window.focus(&self.add_button, cx);
        }
        cx.notify();
    }

    /// A key in + Bible's menu: Esc closes it, Up and Down move between its items.
    fn add_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.chips.others.len().min(self.add_items.len());
        let at = self.add_items[..n]
            .iter()
            .position(|f| f.is_focused(window));
        let next = match (ev.keystroke.key.as_str(), at) {
            ("escape", _) => {
                self.close_add(window, cx);
                cx.stop_propagation();
                return;
            }
            _ if n == 0 => return,
            ("down", Some(i)) => (i + 1) % n,
            ("down", None) => 0,
            ("up", Some(i)) => (i + n - 1) % n,
            ("up", None) => n - 1,
            _ => return,
        };
        let item = self.add_items[next].clone();
        window.focus(&item, cx);
        cx.stop_propagation();
    }

    /// The chips under the header (the egui `comparison_chips`).
    fn chips_row(&mut self, look: &Look, cx: &mut Context<Self>) -> AnyElement {
        let ch = look.chrome;
        let tab = self.tab;
        let chips = self.chips.clone();
        let mut row = div()
            .id(("compare-chips", tab.0))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::XS)))
            .px(px(look.pt(inset::BAR.0)))
            .py(px(look.pt(inset::BAR.1)))
            .bg(rgba(ch.surface))
            .flex_none();
        for (i, (id, abbreviation)) in chips.bibles.iter().enumerate() {
            row = row.child(self.bible_chip(i, id, abbreviation, chips.base == Some(i), look, cx));
        }
        row = row.child(self.add_bible(&chips.others, look, cx));
        let me = cx.entity().downgrade();
        row = row.child(components::toggle(
            ("compare-differences", tab.0),
            chips.differences,
            DIFFERENCES,
            look,
            move |_, _, _, cx| {
                let _ = me.update(cx, |p, cx| {
                    p.run(cx, "compare.differences", json!({ "tab": tab.0 }));
                });
            },
        ));
        if let Some(range) = chips.range {
            row = row.child(
                components::button_frame(
                    Button::new(("compare-range", tab.0)).accessibility_label(range.clone()),
                    look,
                )
                .rounded(px(look.pt(radius::PILL)))
                .flex()
                .items_center()
                .gap(px(look.pt(space::XXS)))
                .child(div().child(range.clone()).test_text(range))
                .child(Icon::Close.element(look.pt(size::ICON_SMALL), rgba(ch.muted)))
                .with_tip(WHOLE_CHAPTER_TIP)
                .on_click(cx.listener(move |p, _, _, cx| {
                    p.run(cx, "compare.clear_range", json!({ "tab": tab.0 }));
                })),
            );
        }
        row.into_any_element()
    }

    /// One Bible's chip: ☆ (★ for the base), its abbreviation and ×.
    fn bible_chip(
        &self,
        i: usize,
        id: &str,
        abbreviation: &str,
        base: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let tab = self.tab;
        let ring = rgba(ch.lapis);
        let ring_width = look.focus_width();
        let star_color = if base { ch.lapis } else { ch.muted };
        let (star_id, close_id) = (id.to_string(), id.to_string());
        let star = Button::new(ElementId::Name(format!("compare-base-{id}").into()))
            .accessibility_label(format!("Compare the others with {abbreviation}"))
            .selected(base)
            .size(px(look.pt(size::ICON)))
            .rounded_full()
            .border(px(ring_width))
            .border_color(gpui_kit::transparent_black())
            .hover(move |s| s.bg(rgba(ch.hover)))
            .focus_visible(move |s| s.border_color(ring))
            .child(
                if base { Icon::StarFilled } else { Icon::Star }
                    .element(look.pt(size::ICON_SMALL), rgba(star_color)),
            )
            .with_tip(BASE_TIP)
            .on_click(cx.listener(move |p, _, _, cx| {
                p.run(cx, "compare.base", json!({ "tab": tab.0, "id": star_id }));
            }));
        let close = Button::new(ElementId::Name(format!("compare-remove-{id}").into()))
            .accessibility_label(format!("Remove {abbreviation}"))
            .size(px(look.pt(size::ICON)))
            .rounded_full()
            .border(px(ring_width))
            .border_color(gpui_kit::transparent_black())
            .hover(move |s| s.bg(rgba(ch.hover)))
            .focus_visible(move |s| s.border_color(ring))
            .child(Icon::Close.element(look.pt(size::ICON_SMALL), rgba(ch.muted)))
            .with_tip("Remove")
            .on_click(cx.listener(move |p, _, _, cx| {
                p.run(cx, "compare.bible", json!({ "tab": tab.0, "id": close_id }));
            }));
        let label = SharedString::from(abbreviation.to_string());
        div()
            .id(ElementId::NamedInteger("compare-chip".into(), i as u64))
            .role(Role::Group)
            .aria_label(label.clone())
            .flex()
            .items_center()
            .gap(px(look.pt(space::XXS)))
            .h(px(look.pt(size::CHIP)))
            .px(px(look.pt(inset::CHIP.0)))
            .rounded(px(look.pt(radius::PILL)))
            .border(px(stroke::HAIR))
            .border_color(rgba(ch.rule))
            .bg(rgba(ch.field))
            .text_color(rgba(ch.ink))
            .text_size(px(look.pt(text::LABEL)))
            .child(star)
            .child(div().child(label.clone()).test_text(label))
            .child(close)
            .into_any_element()
    }

    /// + Bible, with its menu of the library's other Bibles under it while open.
    fn add_bible(
        &mut self,
        others: &[(String, String)],
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = self.tab;
        let open = self.add_open;
        let opener = components::button(("compare-add-bible", tab.0), ADD_BIBLE, look)
            .track_focus(&self.add_button)
            .aria_expanded(open)
            .on_key_down(cx.listener(|p, ev: &KeyDownEvent, window, cx| {
                if p.add_open {
                    p.add_key_down(ev, window, cx);
                }
            }))
            .on_click(cx.listener(|p, _, window, cx| p.toggle_add(window, cx)));
        let menu = open.then(|| {
            let mut m = components::menu(ADD_BIBLE_MENU, look);
            if others.is_empty() {
                m = m.child(
                    div()
                        .px(px(look.pt(space::M)))
                        .py(px(look.pt(space::XS)))
                        .text_color(rgba(look.chrome.muted))
                        .child(EVERY_BIBLE_SHOWN)
                        .test_text(EVERY_BIBLE_SHOWN),
                );
            }
            for (i, (id, label)) in others.iter().enumerate() {
                let focus = self.add_item(i, cx);
                let id = id.clone();
                m = m.child(
                    components::menu_item(
                        ElementId::Name(format!("compare-add-{id}").into()),
                        label.clone(),
                        None,
                        look,
                    )
                    .track_focus(&focus)
                    .on_click(cx.listener(move |p, _, window, cx| {
                        p.close_add(window, cx);
                        p.run(cx, "compare.bible", json!({ "tab": tab.0, "id": id }));
                    })),
                );
            }
            let m = m
                .occlude()
                .on_key_down(cx.listener(Self::add_key_down))
                .on_mouse_down_out(cx.listener(|p, _, window, cx| {
                    if p.add_open && !std::mem::take(&mut p.add_pressed) {
                        p.close_add(window, cx);
                    }
                }))
                .test_support();
            deferred(
                anchored()
                    .position_mode(AnchoredPositionMode::Local)
                    .position(point(px(0.0), px(look.pt(space::XXS))))
                    .snap_to_window()
                    .child(m),
            )
            .with_priority(1)
        });
        div()
            .relative()
            .flex_none()
            // A press on + Bible with its menu open toggles it shut, before the menu's own
            // press-outside listener sees it.
            .capture_any_mouse_down(cx.listener(|p, ev: &MouseDownEvent, _, _| {
                if ev.button == MouseButton::Left && p.add_open {
                    p.add_pressed = true;
                }
            }))
            .child(opener)
            .children(menu)
            .into_any_element()
    }

    /// The error state above the blocks: which Bibles could not be opened, Retry (read them
    /// again) and Details (the errors), as the egui `error_state`.
    fn error_banner(&self, look: &Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (message, details) = self.error_state.clone()?;
        let open = self.details_open.contains(&message);
        let tab = self.tab;
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(look.pt(space::S)))
                .p(px(look.pt(space::L)))
                .child(components::error_state(message.clone(), "", look).test_support())
                .when(open, |d| {
                    d.child(
                        div()
                            .id(("compare-error-details", tab.0))
                            .role(Role::Label)
                            .aria_label(SharedString::from(details.clone()))
                            .child(components::hint(details.clone(), look))
                            .test_support(),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(look.pt(space::S)))
                        .child(
                            components::button(
                                ("compare-retry", tab.0),
                                crate::workspace::RETRY,
                                look,
                            )
                            .on_click(cx.listener(|p, _, _, cx| {
                                // The failures are forgotten: the next frame reads them again.
                                p.errors.clear();
                                cx.notify();
                            })),
                        )
                        .child(
                            components::button(
                                ("compare-details", tab.0),
                                if open {
                                    crate::workspace::HIDE_DETAILS
                                } else {
                                    crate::workspace::DETAILS
                                },
                                look,
                            )
                            .on_click(cx.listener(
                                move |p, _, _, cx| {
                                    if !p.details_open.remove(&message) {
                                        p.details_open.insert(message.clone());
                                    }
                                    cx.notify();
                                },
                            )),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The row drawn at window point `p` last frame: its block and row.
    fn row_at(&self, p: Point<Pixels>) -> Option<(usize, Option<usize>)> {
        let y = f32::from(p.y - self.bounds.origin.y);
        let spot = self.spots.iter().find(|s| (s.top..s.bottom).contains(&y))?;
        let row = (spot.rows.iter())
            .find(|(_, top, bottom)| (*top..*bottom).contains(&y))
            .map(|(r, ..)| *r);
        Some((spot.index, row))
    }

    /// A right-click in the blocks, as it goes down: the Bible whose row it is is the one the
    /// Text size controls change, and it asks for the Verse block's menu (the egui
    /// `comparison_menu`). A left click is the mouse-up's (`click_from`).
    fn right_pressed(&mut self, at: Point<Pixels>) {
        if let Some(bible) = self.bible_at(at) {
            self.clicked_into = Some(bible);
        }
        let Some((block, row)) = self.row_at(at) else {
            return;
        };
        let Some(b) = self.view.blocks.get(block) else {
            return;
        };
        let copy = row.and_then(|r| {
            let Cell::Text { natives, text } = &b.cells.get(r)?.cell else {
                return None;
            };
            let bible = self.view.docs.get(r)?;
            (!text.is_empty()).then(|| VerseCopy {
                bible: bible.id.clone(),
                abbreviation: bible.abbreviation.clone(),
                natives: natives.clone(),
                text: Some(text.clone()),
            })
        });
        self.menu_request = Some(ComparisonMenuRequest {
            verse: b.verse,
            copy,
            at,
        });
    }

    /// The Bible whose row was drawn at window point `p` last frame.
    fn bible_at(&self, p: Point<Pixels>) -> Option<String> {
        let (_, row) = self.row_at(p)?;
        Some(self.view.docs.get(row?)?.id.clone())
    }

    /// The scroll bar's track, in window points.
    fn track(&self) -> Bounds<Pixels> {
        let b = self.bounds;
        let bar = self.view.pt(SCROLLBAR);
        Bounds {
            origin: point(b.origin.x + b.size.width - px(bar), b.origin.y),
            size: size(px(bar), b.size.height),
        }
    }

    /// Drag the thumb to window point `y` (the egui pane's drag in its track).
    fn drag_to(&mut self, y: Pixels) {
        let track = self.track();
        let height = f32::from(track.size.height);
        if height <= 0.0 {
            return;
        }
        let (at, _) = self.view.position();
        let max = self.view.max_scroll();
        let frac = f64::from((f32::from(y - track.origin.y) / height).clamp(0.0, 1.0));
        self.scroll((frac * max - at) as f32);
    }

    /// Scroll by `dy` points, as the user: the Link set follows.
    fn scroll(&mut self, dy: f32) {
        let before = self.view.position().0;
        self.view.scroll_by(dy);
        if (self.view.position().0 - before).abs() > 0.01 {
            self.user_moved = true;
            self.view.revealing = false;
        }
    }

    /// A key on the blocks: Page Down and Page Up move 0.9 of the view, ↓ and ↑ 40 points at
    /// the Scroll speed, Home and End to the first and last block. True when it was used.
    fn key(&mut self, ev: &KeyDownEvent) -> bool {
        let ks = &ev.keystroke;
        let m = ks.modifiers;
        if m.control || m.alt || m.platform || m.shift {
            return false;
        }
        let page = self.view.viewport_height * crate::reading::PAGE_SHARE;
        let arrow = crate::reading::ARROW_STEP * self.scroll_speed;
        let dy = match ks.key.as_str() {
            "pagedown" => page,
            "pageup" => -page,
            "down" => arrow,
            "up" => -arrow,
            "home" => -f32::MAX / 4.0,
            "end" => f32::MAX / 4.0,
            _ => return false,
        };
        self.scroll(dy);
        true
    }
}

impl FindHost for ComparisonPane {
    fn find_bar(&self) -> Option<&FindBar> {
        self.find.as_ref()
    }

    fn find_bar_mut(&mut self) -> Option<&mut FindBar> {
        self.find.as_mut()
    }

    fn step_find_bar(&mut self, forward: bool) {
        self.step_find(forward);
    }

    fn close_find_bar(&mut self) {
        self.close_find();
    }

    fn find_focus(&self) -> FocusHandle {
        self.focus.clone()
    }
}

/// The error state's message and details for the Bibles that could not be opened (the egui
/// `comparison_body`: the plain message on the page, the errors on Details, #223).
fn error_state_of(docs: &[ComparisonBible]) -> Option<(String, String)> {
    let failed: Vec<&ComparisonBible> = docs.iter().filter(|d| d.doc.is_err()).collect();
    if failed.is_empty() {
        return None;
    }
    let names: Vec<&str> = failed.iter().map(|d| d.abbreviation.as_str()).collect();
    let message = format!("{} could not be opened.", names.join(", "));
    let details = (failed.iter())
        .filter_map(|d| Some(format!("{}: {}", d.abbreviation, d.doc.as_ref().err()?)))
        .collect::<Vec<_>>()
        .join("\n");
    Some((message, details))
}

impl Render for ComparisonPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = crate::theme::look(cx);
        let chips = self.chips_row(&look, cx);
        let banner = self.error_banner(&look, cx);
        let pane = cx.entity();
        let page = hsla(self.palette.page);
        div()
            .id(("text-comparison", self.tab.0))
            .size_full()
            .flex()
            .flex_col()
            .child(chips)
            .children(banner)
            .child(
                div()
                    .id(("compare-blocks", self.tab.0))
                    .role(Role::Document)
                    .aria_label(PANE_LABEL)
                    .test_support()
                    .track_focus(&self.focus)
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_hidden()
                    .bg(page)
                    .on_key_down(cx.listener(|p, ev: &KeyDownEvent, _, cx| {
                        if p.key(ev) {
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .on_scroll(cx.listener(|p, ev: &ScrollEvent, _, cx| {
                        if crate::workspace::command_held(&ev.modifiers) {
                            return;
                        }
                        let dy = match ev.delta {
                            ScrollDelta::Pixels(d) => -f32::from(d.y),
                            ScrollDelta::Lines(d) => -d.y * crate::reading::LINE_STEP,
                        };
                        if dy != 0.0 {
                            p.scroll(dy * p.scroll_speed);
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, ev: &MouseDownEvent, window, cx| {
                            window.focus(&p.focus, cx);
                            let track = p.track();
                            let in_track =
                                f32::from(ev.position.x) >= f32::from(track.origin.x) - space::XS;
                            p.dragging = in_track;
                            // A click anywhere on the pane, the scroll bar's track too, clicks
                            // into the row beside it as the button comes up (egui's
                            // `clicked()`, never a drag); the thumb moves only once the press
                            // is a drag (egui's `dragged()`), so the row is the one beside the
                            // press.
                            p.click_from = Some((ev.position, p.bible_at(ev.position)));
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|p, ev: &MouseDownEvent, window, cx| {
                            window.focus(&p.focus, cx);
                            p.right_pressed(ev.position);
                            cx.notify();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|p, _, _, cx| {
                            p.dragging = false;
                            if let Some((_, Some(bible))) = p.click_from.take() {
                                p.clicked_into = Some(bible);
                            }
                            cx.notify();
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|p, _, _, cx| {
                            p.click_from = None;
                            if p.dragging {
                                p.dragging = false;
                                cx.notify();
                            }
                        }),
                    )
                    .child(BlocksElement { pane, look }),
            )
    }
}

fn hsla(c: obs_engine::Rgb) -> Hsla {
    rgba(c).into()
}

/// The Verse blocks' element: lays the blocks in view out in prepaint, where its size is
/// known, from the rows the workers have laid out, and paints them (the egui
/// `comparison_pane`).
struct BlocksElement {
    pane: Entity<ComparisonPane>,
    look: Look,
}

#[derive(Default)]
struct BlocksPrepaint {
    page: Hsla,
    tints: Vec<Bounds<Pixels>>,
    tint: Hsla,
    /// Find matches, and whether each is the current one.
    found: Vec<(Bounds<Pixels>, bool)>,
    find_match: Hsla,
    search_hit: Hsla,
    find_current: Hsla,
    rules: Vec<Bounds<Pixels>>,
    rule: Hsla,
    placeholders: Vec<Bounds<Pixels>>,
    wash: Hsla,
    /// Each ‸: x, bottom, and its row's Text size.
    carets: Vec<(f32, f32, f32)>,
    caret: Hsla,
    children: Vec<AnyElement>,
    thumb: Option<Bounds<Pixels>>,
    thumb_color: Hsla,
}

impl IntoElement for BlocksElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

/// A piece of chrome text: laid out at `at`, its size returned.
fn place(
    mut el: AnyElement,
    at: Point<Pixels>,
    width: Option<f32>,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, gpui_kit::Size<Pixels>) {
    let w = width.map_or(AvailableSpace::MinContent, |w| {
        AvailableSpace::Definite(px(w))
    });
    let measured = el.layout_as_root(size(w, AvailableSpace::MinContent), window, cx);
    el.prepaint_at(at, window, cx);
    (el, measured)
}

fn label(text_: impl Into<SharedString>, size_: f32, color: Hsla, look: &Look) -> AnyElement {
    let t: SharedString = text_.into();
    #[cfg(feature = "test-support")]
    observed::record_label(t.to_string(), color);
    div()
        .text_size(px(look.pt(size_)))
        .text_color(color)
        .whitespace_nowrap()
        .child(t.clone())
        .test_text(t)
        .into_any_element()
}

/// A [`label`] in the text column, wrapped at its `width`: an Absent verse's or a merged
/// Verse's note, so a narrow Panel does not cut it off (egui paints it on one line, its
/// narrow Panel wider than GPUI's split).
fn wrapped_label(
    text_: impl Into<SharedString>,
    color: Hsla,
    look: &Look,
    width: f32,
) -> AnyElement {
    let t: SharedString = text_.into();
    #[cfg(feature = "test-support")]
    observed::record_label(t.to_string(), color);
    div()
        .w(px(width))
        .text_size(px(look.pt(text::LABEL)))
        .text_color(color)
        .child(t.clone())
        .test_text(t)
        .into_any_element()
}

impl Element for BlocksElement {
    type RequestLayoutState = ();
    type PrepaintState = BlocksPrepaint;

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

    #[allow(clippy::too_many_lines)]
    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _rl: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> BlocksPrepaint {
        let look = self.look.clone();
        let pane = self.pane.clone();
        pane.update(cx, |p, cx| {
            let palette = p.palette;
            let mut out = BlocksPrepaint {
                page: hsla(palette.page),
                tint: hsla(palette.search_hit).opacity(alpha::STRONG),
                find_match: hsla(palette.find_match),
                search_hit: hsla(palette.search_hit),
                find_current: hsla(palette.find_current),
                rule: hsla(palette.verse_number).opacity(alpha::TINT),
                wash: hsla(palette.verse_number).opacity(alpha::WASH),
                caret: hsla(palette.underline),
                thumb_color: hsla(palette.verse_number).opacity(alpha::HALF),
                ..BlocksPrepaint::default()
            };
            // Navigation can leave only Absent rows (or no Bibles), so `get` may never run.
            p.view.snippets.drain();
            p.bounds = bounds;
            let height = f32::from(bounds.size.height);
            let width = f32::from(bounds.size.width);
            if height <= 0.0 || width <= 0.0 {
                p.spots.clear();
                return out;
            }
            p.view.viewport_height = height;
            // The view's points at the Interface size (#137).
            let z = p.view.zoom;
            let pt = |v: f32| v * z;
            p.view.set_width(width - 2.0 * pt(MARGIN) - pt(SCROLLBAR));
            // The Find bar finds (on its worker) and steps before the blocks are drawn, so a
            // match it scrolls to is drawn in this frame. The Tab drew the bar's count before
            // this pane: when it changes, another frame shows it.
            let mut find_changed = false;
            let mut finding = false;
            if let Some(bar) = p.find.as_mut() {
                let update = bar.update_comparison(&mut p.view);
                if update.scrolled {
                    p.user_moved = true;
                }
                find_changed = update.changed;
                finding = bar.is_finding();
            }
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let at = |x: f32, y: f32| point(px(ox + x), px(oy + y));
            let rect = |x0: f32, y0: f32, x1: f32, y1: f32| Bounds {
                origin: at(x0, y0),
                size: size(px((x1 - x0).max(0.0)), px((y1 - y0).max(0.0))),
            };
            if p.view.blocks.is_empty() {
                p.spots.clear();
                let mut el = label(
                    NOTHING_TO_COMPARE,
                    text::BODY,
                    hsla(palette.verse_number),
                    &look,
                );
                let s = el.layout_as_root(
                    size(AvailableSpace::MinContent, AvailableSpace::MinContent),
                    window,
                    cx,
                );
                el.prepaint_at(
                    at(
                        (width - f32::from(s.width)) / 2.0,
                        (height - f32::from(s.height)) / 2.0,
                    ),
                    window,
                    cx,
                );
                out.children.push(el);
                return out;
            }
            // The current Find match, while it is being scrolled into view: its (block, row).
            let (matches, current) = p
                .find
                .as_ref()
                .map_or((Vec::new(), None), |b| (b.matches().to_vec(), b.current));
            let reveal = current
                .and_then(|k| matches.get(k))
                .filter(|_| p.view.revealing)
                .map(|m| (m.unit, m.row));
            // Where it was drawn (block top, its top and bottom), or whether its row awaits
            // layout.
            let mut revealed: Option<(f32, f32, f32)> = None;
            let mut reveal_pending = false;
            let left = pt(MARGIN);
            let text_left = left + pt(LABEL_WIDTH);
            let text_width = p.view.text_width();
            let (first, offset) = p.view.anchor;
            let mut y = -offset;
            let mut i = first;
            let mut placeholders = 0;
            let mut spots = Vec::new();
            let star = look.pt(size::ICON_SMALL);
            while i < p.view.blocks.len() && y < height {
                let block = p.view.blocks[i].clone();
                let mut row_y = y + pt(BLOCK_HEAD);
                let reference =
                    format_passage(Passage::verse(block.verse), &Standard, RefStyle::Long);
                let (el, _) = place(
                    label(
                        reference.clone(),
                        text::LABEL,
                        hsla(palette.verse_number),
                        &look,
                    ),
                    at(left, y + pt(space::XS)),
                    None,
                    window,
                    cx,
                );
                out.children.push(el);
                let mut measured = true;
                let mut rows = Vec::new();
                for (row, c) in block.cells.iter().enumerate() {
                    let rtl = p.view.rtl(row);
                    let settings = p.view.row_settings(row);
                    let mut row_height = p.view.line_height(row);
                    let abbreviation = p.view.abbreviation(row).to_string();
                    let mut name = format!("{abbreviation} — {reference}");
                    let mut value = String::new();
                    // The label column: the abbreviation (a star for the base), the Bible's own
                    // number where it differs, and "not compared".
                    let (el, s) = place(
                        label(abbreviation.clone(), text::LABEL, hsla(palette.ink), &look),
                        at(left, row_y + pt(space::XXS)),
                        None,
                        window,
                        cx,
                    );
                    out.children.push(el);
                    let is_base = p.view.key.as_ref().is_some_and(|k| k.base == Some(row));
                    if is_base {
                        name.push_str(" — base Bible");
                        let cx_ = left + f32::from(s.width) + pt(space::L);
                        let cy = row_y + pt(space::XXS) + f32::from(s.height) / 2.0;
                        let mut icon = div()
                            .child(Icon::StarFilled.element(star, hsla(palette.verse_number)))
                            .into_any_element();
                        icon.prepaint_as_root(
                            at(cx_ - star / 2.0, cy - star / 2.0),
                            size(
                                AvailableSpace::Definite(px(star)),
                                AvailableSpace::Definite(px(star)),
                            ),
                            window,
                            cx,
                        );
                        out.children.push(icon);
                    }
                    let mut label_h = pt(text::LABEL_LINE);
                    let notes = [
                        c.cell.native_label(block.verse),
                        (c.marks == Marks::NotCompared).then(|| NOT_COMPARED.to_string()),
                    ];
                    for note in notes.into_iter().flatten() {
                        name.push_str(&format!(" — {note}"));
                        let (el, _) = place(
                            label(note, text::SMALL, hsla(palette.verse_number), &look),
                            at(left, row_y + label_h + pt(space::PX)),
                            None,
                            window,
                            cx,
                        );
                        out.children.push(el);
                        label_h += pt(text::CAPTION_LINE);
                    }
                    let mut body: Option<AnyElement> = None;
                    let error = p.view.docs.get(row).and_then(|d| d.doc.as_ref().err());
                    if let Some(error) = error {
                        // The plain message on the page (#223); screen readers get the error
                        // too.
                        let message = if is_base {
                            BASE_UNAVAILABLE
                        } else {
                            UNAVAILABLE
                        };
                        let el = div()
                            .w(px(text_width))
                            .text_size(px(look.pt(text::LABEL)))
                            .text_color(hsla(palette.ink))
                            .child(message)
                            .test_text(message)
                            .into_any_element();
                        let (el, s) = place(
                            el,
                            at(text_left, row_y + pt(space::XS)),
                            Some(text_width),
                            window,
                            cx,
                        );
                        row_height = f32::from(s.height);
                        body = Some(el);
                        value = format!("{message} {error}");
                    } else {
                        match &c.cell {
                            Cell::Text { text, .. } if !text.is_empty() => {
                                let laid = p.view.snippets.get(
                                    text,
                                    ColorRole::Ink,
                                    rtl,
                                    text_width,
                                    &settings,
                                );
                                match laid {
                                    Some(laid) => {
                                        if let Marks::Diff(d) = &c.marks {
                                            for r in &d.changed {
                                                for [x0, y0, x1, y1] in range_rects(&laid, r) {
                                                    out.tints.push(rect(
                                                        text_left + x0,
                                                        row_y + y0,
                                                        text_left + x1,
                                                        row_y + y1,
                                                    ));
                                                }
                                            }
                                            for &m in &d.missing {
                                                if let Some([x, _, b]) = caret_at(&laid, m) {
                                                    out.carets.push((
                                                        ox + text_left + x,
                                                        oy + row_y + b,
                                                        settings.size,
                                                    ));
                                                }
                                            }
                                        }
                                        let bar = p.find.as_ref();
                                        let within = bar
                                            .map_or(0..0, |b| b.within_row(i, row, 0..text.len()));
                                        for k in within {
                                            let is_current = current == Some(k);
                                            for [x0, y0, x1, y1] in
                                                range_rects(&laid, &matches[k].range)
                                            {
                                                if is_current && reveal.is_some() {
                                                    let (t, b) = revealed.map_or(
                                                        (row_y + y0, row_y + y1),
                                                        |(_, t, b)| {
                                                            (t.min(row_y + y0), b.max(row_y + y1))
                                                        },
                                                    );
                                                    revealed = Some((y, t, b));
                                                }
                                                out.found.push((
                                                    rect(
                                                        text_left + x0,
                                                        row_y + y0,
                                                        text_left + x1,
                                                        row_y + y1,
                                                    ),
                                                    is_current,
                                                ));
                                            }
                                        }
                                        row_height = laid.height;
                                        value = text.clone();
                                        let mut el = SnippetElement::from_laid(
                                            Arc::clone(&laid),
                                            palette,
                                            cx,
                                        )
                                        .into_any_element();
                                        el.prepaint_as_root(
                                            at(text_left, row_y),
                                            size(
                                                AvailableSpace::Definite(px(laid.width)),
                                                AvailableSpace::Definite(px(laid.height)),
                                            ),
                                            window,
                                            cx,
                                        );
                                        body = Some(el);
                                    }
                                    None => {
                                        measured = false;
                                        placeholders += 1;
                                        reveal_pending |= reveal == Some((i, row));
                                        out.placeholders.push(rect(
                                            text_left,
                                            row_y,
                                            text_left + text_width,
                                            row_y + row_height.max(1.0),
                                        ));
                                    }
                                }
                            }
                            Cell::Text { .. } => {}
                            Cell::Merged { into, native } => {
                                let merged = format!(
                                    "{}:{} is shown at {}:{}",
                                    native.chapter, native.verse, into.chapter, into.verse
                                );
                                let (el, s) = place(
                                    wrapped_label(
                                        merged.clone(),
                                        hsla(palette.verse_number),
                                        &look,
                                        text_width,
                                    ),
                                    at(text_left, row_y + pt(space::XS)),
                                    Some(text_width),
                                    window,
                                    cx,
                                );
                                // Drawn XS below the row's top: the row holds all of it.
                                row_height = row_height.max(f32::from(s.height) + pt(space::XS));
                                body = Some(el);
                                value = merged;
                            }
                            Cell::Absent => {
                                let (el, s) = place(
                                    wrapped_label(
                                        ABSENT,
                                        hsla(palette.verse_number),
                                        &look,
                                        text_width,
                                    ),
                                    at(text_left, row_y + pt(space::XS)),
                                    Some(text_width),
                                    window,
                                    cx,
                                );
                                // Drawn XS below the row's top: the row holds all of it.
                                row_height = row_height.max(f32::from(s.height) + pt(space::XS));
                                body = Some(el);
                                value = ABSENT.to_string();
                            }
                        }
                    }
                    row_height = row_height.max(label_h);
                    if let Some(body) = body {
                        out.children.push(body);
                    }
                    // The row's node for a screen reader: a paragraph named by its Bible,
                    // Verse and notes, its text as its value (the egui
                    // `publish_comparison_row`).
                    if !value.is_empty() {
                        let mut node = div()
                            .id(ElementId::Name(format!("compare-row-{i}-{row}").into()))
                            .role(Role::Paragraph)
                            .aria_label(SharedString::from(name))
                            .aria_value(SharedString::from(value))
                            .w(px(text_width))
                            .h(px(row_height))
                            .test_support()
                            .into_any_element();
                        node.prepaint_as_root(
                            at(text_left, row_y),
                            size(
                                AvailableSpace::Definite(px(text_width)),
                                AvailableSpace::Definite(px(row_height)),
                            ),
                            window,
                            cx,
                        );
                        out.children.push(node);
                    }
                    rows.push((row, row_y, row_y + row_height + pt(ROW_GAP)));
                    row_y += row_height + pt(ROW_GAP);
                }
                let block_height = row_y - y + pt(BLOCK_GAP);
                if measured {
                    p.view.heights.set(i, block_height);
                }
                spots.push(BlockSpot {
                    index: i,
                    top: y,
                    bottom: y + block_height,
                    rows,
                });
                let rule_y = y + block_height - pt(BLOCK_GAP) / 2.0;
                out.rules.push(rect(
                    left,
                    rule_y - stroke::HAIR / 2.0,
                    width - pt(MARGIN) - pt(SCROLLBAR),
                    rule_y + stroke::HAIR / 2.0,
                ));
                y += block_height;
                i += 1;
            }
            p.spots = spots;
            p.view.placeholders = Some(placeholders);
            let mut moved = false;
            if let Some((block, _)) = reveal
                && p.view.reveal_drawn(block, revealed, reveal_pending)
            {
                p.user_moved = true;
                moved = true;
            }
            let (pos, total) = p.view.position();
            if total > f64::from(height) {
                let max = p.view.max_scroll().max(1.0);
                let frac = (pos / max) as f32;
                let share = (height / total as f32).clamp(0.0, 1.0);
                let h = (height * share).max(pt(size::THUMB_MIN)).min(height);
                let travel = (height - h).max(0.0);
                out.thumb = Some(rect(
                    width - pt(SCROLLBAR) + pt(2.0),
                    travel * frac,
                    width - pt(2.0),
                    travel * frac + h,
                ));
            }
            // More frames while rows are laid out, the Find bar finds or a match is brought
            // into view; the count it drew changed: the Tab draws it again.
            if p.view.has_pending() || placeholders > 0 || finding || moved {
                window.request_animation_frame();
            }
            if find_changed || moved {
                cx.notify();
            }
            out
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _rl: &mut (),
        pp: &mut BlocksPrepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        // A thumb drag follows the pointer wherever it goes while the button is down, from the
        // move that takes it past the click distance.
        let pane = self.pane.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || ev.pressed_button != Some(MouseButton::Left) {
                return;
            }
            pane.update(cx, |p, cx| {
                let moved = |from: &Point<Pixels>| {
                    let (dx, dy) = (ev.position.x - from.x, ev.position.y - from.y);
                    f32::from(dx).hypot(f32::from(dy)) >= crate::reading::CLICK_SLOP
                };
                if p.click_from.as_ref().is_some_and(|(from, _)| moved(from)) {
                    p.click_from = None;
                }
                if p.dragging && p.click_from.is_none() {
                    p.drag_to(ev.position.y);
                    cx.notify();
                }
            });
        });
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(fill(bounds, pp.page));
            for r in &pp.rules {
                window.paint_quad(fill(*r, pp.rule));
            }
            for r in &pp.tints {
                window.paint_quad(fill(*r, pp.tint).corner_radii(px(radius::XS)));
            }
            // Find matches (#175): the current one in the search-hit colour with an outline,
            // the others in the paler find-match colour.
            for (r, current) in &pp.found {
                if *current {
                    let w = px(stroke::MEDIUM);
                    window.paint_quad(
                        fill(r.dilate(w), pp.search_hit)
                            .corner_radii(px(radius::XS))
                            .border_widths(w)
                            .border_color(pp.find_current),
                    );
                } else {
                    window.paint_quad(fill(*r, pp.find_match).corner_radii(px(radius::XS)));
                }
            }
            for r in &pp.placeholders {
                window.paint_quad(fill(*r, pp.wash).corner_radii(px(radius::XS)));
            }
            #[cfg(feature = "bench")]
            self.pane.read(cx).bench_text_paint.begin();
            for el in &mut pp.children {
                el.paint(window, cx);
            }
            #[cfg(feature = "bench")]
            {
                let pane = self.pane.read(cx);
                pane.bench_text_paint.finish(pane.view.drew_all_text());
            }
            for &(x, b, size_) in &pp.carets {
                let s = size_ * mark::CARET_EMS;
                let mut path = PathBuilder::stroke(px(stroke::MEDIUM));
                path.move_to(point(px(x - s), px(b)));
                path.line_to(point(px(x), px(b - s * mark::CARET_RISE)));
                path.line_to(point(px(x + s), px(b)));
                if let Ok(path) = path.build() {
                    window.paint_path(path, pp.caret);
                }
            }
            if let Some(t) = pp.thumb {
                window.paint_quad(fill(t, pp.thumb_color).corner_radii(t.size.width / 2.0));
            }
        });
        #[cfg(feature = "test-support")]
        observed::record(observed::Comparison {
            pane: bounds,
            page: pp.page,
            tints: pp.tints.clone(),
            found: pp.found.clone(),
            carets: pp
                .carets
                .iter()
                .map(|&(x, b, _)| point(px(x), px(b)))
                .collect(),
        });
    }
}

/// The Text Comparison Tabs' panes, and the Resources read for them and for the Resource
/// Tabs (the egui Shell's `docs`).
#[derive(Default)]
pub struct Comparisons {
    panes: BTreeMap<TabId, Entity<ComparisonPane>>,
    docs: HashMap<String, Arc<ReadingDoc>>,
}

impl Shell {
    /// Text Comparison Tab `tab`'s pane, once the Shell has made it.
    pub fn comparison(&self, tab: TabId) -> Option<&Entity<ComparisonPane>> {
        self.comparisons.panes.get(&tab)
    }

    /// A Resource of the library, read once (the egui Shell's `doc`): for a Resource Tab's
    /// pane ([`Shell::load_pane`]), for comparing and for a Word Study's Lexicon entry, kept in
    /// the one `Comparisons::docs` until it is removed or replaced. One that cannot be read is
    /// not kept.
    pub(crate) fn resource_doc(&mut self, id: &str) -> Result<Arc<ReadingDoc>, String> {
        if let Some(d) = self.comparisons.docs.get(id) {
            return Ok(Arc::clone(d));
        }
        let doc = crate::reading::open_doc(&self.session, id)?.0;
        self.comparisons
            .docs
            .insert(id.to_string(), Arc::clone(&doc));
        Ok(doc)
    }

    /// Tests: open Resource `id` as `doc` from now on (the egui tests' `docs.insert`), as if
    /// it had been read so.
    #[cfg(feature = "test-support")]
    pub fn set_resource_doc(&mut self, id: &str, doc: Arc<ReadingDoc>) {
        self.comparisons.docs.insert(id.to_string(), doc);
    }

    /// Resource `id` was removed (`replaced`: its file replaced): it is read again, by its
    /// Resource Tabs (after this) and the comparisons. On a replaced one every Text Comparison
    /// starts afresh (the egui Shell gives each a new `TabUi`): its failures, Find bar and
    /// Details go, and it reads its Bibles again.
    pub(crate) fn comparison_resource_changed(&mut self, id: &str, replaced: bool) {
        self.comparisons.docs.remove(id);
        if replaced {
            self.comparisons.panes.clear();
        }
    }

    /// The Workspace was rebuilt: its Tabs may reuse the ids of those they replace, so every
    /// Text Comparison starts afresh (the egui Shell's `rebuild` clears every `TabUi`).
    pub(crate) fn comparisons_rebuilt(&mut self) {
        self.comparisons.panes.clear();
    }

    /// Each Text Comparison Tab's pane given what it compares this frame, before the Tabs
    /// draw (the egui `comparison_body`): its Bibles (opened here, as the egui Shell opens
    /// them as it draws; one that cannot be opened keeps its row, and its failure is kept
    /// until Retry), the ★ base, its extent around the Tab's location, the chips, the Text
    /// settings and the Page tone; only for a Tab shown (by its dock or its Panel). A pane is
    /// made for a Tab that has none yet.
    pub(crate) fn sync_comparisons(&mut self, look: &Look, cx: &mut Context<Self>) {
        let tabs: Vec<TabId> = (self.session.workspace.tabs())
            .filter(|t| t.kind == TabKind::Tool(Tool::TextComparison))
            .map(|t| t.id)
            .collect();
        self.comparisons.panes.retain(|t, _| tabs.contains(t));
        let shown = self.dock_shown_tabs(cx);
        let palette = crate::reading::palette_for(&self.session, look);
        for tab in tabs {
            let pane = match self.comparisons.panes.get(&tab) {
                Some(p) => p.clone(),
                None => {
                    let settings = self.session.text;
                    let shell = cx.weak_entity();
                    let pane = cx.new(|cx| ComparisonPane::new(shell, tab, settings, cx));
                    cx.observe(&pane, |_, _, cx| cx.notify()).detach();
                    self.comparisons.panes.insert(tab, pane.clone());
                    pane
                }
            };
            let ws = &self.session.workspace;
            // Only a Tab shown compares (egui's `comparison_body` runs as the Tab is drawn): one
            // its dock shows (a dropped tab is shown before the engine's Panel takes it) or
            // its Panel shows (a floating window applies a Show as it draws). A Tab behind
            // another reads nothing and makes no Verse blocks.
            let in_dock = shown.as_ref().is_some_and(|s| s.contains(&tab));
            if !in_dock && ws.panel_of(tab).and_then(|p| ws.active_in(p)) != Some(tab) {
                continue;
            }
            let Some(t) = ws.tab(tab) else {
                continue;
            };
            let comparison = t.comparison.clone();
            let location = t.history.current();
            let bibles = comparison.bibles(&self.session.library);
            let base = comparison.base_index(&bibles);
            let mut errors = pane.read(cx).errors.clone();
            errors.retain(|id, _| bibles.contains(id));
            let mut docs = Vec::new();
            for id in &bibles {
                let result = match errors.get(id) {
                    Some(error) => Err(error.clone()),
                    None => self.resource_doc(id),
                };
                if let Err(error) = &result {
                    errors.insert(id.clone(), error.clone());
                }
                if let Some(entry) = self.session.library.get(id) {
                    docs.push(ComparisonBible {
                        id: id.clone(),
                        abbreviation: entry.manifest.abbreviation.clone(),
                        language: entry.manifest.language.clone(),
                        doc: result,
                    });
                }
            }
            let extent = location.map(|v| comparison.extent(v)).unwrap_or_default();
            let abbreviation = |id: &str| {
                self.session
                    .library
                    .get(id)
                    .map_or_else(|| id.to_string(), |e| e.manifest.abbreviation.clone())
            };
            let chips = Chips {
                bibles: bibles
                    .iter()
                    .map(|id| (id.clone(), abbreviation(id)))
                    .collect(),
                base,
                differences: comparison.differences,
                range: comparison
                    .range
                    .map(|r| format_passage(r, &Standard, RefStyle::Short)),
                others: (self.session.library.of_type(ResourceType::Bible))
                    .filter(|e| !bibles.contains(&e.manifest.resource_id))
                    .map(|e| {
                        (
                            e.manifest.resource_id.clone(),
                            format!("{} — {}", e.manifest.abbreviation, e.manifest.title),
                        )
                    })
                    .collect(),
            };
            let session = &self.session;
            pane.update(cx, |p, cx| {
                if p.sync(
                    docs, errors, chips, extent, location, session, palette, look.zoom,
                ) {
                    cx.notify();
                }
            });
        }
    }

    /// What the user did in each Text Comparison since the last frame (the egui
    /// `comparison_body` after it draws): scrolled blocks move the Tab's Link set
    /// (`Workspace::user_scrolled`, followed in this same frame), a row clicked into is the
    /// one the Text size controls change, and a right-click opens the Verse block's menu.
    pub(crate) fn comparison_reports(&mut self, cx: &mut Context<Self>) {
        let mut reports = Vec::new();
        for (tab, pane) in &self.comparisons.panes {
            let report = pane.update(cx, |p, _| {
                let moved = p.take_user_moved();
                let view = &mut p.view;
                let at = view
                    .current_location()
                    .filter(|v| moved && Some(*v) != view.synced);
                if let Some(v) = at {
                    view.synced = Some(v);
                }
                (
                    *tab,
                    at,
                    p.take_clicked_into(),
                    p.take_menu_request(),
                    p.focus.clone(),
                )
            });
            reports.push(report);
        }
        for (tab, at, clicked, menu, focus) in reports {
            if let Some(bible) = clicked {
                self.session.workspace.clicked_into(tab, &bible);
            }
            if let Some(v) = at {
                self.session.workspace.user_scrolled(tab, v);
            }
            if let Some(req) = menu {
                self.open_comparison_menu(tab, req, focus, cx);
            }
        }
    }

    /// The engine's `Find` for Text Comparison `tab` (#175): its Find bar opens, with `text`
    /// or as it was. False when the Tab has no pane.
    pub(crate) fn comparison_open_find(
        &mut self,
        tab: TabId,
        text: Option<String>,
        cx: &mut App,
    ) -> bool {
        let Some(pane) = self.comparisons.panes.get(&tab).cloned() else {
            return false;
        };
        pane.update(cx, |p, cx| {
            p.open_find(text);
            cx.notify();
        });
        true
    }

    /// The engine's `FindStep` for Text Comparison `tab`.
    pub(crate) fn comparison_step_find(&mut self, tab: TabId, forward: bool, cx: &mut App) -> bool {
        let Some(pane) = self.comparisons.panes.get(&tab).cloned() else {
            return false;
        };
        pane.update(cx, |p, cx| {
            p.step_find(forward);
            cx.notify();
        });
        true
    }
}

#[cfg(feature = "test-support")]
thread_local! {
    static RESOURCE_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Tests: how many Resources this thread has read from disk ([`crate::reading::open_doc`]:
/// through [`Shell::resource_doc`] for Resource Tabs, Text Comparisons, Word Study Lexicon
/// entries, Copy verses and the popup Note editor, or on its own).
#[cfg(feature = "test-support")]
pub fn resource_reads() -> usize {
    RESOURCE_READS.with(|c| c.get())
}

/// Tests: one more Resource read from disk.
#[cfg(feature = "test-support")]
pub(crate) fn count_resource_read() {
    RESOURCE_READS.with(|c| c.set(c.get() + 1));
}

/// Tests: what the last frame's Text Comparisons painted with their text, in window points.
#[cfg(feature = "test-support")]
pub mod observed {
    use std::cell::RefCell;

    use gpui_kit::{Bounds, Pixels, Point};

    /// One Text Comparison's marks.
    #[derive(Debug, Clone, Default)]
    pub struct Comparison {
        /// The pane's bounds: which Tab painted it.
        pub pane: Bounds<Pixels>,
        /// The page the blocks are painted on (the Page tone's).
        pub page: gpui_kit::Hsla,
        /// The tints under words that differ from the ★ base.
        pub tints: Vec<Bounds<Pixels>>,
        /// The Find matches, and whether each is the current one.
        pub found: Vec<(Bounds<Pixels>, bool)>,
        /// Each ‸'s point (its x, the bottom of its line).
        pub carets: Vec<Point<Pixels>>,
    }

    thread_local! {
        static FRAME: RefCell<Vec<Comparison>> = const { RefCell::new(Vec::new()) };
        static LABELS: RefCell<Vec<(String, gpui_kit::Hsla)>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn record_label(text: String, color: gpui_kit::Hsla) {
        LABELS.with(|l| l.borrow_mut().push((text, color)));
    }

    /// The chrome labels the Verse blocks were laid out with since the last [`clear`] (the
    /// references, abbreviations, notes and Absent and merged rows), with their colours.
    pub fn labels() -> Vec<(String, gpui_kit::Hsla)> {
        LABELS.with(|l| l.borrow().clone())
    }

    pub(super) fn record(c: Comparison) {
        FRAME.with(|f| {
            let mut f = f.borrow_mut();
            // A pane painted again (another window's frame) replaces its last record.
            f.retain(|o| o.pane != c.pane);
            f.push(c);
        });
    }

    /// What each Text Comparison painted in its latest frame.
    pub fn comparisons() -> Vec<Comparison> {
        FRAME.with(|f| f.borrow().clone())
    }

    /// Forget every record (each main window frame starts over).
    pub fn clear() {
        FRAME.with(|f| f.borrow_mut().clear());
        LABELS.with(|l| l.borrow_mut().clear());
    }
}
