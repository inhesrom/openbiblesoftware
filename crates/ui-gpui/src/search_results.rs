//! The Search Tool's results lists (#394, the egui `search_view.rs`): a virtualized list whose
//! rows are laid out only when in view, off the UI thread (`obs_reading::SnippetCache` on the
//! layout workers), with only their pages of snippets fetched. Resource text is painted with
//! `paint_glyph` ([`crate::reading::SnippetElement`]) and the engine's highlights under the
//! glyphs; references, Bible abbreviations and group headers are chrome.
//!
//! - **Bible mode** (#59, #16 rule 11): the Verse list in Standard canonical order. Each row is
//!   a reference and the matching text of each searched Bible (Hebrew rows right to left).
//! - **Library mode** (#60, #16 rule 12): paragraph rows grouped by Resource, a header above each
//!   group's first row. Each row is its unit's title or Key and an excerpt of the paragraph.
//! - **Notes mode** (#64): a row per Note found, newest change first: its anchor's reference, its
//!   Notebook and a snippet with the hits marked.
//!
//! Rows are positioned from their laid text's heights (a [`HeightIndex`] of estimates until
//! they are laid out), as the egui list does, so nothing is laid out on the UI thread.
//!
//! The Interface size scales the whole list, as egui's (its points are logical pixels): its
//! chrome (labels, insets, the scroll bar) and its Resource text, laid out at the Text size
//! times the Interface size's zoom (#504).

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::TestSupportExt;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, DispatchPhase, Element, ElementId,
    Entity, GlobalElementId, Hsla, InspectorElementId, LayoutId, MouseButton, MouseMoveEvent,
    Pixels, Point, Role, SharedString, Style, WeakEntity, Window, div, fill, point, px, relative,
    size,
};
use obs_engine::bible_search::PAGE_ROWS;
use obs_engine::library_search::row_label;
use obs_engine::notes::NotesResults;
use obs_engine::resource_text_size::ResourceTextSizes;
use obs_engine::{BibleResults, LibraryResults, SearchTab, TabId};
use obs_layout::{ColorRole, LaidBlock, TextSettings};
use obs_reading::{HeightIndex, SnippetCache, TonePalette};

use crate::Shell;
use crate::reading::SnippetElement;
use crate::search::SearchTool;
use crate::theme::Look;
use crate::tokens::{alpha, rgba, scale, share, size, space, stroke, text};

/// The Bible label column's width (at the default Interface size).
pub const LABEL_WIDTH: f32 = size::LABEL_COLUMN;
/// A row's reference line.
const ROW_HEAD: f32 = size::CONTROL_COMPACT;
const HIT_GAP: f32 = space::XS;
const ROW_GAP: f32 = space::L;
/// A Library group's header line.
const GROUP_HEAD: f32 = size::ROW;
/// How far Library rows are indented under their group's header.
const INDENT: f32 = space::L;
/// Library row labels are drawn this much smaller than the text.
const LABEL_SCALE: f32 = scale::LABEL;
const MARGIN: f32 = space::L;
const SCROLLBAR: f32 = size::SCROLLBAR;

/// What the last frame drew.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFrame {
    /// Rows in view.
    pub visible: Range<usize>,
    /// Hits in view still waiting for their snippet or its layout.
    pub placeholders: usize,
    /// Hits in view drawn with their text.
    pub drawn: usize,
}

/// A hit the pointer can click: where it was drawn, its row and its hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub bounds: Bounds<Pixels>,
    pub row: usize,
    pub hit: usize,
}

/// One Search Tab's results list: row heights and where it is scrolled (the egui
/// `SearchView`).
pub struct ResultsList {
    /// The search shown (the Tab's generation, its row count and whether it is Notes mode).
    shown: Option<(u64, usize, bool)>,
    heights: HeightIndex,
    width: f32,
    viewport_height: f32,
    settings: TextSettings,
    /// The Resources with their own Text size (#292): each hit is drawn at its Resource's.
    own_sizes: ResourceTextSizes,
    /// The Interface size's zoom: the list's points, and its text, scaled by it (#504).
    zoom: f32,
    /// The top of the view: a row, and how far into it.
    anchor: (usize, f32),
    /// Bring this row into view at the next frame.
    reveal: Option<usize>,
    pub(crate) snippets: SnippetCache,
    /// What the last frame drew.
    pub last: SearchFrame,
    /// Text size measured from the actual painted snippets (#459).
    #[cfg(feature = "bench")]
    pub bench_text_paint: crate::reading::SnippetPaintProbe,
    /// Generation and first complete result paint for the scale benchmark.
    #[cfg(feature = "bench")]
    pub(crate) library_painted: std::cell::Cell<Option<(u64, std::time::Instant)>>,
    /// Where each row in view was drawn last frame, in window points.
    pub row_rects: Vec<(usize, Bounds<Pixels>)>,
    /// Where each hit in view was drawn last frame.
    pub targets: Vec<Target>,
    /// The list's bounds last frame.
    pub bounds: Bounds<Pixels>,
    /// The scroll bar's thumb is being dragged.
    pub(crate) dragging: bool,
}

impl ResultsList {
    pub fn new(settings: TextSettings) -> Self {
        Self {
            shown: None,
            heights: HeightIndex::new(Vec::new()),
            width: 400.0,
            viewport_height: 400.0,
            settings,
            own_sizes: ResourceTextSizes::default(),
            zoom: 1.0,
            anchor: (0, 0.0),
            reveal: None,
            snippets: SnippetCache::default(),
            last: SearchFrame::default(),
            #[cfg(feature = "bench")]
            bench_text_paint: Default::default(),
            #[cfg(feature = "bench")]
            library_painted: Default::default(),
            row_rects: Vec::new(),
            targets: Vec::new(),
            bounds: Bounds::default(),
            dragging: false,
        }
    }

    pub fn set_settings(&mut self, settings: TextSettings) {
        if settings != self.settings {
            self.settings = settings;
            self.text_size_changed();
        }
    }

    /// The Resources with their own Text size (#292); a change lays the hits out again at
    /// their new sizes.
    pub fn set_own_sizes(&mut self, own: &ResourceTextSizes) {
        if *own != self.own_sizes {
            self.own_sizes = own.clone();
            self.text_size_changed();
        }
    }

    /// The Interface size's zoom (#504): a change lays the hits out again at the new size.
    pub fn set_zoom(&mut self, zoom: f32) {
        if (zoom - self.zoom).abs() > f32::EPSILON {
            self.zoom = zoom;
            self.text_size_changed();
        }
    }

    /// The rows' width, in window points: the list's less its margins and scroll bar (tests).
    pub fn width(&self) -> f32 {
        self.width
    }

    /// `v` points at the Interface size.
    fn pt(&self, v: f32) -> f32 {
        v * self.zoom
    }

    fn text_size_changed(&mut self) {
        // Hits queued for layout at the old settings are not wanted any more (#299).
        self.snippets.forget_pending();
        self.last = SearchFrame::default();
        self.reset_heights();
    }

    /// The Text settings Resource `resource`'s hits are drawn with: its own size, else the
    /// global one, at the Interface size.
    pub fn settings_of(&self, resource: &str) -> TextSettings {
        TextSettings {
            size: self.pt(self.own_sizes.get(resource).unwrap_or(self.settings.size)),
            ..self.settings
        }
    }

    /// The global Text settings at the Interface size.
    fn text_settings(&self) -> TextSettings {
        TextSettings {
            size: self.pt(self.settings.size),
            ..self.settings
        }
    }

    fn line_height(&self) -> f32 {
        line_height(&self.text_settings())
    }

    fn line_height_of(&self, resource: &str) -> f32 {
        line_height(&self.settings_of(resource))
    }

    fn text_width(&self) -> f32 {
        (self.width - self.pt(LABEL_WIDTH)).max(self.pt(size::TEXT_MIN))
    }

    /// Rows are estimated at two lines per hit until laid out.
    fn estimate(&self, hits: usize) -> f32 {
        self.pt(ROW_HEAD) + hits as f32 * self.hit_estimate(self.line_height()) + self.pt(ROW_GAP)
    }

    /// A Library row: its label and three lines of excerpt (and its group's header).
    fn library_estimate(&self, starts_group: bool, line_height: f32) -> f32 {
        let head = if starts_group {
            self.pt(GROUP_HEAD)
        } else {
            0.0
        };
        head + line_height * (LABEL_SCALE + 3.0) + self.pt(HIT_GAP + ROW_GAP)
    }

    /// A Notes row: its reference line and two lines of its snippet.
    fn notes_row(&self) -> f32 {
        self.pt(size::ROW) + 2.0 * self.line_height()
    }

    /// Estimated heights of the Tab's result rows, each hit at its Resource's Text size.
    fn estimates(&self, tab: &SearchTab, notes: bool) -> Vec<f32> {
        if notes {
            let n = tab.notes.as_ref().map_or(0, |r| r.hits.len());
            return vec![self.notes_row(); n];
        }
        match (&tab.results, &tab.library_results) {
            (Some(r), _) => (r.rows.iter())
                .map(|row| {
                    let hits: f32 = (row.hits.iter())
                        .map(|h| {
                            let line = r
                                .bibles
                                .get(h.bible)
                                .map_or_else(|| self.line_height(), |b| self.line_height_of(&b.id));
                            self.hit_estimate(line)
                        })
                        .sum();
                    self.pt(ROW_HEAD) + hits + self.pt(ROW_GAP)
                })
                .collect(),
            (None, Some(r)) => (0..r.rows.len())
                .map(|i| {
                    let line = r
                        .group_of(i)
                        .map_or_else(|| self.line_height(), |g| self.line_height_of(&g.id));
                    self.library_estimate(r.starts_group(i), line)
                })
                .collect(),
            (None, None) => Vec::new(),
        }
    }

    fn reset_heights(&mut self) {
        let (rows, notes) = self.shown.map_or((0, false), |(_, n, notes)| (n, notes));
        let per = if notes {
            self.notes_row()
        } else {
            self.estimate(1)
        };
        self.heights = HeightIndex::new(vec![per; rows]);
        self.anchor.1 = 0.0;
    }

    /// Follow the Tab's latest search: a new one starts at the top.
    fn sync(&mut self, tab: &SearchTab, notes: bool) {
        let rows = if notes {
            tab.notes.as_ref().map_or(0, |r| r.hits.len())
        } else {
            tab.row_count()
        };
        let key = (tab.generation(), rows, notes);
        if self.shown == Some(key) {
            return;
        }
        self.shown = Some(key);
        self.heights = HeightIndex::new(self.estimates(tab, notes));
        self.anchor = (0, 0.0);
        self.reveal = None;
    }

    fn set_width(&mut self, width: f32) {
        if (width - self.width).abs() > 0.5 {
            self.width = width;
            self.reset_heights();
        }
    }

    /// Scroll so `row` is in view at the next frame (↑/↓).
    pub fn reveal(&mut self, row: usize) {
        self.reveal = Some(row);
    }

    /// The row at the top of the view.
    pub fn top_row(&self) -> usize {
        self.anchor.0
    }

    pub fn scroll_by(&mut self, dy: f32) {
        if self.heights.is_empty() {
            return;
        }
        let max = self.max_scroll();
        let y = (self.heights.offset(self.anchor.0) + f64::from(self.anchor.1) + f64::from(dy))
            .clamp(0.0, max);
        self.anchor = self.heights.at(y);
    }

    fn max_scroll(&mut self) -> f64 {
        let last = self.heights.len().saturating_sub(1);
        self.heights
            .offset(last)
            .max(self.heights.total() - f64::from(self.viewport_height))
            .max(0.0)
    }

    fn position(&mut self) -> (f64, f64) {
        (
            self.heights.offset(self.anchor.0) + f64::from(self.anchor.1),
            self.heights.total(),
        )
    }

    fn apply_reveal(&mut self) {
        let Some(row) = self.reveal.take() else {
            return;
        };
        if row >= self.heights.len() {
            return;
        }
        let top = self.heights.offset(row);
        let bottom = top + f64::from(self.heights.height(row));
        let (y, _) = self.position();
        let view = f64::from(self.viewport_height);
        if top < y {
            self.anchor = (row, 0.0);
        } else if bottom > y + view {
            self.anchor = self.heights.at((bottom - view).min(top));
        }
    }

    /// Layouts still being made.
    pub fn has_pending(&self) -> bool {
        self.snippets.has_pending()
    }

    /// Collect finished layouts while the list is not drawn (another results view is shown).
    pub fn drain(&mut self) {
        self.snippets.drain();
    }

    /// The scroll bar's track, in window points.
    pub fn track(&self) -> Bounds<Pixels> {
        let b = self.bounds;
        let bar = px(self.pt(SCROLLBAR));
        Bounds {
            origin: point(b.origin.x + b.size.width - bar, b.origin.y),
            size: size(bar, b.size.height),
        }
    }

    /// A hit is estimated at two lines until laid out.
    fn hit_estimate(&self, line_height: f32) -> f32 {
        2.0 * line_height + self.pt(HIT_GAP)
    }

    /// Drag the thumb to window point `y`: the position the track's fraction asks for (the
    /// egui list's drag in its track).
    pub fn drag_to(&mut self, y: Pixels) {
        let track = self.track();
        let height = f32::from(track.size.height);
        if height <= 0.0 {
            return;
        }
        let (at, _) = self.position();
        let max = self.max_scroll();
        let frac = f64::from((f32::from(y - track.origin.y) / height).clamp(0.0, 1.0));
        self.scroll_by((frac * max - at) as f32);
    }

    /// The hit (or else the row, at its first hit) drawn at window point `p` last frame.
    pub fn hit_at(&self, p: Point<Pixels>) -> Option<(usize, usize)> {
        if self.track().contains(&p) {
            return None;
        }
        self.targets
            .iter()
            .find(|t| t.bounds.contains(&p))
            .map(|t| (t.row, t.hit))
            .or_else(|| {
                self.row_rects
                    .iter()
                    .find(|(_, r)| r.contains(&p))
                    .map(|&(row, _)| (row, 0))
            })
    }
}

/// A row line's height at `settings`.
fn line_height(settings: &TextSettings) -> f32 {
    settings.size * settings.line_spacing * scale::ROW_LINE
}

/// What the list draws: the Tab's results, or its Notes.
#[derive(Clone)]
pub enum Shown {
    Search(Arc<SearchTab>),
    /// Notes mode: the Tab, whose `notes` are listed.
    Notes(Arc<SearchTab>),
}

/// The results list's element: lays its rows out in prepaint, where its size is known, from
/// the laid snippets the workers have delivered, and paints them.
pub struct ResultsElement {
    pub tool: Entity<SearchTool>,
    pub shell: WeakEntity<Shell>,
    pub tab: TabId,
    pub shown: Shown,
    pub selected: Option<usize>,
    pub palette: TonePalette,
    pub look: Look,
}

/// A piece of chrome text in a row.
struct Label {
    text: String,
    at: Point<Pixels>,
    size: f32,
    color: Hsla,
    /// What it is named for a screen reader (none: it is part of its row's name).
    name: Option<String>,
    /// Laid out no wider than this (a group header in a narrow Tab).
    max_width: Option<f32>,
    /// The part kept whole when the rest is cut short (a group header's count).
    tail: Option<String>,
}

/// A hit's Resource text.
struct Hit {
    at: Point<Pixels>,
    laid: Option<Arc<LaidBlock>>,
    width: f32,
    height: f32,
    highlights: Vec<Range<usize>>,
    name: String,
    clip: Option<f32>,
    /// It is in the chosen row (a screen reader hears it as selected).
    selected: bool,
}

/// What prepaint hands to paint.
#[derive(Default)]
pub struct ResultsPrepaint {
    fills: Vec<(Bounds<Pixels>, Hsla)>,
    outlines: Vec<(Bounds<Pixels>, Hsla)>,
    rules: Vec<Bounds<Pixels>>,
    placeholders: Vec<Bounds<Pixels>>,
    children: Vec<AnyElement>,
    thumb: Option<Bounds<Pixels>>,
    rule: Hsla,
    wash: Hsla,
    thumb_color: Hsla,
}

impl IntoElement for ResultsElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for ResultsElement {
    type RequestLayoutState = ();
    type PrepaintState = ResultsPrepaint;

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
    ) -> ResultsPrepaint {
        let palette = self.palette;
        let look = self.look.clone();
        let hover = Some(window.mouse_position()).filter(|p| bounds.contains(p));
        let shown = self.shown.clone();
        let selected = self.selected;
        let (labels, hits, mut out, pending, visible) = self.tool.update(cx, |tool, _| {
            let list = &mut tool.list;
            list.snippets.drain();
            let notes = matches!(shown, Shown::Notes(_));
            match &shown {
                Shown::Search(st) => list.sync(st, false),
                Shown::Notes(st) => list.sync(st, true),
            }
            list.bounds = bounds;
            list.viewport_height = f32::from(bounds.size.height);
            list.set_zoom(look.zoom);
            let (margin, bar) = (list.pt(MARGIN), list.pt(SCROLLBAR));
            list.set_width(f32::from(bounds.size.width) - 2.0 * margin - bar);
            list.apply_reveal();
            let mut labels: Vec<Label> = Vec::new();
            let mut hits: Vec<Hit> = Vec::new();
            let mut out = ResultsPrepaint {
                rule: hsla(palette.verse_number).opacity(alpha::TINT),
                wash: hsla(palette.verse_number).opacity(alpha::WASH),
                thumb_color: hsla(palette.verse_number).opacity(alpha::HALF),
                ..ResultsPrepaint::default()
            };
            let mut frame = SearchFrame::default();
            let mut row_rects = Vec::new();
            let mut targets = Vec::new();
            let rows = match &shown {
                Shown::Search(st) => st.row_count(),
                Shown::Notes(st) => st.notes.as_ref().map_or(0, |n| n.hits.len()),
            };
            let left = f32::from(bounds.origin.x) + margin;
            let right = f32::from(bounds.origin.x + bounds.size.width) - bar;
            let bottom = f32::from(bounds.origin.y + bounds.size.height);
            let (first, offset) = list.anchor;
            let mut y = f32::from(bounds.origin.y) - offset;
            let mut i = first;
            while i < rows && y < bottom {
                let row_hits = hits.len();
                let mut row = RowOut {
                    labels: &mut labels,
                    hits: &mut hits,
                    targets: &mut targets,
                    frame: &mut frame,
                    placeholders: &mut out.placeholders,
                    palette: &palette,
                };
                let (height, measured, top) = match &shown {
                    Shown::Search(st) => match (&st.results, &st.library_results) {
                        (Some(r), _) => bible_row(list, st, r, i, left, y, &mut row),
                        (None, Some(r)) => library_row(list, st, r, i, left, y, &mut row),
                        (None, None) => break,
                    },
                    Shown::Notes(st) => match &st.notes {
                        Some(n) => notes_row(list, n, i, left, y, &mut row),
                        None => break,
                    },
                };
                if measured {
                    list.heights.set(i, height);
                }
                if selected == Some(i) {
                    hits[row_hits..].iter_mut().for_each(|h| h.selected = true);
                }
                let line_bottom = if notes {
                    y + height
                } else {
                    y + height - list.pt(ROW_GAP) / 2.0
                };
                let row_rect = Bounds::from_corners(
                    point(bounds.origin.x, px(top)),
                    point(px(right), px(line_bottom)),
                );
                row_rects.push((i, row_rect));
                let fill_color = if selected == Some(i) {
                    Some(hsla(palette.selection))
                } else if hover.is_some_and(|p| row_rect.contains(&p)) {
                    Some(hsla(palette.hover))
                } else {
                    None
                };
                if let Some(c) = fill_color {
                    out.fills.push((row_rect, c));
                }
                // In a High contrast page (#224) the selected row is framed in ink, so it
                // shows without its fill.
                if selected == Some(i) && palette.high_contrast {
                    out.outlines.push((row_rect, hsla(palette.ink)));
                }
                let rule_left = if notes {
                    f32::from(bounds.origin.x)
                } else {
                    left
                };
                let rule_right = if notes { right } else { right - margin };
                out.rules.push(Bounds {
                    origin: point(px(rule_left), px(line_bottom - stroke::HAIR)),
                    size: size(px((rule_right - rule_left).max(0.0)), px(stroke::HAIR)),
                });
                y += height;
                i += 1;
            }
            frame.visible = first..i;
            let (pos, total) = list.position();
            let height = f32::from(bounds.size.height);
            if total > f64::from(height) {
                let max = list.max_scroll().max(1.0);
                let frac = (pos / max) as f32;
                let share = (height / total as f32).clamp(0.0, 1.0);
                let h = (height * share).max(list.pt(size::THUMB_MIN)).min(height);
                let travel = (height - h).max(0.0);
                out.thumb = Some(Bounds {
                    origin: point(
                        px(right + list.pt(2.0)),
                        bounds.origin.y + px(travel * frac),
                    ),
                    size: size(px(bar - list.pt(4.0)), px(h)),
                });
            }
            let pending = list.has_pending() || frame.placeholders > 0;
            let visible = frame.visible.clone();
            list.last = frame;
            list.row_rects = row_rects;
            list.targets = targets;
            (labels, hits, out, pending, visible)
        });
        // The rows in view, and the next stretch to keep scrolling smooth.
        if matches!(self.shown, Shown::Search(_))
            && !visible.is_empty()
            && let Some(shell) = self.shell.upgrade()
        {
            let tab = self.tab;
            let rows = visible.start..visible.end + PAGE_ROWS / 3;
            shell.update(cx, |s, _| {
                s.session_mut().request_search_snippets(tab, rows)
            });
        }
        if pending {
            window.request_animation_frame();
        }
        let ch = look.chrome;
        let _ = ch;
        for (k, l) in labels.into_iter().enumerate() {
            let mut d = div()
                .text_size(px(look.pt(l.size)))
                .text_color(l.color)
                .whitespace_nowrap();
            if let Some(w) = l.max_width {
                d = d.max_w(px(w)).overflow_hidden();
            }
            let mut el = match (l.name, l.tail) {
                (Some(name), tail) => {
                    let body = match tail {
                        Some(tail) => d
                            .flex()
                            .child(
                                div()
                                    .flex_shrink(1.0)
                                    .min_w(px(0.0))
                                    .truncate()
                                    .child(l.text),
                            )
                            .child(div().flex_none().child(tail)),
                        None => d.child(l.text),
                    };
                    body.id(ElementId::NamedInteger("search-label".into(), k as u64))
                        .role(Role::Label)
                        .aria_label(SharedString::from(name))
                        .test_support()
                        .into_any_element()
                }
                (None, _) => d.child(l.text).into_any_element(),
            };
            el.prepaint_as_root(
                l.at,
                size(AvailableSpace::MinContent, AvailableSpace::MinContent),
                window,
                cx,
            );
            out.children.push(el);
        }
        for (k, h) in hits.into_iter().enumerate() {
            let Some(laid) = h.laid else {
                continue;
            };
            let mut snippet = SnippetElement::from_laid(laid, palette, cx).with_hits(&h.highlights);
            if let Some(max) = h.clip {
                snippet = snippet.within(max);
            }
            let mut el = div()
                .id(ElementId::NamedInteger("search-hit".into(), k as u64))
                .role(Role::ListItem)
                .aria_label(SharedString::from(h.name))
                .aria_selected(h.selected)
                .test_support()
                .child(snippet)
                .into_any_element();
            el.prepaint_as_root(
                h.at,
                size(
                    AvailableSpace::Definite(px(h.width)),
                    AvailableSpace::Definite(px(h.height)),
                ),
                window,
                cx,
            );
            out.children.push(el);
        }
        out
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _rl: &mut (),
        pp: &mut ResultsPrepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        // A thumb drag follows the pointer wherever it goes while the button is down.
        let tool = self.tool.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || ev.pressed_button != Some(MouseButton::Left) {
                return;
            }
            tool.update(cx, |t, cx| {
                if t.list.dragging {
                    t.list.drag_to(ev.position.y);
                    cx.notify();
                }
            });
        });
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(fill(bounds, hsla(self.palette.page)));
            for (r, c) in &pp.fills {
                window.paint_quad(fill(*r, *c));
            }
            for (r, c) in &pp.outlines {
                window.paint_quad(
                    fill(*r, gpui_kit::transparent_black())
                        .border_widths(px(stroke::MEDIUM))
                        .border_color(*c),
                );
            }
            for r in &pp.rules {
                window.paint_quad(fill(*r, pp.rule));
            }
            for r in &pp.placeholders {
                let corner = px(self.look.pt(crate::tokens::radius::XS));
                window.paint_quad(fill(*r, pp.wash).corner_radii(corner));
            }
            #[cfg(feature = "bench")]
            self.tool.read(cx).list.bench_text_paint.begin();
            for el in &mut pp.children {
                el.paint(window, cx);
            }
            #[cfg(feature = "bench")]
            {
                let list = &self.tool.read(cx).list;
                list.bench_text_paint
                    .finish(list.last.drawn > 0 && list.last.placeholders == 0);
            }
            if let Some(t) = pp.thumb {
                window.paint_quad(fill(t, pp.thumb_color).corner_radii(t.size.width / 2.0));
            }
        });
        #[cfg(feature = "bench")]
        if let Shown::Search(search) = &self.shown
            && search.library_results.is_some()
            && !search.running
            && bounds.intersect(&window.content_mask().bounds).size.width > px(0.0)
            && bounds.intersect(&window.content_mask().bounds).size.height > px(0.0)
        {
            let list = &self.tool.read(cx).list;
            let generation = search.generation();
            if list.last.drawn > 0
                && list.last.placeholders == 0
                && list
                    .library_painted
                    .get()
                    .is_none_or(|(prior, _)| prior != generation)
            {
                list.library_painted
                    .set(Some((generation, std::time::Instant::now())));
            }
        }
    }
}

fn hsla(c: obs_engine::Rgb) -> Hsla {
    rgba(c).into()
}

/// Where one row's pieces go.
struct RowOut<'a> {
    labels: &'a mut Vec<Label>,
    hits: &'a mut Vec<Hit>,
    targets: &'a mut Vec<Target>,
    frame: &'a mut SearchFrame,
    placeholders: &'a mut Vec<Bounds<Pixels>>,
    palette: &'a TonePalette,
}

impl RowOut<'_> {
    fn label(&mut self, text: impl Into<String>, at: (f32, f32), size: f32, color: Hsla) {
        self.labels.push(Label {
            text: text.into(),
            at: point(px(at.0), px(at.1)),
            size,
            color,
            name: None,
            max_width: None,
            tail: None,
        });
    }

    fn named(&mut self, text: impl Into<String>, at: (f32, f32), size: f32, color: Hsla) {
        let text = text.into();
        self.labels.push(Label {
            name: Some(text.clone()),
            text,
            at: point(px(at.0), px(at.1)),
            size,
            color,
            max_width: None,
            tail: None,
        });
    }

    /// A grey bar where text will be once its snippet or layout arrives.
    fn placeholder(&mut self, at: (f32, f32), width: f32, height: f32) {
        self.frame.placeholders += 1;
        self.placeholders.push(Bounds {
            origin: point(px(at.0), px(at.1)),
            size: size(px(width), px(height.max(1.0))),
        });
    }

    /// A laid snippet at `at` with its highlights; returns its height.
    fn laid(
        &mut self,
        laid: Arc<LaidBlock>,
        highlights: &[Range<usize>],
        at: (f32, f32),
        name: String,
        clip: Option<f32>,
    ) -> f32 {
        let height = laid.height;
        self.frame.drawn += 1;
        self.hits.push(Hit {
            at: point(px(at.0), px(at.1)),
            width: laid.width,
            height: clip.map_or(height, |c| height.min(c)),
            laid: Some(laid),
            highlights: highlights.to_vec(),
            name,
            clip,
            selected: false,
        });
        height
    }
}

/// One Verse row: the reference, then each Bible's label and text. Returns its height,
/// whether it is fully laid out, and where its highlight area starts.
fn bible_row(
    list: &mut ResultsList,
    tab: &SearchTab,
    results: &BibleResults,
    i: usize,
    left: f32,
    y: f32,
    out: &mut RowOut<'_>,
) -> (f32, bool, f32) {
    let palette = *out.palette;
    let text_left = left + list.pt(LABEL_WIDTH);
    let text_width = list.text_width();
    let row = &results.rows[i];
    let reference = results.row_reference(row);
    out.named(
        reference.clone(),
        (left, y + list.pt(space::XS)),
        text::LABEL,
        hsla(palette.verse_number),
    );
    let mut row_y = y + list.pt(ROW_HEAD);
    let mut measured = true;
    for (j, h) in row.hits.iter().enumerate() {
        let bible = results.bibles.get(h.bible);
        let abbreviation = bible.map_or("", |b| b.abbreviation.as_str());
        let rtl = bible.is_some_and(|b| b.rtl);
        let settings = bible.map_or(list.text_settings(), |b| list.settings_of(&b.id));
        out.label(
            abbreviation,
            (left, row_y + list.pt(space::XXS)),
            text::LABEL,
            hsla(palette.ink),
        );
        let mut label_h = list.pt(text::LABEL_LINE);
        // The Bible's own number where it differs from the row's Standard Verse.
        if row.standard.is_some_and(|s| s != h.native) {
            out.label(
                format!("{}:{}", h.native.chapter, h.native.verse),
                (left, row_y + label_h),
                text::CAPTION,
                hsla(palette.verse_number),
            );
            label_h += list.pt(text::CAPTION_LINE);
        }
        let mut height = line_height(&settings);
        let at = (text_left, row_y);
        let snippet = tab.snippet(i, j);
        let laid = snippet.and_then(|s| {
            list.snippets
                .get(&s.text, ColorRole::Ink, rtl, text_width, &settings)
        });
        match (snippet, laid) {
            (Some(s), Some(laid)) => {
                height = out.laid(
                    laid,
                    &s.highlights,
                    at,
                    format!("{abbreviation} — {reference}"),
                    None,
                );
            }
            _ => {
                measured = false;
                out.placeholder(at, text_width, height);
            }
        }
        height = height.max(label_h);
        out.targets.push(Target {
            bounds: Bounds::from_corners(
                point(px(left), px(row_y)),
                point(px(text_left + text_width), px(row_y + height)),
            ),
            row: i,
            hit: j,
        });
        row_y += height + list.pt(HIT_GAP);
    }
    (row_y - y + list.pt(ROW_GAP), measured, y)
}

/// One Library row: its group's header if it is the group's first, then the unit's title or
/// Key and the paragraph's excerpt. Returns its height, whether it is fully laid out, and
/// where its highlight area starts (below the header).
fn library_row(
    list: &mut ResultsList,
    tab: &SearchTab,
    results: &LibraryResults,
    i: usize,
    left: f32,
    y: f32,
    out: &mut RowOut<'_>,
) -> (f32, bool, f32) {
    let palette = *out.palette;
    let row = &results.rows[i];
    let group = results.group_of(i);
    let settings = group.map_or(list.text_settings(), |g| list.settings_of(&g.id));
    let line_height = line_height(&settings);
    let mut label_settings = settings;
    label_settings.size *= LABEL_SCALE;
    let mut row_y = y;
    if results.starts_group(i)
        && let Some(g) = group
    {
        // The Resource's name gives way to its count in a narrow Tab (#303).
        let (name, hits) = results.group_header_parts(g);
        out.labels.push(Label {
            name: Some(results.group_header(g)),
            text: name,
            tail: Some(hits),
            at: point(px(left), px(y + list.pt(space::M))),
            size: text::LABEL,
            color: hsla(palette.ink),
            max_width: Some(list.width),
        });
        row_y += list.pt(GROUP_HEAD);
    }
    let top = row_y;
    let text_left = left + list.pt(INDENT);
    let text_width = (list.width - list.pt(INDENT)).max(list.pt(size::TEXT_MIN));
    let rtl = group.is_some_and(|g| g.rtl);
    let mut measured = true;
    // The unit's title or Key, through the text pipeline (Lexicon titles are Greek or Hebrew).
    let label = row_label(row);
    let at = (text_left, row_y + list.pt(space::XXS));
    let label_h = match list.snippets.get(
        &label,
        ColorRole::Accent,
        false,
        text_width,
        &label_settings,
    ) {
        Some(laid) => {
            let abbreviation = group.map_or("", |g| g.abbreviation.as_str());
            out.laid(laid, &[], at, format!("{abbreviation} — {label}"), None)
        }
        None => {
            measured = false;
            let h = line_height * LABEL_SCALE;
            out.placeholder(at, text_width * share::LABEL, h);
            h
        }
    };
    row_y += list.pt(space::XXS) + label_h + list.pt(space::XXS);
    let mut height = line_height;
    let at = (text_left, row_y);
    let snippet = tab.snippet(i, 0);
    let laid = snippet.and_then(|s| {
        list.snippets
            .get(&s.text, ColorRole::Ink, rtl, text_width, &settings)
    });
    match (snippet, laid) {
        (Some(s), Some(laid)) => {
            let name = s.text.clone();
            height = out.laid(laid, &s.highlights, at, name, None);
        }
        _ => {
            measured = false;
            out.placeholder(at, text_width, height);
        }
    }
    row_y += height + list.pt(HIT_GAP);
    out.targets.push(Target {
        bounds: Bounds::from_corners(
            point(px(left), px(top)),
            point(px(text_left + text_width), px(row_y)),
        ),
        row: i,
        hit: 0,
    });
    (row_y - y + list.pt(ROW_GAP), measured, top)
}

/// One Note found: its anchor's reference and Notebook, then its snippet with the hits marked,
/// at a fixed height (the egui `notes_results`' rows).
fn notes_row(
    list: &mut ResultsList,
    results: &NotesResults,
    i: usize,
    left: f32,
    y: f32,
    out: &mut RowOut<'_>,
) -> (f32, bool, f32) {
    let palette = *out.palette;
    let row_height = list.notes_row();
    let line = list.line_height();
    let Some(hit) = results.hits.get(i) else {
        return (row_height, true, y);
    };
    let left = left + list.pt(space::L - MARGIN);
    out.named(
        format!("{} · {}", hit.reference, hit.notebook),
        (left, y + list.pt(space::XS)),
        text::LABEL,
        hsla(palette.verse_number),
    );
    let width = (list.width + list.pt(2.0 * MARGIN - 2.0 * space::L)).max(list.pt(size::TEXT_MIN));
    let at = (left, y + list.pt(size::CONTROL_COMPACT));
    let settings = list.text_settings();
    match list
        .snippets
        .get(&hit.snippet.text, ColorRole::Ink, false, width, &settings)
    {
        Some(laid) => {
            let clip = row_height - list.pt(size::CONTROL_COMPACT);
            out.laid(
                laid,
                &hit.snippet.highlights,
                at,
                hit.snippet.text.clone(),
                Some(clip),
            );
        }
        None => out.placeholder(at, width, line),
    }
    out.targets.push(Target {
        bounds: Bounds {
            origin: point(px(left - list.pt(space::L)), px(y)),
            size: size(px(width + list.pt(2.0 * space::L)), px(row_height)),
        },
        row: i,
        hit: 0,
    });
    (row_height, true, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #507 review: a Tab too narrow for its text keeps the text its least width in points,
    /// scaled by the Interface size as egui's points are.
    #[test]
    fn the_least_text_width_is_scaled_by_the_interface_size() {
        let mut list = ResultsList::new(TextSettings::default());
        list.set_width(1.0);
        assert_eq!(list.text_width(), size::TEXT_MIN);
        list.set_zoom(1.5);
        assert_eq!(list.text_width(), size::TEXT_MIN * 1.5);
    }
}
