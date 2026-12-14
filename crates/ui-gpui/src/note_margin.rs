//! Position Note cards beside the reading pane's inline Note markers (#383).
//!
//! - **Editing in place** (#513): clicking an expanded card's text (or Enter on it) edits it
//!   with the Note editor, as a Notes Tool card does: it saves as you type, and when the
//!   editor loses the keys (a press elsewhere, Tab away, Esc) or on Ctrl+Enter. One Note is
//!   edited at a time, here or in the Notes Tool ([`crate::notes::EditPlace`]); the same Note's
//!   card pressed in another margin or in the Notes Tool takes the edit over with the text
//!   typed so far. The editor is made in the window that shows the Tab, and the card grows to
//!   it, scrolling inside past [`EXPANDED`] of the pane as an expanded card's text does.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::sync::{
    Arc, Mutex, OnceLock, Weak,
    atomic::{AtomicU64, Ordering},
};

use gpui_kit::base::{Button, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AvailableSpace, Bounds, ContentMask, Context, DispatchPhase,
    Entity, FocusHandle, Hitbox, HitboxBehavior, Hsla, MouseButton, MouseMoveEvent, PathBuilder,
    Pixels, Point, Render, ScrollEvent, ScrollHandle, SharedString, Subscription, WeakEntity,
    Window, div, fill, point, px, size, transparent_black,
};
use obs_layout::{ColorRole, LaidBlock, SnippetStyle};
use obs_model::{NoteLineKind, NoteMarkKind};
use obs_reading::TonePalette;
use obs_reading::note_margin::{fit, stack};

use crate::marks::NoteMarker;
use crate::note_editor::{NoteEditor, NoteEditorEvent};
use crate::notes::{CardClick, EditPlace};
use crate::reading::{ReadingPane, SnippetElement, laid_range_rects_in, visible_laid_rows};
use crate::tokens::{radius, rgba, space, stroke, text};
use crate::user_guide::{LinkTarget, link_targets};
use obs_reading::tokens::note_margin::{
    BORDER_MIX, EXPANDED, FILL_MIX, LEADER, LEADER_HOVER, LIFT,
};

/// Note text and its underlay both follow the Page tone, not the window's Look.
fn card_colors(palette: TonePalette) -> (obs_engine::Rgb, obs_engine::Rgb) {
    let mix = |t: f32| {
        let [r, g, b] = std::array::from_fn(|i| {
            let page = f32::from(palette.page.0[i]);
            let mark = f32::from(palette.note_marker.0[i]);
            (page + (mark - page) * t).round() as u8
        });
        obs_engine::Rgb::new(r, g, b)
    };
    if palette.high_contrast {
        (palette.page, palette.note_marker)
    } else {
        (mix(FILL_MIX), mix(BORDER_MIX))
    }
}

/// An inset ring leaves the measured text area unchanged and stays inside its clip.
fn card_focus_ring(palette: TonePalette, look: &crate::theme::Look) -> gpui_kit::BoxShadow {
    gpui_kit::BoxShadow {
        color: rgba(palette.link).into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: px(look.focus_width()),
        inset: true,
    }
}

pub(crate) type CardTexts = BTreeMap<String, CardText>;

pub(crate) struct CardText {
    notebook: String,
    body: Arc<CardBody>,
}

const PREVIEW_ROWS: usize = 3;
/// Bound outstanding work and completed replies together across the whole pane.
const MAX_OUTSTANDING_LAYOUTS: usize = 128;

struct CardBody {
    id: u64,
    source: String,
    // Panes share work without the shell's source cache owning the parsed payload.
    parsed: Mutex<Weak<ParseSlot>>,
}

type ParseSlot = OnceLock<Arc<ParsedCard>>;
type ParseSlots = HashMap<u64, Arc<ParseSlot>>;

struct ParsedCard {
    lines: Vec<CardLine>,
    summary: Option<String>,
    /// The first few preview candidates, including one extra to detect truncation.
    preview: Vec<usize>,
}

impl ParsedCard {
    fn new(lines: Vec<CardLine>) -> Self {
        let mut blank = false;
        let preview = lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| {
                let empty = line.text.is_empty();
                let repeated_blank = std::mem::replace(&mut blank, empty) && empty;
                (!repeated_blank).then_some(i)
            })
            .take(PREVIEW_ROWS + 1)
            .collect();
        let summary = lines
            .iter()
            .find(|line| !line.text.trim().is_empty())
            .map(|line| short_label(&line.text).into_owned());
        Self {
            lines,
            summary,
            preview,
        }
    }
}

struct CardLine {
    text: String,
    styles: Vec<(Range<usize>, SnippetStyle)>,
    links: Vec<(Range<usize>, LinkTarget)>,
}

impl CardText {
    pub(crate) fn reusing(notebook: String, body: &str, previous: Option<&Self>) -> Self {
        let body = previous
            .filter(|card| card.body.source == body)
            .map_or_else(
                || {
                    static NEXT_BODY: AtomicU64 = AtomicU64::new(0);
                    Arc::new(CardBody {
                        id: NEXT_BODY.fetch_add(1, Ordering::Relaxed),
                        source: body.into(),
                        parsed: Mutex::default(),
                    })
                },
                |card| Arc::clone(&card.body),
            );
        Self { notebook, body }
    }

    fn parse(body: &str) -> Vec<CardLine> {
        let parsed = obs_engine::note_body(body);
        let first = parsed
            .iter()
            .position(|l| l.line.kind != NoteLineKind::Blank);
        let last = parsed
            .iter()
            .rposition(|l| l.line.kind != NoteLineKind::Blank);
        first.zip(last).map_or_else(Vec::new, |(first, last)| {
            parsed[first..=last]
                .iter()
                .map(|body| {
                    let line = &body.line;
                    let indent = |level: u8| "    ".repeat(usize::from(level));
                    let (prefix, suffix) = match line.kind {
                        NoteLineKind::Bullet { level } => (format!("{}• ", indent(level)), ""),
                        NoteLineKind::Numbered { level, number } => {
                            (format!("{}{number}. ", indent(level)), "")
                        }
                        NoteLineKind::Quote => ("“".into(), "”"),
                        _ => (String::new(), ""),
                    };
                    let shift = |r: &Range<usize>| r.start + prefix.len()..r.end + prefix.len();
                    let link = SnippetStyle {
                        role: Some(ColorRole::Link),
                        ..Default::default()
                    };
                    let mut links: Vec<_> = link_targets(body)
                        .into_iter()
                        .map(|(r, to)| (shift(&r), to))
                        .collect();
                    // Implicit references exclude explicit links. Keep the non-overlapping
                    // ranges in source order so the wrapped viewport can binary-search them.
                    links.sort_unstable_by_key(|(range, _)| range.start);
                    debug_assert!(links.windows(2).all(|w| w[0].0.end <= w[1].0.start));
                    let mut styles: Vec<_> = links.iter().map(|(r, _)| (r.clone(), link)).collect();
                    if matches!(line.kind, NoteLineKind::Heading(_)) {
                        styles.push((
                            shift(&(0..line.text.len())),
                            SnippetStyle {
                                bold: true,
                                ..Default::default()
                            },
                        ));
                    }
                    for mark in &line.marks {
                        let style = match mark.kind {
                            NoteMarkKind::Bold => SnippetStyle {
                                bold: true,
                                ..Default::default()
                            },
                            NoteMarkKind::Italic => SnippetStyle {
                                italic: true,
                                ..Default::default()
                            },
                            NoteMarkKind::Link(_) => continue,
                        };
                        styles.push((shift(&mark.range), style));
                    }
                    // Roles come only from disjoint links; bold and italic combine
                    // independently. Sorting lets the preview stop at its last byte.
                    styles.sort_by_key(|(range, _)| range.start);
                    CardLine {
                        text: format!("{prefix}{}{suffix}", line.text),
                        styles,
                        links,
                    }
                })
                .collect()
        })
    }
}

impl CardBody {
    fn parse(&self) -> ParsedCard {
        ParsedCard::new(CardText::parse(&self.source))
    }

    fn parse_slot(self: &Arc<Self>, cx: &App) -> Arc<ParseSlot> {
        let slot = {
            let mut saved = self.parsed.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(slot) = saved.upgrade() {
                return slot;
            }
            let slot = Arc::new(ParseSlot::new());
            *saved = Arc::downgrade(&slot);
            slot
        };
        let pending = Arc::downgrade(&slot);
        let body = Arc::downgrade(self);
        cx.background_executor()
            .spawn(async move {
                if let (Some(slot), Some(body)) = (pending.upgrade(), body.upgrade()) {
                    let _ = slot.set(Arc::new(body.parse()));
                }
            })
            .detach();
        slot
    }
}

/// Layout requests are keyed by immutable body identity, never by text or style bytes.
#[derive(Default)]
pub(crate) struct CardLayouts {
    pending: HashMap<LayoutOwner, ScopedLayouts>,
    outstanding: usize,
    geometry: Option<(u32, u64)>,
    ready: HashMap<u64, Arc<LaidBlock>>,
    // Rows painted last frame stay available across measurement-cache eviction,
    // including preview rows of a Note that is still expanding.
    visible: VisibleLayouts,
    next_visible: VisibleLayouts,
    previews: HashMap<PreviewKey, CollapsedPreview>,
    parsed: ParseSlots,
    previous_parsed: ParseSlots,
}

type VisibleLayouts = HashMap<(u64, usize), Arc<LaidBlock>>;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum LayoutOwner {
    Cue,
    Preview(u64),
    Expanded(u64),
}

struct ScopedLayouts {
    note: String,
    client: obs_reading::LayoutClient,
}

impl Drop for ScopedLayouts {
    fn drop(&mut self) {
        // Cancel before dropping the receiver: queued jobs hold their own sender.
        self.client.forget_pending();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PreviewKey {
    body: u64,
    width: u32,
    row: u32,
    settings: u64,
}

#[derive(Clone)]
struct CollapsedPreview {
    measured: MeasuredBody,
    separate_cue: bool,
    /// Full layout behind the final shortened row, for the handoff to expansion.
    before_elision: Option<Arc<LaidBlock>>,
    pending: bool,
}

struct CardMeasurement {
    lines: Rc<Vec<MeasuredLine>>,
    height: Pixels,
    total: Pixels,
    separate_cue: bool,
    before_elision: Option<Arc<LaidBlock>>,
    pending: bool,
    preview_pending: bool,
}

struct CardBodyClip {
    top: Pixels,
    height: Pixels,
    text_height: Pixels,
    cue: Option<&'static str>,
    cue_height: Pixels,
}

impl CardMeasurement {
    fn body_clip(&self, desired_top: Pixels, clip: Bounds<Pixels>, row: Pixels) -> CardBodyClip {
        let (top, height) = clipped_body(desired_top, self.height, clip);
        // Replace a clipped inline cue with a separate row, if it fits.
        let clipped_inline_top = self.lines.last().and_then(|line| {
            line.inline_text_end?;
            let last = line.laid.as_ref()?.lines.last()?;
            (line.top + px(last.bottom) > height).then(|| line.top + px(last.top))
        });
        let cue = if self.lines.is_empty() {
            Some("Empty Note")
        } else if self.separate_cue || clipped_inline_top.is_some() {
            Some("…")
        } else {
            None
        };
        // A cue must leave room for the actual first wrap, not a nominal row.
        let first_row_height = self.lines.first().map(|line| {
            line.laid
                .as_ref()
                .and_then(|laid| laid.lines.first())
                .map_or(line.height, |first| px(first.bottom))
        });
        let cue_height = cue.map_or(px(0.0), |_| {
            visible_cue_height(height, row, first_row_height)
        });
        let mut text_height = height - cue_height;
        if let Some(cutoff) = clipped_inline_top.filter(|_| cue_height > px(0.0)) {
            text_height = text_height.min(cutoff);
        }
        CardBodyClip {
            top,
            height,
            text_height,
            cue,
            cue_height,
        }
    }

    // None means the projected link geometry is unavailable, not that it is hidden.
    fn projected_link_visible(
        &self,
        viewport: &CardBodyClip,
        offset: Pixels,
        key: LinkPosition,
        parsed: &ParsedCard,
        visible_layout: Option<&LaidBlock>,
    ) -> Option<bool> {
        if viewport.text_height <= px(0.0) {
            return Some(false);
        }
        let i = self
            .lines
            .binary_search_by_key(&key.source_line, |line| line.source)
            .ok()?;
        let line = &self.lines[i];
        let line_top = viewport.top + offset + line.top;
        let lo = viewport.top - line_top;
        let hi = (viewport.top + viewport.text_height - line_top).min(line.height);
        if hi <= lo || hi <= px(0.0) {
            return Some(false);
        }
        let source = parsed.lines.get(key.source_line)?;
        let (range, _) = source.links.get(key.index)?;
        let limit = line.inline_text_end.unwrap_or(source.text.len());
        let bytes = range.start..range.end.min(limit);
        let laid = line.laid.as_deref().or(visible_layout)?;
        let rows = visible_laid_rows(laid, f32::from(lo), f32::from(hi));
        Some(
            laid_range_rects_in(laid, &bytes, &laid.lines[rows])
                .into_iter()
                .any(|[_, y0, _, y1]| clipped_link_fragment(y0, y1, lo, hi).is_some()),
        )
    }
}

#[derive(Clone, Copy, Hash)]
enum CardLayout {
    Cue,
    Line(usize),
    Prefix { line: usize, end: usize, rtl: bool },
}

impl CardLayouts {
    fn begin(&mut self, width: f32, settings: &obs_layout::TextSettings) {
        let geometry = (width.to_bits(), settings.key());
        if self.geometry != Some(geometry) {
            self.clear_shaped();
            self.geometry = Some(geometry);
        }
        std::mem::swap(&mut self.parsed, &mut self.previous_parsed);
        std::mem::swap(&mut self.visible, &mut self.next_visible);
        self.next_visible.clear();
        self.drain();
    }

    /// Obsolete requests must not hold up the next width or run while the margin is hidden.
    pub(crate) fn suspend(&mut self) {
        if self.geometry.take().is_some() {
            self.clear_shaped();
        }
        self.parsed.clear();
        self.previous_parsed.clear();
    }

    fn clear_shaped(&mut self) {
        self.pending.clear();
        self.outstanding = 0;
        self.ready.clear();
        self.visible.clear();
        self.next_visible.clear();
        self.previews.clear();
    }

    /// Keep parse slots only for Notes requested in this viewport. Parsing never blocks paint.
    fn prepare(&mut self, body: &Arc<CardBody>, cx: &App) -> Option<Arc<ParsedCard>> {
        let previous = &mut self.previous_parsed;
        self.parsed
            .entry(body.id)
            .or_insert_with(|| {
                previous
                    .remove(&body.id)
                    .unwrap_or_else(|| body.parse_slot(cx))
            })
            .get()
            .cloned()
    }

    fn finish_prepare(&mut self) {
        self.previous_parsed.clear();
        let parsed = &self.parsed;
        Self::retain_scopes(
            &mut self.pending,
            &mut self.outstanding,
            |owner, _| match owner {
                LayoutOwner::Cue => !parsed.is_empty(),
                LayoutOwner::Preview(body) | LayoutOwner::Expanded(body) => {
                    parsed.contains_key(&body)
                }
            },
        );
    }

    fn parsed(&self, id: u64) -> Option<Arc<ParsedCard>> {
        self.parsed.get(&id)?.get().cloned()
    }

    fn drain(&mut self) {
        let mut done = Vec::new();
        self.pending.retain(|_, scope| {
            done.extend(scope.client.drain());
            scope.client.pending() != 0
        });
        self.outstanding -= done.len();
        if self.ready.len() + done.len() > 2000 {
            self.ready.clear();
        }
        self.ready.extend(done);
    }

    pub(crate) fn has_pending(&self) -> bool {
        self.outstanding != 0
    }

    pub(crate) fn collapse(&mut self, card: &CardText) {
        if let Some(scope) = self.pending.remove(&LayoutOwner::Expanded(card.body.id)) {
            self.outstanding -= scope.client.pending();
        }
    }

    pub(crate) fn retain_requests(&mut self, cards: &CardTexts) {
        Self::retain_scopes(
            &mut self.pending,
            &mut self.outstanding,
            |owner, scope| match owner {
                LayoutOwner::Cue => true,
                LayoutOwner::Preview(body) | LayoutOwner::Expanded(body) => cards
                    .get(&scope.note)
                    .is_some_and(|card| card.body.id == body),
            },
        );
    }

    fn retain_visible_expansions(&mut self, bodies: &HashSet<u64>) {
        Self::retain_scopes(
            &mut self.pending,
            &mut self.outstanding,
            |owner, _| !matches!(owner, LayoutOwner::Expanded(body) if !bodies.contains(&body)),
        );
    }

    fn retain_scopes(
        pending: &mut HashMap<LayoutOwner, ScopedLayouts>,
        outstanding: &mut usize,
        mut keep: impl FnMut(LayoutOwner, &ScopedLayouts) -> bool,
    ) {
        pending.retain(|&owner, scope| {
            let keep = keep(owner, scope);
            if !keep {
                *outstanding -= scope.client.pending();
            }
            keep
        });
    }

    fn collapsed(
        &mut self,
        note: &str,
        card: &CardText,
        parsed: &Arc<ParsedCard>,
        width: f32,
        row: Pixels,
        settings: &obs_layout::TextSettings,
    ) -> CollapsedPreview {
        let key = PreviewKey {
            body: card.body.id,
            width: width.to_bits(),
            row: f32::from(row).to_bits(),
            settings: settings.key(),
        };
        if let Some(preview) = self.previews.get(&key) {
            return preview.clone();
        }
        let mut pending = false;
        let mut layout = |request| {
            let ready = self.get(
                note,
                LayoutOwner::Preview(card.body.id),
                parsed,
                request,
                width,
                settings,
            );
            pending |= ready.is_none();
            ready
        };
        let mut before_elision = None;
        let ((mut lines, mut total), mut separate_cue) =
            collapsed_measurement(parsed, row, |line| layout(CardLayout::Line(line)));
        if separate_cue
            && let Some(rows) = Rc::get_mut(&mut lines)
            && let Some(last) = rows.last_mut()
            && let Some(laid) = last.laid.as_ref()
        {
            let visible = laid
                .lines
                .partition_point(|wrap| wrap.top < f32::from(last.height));
            if visible > 0 && visible < laid.lines.len() {
                if let Some((replacement, end)) = inline_preview(
                    last,
                    &parsed.lines[last.source],
                    visible,
                    width,
                    &mut layout,
                ) {
                    last.height = px(replacement.height);
                    total = last.top + last.height;
                    before_elision = last.laid.replace(replacement);
                    last.inline_text_end = Some(end);
                    separate_cue = false;
                } else {
                    // A mid-wrap cut has already used the whole row budget. Use
                    // its final slot for the cue, not an extra row below it.
                    let cutoff = px(laid.lines[visible - 1].top);
                    total = last.top + cutoff;
                    if visible == 1 {
                        rows.pop();
                    } else {
                        last.height = cutoff;
                    }
                }
            }
        }
        let height = if separate_cue { total + row } else { total };
        let preview = CollapsedPreview {
            measured: (lines, height),
            separate_cue,
            before_elision,
            pending,
        };
        if !pending {
            if self.previews.len() >= 128 {
                self.previews.clear();
            }
            self.previews.insert(key, preview.clone());
        }
        preview
    }

    fn visible_line(
        &mut self,
        note: &str,
        body: u64,
        parsed: &Arc<ParsedCard>,
        line: usize,
        width: f32,
        settings: &obs_layout::TextSettings,
    ) -> Option<Arc<LaidBlock>> {
        let key = (body, line);
        let laid = self.visible.get(&key).cloned().or_else(|| {
            self.get(
                note,
                LayoutOwner::Expanded(body),
                parsed,
                CardLayout::Line(line),
                width,
                settings,
            )
        })?;
        self.next_visible.insert(key, Arc::clone(&laid));
        Some(laid)
    }

    fn get(
        &mut self,
        note: &str,
        owner: LayoutOwner,
        parsed: &Arc<ParsedCard>,
        request: CardLayout,
        width: f32,
        settings: &obs_layout::TextSettings,
    ) -> Option<Arc<LaidBlock>> {
        let mut hash = DefaultHasher::new();
        let owner = match request {
            CardLayout::Cue => LayoutOwner::Cue,
            _ => owner,
        };
        let body_key = match owner {
            LayoutOwner::Cue => 0,
            LayoutOwner::Preview(body) | LayoutOwner::Expanded(body) => body,
        };
        (body_key, request, width.to_bits(), settings.key()).hash(&mut hash);
        let key = hash.finish();
        if let Some(ready) = self.ready.get(&key) {
            return Some(Arc::clone(ready));
        }
        let other = match owner {
            LayoutOwner::Cue => None,
            LayoutOwner::Expanded(body) => Some(LayoutOwner::Preview(body)),
            LayoutOwner::Preview(body) => Some(LayoutOwner::Expanded(body)),
        };
        if [Some(owner), other].into_iter().flatten().any(|scope| {
            self.pending
                .get(&scope)
                .is_some_and(|scope| scope.client.is_pending(key))
        }) {
            return None;
        }
        self.submit(owner, note, key, {
            let parsed = Arc::clone(parsed);
            let settings = *settings;
            move || {
                let format = |text: &str, styles: &[(Range<usize>, SnippetStyle)]| {
                    obs_layout::formatted_snippet_paragraph(
                        text,
                        ColorRole::Ink,
                        styles,
                        1.0,
                        &settings,
                    )
                };
                let paragraph = match request {
                    CardLayout::Cue => format("…", &[]),
                    CardLayout::Line(line) => {
                        let line = &parsed.lines[line];
                        format(&line.text, &line.styles)
                    }
                    CardLayout::Prefix { line, end, rtl } => {
                        let line = &parsed.lines[line];
                        let mut text = String::with_capacity(end + '…'.len_utf8());
                        text.push_str(&line.text[..end]);
                        text.push('…');
                        let styles: Vec<_> = line
                            .styles
                            .iter()
                            .take_while(|(range, _)| range.start < end)
                            .map(|(range, style)| (range.start..range.end.min(end), *style))
                            .collect();
                        let mut paragraph = format(&text, &styles);
                        // A shortened prefix may omit the first strong letter of this line.
                        // Set the original base direction without inserting a source byte.
                        paragraph.rtl = rtl;
                        paragraph
                    }
                };
                obs_reading::lay_out(&paragraph, width)
            }
        });
        None
    }

    fn submit(
        &mut self,
        owner: LayoutOwner,
        note: &str,
        key: u64,
        work: impl FnOnce() -> LaidBlock + Send + 'static,
    ) {
        if self.outstanding >= MAX_OUTSTANDING_LAYOUTS {
            return;
        }
        let client = &mut self
            .pending
            .entry(owner)
            .or_insert_with(|| ScopedLayouts {
                note: note.to_owned(),
                client: obs_reading::LayoutClient::default(),
            })
            .client;
        if !client.is_pending(key) {
            client.submit_with(key, work);
            self.outstanding += 1;
        }
    }
}

struct MeasuredLine {
    source: usize,
    laid: Option<Arc<LaidBlock>>,
    top: Pixels,
    /// Visible height; collapsed cards may show only the first wrapped lines.
    height: Pixels,
    /// End of the original text before an inline ellipsis, if one was shaped.
    inline_text_end: Option<usize>,
}

type MeasuredBody = (Rc<Vec<MeasuredLine>>, Pixels);

/// One expanded card in one pane; keep its settled row positions across wheel/hover frames.
#[derive(Default)]
pub(crate) struct ExpandedCard {
    pub(crate) scroll: gpui_kit::ScrollHandle,
    measured: RefCell<Option<ExpandedMeasurement>>,
    pending_end: Rc<std::cell::Cell<bool>>,
    scrolled: Rc<std::cell::Cell<bool>>,
}

pub(crate) type MarginFocus = RefCell<HashMap<String, CardFocus>>;

#[derive(Clone, Copy, PartialEq)]
struct PlacementContributor {
    body: Option<u64>,
    expanded: bool,
    settled: bool,
    height: Option<Pixels>,
}

impl PlacementContributor {
    /// Other Notes affect placement only through height. A replacement can
    /// keep its settled height, but provisional equality is not enough.
    fn compatible_with(self, current: Self) -> bool {
        (self.body == current.body && self.expanded == current.expanded)
            || (self.height == current.height
                && (self.height.is_none() || (self.settled && current.settled)))
    }
}

/// Placement inputs from the last draw, not the positions resulting from scrolling.
/// Keep no glyphs or worker state alive for this comparison.
pub(crate) struct MarginPlacement {
    column: Bounds<Pixels>,
    clip: Bounds<Pixels>,
    layout: (u32, u64),
    contributors: HashMap<String, PlacementContributor>,
}

impl MarginPlacement {
    fn same_geometry(&self, next: &Self) -> bool {
        self.column == next.column && self.clip == next.clip && self.layout == next.layout
    }
}

#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
struct LinkPosition {
    source_line: usize,
    index: usize,
}

#[derive(Default)]
pub(crate) struct CardFocus {
    body: Option<FocusHandle>,
    toggle: Option<FocusHandle>,
    links: HashMap<LinkPosition, FocusHandle>,
    /// The traversal origin retained without visible link geometry last frame.
    parked_link: Option<LinkPosition>,
    link_body: Option<u64>,
    /// Last settled presentation and local scroll offset, after GPUI prepaint.
    link_view: Option<(bool, Pixels)>,
}

impl CardFocus {
    fn handles(&self) -> impl Iterator<Item = &FocusHandle> {
        self.body
            .iter()
            .chain(self.toggle.iter())
            .chain(self.links.values())
    }
}

/// Whether a visible margin control owns the keyboard instead of its Bible.
pub(crate) fn has_focus(cards: &MarginFocus, window: &Window) -> bool {
    cards
        .borrow()
        .values()
        .flat_map(CardFocus::handles)
        .any(|handle| handle.is_focused(window))
}

fn return_focus(old: FocusHandle, to: FocusHandle, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        if old.is_focused(window) {
            window.focus(&to, cx);
        }
    });
}

pub(crate) fn clear_focus(pane: &Entity<ReadingPane>, window: &mut Window, cx: &mut App) {
    let state = pane.read(cx);
    *state.margin_placement.borrow_mut() = None;
    let old = std::mem::take(&mut *state.margin_card_focus.borrow_mut());
    let bible_focus = state.focus_handle().clone();
    if let Some(focused) = old
        .values()
        .flat_map(CardFocus::handles)
        .find(|focus| focus.is_focused(window))
    {
        return_focus(focused.clone(), bible_focus, window, cx);
    }
}

struct ExpandedMeasurement {
    body: u64,
    width: f32,
    settings: u64,
    rows: Vec<MeasuredLine>,
    total: Pixels,
    batch: Vec<Option<Pixels>>,
    settled: Option<MeasuredBody>,
}

impl ExpandedCard {
    fn measure(
        &self,
        body: u64,
        width: f32,
        settings: u64,
        source: &[CardLine],
        row: Pixels,
        measure: impl FnMut(usize) -> Option<Pixels>,
    ) {
        let mut slot = self.measured.borrow_mut();
        if slot
            .as_ref()
            .is_none_or(|prior| !prior.matches(body, width, settings))
        {
            *slot = Some(ExpandedMeasurement {
                body,
                width,
                settings,
                rows: Vec::new(),
                total: px(0.0),
                batch: Vec::new(),
                settled: None,
            });
        }
        if let Some(measurement) = slot.as_mut() {
            let _ = measurement.advance(source, row, measure);
        }
    }
}

impl ExpandedMeasurement {
    fn matches(&self, body: u64, width: f32, settings: u64) -> bool {
        self.body == body && self.width == width && self.settings == settings
    }

    fn advance(
        &mut self,
        source: &[CardLine],
        row: Pixels,
        mut measure: impl FnMut(usize) -> Option<Pixels>,
    ) -> Option<&MeasuredBody> {
        const BATCH: usize = 128;
        if self.settled.is_none() {
            let start = self.rows.len();
            let batch = &source[start..(start + BATCH).min(source.len())];
            self.batch.resize(batch.len(), None);
            for (i, (line, height)) in batch.iter().zip(&mut self.batch).enumerate() {
                if height.is_none() {
                    *height = if line.text.is_empty() {
                        Some(row)
                    } else {
                        measure(start + i)
                    };
                }
            }
            if self.batch.iter().any(Option::is_none) {
                return None;
            }
            for height in self.batch.drain(..).flatten() {
                // Retain geometry, not glyphs. The viewport fetches layouts from the pane cache.
                self.rows.push(MeasuredLine {
                    source: self.rows.len(),
                    laid: None,
                    top: self.total,
                    height,
                    inline_text_end: None,
                });
                self.total += height;
            }
            if self.rows.len() == source.len() {
                self.settled = Some((Rc::new(std::mem::take(&mut self.rows)), self.total.max(row)));
            }
        }
        self.settled.as_ref()
    }
}

fn collapsed_measurement(
    card: &ParsedCard,
    row: Pixels,
    mut layout: impl FnMut(usize) -> Option<Arc<LaidBlock>>,
) -> (MeasuredBody, bool) {
    let mut remaining = PREVIEW_ROWS;
    let mut truncated = false;
    let mut total = px(0.0);
    let mut lines = Vec::new();
    for &source in &card.preview {
        if remaining == 0 {
            truncated = true;
            break;
        }
        let line = &card.lines[source];
        let laid = (!line.text.is_empty()).then(|| layout(source)).flatten();
        let height = laid.as_ref().map_or(row, |laid| {
            px(laid
                .lines
                .get(remaining)
                .map_or(laid.height, |next| next.top))
        });
        let used = laid.as_ref().map_or(1, |l| l.lines.len().max(1));
        truncated |= used > remaining;
        remaining = remaining.saturating_sub(used);
        lines.push(MeasuredLine {
            source,
            laid,
            top: total,
            height,
            inline_text_end: None,
        });
        total += height;
    }
    ((Rc::new(lines), total.max(row)), truncated)
}

/// Replace a paragraph cut mid-wrap with a matching prefix ending in an ellipsis.
/// The worker re-shapes it, so even RTL text and contextual glyphs stay on the same
/// pipeline. Removing the paragraph's later text can change wraps. Try shorter
/// cluster-aligned prefixes if reflow splits the retained text and its cue.
fn inline_preview(
    line: &MeasuredLine,
    source: &CardLine,
    visible: usize,
    width: f32,
    mut layout: impl FnMut(CardLayout) -> Option<Arc<LaidBlock>>,
) -> Option<(Arc<LaidBlock>, usize)> {
    let laid = line.laid.as_ref()?;
    let last = &laid.lines[visible - 1];
    let ellipsis = layout(CardLayout::Cue)?;
    let ellipsis_width = ellipsis
        .lines
        .first()?
        .items
        .iter()
        .map(|item| item.width)
        .sum::<f32>();
    let mut clusters: Vec<_> = last.items.iter().flat_map(|item| item.clusters()).collect();
    clusters.sort_unstable_by_key(|(bytes, _, _)| bytes.start);
    let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
    let mut ends = Vec::new();
    for (bytes, x0, x1) in clusters {
        left = left.min(x0);
        right = right.max(x1);
        if right - left + ellipsis_width > width {
            break;
        }
        if bytes.end > last.bytes.start && ends.last().is_none_or(|&prior| bytes.end > prior) {
            ends.push(bytes.end);
        }
    }
    // Bound work when no inline cue fits. A pending candidate stops the walk
    // until the next frame, so we never queue this card's retries all at once.
    const MAX_ATTEMPTS: usize = 8;
    let mut ends = ends.into_iter().rev().peekable();
    for _ in 0..MAX_ATTEMPTS {
        let end = source.text.get(..ends.next()?)?.trim_end().len();
        if end <= last.bytes.start {
            break;
        }
        // Trimming can skip several trailing space clusters at once.
        while ends.next_if(|&candidate| candidate >= end).is_some() {}
        let replacement = layout(CardLayout::Prefix {
            line: line.source,
            end,
            rtl: laid.rtl,
        })?;
        if replacement.lines.len() == visible
            && replacement.rtl == laid.rtl
            && replacement
                .lines
                .last()
                .is_some_and(|row| row.bytes.start < end && row.bytes.end == replacement.text.len())
        {
            return Some((replacement, end));
        }
    }
    None
}

#[derive(Clone)]
pub(crate) struct MarginContext {
    pub tab: obs_engine::TabId,
    pub column: obs_layout::ColumnWidth,
    pub shell: WeakEntity<crate::Shell>,
    pub hovered_link: Option<crate::notes::HoveredLink>,
}

pub(crate) struct PaintedCard {
    pub(crate) hovered_link_visible: bool,
    element: AnyElement,
    decoration: Option<CardDecoration>,
    /// The Note editor's body of a card being edited, laid out on its own (its card is as tall
    /// as it), and the part of it in view.
    editor: Option<(AnyElement, Bounds<Pixels>)>,
}

struct CardDecoration {
    /// The Note the card shows.
    id: String,
    hitbox: Hitbox,
    marker: Bounds<Pixels>,
    leader: [Point<Pixels>; 3],
}

impl PaintedCard {
    /// The Note the card shows and its bounds as clipped for hit-testing; `None` for a focus
    /// anchor drawn alone.
    pub(crate) fn drawn(&self) -> Option<(String, Bounds<Pixels>)> {
        let decoration = self.decoration.as_ref()?;
        let hitbox = &decoration.hitbox;
        Some((
            decoration.id.clone(),
            hitbox.bounds.intersect(&hitbox.content_mask.bounds),
        ))
    }

    pub fn paint(&mut self, color: Hsla, window: &mut Window, cx: &mut App) {
        if let Some(decoration) = &self.decoration {
            decoration.paint(color, window);
        }
        self.element.paint(window, cx);
        if let Some((editor, mask)) = &mut self.editor {
            window.with_content_mask(Some(ContentMask { bounds: *mask }), |window| {
                editor.paint(window, cx);
            });
        }
    }
}

impl CardDecoration {
    fn paint(&self, color: Hsla, window: &mut Window) {
        let hovered = self.hitbox.is_hovered(window);
        let hitbox = self.hitbox.clone();
        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
            if phase == DispatchPhase::Capture && hitbox.is_hovered(window) != hovered {
                window.refresh();
            }
        });
        let (width, opacity) = if hovered {
            (stroke::MEDIUM, LEADER_HOVER)
        } else {
            (stroke::HAIR, LEADER)
        };
        let mut path = PathBuilder::stroke(px(width));
        let [start, bend, end] = self.leader;
        path.move_to(start);
        path.line_to(bend);
        path.line_to(end);
        if let Ok(path) = path.build() {
            window.paint_path(path, color.opacity(opacity));
        }
        if hovered {
            window.paint_quad(
                fill(self.marker.dilate(px(space::XXS)), transparent_black())
                    .corner_radii(px(radius::XS))
                    .border_widths(px(stroke::HAIR))
                    .border_color(color),
            );
        }
    }
}

/// The Note editor of the card this pane's margin edits, made in the window drawing the pane.
pub(crate) struct MarginEditor {
    window: AnyWindowHandle,
    pub(crate) id: String,
    /// The edit's `CardEdit::arrival` it was made for.
    arrival: u64,
    pub(crate) editor: Entity<NoteEditor>,
    /// How far its card's body is scrolled.
    scroll: ScrollHandle,
    /// Where its caret was (and how long its text) when its card was last drawn with the
    /// keyboard in it: the body scrolls to the caret when either changes.
    caret: Rc<std::cell::Cell<Option<(usize, usize)>>>,
    _subscription: Subscription,
}

/// What laying a [`MarginEditor`]'s card out takes of it.
struct EditorParts {
    id: String,
    editor: Entity<NoteEditor>,
    scroll: ScrollHandle,
    caret: Rc<std::cell::Cell<Option<(usize, usize)>>>,
}

impl MarginEditor {
    fn parts(&self) -> EditorParts {
        EditorParts {
            id: self.id.clone(),
            editor: self.editor.clone(),
            scroll: self.scroll.clone(),
            caret: Rc::clone(&self.caret),
        }
    }
}

/// The rows a margin card's Note editor shows at least (the egui `margin_editor`'s).
const EDITOR_ROWS: usize = 4;

/// In the pane's render: the Note editor of the card its margin edits (the Shell's
/// [`crate::notes::CardEdit`] at [`EditPlace::Margin`] of its Tab), made in this window with
/// the text typed so far, and given the keyboard once when the edit asks for it; none when
/// nothing is edited here.
pub(crate) fn sync_editor(
    pane: &mut ReadingPane,
    window: &mut Window,
    cx: &mut Context<ReadingPane>,
) {
    let wanted = pane.margin_context().and_then(|context| {
        let shell = context.shell.upgrade()?;
        let ed = shell.read(cx).card_edit()?;
        (ed.place == EditPlace::Margin(context.tab)).then(|| {
            (
                context.tab,
                context.shell.clone(),
                ed.id.clone(),
                ed.text.clone(),
                ed.focus,
                ed.arrival,
            )
        })
    });
    let Some((tab, shell, id, text, focus, arrival)) = wanted else {
        pane.margin_editor = None;
        return;
    };
    let here = window.window_handle();
    // Kept while the same arrival of the edit is here in this window: an editor left behind by
    // an edit that moved away and back (or ended and started again) unseen is made again from
    // the text typed.
    let current = (pane.margin_editor.as_ref())
        .is_some_and(|e| e.window == here && e.id == id && e.arrival == arrival);
    if !current {
        let editor = cx.new(|cx| NoteEditor::new(&text, EDITOR_ROWS, window, cx));
        let edited = id.clone();
        let shell = shell.clone();
        let subscription =
            cx.subscribe_in(&editor, window, move |pane, editor, event, window, cx| {
                let Some(shell) = shell.upgrade() else {
                    return;
                };
                // The edit moved to another place: this editor giving up the keys does not
                // end it.
                let here = shell
                    .read(cx)
                    .card_edit()
                    .is_some_and(|e| e.id == edited && e.place == EditPlace::Margin(tab));
                match event {
                    NoteEditorEvent::Changed => {
                        let text = editor.read(cx).text(cx);
                        if here {
                            shell.update(cx, |s, cx| s.card_typed(text, cx));
                        }
                    }
                    NoteEditorEvent::Finished | NoteEditorEvent::Left => {
                        if here {
                            shell.update(cx, |s, cx| s.finish_card_edit(cx));
                        }
                        // Esc or Ctrl+Enter leave the keyboard on the card's text, as in the
                        // Notes Tool.
                        if *event == NoteEditorEvent::Finished {
                            let body = (pane.margin_card_focus.borrow().get(&edited))
                                .and_then(|card| card.body.clone())
                                .unwrap_or_else(|| pane.focus_handle().clone());
                            window.focus(&body, cx);
                        }
                        cx.notify();
                    }
                }
            });
        pane.margin_editor = Some(MarginEditor {
            window: here,
            id,
            arrival,
            editor,
            scroll: ScrollHandle::new(),
            caret: Rc::default(),
            _subscription: subscription,
        });
    }
    if !focus {
        return;
    }
    let Some(margin) = &pane.margin_editor else {
        return;
    };
    if margin.editor.read(cx).has_keyboard(window, cx) {
        let id = margin.id.clone();
        cx.defer(move |cx| {
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, _| s.card_edit_focused(&id, EditPlace::Margin(tab)));
            }
        });
    } else {
        margin.editor.update(cx, |e, cx| e.focus(window, cx));
        window.request_animation_frame();
    }
}

impl crate::Shell {
    /// Each frame of a window: a margin's Note editor made in it that no longer edits there (the
    /// edit ended or moved), or whose Tab is not drawn, gives the keyboard back to the window,
    /// as egui drops the focus of a field it does not draw; one whose edit is over goes.
    pub(crate) fn release_hidden_margin_editors(&mut self, window: &mut Window, cx: &mut App) {
        let here = window.window_handle();
        let shown = self.dock_shown_tabs(cx);
        let edit = self.card_edit().map(|e| (e.id.clone(), e.place));
        let panes: Vec<_> = (self.panes.iter())
            .filter_map(|(tab, pane)| match pane {
                crate::workspace::ResourcePane::Reading(pane) => Some((*tab, pane.clone())),
                _ => None,
            })
            .collect();
        for (tab, pane) in panes {
            let Some((id, editor)) = (pane.read(cx).margin_editor.as_ref())
                .filter(|e| e.window == here)
                .map(|e| (e.id.clone(), e.editor.clone()))
            else {
                continue;
            };
            let current = edit.as_ref() == Some(&(id, EditPlace::Margin(tab)));
            let drawn = shown.as_ref().is_none_or(|s| s.contains(&tab));
            if (!current || !drawn) && editor.read(cx).has_keyboard(window, cx) {
                window.blur(cx);
            }
            if !current {
                pane.update(cx, |p, _| p.margin_editor = None);
            }
        }
    }
}

/// The wheel over an open card's body: it scrolls the body while it can; the rest of the same
/// step goes to the pane (its Resource text and Link set), as egui's margin passes on what an
/// open card did not take.
fn card_wheel(
    pane: Entity<ReadingPane>,
    scroll: ScrollHandle,
    scrolled: Option<Rc<std::cell::Cell<bool>>>,
) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        let Some(distance) = pane.read(cx).wheel_distance(event) else {
            return;
        };
        let old = scroll.offset();
        let requested = old.y - px(distance);
        let y = requested.clamp(-scroll.max_offset().y, px(0.0));
        if y == old.y {
            return;
        }
        scroll.set_offset(point(old.x, y));
        if let Some(scrolled) = &scrolled {
            scrolled.set(true);
        }
        if y != requested {
            let remaining = f32::from(y - requested);
            pane.update(cx, |p, cx| {
                if p.scroll_wheel_distance(remaining) {
                    cx.notify();
                }
            });
        }
        cx.stop_propagation();
        window.refresh();
    }
}

/// A card body's tooltip ("Click to edit this Note"), which says nothing while a Bible
/// reference in the card has the pointer (egui shows none over a link; a web or User guide
/// link's own tooltip is drawn over it).
struct BodyTip {
    text: SharedString,
    tab: obs_engine::TabId,
    shell: WeakEntity<crate::Shell>,
}

impl Render for BodyTip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on_link = self
            .shell
            .upgrade()
            .is_some_and(|s| s.read(cx).hovered_margin_link(self.tab).is_some());
        if on_link {
            return div().into_any_element();
        }
        let look = crate::theme::look(cx);
        crate::components::tooltip(self.text.clone(), &look)
            .test_support()
            .into_any_element()
    }
}

/// A card's header row: its Note icon, its Notebook's name cut short, and its chevron (none
/// while the card is edited, as egui's).
fn card_header(
    notebook: &str,
    toggle: Option<Button>,
    row: Pixels,
    look: &crate::theme::Look,
    palette: TonePalette,
) -> gpui_kit::Div {
    let muted = rgba(palette.verse_number);
    let notebook = SharedString::from(notebook.to_string());
    div()
        .flex()
        .items_center()
        .flex_none()
        .gap(px(look.pt(space::XS)))
        .h(row)
        .child(crate::icons::Icon::Note.element(look.pt(text::SMALL), muted))
        .child(
            div()
                .id("note-margin-notebook")
                .role(gpui_kit::Role::Label)
                .aria_value(notebook.clone())
                .min_w(px(0.0))
                .flex_1()
                .truncate()
                .text_size(px(look.pt(text::SMALL)))
                .text_color(muted)
                .child(notebook)
                .test_support(),
        )
        .children(toggle)
}

/// The card being edited, laid out before the cards are placed so its card is as tall as its
/// editor (at most `limit`, scrolling inside past it).
struct EditedCard {
    id: String,
    body: AnyElement,
    height: Pixels,
    editor: Entity<NoteEditor>,
    scroll: ScrollHandle,
    caret: Rc<std::cell::Cell<Option<(usize, usize)>>>,
}

/// The Note editor's body for the card `margin` edits: the editor and, while a save fails,
/// why (the egui `margin_editor`'s "Not saved: … Trying again…").
fn edited_card(
    pane: &Entity<ReadingPane>,
    margin: EditorParts,
    error: Option<String>,
    width: f32,
    limit: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> EditedCard {
    let EditorParts {
        id,
        editor,
        scroll,
        caret,
    } = margin;
    let look = crate::theme::look(cx);
    let error = error.map(|e| {
        let shown = format!("Not saved: {e}. Trying again…");
        div()
            .id(SharedString::from(format!("note-margin-error-{id}")))
            .role(gpui_kit::Role::Alert)
            .aria_label(SharedString::from(shown.clone()))
            .text_size(px(look.pt(text::SMALL)))
            .text_color(rgba(look.chrome.warn))
            .child(shown)
            .test_support()
    });
    let mut body = div()
        .id(SharedString::from(format!("note-margin-editor-{id}")))
        .w(px(width))
        .max_h(limit)
        .overflow_hidden()
        .track_scroll(&scroll)
        .on_scroll(card_wheel(pane.clone(), scroll.clone(), None))
        .child(
            div()
                .flex_none()
                .w(px(width))
                .flex()
                .flex_col()
                .gap(px(look.pt(space::XS)))
                .child(editor.clone())
                .children(error),
        )
        .into_any_element();
    let height = body
        .layout_as_root(
            size(
                AvailableSpace::Definite(px(width)),
                AvailableSpace::MinContent,
            ),
            window,
            cx,
        )
        .height;
    EditedCard {
        id,
        body,
        height,
        editor,
        scroll,
        caret,
    }
}

/// Lay out collapsed previews and bounded, scrollable expanded cards.
pub(crate) fn card_elements(
    pane: &Entity<ReadingPane>,
    markers: &[NoteMarker],
    column: Bounds<Pixels>,
    rtl: bool,
    cards: &CardTexts,
    window: &mut Window,
    cx: &mut App,
) -> Vec<PaintedCard> {
    let look = crate::theme::look(cx);
    let row = px(look.pt(text::SMALL * 1.4));
    let pad = px(look.pt(space::S));
    let border = px(stroke::HAIR);
    let gap = px(look.pt(space::XS));
    let body_inset = border + pad + row + gap;
    let expanded_limit = (column.size.height * EXPANDED).max(row * PREVIEW_ROWS as f32);
    let width = f32::from((column.size.width - (pad + border) * 2.0).max(px(1.0)));
    // The card this margin edits: its editor is laid out first, so its card is as tall.
    let mut edited = {
        let p = pane.read(cx);
        let error = (p.margin_context())
            .and_then(|c| c.shell.upgrade())
            .and_then(|s| s.read(cx).card_edit().and_then(|e| e.error.clone()));
        p.margin_editor
            .as_ref()
            .filter(|m| m.window == window.window_handle() && cards.contains_key(&m.id))
            .filter(|m| {
                markers
                    .iter()
                    .any(|marker| marker.id == m.id && marker.bounds.top() < column.bottom())
            })
            .map(|m| (m.parts(), error))
    }
    .map(|(margin, error)| edited_card(pane, margin, error, width, expanded_limit, window, cx));
    let (measured, context, palette, settings, waiting_for_parse) = {
        let pane = pane.read(cx);
        let mut cache = pane.margin_layouts.borrow_mut();
        let mut settings = *pane.view().settings();
        settings.size = look.pt(text::SMALL);
        settings.line_spacing = 1.4;
        settings.layout.justified = false;
        cache.begin(width, &settings);
        let context = pane.margin_context().cloned();
        let mut measured = HashMap::new();
        let mut waiting_for_parse = false;
        for marker in markers.iter().filter(|m| m.bounds.top() < column.bottom()) {
            if let Some(edited) = edited.as_ref().filter(|e| e.id == marker.id) {
                measured
                    .entry(marker.id.as_str())
                    .or_insert_with(|| CardMeasurement {
                        lines: Rc::new(Vec::new()),
                        height: edited.height,
                        total: edited.height,
                        separate_cue: false,
                        before_elision: None,
                        pending: false,
                        preview_pending: false,
                    });
                continue;
            }
            let Some(card) = cards.get(&marker.id) else {
                continue;
            };
            let Some(parsed) = cache.prepare(&card.body, cx) else {
                waiting_for_parse = true;
                continue;
            };
            measured.entry(marker.id.as_str()).or_insert_with(|| {
                let expanded = pane.expanded_margin_note(&marker.id);
                let state = expanded.map(|card| card.measured.borrow());
                if let Some((lines, total)) = state
                    .as_deref()
                    .and_then(Option::as_ref)
                    .filter(|state| state.matches(card.body.id, width, settings.key()))
                    .and_then(|state| state.settled.as_ref())
                {
                    return CardMeasurement {
                        lines: Rc::clone(lines),
                        height: (*total).min(expanded_limit),
                        total: *total,
                        separate_cue: false,
                        before_elision: None,
                        pending: false,
                        preview_pending: false,
                    };
                }
                // Keep the short preview while lengths beyond it are still being measured.
                let CollapsedPreview {
                    measured: (lines, height),
                    separate_cue,
                    before_elision,
                    pending,
                } = cache.collapsed(&marker.id, card, &parsed, width, row, &settings);
                CardMeasurement {
                    lines,
                    height,
                    total: height,
                    separate_cue,
                    before_elision,
                    pending: pending || expanded.is_some(),
                    preview_pending: pending,
                }
            });
        }
        cache.finish_prepare();
        (
            measured,
            context,
            pane.palette(),
            settings,
            waiting_for_parse,
        )
    };
    let clip = column.intersect(&window.content_mask().bounds);
    let height = |marker: &NoteMarker| {
        measured
            .get(marker.id.as_str())
            .map(|card| card.height + body_inset + pad + border)
    };
    let mut input = MarginPlacement {
        column,
        clip,
        layout: (width.to_bits(), settings.key()),
        contributors: HashMap::new(),
    };
    let positions = {
        let pane = pane.read(cx);
        card_positions(markers, column, rtl, px(look.pt(LIFT)), |marker| {
            let height = height(marker);
            // Keep identity even when the Note's first height is still pending.
            // This runs once per requested Note after marker deduplication.
            input.contributors.insert(
                marker.id.clone(),
                PlacementContributor {
                    body: cards.get(&marker.id).map(|text| text.body.id),
                    expanded: pane.expanded_margin_note(&marker.id).is_some(),
                    settled: measured
                        .get(marker.id.as_str())
                        .is_some_and(|card| !card.pending),
                    height,
                },
            );
            height
        })
    };
    let mut visible_expansions = HashSet::new();
    let mut measure_expansions = Vec::new();
    {
        let state = pane.read(cx);
        for pos in &positions {
            let id = pos.marker.id.as_str();
            let card = &measured[id];
            let visible = clipped_body(pos.bounds.top() + body_inset, card.height, clip).1;
            if visible > px(0.0) && state.expanded_margin_note(id).is_some() {
                let body = cards[id].body.id;
                visible_expansions.insert(body);
                if card.pending {
                    measure_expansions.push((id, body));
                }
            }
        }
        state
            .margin_layouts
            .borrow_mut()
            .retain_visible_expansions(&visible_expansions);
    }
    let placement_pending = waiting_for_parse
        || measured.values().any(|card| card.preview_pending)
        || !measure_expansions.is_empty();
    let viewport_scrolled = pane.read(cx).take_margin_viewport_scroll();
    let (card_fill, card_border) = card_colors(palette);
    let lift = px(look.pt(LIFT));
    let bible_focus = pane.read(cx).focus_handle().clone();
    let mut old_cards = std::mem::take(&mut *pane.read(cx).margin_card_focus.borrow_mut());
    let previous = pane.read(cx).margin_placement.borrow_mut().take();
    // Called only after the actual traversal has passed the focused link without
    // painting it, or when its entire card is absent. Evaluate at most once.
    let scroll_explains_target_placement = std::cell::OnceCell::new();
    let scrolled_out = |id: &str,
                        state: &CardFocus,
                        key: LinkPosition,
                        actual: Option<Bounds<Pixels>>,
                        cx: &App| {
        if !viewport_scrolled || !placement_pending || state.parked_link == Some(key) {
            return false;
        }
        *scroll_explains_target_placement.get_or_init(|| {
            let Some(old) = previous.as_ref().filter(|old| old.same_geometry(&input)) else {
                return false;
            };
            let Some(text) = cards
                .get(id)
                .filter(|text| Some(text.body.id) == state.link_body)
            else {
                return false;
            };
            let Some(card) = measured.get(id).filter(|card| !card.pending) else {
                return false;
            };
            let expanded = pane.read(cx).expanded_margin_note(id);
            let offset = expanded.map_or(px(0.0), |card| card.scroll.offset().y);
            if state.link_view != Some((expanded.is_some(), offset))
                || expanded.is_some_and(|card| card.pending_end.get())
                || old.contributors.get(id) != input.contributors.get(id)
            {
                return false;
            }
            if old.contributors == input.contributors {
                return true;
            }
            if input.contributors.iter().any(|(id, current)| {
                old.contributors
                    .get(id)
                    .is_some_and(|prior| !prior.compatible_with(*current))
            }) {
                // Stack and fit can move the target from either side. With an
                // incompatible contributor, this replay cannot prove scroll-out.
                return false;
            }
            let projected = card_positions(markers, column, rtl, lift, |marker| {
                // Preserve compatible contributions for known IDs. A new Note
                // may enter the stack if its measured height is already final.
                if let Some(prior) = old.contributors.get(&marker.id) {
                    return prior.height;
                }
                measured
                    .get(marker.id.as_str())
                    .filter(|card| !card.pending)?;
                input.contributors.get(&marker.id)?.height
            });
            let projected = projected
                .iter()
                .find(|pos| pos.marker.id == id)
                .map(|pos| pos.bounds);
            if projected == actual {
                return true;
            }
            let Some(projected) = projected else {
                return true;
            };
            let cache = pane.read(cx).margin_layouts.borrow();
            let Some(parsed) = cache.parsed(text.body.id) else {
                return false;
            };
            let viewport = card.body_clip(projected.top() + body_inset, clip, row);
            let offset = if expanded.is_some() && viewport.cue.is_none() {
                clamp_card_scroll(offset, viewport.height, card.total)
            } else {
                px(0.0)
            };
            card.projected_link_visible(
                &viewport,
                offset,
                key,
                &parsed,
                cache
                    .visible
                    .get(&(text.body.id, key.source_line))
                    .map(Arc::as_ref),
            ) == Some(false)
        })
    };
    let mut new_cards = HashMap::with_capacity(positions.len());
    let mut painted: Vec<_> = positions
        .into_iter()
        .filter_map(|pos| {
            let id = pos.marker.id.clone();
            let text = cards.get(&id)?;
            let measured = measured.get(id.as_str())?;
            if let Some(edited) = edited.take_if(|e| e.id == id) {
                let mut card_focus = old_cards.remove(&id).unwrap_or_default();
                // Its text's controls are not drawn while its editor is; the body's handle
                // stays, for the keyboard to come back to after Esc or Ctrl+Enter.
                card_focus.toggle = None;
                card_focus.links.clear();
                card_focus.parked_link = None;
                card_focus.link_view = None;
                let painted = edited_card_element(
                    edited,
                    &pos,
                    &text.notebook,
                    (card_fill, card_border),
                    (column, clip),
                    rtl,
                    &look,
                    palette,
                    window,
                    cx,
                );
                new_cards.insert(id, card_focus);
                return Some(painted);
            }
            let CardMeasurement {
                lines,
                total,
                separate_cue: truncated,
                before_elision,
                pending,
                ..
            } = measured;
            let mut focused_layout_pending = *pending;
            let pane_state = pane.read(cx);
            let parsed = pane_state.margin_layouts.borrow().parsed(text.body.id)?;
            let expanded_card = pane_state.expanded_margin_note(&id);
            let scroll = expanded_card.map(|card| card.scroll.clone());
            let pending_end = expanded_card.map(|card| Rc::clone(&card.pending_end));
            let scrolled = expanded_card.map(|card| Rc::clone(&card.scrolled));
            let measuring = expanded_card.is_some() && *pending;
            let mut card_focus = old_cards.remove(&id).unwrap_or_default();
            let same_body = card_focus.link_body.replace(text.body.id) == Some(text.body.id);
            let focused = card_focus
                .handles()
                .find(|focus| focus.is_focused(window))
                .cloned();
            let mut parked = match &focused {
                Some(handle) if same_body => card_focus
                    .links
                    .iter()
                    .find(|(_, old)| *old == handle)
                    .map(|(&position, _)| (position, handle.clone())),
                _ => None,
            };
            let was_parked = parked
                .as_ref()
                .is_some_and(|(position, _)| card_focus.parked_link == Some(*position));
            let mut parked_link = None;
            let mut next_links = HashMap::new();
            let expanded = scroll.is_some();
            let desired_top = pos.bounds.top() + body_inset;
            let CardBodyClip {
                top: body_top,
                height: body_height,
                text_height,
                cue,
                cue_height,
            } = measured.body_clip(desired_top, clip, row);
            let body_bottom = body_top + text_height;
            let (label, chevron) = if expanded {
                ("Collapse Note", crate::icons::Icon::ChevronUp)
            } else {
                ("Expand Note", crate::icons::Icon::ChevronDown)
            };
            let toggle_pane = pane.clone();
            let toggle_id = id.clone();
            let toggle = crate::components::icon_button(
                SharedString::from(format!("note-margin-expand-{id}")),
                chevron,
                label,
                &look,
            )
            .aria_expanded(expanded)
            .h(row)
            .flex_none()
            .on_click(move |_, _, cx| {
                toggle_pane.update(cx, |p, cx| {
                    p.toggle_margin_note(&toggle_id);
                    cx.notify();
                })
            });
            let card_id = id.clone();
            let (_, visible_heading) = clipped_body(pos.bounds.top() + border + pad, row, clip);
            let header = if visible_heading > px(0.0) {
                let toggle_focus = card_focus.toggle.get_or_insert_with(|| cx.focus_handle());
                let toggle = toggle.track_focus(toggle_focus);
                card_header(&text.notebook, Some(toggle), row, &look, palette)
            } else {
                card_focus.toggle = None;
                div().h(row).flex_none()
            };
            let card = crate::components::card(&look)
                .bg(rgba(card_fill))
                .border_color(rgba(card_border))
                .size_full()
                .overflow_hidden()
                .px(pad)
                .py(pad)
                .gap(gap)
                .child(header);
            let mut body = div()
                .id(SharedString::from(format!("note-margin-body-{card_id}")))
                .h(text_height)
                .w_full()
                .flex_none()
                .overflow_hidden();
            // Pending measurement can paint a short preview without a cue. Tracking the
            // expanded handle on that preview would clamp its saved offset to zero.
            let live_scroll = scroll.as_ref().filter(|_| !measuring && cue.is_none());
            let tracks_scroll = live_scroll.is_some();
            if let Some(scroll) = live_scroll.cloned() {
                // Take only what the card can scroll. Give the pane the remainder of
                // the same scaled input (and suppress the parent's original wheel step).
                body = body.track_scroll(&scroll).on_scroll(card_wheel(
                    pane.clone(),
                    scroll,
                    scrolled.clone(),
                ));
            }
            let offset = live_scroll.map_or(px(0.0), |s| {
                let bottom = (body_height - *total).min(px(0.0));
                let old = s.offset();
                let clamped = clamp_card_scroll(old.y, body_height, *total);
                if body_height > px(0.0)
                    && pending_end
                        .as_ref()
                        .is_some_and(|intent| intent.replace(false))
                {
                    s.set_offset(point(old.x, bottom));
                    if clamped != bottom
                        && let Some(scrolled) = &scrolled
                    {
                        scrolled.set(true);
                    }
                    bottom
                } else {
                    clamped
                }
            });
            // Actual body scrolling can hide a live link even while some other
            // card is measuring. Passive offset clamping is not a scroll action.
            let body_scrolled = scrolled.as_ref().is_some_and(|scrolled| scrolled.take());
            let may_park_link = |key, state: &CardFocus, cx: &App| {
                placement_pending
                    && (was_parked
                        || !(tracks_scroll && body_scrolled
                            || scrolled_out(&id, state, key, Some(pos.bounds), cx)))
            };
            let origin = body_top + offset;
            let Range { start: first, end } =
                visible_card_lines(lines, origin, body_top, body_bottom);
            // Keep the scrolling extent, but don't construct elements or link hitboxes for
            // the rows outside the expanded body’s clip.
            let content_total = if lines.is_empty() || *truncated {
                *total - row
            } else {
                *total
            };
            let head = lines.get(first).map_or(content_total, |line| line.top);
            if head > px(0.0) {
                body = body.child(div().h(head).w_full());
            }
            let mut hovered_link_visible = false;
            // Where the card's links are, in window points, and where each goes: a press there
            // is the link's.
            let mut link_rects = Vec::new();
            for (i, line) in (first..end).zip(&lines[first..end]) {
                let top = origin + line.top;
                let source = &parsed.lines[line.source];
                let mut line_el = div()
                    .id(("note-margin-line", i))
                    .relative()
                    .h(line.height)
                    .w_full()
                    .overflow_hidden();
                let laid = if expanded && !measuring && !source.text.is_empty() {
                    let laid = pane.read(cx).margin_layouts.borrow_mut().visible_line(
                        &id,
                        text.body.id,
                        &parsed,
                        line.source,
                        width,
                        &settings,
                    );
                    if laid.is_none() {
                        // Unrelated cold rows do not justify parking a link that
                        // has already left the settled viewport.
                        focused_layout_pending |= parked
                            .as_ref()
                            .is_some_and(|(position, _)| position.source_line == line.source);
                        window.request_animation_frame();
                    }
                    laid
                } else {
                    line.laid.clone()
                };
                if let Some(laid) = &laid {
                    let wrapped = visible_laid_rows(
                        laid,
                        f32::from(body_top - top),
                        f32::from((body_bottom - top).min(line.height)),
                    );
                    let rows = &laid.lines[wrapped];
                    let Some((start, end)) = rows.first().zip(rows.last()) else {
                        body = body.child(line_el);
                        continue;
                    };
                    if measuring {
                        // The first expanded frame must keep the preview's live links even
                        // if measuring this Note evicted its own early paragraphs. Keep the
                        // full layout, never the shortened layout with the inline cue.
                        let full = if line.inline_text_end.is_some() {
                            before_elision.as_ref().unwrap_or(laid)
                        } else {
                            laid
                        };
                        pane.read(cx)
                            .margin_layouts
                            .borrow_mut()
                            .next_visible
                            .insert((text.body.id, line.source), Arc::clone(full));
                    }
                    // Formatted Note paragraphs contain no synthetic runs, so their logical
                    // byte ranges index the displayed source text directly.
                    let link_limit = line.inline_text_end.unwrap_or(source.text.len());
                    let bytes = start.bytes.start..end.bytes.end.min(link_limit);
                    if laid.lines.len() == 1 {
                        line_el = line_el
                            .role(gpui_kit::Role::Label)
                            .aria_value(laid.text.clone());
                    } else {
                        // AccessKit reads static text from the value. Export each visible
                        // wrapped row, without truncating the viewport's text.
                        for (j, wrapped) in rows.iter().enumerate() {
                            let Some(label) = laid
                                .text
                                .get(wrapped.bytes.clone())
                                .filter(|s| !s.is_empty())
                            else {
                                continue;
                            };
                            let start = px(wrapped.top).max(body_top - top);
                            let end = px(wrapped.bottom).min(line.height).min(body_bottom - top);
                            line_el = line_el.child(
                                div()
                                    .id(("note-margin-wrap", j))
                                    .absolute()
                                    .left_0()
                                    .top(start)
                                    .w_full()
                                    .h(end - start)
                                    .role(gpui_kit::Role::Label)
                                    .aria_value(label.to_owned())
                                    .test_support(),
                            );
                        }
                    }
                    line_el = line_el.child(
                        SnippetElement::from_laid(Arc::clone(laid), palette, cx)
                            .clip_wrapped_rows(),
                    );
                    if let Some(ctx) = &context {
                        let start = source.links.partition_point(|(r, _)| r.end <= bytes.start);
                        let end = start
                            + source.links[start..].partition_point(|(r, _)| r.start < bytes.end);
                        for (k, (range, target)) in (start..end).zip(&source.links[start..end]) {
                            let name =
                                short_label(source.text.get(range.clone()).unwrap_or_default());
                            let mut hasher = DefaultHasher::new();
                            // Expansion restores skipped blank rows. Key focus by the
                            // source line, not its index among the displayed rows.
                            (&pos.marker.id, line.source, k).hash(&mut hasher);
                            let key = hasher.finish() as usize;
                            let position = LinkPosition {
                                source_line: line.source,
                                index: k,
                            };
                            let mut first_visible = true;
                            let visible_range = range.start..range.end.min(link_limit);
                            let fragments = rows
                                .iter()
                                .filter(|wrap| {
                                    wrap.bytes.start < visible_range.end
                                        && visible_range.start < wrap.bytes.end
                                })
                                .flat_map(|wrap| {
                                    laid_range_rects_in(
                                        laid,
                                        &visible_range,
                                        std::slice::from_ref(wrap),
                                    )
                                    .into_iter()
                                    .enumerate()
                                    .map(move |(j, rect)| (wrap.bytes.clone(), j, rect))
                                });
                            for (wrap_bytes, j, [x0, y0, x1, y1]) in fragments {
                                let Some((start, end)) = clipped_link_fragment(
                                    y0,
                                    y1,
                                    body_top - top,
                                    (body_bottom - top).min(line.height),
                                ) else {
                                    continue;
                                };
                                let left = pos.bounds.left() + pad + border;
                                link_rects.push((
                                    Bounds::from_corners(
                                        point(left + px(x0), top + start),
                                        point(left + px(x1), top + end),
                                    ),
                                    target.clone(),
                                ));
                                hovered_link_visible |=
                                    ctx.hovered_link.as_ref().is_some_and(|hover| {
                                        let clip = window.content_mask().bounds;
                                        let at = window.mouse_position();
                                        hover.is_over_link(key, window)
                                            && clip.contains(&at)
                                            && at.x >= left + px(x0)
                                            && at.x < left + px(x1)
                                            && at.y >= top + start
                                            && at.y < top + end
                                    });
                                let bid = gpui_kit::ElementId::Name(
                                    format!(
                                        "note-margin-link-{}-{}-{k}-{}-{}-{j}",
                                        text.body.id, line.source, wrap_bytes.start, wrap_bytes.end,
                                    )
                                    .into(),
                                );
                                let button = crate::notes::NotesView::note_link_button(
                                    ctx.tab, &ctx.shell, bid, &name, key, target,
                                )
                                .focus_visible({
                                    let ring = card_focus_ring(palette, &look);
                                    move |s| s.shadow(vec![ring.clone()])
                                })
                                .absolute()
                                .left(px(x0))
                                .top(start)
                                .w(px(x1 - x0))
                                .h(end - start)
                                .when(px(y1) <= end, |button| {
                                    let ink = rgba(palette.link);
                                    button.border_b(px(stroke::HAIR)).border_color(ink)
                                });
                                if first_visible
                                    && parked.as_ref().is_some_and(|(prior, _)| {
                                        *prior < position
                                            && (focused_layout_pending
                                                || may_park_link(*prior, &card_focus, cx))
                                    })
                                    && let Some((prior, handle)) = parked.take()
                                {
                                    // Keep the traversal origin before the first later
                                    // live link, without registering a destination.
                                    line_el = line_el.child(parked_link_anchor(handle.clone()));
                                    parked_link = Some(prior);
                                    next_links.insert(prior, handle);
                                }
                                line_el = line_el.child(if std::mem::take(&mut first_visible) {
                                    if parked.as_ref().is_some_and(|(prior, _)| *prior == position)
                                    {
                                        parked = None;
                                    }
                                    let handle = card_focus
                                        .links
                                        .remove(&position)
                                        .unwrap_or_else(|| cx.focus_handle());
                                    let button = button.track_focus(&handle);
                                    next_links.insert(position, handle);
                                    button
                                } else {
                                    button
                                        .focusable(false)
                                        .tab_stop(false)
                                        .role(gpui_kit::base::RoleOverride::Presentational)
                                });
                            }
                        }
                    }
                }
                body = body.child(line_el.test_support());
            }
            let tail = content_total - lines.get(end).map_or(content_total, |line| line.top);
            if tail > px(0.0) {
                body = body.child(div().h(tail).w_full());
            }
            // A same-body link may temporarily lose its geometry to reflow or stacking.
            let mut header_only_anchor = None;
            if parked.as_ref().is_some_and(|(position, _)| {
                (focused_layout_pending && body_height > px(0.0))
                    || may_park_link(*position, &card_focus, cx)
            }) && let Some((position, handle)) = parked.take()
            {
                parked_link = Some(position);
                next_links.insert(position, handle.clone());
                let anchor = parked_link_anchor(handle);
                if body_height <= px(0.0) {
                    header_only_anchor = Some(anchor);
                } else {
                    body = body.child(anchor);
                }
            }
            let mut preview_contents = div().flex().flex_col().w_full().child(body);
            if let Some(cue) = cue.filter(|_| cue_height > px(0.0)) {
                preview_contents = preview_contents.child(
                    div()
                        .id("note-margin-cue")
                        .h(cue_height)
                        .overflow_hidden()
                        .flex_none()
                        .w_full()
                        .text_size(px(look.pt(text::SMALL)))
                        .text_color(rgba(palette.ink))
                        .when(lines.is_empty(), |label| label.italic())
                        .role(gpui_kit::Role::Label)
                        .aria_value(cue)
                        .child(cue)
                        .test_support(),
                );
            }
            let body = if body_height <= px(0.0) {
                card_focus.body = None;
                // There is no body control, but provisional clipping can leave a
                // parked link. Mount its anchor in the surviving zero-height slot.
                div()
                    .h(px(0.0))
                    .children(header_only_anchor)
                    .into_any_element()
            } else {
                // egui's name for the card's text, collapsed or expanded.
                let summary = format!("Note: {}", parsed.summary.as_deref().unwrap_or(""));
                let ring = card_focus_ring(palette, &look);
                let body_focus = card_focus
                    .body
                    .get_or_insert_with(|| cx.focus_handle().tab_stop(true));
                let preview_id = SharedString::from(format!("note-margin-preview-{card_id}"));
                let tip = if expanded {
                    "Click to edit this Note"
                } else {
                    "Click to show the whole Note"
                };
                let mut preview = Button::new(preview_id)
                    .accessibility_label(summary)
                    .track_focus(body_focus)
                    .w_full()
                    .rounded(px(radius::XS))
                    .focus_visible(move |s| s.shadow(vec![ring.clone()]));
                if let Some(ctx) = &context {
                    let (tab, shell) = (ctx.tab, ctx.shell.clone());
                    preview = preview.tooltip(move |_, cx| {
                        let shell = shell.clone();
                        cx.new(|_| BodyTip {
                            text: tip.into(),
                            tab,
                            shell,
                        })
                        .into()
                    });
                }
                let preview = if let Some(ctx) = context.as_ref().filter(|_| expanded) {
                    let (tab, shell) = (ctx.tab, ctx.shell.clone());
                    let move_shell = shell.clone();
                    let move_id = card_id.clone();
                    let body_text = text.body.source.clone();
                    let (press_pane, click_pane) = (pane.clone(), pane.clone());
                    preview
                        .cursor_text()
                        // The same Note edited elsewhere moves here with its text on the
                        // press, before the editor it leaves hears the press leave it; a
                        // press on a link is the link's (egui: `!link_hit`) and moves nothing.
                        .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                            let link = (link_rects.iter())
                                .find(|(r, _)| r.contains(&event.position))
                                .map(|(_, target)| {
                                    (move_id.clone(), event.position, target.clone())
                                });
                            let on_link = link.is_some();
                            press_pane.update(cx, |p, _| p.margin_link_press = link);
                            if on_link {
                                return;
                            }
                            if let Some(shell) = move_shell.upgrade() {
                                shell.update(cx, |s, cx| {
                                    s.move_card_edit(&move_id, EditPlace::Margin(tab), cx);
                                });
                            }
                        })
                        .on_click(move |e, _, cx| {
                            // A click begun on a link is the link's, never an edit: followed
                            // here when its button was gone by the release (the text laid out
                            // again after the press saved it from another editor), or by the
                            // pane when the card was gone too (`ReadingPane::render`).
                            let press = click_pane.update(cx, |p, _| p.margin_link_click.take());
                            match crate::notes::card_click(press, &card_id, e) {
                                CardClick::Text => {}
                                CardClick::Link(target) => {
                                    crate::notes::NotesView::follow_note_link(
                                        &shell,
                                        &target,
                                        &e.modifiers(),
                                        cx,
                                    );
                                    return;
                                }
                                CardClick::Dragged => return,
                            }
                            if let Some(shell) = shell.upgrade() {
                                shell.update(cx, |s, cx| {
                                    s.start_card_edit(
                                        &card_id,
                                        &body_text,
                                        EditPlace::Margin(tab),
                                        cx,
                                    );
                                });
                            }
                        })
                        .child(preview_contents)
                        .into_any_element()
                } else if expanded {
                    preview.child(preview_contents).into_any_element()
                } else {
                    let expand_pane = pane.clone();
                    preview
                        .aria_expanded(false)
                        .on_click(move |_, _, cx| {
                            expand_pane.update(cx, |p, cx| {
                                if p.margin_note_scroll(&card_id).is_none() {
                                    p.toggle_margin_note(&card_id);
                                    cx.notify();
                                }
                            });
                        })
                        .child(preview_contents)
                        .into_any_element()
                };
                let key_pane = pane.clone();
                div()
                    .id("note-margin-preview-keys")
                    .when_some(scroll.clone(), |el, scroll| {
                        el.on_key_down(move |event, window, cx| {
                            let key = &event.keystroke;
                            if key.modifiers.control || key.modifiers.alt || key.modifiers.platform
                            {
                                return;
                            }
                            if let Some(intent) = &pending_end {
                                match key.key.as_str() {
                                    "end" if measuring => {
                                        intent.set(true);
                                        cx.stop_propagation();
                                        return;
                                    }
                                    "up" | "pageup" | "home" => intent.set(false),
                                    _ => {}
                                }
                            }
                            let old = scroll.offset();
                            let page = (scroll.bounds().size.height - row).max(row);
                            let max = scroll.max_offset().y;
                            let arrow = row * key_pane.read(cx).scroll_speed();
                            let next = match key.key.as_str() {
                                "up" => old.y + arrow,
                                "down" => old.y - arrow,
                                "pageup" => old.y + page,
                                "pagedown" => old.y - page,
                                "home" => px(0.0),
                                "end" => -max,
                                _ => return,
                            };
                            let y = next.clamp(-max, px(0.0));
                            scroll.set_offset(point(old.x, y));
                            if tracks_scroll
                                && y != old.y
                                && let Some(scrolled) = &scrolled
                            {
                                scrolled.set(true);
                            }
                            cx.stop_propagation();
                            window.refresh();
                        })
                    })
                    .child(preview)
                    .into_any_element()
            };
            card_focus.links = next_links;
            card_focus.parked_link = parked_link;
            let handoff = focused
                .filter(|old| !card_focus.handles().any(|handle| handle == old))
                .map(|old| {
                    let next = card_focus
                        .body
                        .as_ref()
                        .or(card_focus.toggle.as_ref())
                        .unwrap_or(&bible_focus)
                        .clone();
                    // Keep the old handle in this frame's dispatch tree until the
                    // guarded deferred transfer. It is not retained as card focus.
                    return_focus(old.clone(), next, window, cx);
                    parked_link_anchor(old)
                });
            let el = div()
                .id(SharedString::from(format!(
                    "note-margin-card-{}",
                    pos.marker.id
                )))
                .size_full()
                .child(card.child(div().flex_none().pt(body_top - desired_top).child(body)))
                .children(handoff)
                .into_any_element();
            let (element, decoration) = place_card(el, &pos, column, rtl, lift, window, cx);
            // A tracked scroll handle can clamp during prepaint, without input.
            // Compare against that final state on the next scroll frame.
            card_focus.link_view = (!*pending).then(|| {
                (
                    expanded,
                    scroll.as_ref().map_or(px(0.0), |scroll| scroll.offset().y),
                )
            });
            new_cards.insert(pos.marker.id.clone(), card_focus);
            Some(PaintedCard {
                hovered_link_visible,
                element,
                decoration: Some(decoration),
                editor: None,
            })
        })
        .collect();
    if let Some((id, focused)) = old_cards.iter().find_map(|(id, card)| {
        card.handles()
            .find(|focus| focus.is_focused(window))
            .map(|focus| (id, focus.clone()))
    }) {
        let prior = &old_cards[id];
        let still_requested = markers
            .iter()
            .any(|marker| marker.id == *id && marker.bounds.top() < column.bottom());
        let same_body = cards
            .get(id)
            .is_some_and(|card| Some(card.body.id) == prior.link_body);
        // Stacking removes only trailing cards. Keep a traversal origin after the
        // placed controls while placement settles, or just for the deferred handoff.
        let mut element = parked_link_anchor(focused.clone());
        element.prepaint_as_root(
            column.origin,
            size(
                AvailableSpace::Definite(px(0.0)),
                AvailableSpace::Definite(px(0.0)),
            ),
            window,
            cx,
        );
        painted.push(PaintedCard {
            hovered_link_visible: false,
            element,
            decoration: None,
            editor: None,
        });
        if placement_pending && still_requested && prior.body.as_ref() == Some(&focused) {
            // The card's text has the keyboard while its new text is read (an edit just
            // ended, Esc or Ctrl+Enter leaving the keys on it): it keeps them.
            new_cards.insert(
                id.clone(),
                CardFocus {
                    body: Some(focused),
                    link_body: prior.link_body,
                    ..Default::default()
                },
            );
        } else if placement_pending
            && still_requested
            && same_body
            && let Some((&key, _)) = prior.links.iter().find(|(_, h)| **h == focused)
            && !scrolled_out(id, prior, key, None, cx)
        {
            new_cards.insert(
                id.clone(),
                CardFocus {
                    link_body: prior.link_body,
                    links: HashMap::from([(key, focused)]),
                    parked_link: Some(key),
                    ..Default::default()
                },
            );
        } else {
            return_focus(focused, bible_focus, window, cx);
        }
    }
    let state = pane.read(cx);
    *state.margin_card_focus.borrow_mut() = new_cards;
    *state.margin_placement.borrow_mut() = Some(input);
    // Preview and visible rows have asked for layouts. Spend leftover capacity
    // on expanded geometry only for cards whose body made it into the column.
    let mut cache = state.margin_layouts.borrow_mut();
    for &(id, body) in &measure_expansions {
        let Some(parsed) = cache.parsed(body) else {
            continue;
        };
        let Some(expanded) = state.expanded_margin_note(id) else {
            continue;
        };
        expanded.measure(body, width, settings.key(), &parsed.lines, row, |line| {
            cache
                .get(
                    id,
                    LayoutOwner::Expanded(body),
                    &parsed,
                    CardLayout::Line(line),
                    width,
                    &settings,
                )
                .map(|laid| px(laid.height))
        });
    }
    // Even a batch with only blank rows can advance, or settle, without a worker reply.
    let advancing = !measure_expansions.is_empty();
    state
        .margin_measurement_pending
        .set(waiting_for_parse || advancing);
    if cache.has_pending() || waiting_for_parse || advancing {
        window.request_animation_frame();
    }
    painted
}

/// The card being edited, at its place: its header (no chevron, as egui's), and under it the
/// Note editor's body laid out by [`edited_card`], clipped to the margin, scrolled to keep the
/// caret in view.
#[allow(clippy::too_many_arguments)]
fn edited_card_element(
    edited: EditedCard,
    pos: &CardPosition,
    notebook: &str,
    (card_fill, card_border): (obs_engine::Rgb, obs_engine::Rgb),
    (column, clip): (Bounds<Pixels>, Bounds<Pixels>),
    rtl: bool,
    look: &crate::theme::Look,
    palette: TonePalette,
    window: &mut Window,
    cx: &mut App,
) -> PaintedCard {
    let row = px(look.pt(text::SMALL * 1.4));
    let pad = px(look.pt(space::S));
    let border = px(stroke::HAIR);
    let gap = px(look.pt(space::XS));
    let (_, visible_heading) = clipped_body(pos.bounds.top() + border + pad, row, clip);
    let header = if visible_heading > px(0.0) {
        card_header(notebook, None, row, look, palette)
    } else {
        div().h(row).flex_none()
    };
    let card = crate::components::card(look)
        .bg(rgba(card_fill))
        .border_color(rgba(card_border))
        .size_full()
        .overflow_hidden()
        .px(pad)
        .py(pad)
        .gap(gap)
        .child(header);
    let el = div()
        .id(SharedString::from(format!(
            "note-margin-card-{}",
            edited.id
        )))
        .size_full()
        .child(card)
        .into_any_element();
    let (element, decoration) = place_card(el, pos, column, rtl, px(look.pt(LIFT)), window, cx);
    let EditedCard {
        mut body,
        height,
        editor,
        scroll,
        caret,
        ..
    } = edited;
    let origin = point(
        pos.bounds.left() + border + pad,
        pos.bounds.top() + border + pad + row + gap,
    );
    let shown = Bounds::new(origin, size(pos.bounds.size.width, height));
    let mask = shown.intersect(&clip);
    window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
        body.prepaint_at(origin, window, cx);
    });
    // The caret moved or the text changed with the keyboard in the field: the body scrolls
    // to keep the caret in view, as egui's text field asks its scroll area.
    if editor.read(cx).field_has_keyboard(window, cx) {
        let state = editor.read(cx).state().clone();
        let state = state.read(cx);
        let cursor = state.cursor();
        let now = Some((cursor, state.value().len()));
        // Not laid out yet (the field's first frame): looked at again next frame.
        if caret.get() != now
            && let Some(at) = state.range_to_bounds(&(cursor..cursor))
        {
            caret.set(now);
            let old = scroll.offset();
            // Within the part of the body in the pane.
            let view = if mask.size.height > px(0.0) {
                mask
            } else {
                shown
            };
            let below = (at.bottom() - view.bottom()).max(px(0.0));
            let above = (view.top() - at.top()).max(px(0.0));
            let y = (old.y - below + above).clamp(-scroll.max_offset().y, px(0.0));
            if y != old.y {
                scroll.set_offset(point(old.x, y));
                window.request_animation_frame();
            }
        }
    } else {
        caret.set(None);
    }
    PaintedCard {
        hovered_link_visible: false,
        element,
        decoration: Some(decoration),
        editor: Some((body, mask)),
    }
}

/// Card `el` laid out at its place, under its hitbox, with its leader line from the text's
/// edge on its marker's line across the gutter to the card.
fn place_card(
    mut el: AnyElement,
    pos: &CardPosition,
    column: Bounds<Pixels>,
    rtl: bool,
    lift: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, CardDecoration) {
    let hitbox = window.with_content_mask(Some(ContentMask { bounds: column }), |window| {
        let hitbox = window.insert_hitbox(pos.bounds, HitboxBehavior::Normal);
        el.prepaint_as_root(
            pos.bounds.origin,
            size(
                AvailableSpace::Definite(pos.bounds.size.width),
                AvailableSpace::Definite(pos.bounds.size.height),
            ),
            window,
            cx,
        );
        hitbox
    });
    // On the text side of the gutter, independent of how far a line's marker is inset.
    let gutter = px(obs_reading::note_margin::GUTTER);
    let step = px(space::XS);
    let edge = if rtl {
        pos.bounds.right()
    } else {
        pos.bounds.left()
    };
    let x = if rtl {
        edge + gutter - step
    } else {
        edge - gutter + step
    };
    let y = pos.marker.bounds.center().y;
    let first_row = pos.bounds.top() + lift + pos.marker.bounds.size.height / 2.0;
    let last_row = (pos.bounds.bottom() - lift).max(first_row);
    let end = y.max(first_row).min(last_row);
    let decoration = CardDecoration {
        id: pos.marker.id.clone(),
        hitbox,
        marker: pos.marker.bounds,
        leader: [point(x, y), point((x + edge) / 2.0, y), point(edge, end)],
    };
    (el, decoration)
}

fn clamp_card_scroll(offset: Pixels, height: Pixels, extent: Pixels) -> Pixels {
    offset.clamp((height - extent).min(px(0.0)), px(0.0))
}

fn clipped_link_fragment(y0: f32, y1: f32, lo: Pixels, hi: Pixels) -> Option<(Pixels, Pixels)> {
    let start = px(y0).max(lo);
    let end = px(y1).min(hi);
    (end > start).then_some((start, end))
}

// A parked handle is a traversal origin, not a Tab destination or an accessibility link.
fn parked_link_anchor(handle: FocusHandle) -> AnyElement {
    div()
        .absolute()
        .size(px(0.0))
        .track_focus(&handle.tab_stop(false))
        .into_any_element()
}

/// Leave a complete first text row before reserving space for a separate cue.
/// Empty Notes have no text to preserve.
fn visible_cue_height(body: Pixels, cue: Pixels, first_row: Option<Pixels>) -> Pixels {
    match first_row {
        None => cue.min(body),
        Some(first) if body >= first + cue => cue,
        Some(_) => px(0.0),
    }
}

fn visible_card_lines(
    lines: &[MeasuredLine],
    origin: Pixels,
    top: Pixels,
    bottom: Pixels,
) -> Range<usize> {
    if bottom <= top {
        return 0..0;
    }
    let first = lines.partition_point(|line| origin + line.top + line.height <= top);
    let end = first + lines[first..].partition_point(|line| origin + line.top < bottom);
    first..end
}

/// Use the clipped height for layout and scrolling, not just for paint.
fn clipped_body(top: Pixels, height: Pixels, clip: Bounds<Pixels>) -> (Pixels, Pixels) {
    let visible_top = top.max(clip.top());
    let visible_bottom = (top + height).min(clip.bottom());
    (visible_top, (visible_bottom - visible_top).max(px(0.0)))
}

/// Keep labels useful without reading an entire, potentially very long, source line.
fn short_label(text: &str) -> std::borrow::Cow<'_, str> {
    const LIMIT: usize = 120;
    match text.char_indices().nth(LIMIT) {
        Some((end, _)) => format!("{}…", &text[..end]).into(),
        None => text.into(),
    }
}

/// A Note card's position and the marker it follows, in reading order.
#[derive(Debug, PartialEq)]
pub struct CardPosition<'a> {
    pub marker: &'a NoteMarker,
    pub bounds: Bounds<Pixels>,
}

/// Keep one card per Note. Within each line, verse-number markers come first in their
/// original order, then markers in the direction the line is read. The shared stack and
/// fit rules keep cards from overlapping and bring them back into the pane where possible.
pub fn card_positions<'a>(
    markers: &'a [NoteMarker],
    column: Bounds<Pixels>,
    rtl: bool,
    lift: Pixels,
    mut height: impl FnMut(&NoteMarker) -> Option<Pixels>,
) -> Vec<CardPosition<'a>> {
    let line = |m: &NoteMarker| (f32::from(m.bounds.top()) * 2.0).round() as i64;
    let along = |m: &NoteMarker| {
        if m.at_verse_number {
            f32::NEG_INFINITY
        } else if rtl {
            -f32::from(m.bounds.left())
        } else {
            f32::from(m.bounds.left())
        }
    };
    let mut ordered: Vec<_> = markers
        .iter()
        .filter(|m| m.bounds.top() < column.bottom())
        .collect();
    ordered.sort_by(|a, b| line(a).cmp(&line(b)).then(along(a).total_cmp(&along(b))));
    let mut seen = HashSet::new();
    let (cards, heights): (Vec<_>, Vec<f32>) = ordered
        .into_iter()
        .filter(|m| seen.insert(m.id.as_str()))
        .filter_map(|m| Some((m, f32::from(height(m)?))))
        .unzip();
    let wanted: Vec<_> = cards
        .iter()
        .map(|m| f32::from(m.bounds.top() - lift))
        .collect();
    let tops = fit(
        &stack(&wanted, &heights),
        &heights,
        f32::from(column.top()),
        f32::from(column.bottom()),
    );
    cards
        .into_iter()
        .zip(tops)
        .zip(heights)
        .filter(|((_, top), _)| px(*top) < column.bottom())
        .map(|((marker, top), height)| CardPosition {
            marker,
            bounds: Bounds::new(
                point(column.left(), px(top)),
                size(column.size.width, px(height)),
            ),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replaced_or_reexpanded_contributor_cannot_supply_a_stale_height() {
        let original = PlacementContributor {
            body: Some(1),
            expanded: false,
            settled: true,
            height: Some(px(70.0)),
        };
        let unparsed_replacement = PlacementContributor {
            body: Some(2),
            height: None,
            settled: false,
            ..original
        };
        assert!(!original.compatible_with(unparsed_replacement));
        assert!(!original.compatible_with(PlacementContributor {
            expanded: true,
            height: Some(px(90.0)),
            ..original
        }));
        let replacement = PlacementContributor {
            body: Some(2),
            ..original
        };
        assert!(original.compatible_with(replacement));
        assert!(!original.compatible_with(PlacementContributor {
            settled: false,
            ..replacement
        }));
        assert!(
            !PlacementContributor {
                settled: false,
                ..original
            }
            .compatible_with(replacement)
        );
        let unmeasured_original = PlacementContributor {
            height: None,
            settled: false,
            ..original
        };
        assert!(unmeasured_original.compatible_with(original));
        assert!(unmeasured_original.compatible_with(unparsed_replacement));
    }

    #[test]
    fn a_preview_cue_never_takes_the_only_text_row() {
        let cue = px(17.0);
        let first = Some(px(24.0));
        assert_eq!(visible_cue_height(px(24.0), cue, first), px(0.0));
        assert_eq!(visible_cue_height(px(40.0), cue, first), px(0.0));
        assert_eq!(visible_cue_height(px(41.0), cue, first), cue);
        assert_eq!(visible_cue_height(px(12.0), cue, None), px(12.0));
    }

    #[test]
    fn expanded_notes_share_one_pane_layout_budget() {
        // Finished but undrained replies still count against the pane's budget.
        let mut pane = CardLayouts::default();
        for body in 1..=3 {
            for line in 0..128 {
                pane.submit(LayoutOwner::Expanded(body), "expanded", line, || {
                    let paragraph = obs_layout::formatted_snippet_paragraph(
                        "Note row",
                        ColorRole::Ink,
                        &[],
                        1.0,
                        &obs_layout::TextSettings::default(),
                    );
                    obs_reading::lay_out(&paragraph, 240.0)
                });
            }
        }
        let outstanding: usize = pane
            .pending
            .values()
            .map(|scope| scope.client.pending())
            .sum();
        assert!(
            outstanding <= 128,
            "expanded Notes must share one pane layout budget, got {outstanding} outstanding"
        );
    }

    // This diagnostic monopolizes the shared worker pool. Run it by exact name.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires an isolated layout worker pool"]
    fn retiring_note_requests_skips_only_obsolete_worker_closures() {
        use std::sync::mpsc::{Sender, channel};
        use std::time::Duration;

        struct Probe {
            report: Sender<(&'static str, bool)>,
            label: &'static str,
            started: bool,
        }
        impl Drop for Probe {
            fn drop(&mut self) {
                let _ = self.report.send((self.label, self.started));
            }
        }
        impl Probe {
            fn start(mut self) -> LaidBlock {
                self.started = true;
                layout()
            }
        }
        fn layout() -> LaidBlock {
            obs_reading::lay_out(
                &obs_layout::formatted_snippet_paragraph(
                    "Note layout diagnostic",
                    ColorRole::Ink,
                    &[],
                    1.0,
                    &obs_layout::TextSettings::default(),
                ),
                240.0,
            )
        }

        let workers = std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .saturating_sub(1)
            .clamp(1, 4);
        let (ready_tx, ready_rx) = channel();
        let mut release = Vec::new();
        let mut blockers = obs_reading::LayoutClient::default();
        for i in 0..workers {
            let (tx, rx) = channel::<()>();
            release.push(tx);
            let ready = ready_tx.clone();
            blockers.submit_with(i as u64, move || {
                let _ = ready.send(());
                let _ = rx.recv_timeout(Duration::from_secs(10));
                layout()
            });
        }
        for _ in 0..workers {
            assert_eq!(ready_rx.recv_timeout(Duration::from_secs(2)), Ok(()));
        }

        let first = CardText::reusing("Journal".into(), "First", None);
        let second = CardText::reusing("Journal".into(), "Second", None);
        let third = CardText::reusing("Journal".into(), "Third", None);
        let replaced = CardText::reusing("Journal".into(), "Replacement", Some(&third));
        let mut cache = CardLayouts::default();
        let (tx, rx) = channel();
        for (index, (owner, note, label)) in [
            (LayoutOwner::Expanded(first.body.id), "a", "collapsed"),
            (LayoutOwner::Preview(first.body.id), "a", "preview"),
            (LayoutOwner::Expanded(second.body.id), "b", "neighbor"),
            (LayoutOwner::Expanded(third.body.id), "c", "old body"),
        ]
        .into_iter()
        .enumerate()
        {
            let probe = Probe {
                report: tx.clone(),
                label,
                started: false,
            };
            cache.submit(owner, note, index as u64, move || probe.start());
        }
        cache.collapse(&first);
        cache.retain_requests(&BTreeMap::from([
            ("a".into(), first),
            ("b".into(), second),
            ("c".into(), replaced),
        ]));
        drop(release);
        let mut got = BTreeMap::new();
        for _ in 0..4 {
            let (label, started) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
            got.insert(label, started);
        }
        assert_eq!(
            got,
            BTreeMap::from([
                ("collapsed", false),
                ("preview", true),
                ("neighbor", true),
                ("old body", false),
            ])
        );
    }

    #[gpui_kit::test]
    fn leaving_the_note_margin_viewport_retires_only_unrequested_layouts(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let outside = CardText::reusing("Journal".into(), "Old row", None);
        let inside = CardText::reusing("Journal".into(), "Visible row", None);
        let outside_owner = LayoutOwner::Expanded(outside.body.id);
        let inside_owner = LayoutOwner::Expanded(inside.body.id);
        let mut cache = CardLayouts::default();
        let settings = obs_layout::TextSettings::default();
        cache.begin(240.0, &settings);
        cx.update(|cx| {
            let _ = cache.prepare(&outside.body, cx);
            let _ = cache.prepare(&inside.body, cx);
        });
        cache.finish_prepare();
        cache.begin(240.0, &settings);
        // Model requests still owned by the pane when the next frame visits only
        // the second marker. No replies drain between submission and retirement.
        for (owner, id) in [(outside_owner, "outside"), (inside_owner, "inside")] {
            cache.submit(owner, id, 0, move || {
                obs_reading::lay_out(
                    &obs_layout::formatted_snippet_paragraph(
                        id,
                        ColorRole::Ink,
                        &[],
                        1.0,
                        &settings,
                    ),
                    240.0,
                )
            });
        }
        cx.update(|cx| {
            let _ = cache.prepare(&inside.body, cx);
        });
        cache.finish_prepare();
        assert!(
            cache.pending.contains_key(&inside_owner),
            "visible work stays owned"
        );
        assert!(
            !cache.pending.contains_key(&outside_owner),
            "leaving the viewport must retire the unrequested Note layout owner"
        );
        assert_eq!(cache.outstanding, 1, "retiring a scope returns its budget");
    }

    #[gpui_kit::test]
    fn suspending_margin_releases_parsed_notes_while_their_source_survives(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let note = CardText::reusing("Journal".into(), "See Gen 1:1.", None);
        let mut first = CardLayouts::default();
        let mut second = CardLayouts::default();
        let settings = obs_layout::TextSettings::default();
        first.begin(240.0, &settings);
        second.begin(240.0, &settings);
        cx.update(|cx| assert!(first.prepare(&note.body, cx).is_none()));
        cx.run_until_parked();
        let payload = cx.update(|cx| {
            let parsed = first.prepare(&note.body, cx).expect("visible Note parsed");
            assert_eq!(parsed.lines[0].links.len(), 1);
            let renamed = CardText::reusing("Study".into(), "See Gen 1:1.", Some(&note));
            assert_eq!(renamed.notebook, "Study");
            let shared = second
                .prepare(&renamed.body, cx)
                .expect("neighbor shares parsed Note");
            assert!(Arc::ptr_eq(&parsed, &shared));
            Arc::downgrade(&parsed)
        });
        first.suspend();
        assert!(
            payload.upgrade().is_some(),
            "second pane still shows the Note"
        );
        second.begin(280.0, &settings);
        cx.update(|cx| {
            let parsed = second
                .prepare(&note.body, cx)
                .expect("resize reuses parsed text");
            assert!(Weak::ptr_eq(&payload, &Arc::downgrade(&parsed)));
        });
        second.finish_prepare();
        second.begin(280.0, &settings);
        second.finish_prepare();
        assert!(
            payload.upgrade().is_none(),
            "scrolled-away Note releases parsed payload"
        );
        cx.update(|cx| assert!(second.prepare(&note.body, cx).is_none()));
        cx.run_until_parked();
        let reopened =
            cx.update(|cx| Arc::downgrade(&second.prepare(&note.body, cx).expect("visible again")));
        second.suspend();
        assert!(
            reopened.upgrade().is_none(),
            "retaining the source must not pin parsed payload"
        );
        assert_eq!(note.body.source, "See Gen 1:1.");
    }

    #[test]
    fn note_text_and_links_stay_legible_on_the_card_in_every_page_tone() {
        for palette in [
            TonePalette::PAPER,
            TonePalette::SEPIA,
            TonePalette::DARK,
            TonePalette::PAPER_HIGH_CONTRAST,
            TonePalette::SEPIA_HIGH_CONTRAST,
            TonePalette::DARK_HIGH_CONTRAST,
        ] {
            let (fill, _) = card_colors(palette);
            let minimum = if palette.high_contrast { 7.0 } else { 4.5 };
            for ink in [palette.ink, palette.link] {
                let contrast = obs_reading::contrast(ink, fill);
                assert!(
                    contrast >= minimum,
                    "{:?} card: {contrast:.2} < {minimum}",
                    palette.tone
                );
            }
        }
    }

    #[test]
    fn settled_preview_reuses_rows_until_body_width_or_settings_change() {
        let note = CardText::reusing("Notebook".into(), "", None);
        let renamed = CardText::reusing("Journal".into(), "", Some(&note));
        let other = CardText::reusing("Journal".into(), "", None);
        let mut cache = CardLayouts::default();
        let normal = obs_layout::TextSettings::default();
        let larger = obs_layout::TextSettings {
            size: normal.size + 2.0,
            ..normal
        };
        let mut rows = |card: &CardText, width, settings: &obs_layout::TextSettings| {
            cache
                .collapsed(
                    "note",
                    card,
                    &Arc::new(card.body.parse()),
                    width,
                    px(16.0),
                    settings,
                )
                .measured
                .0
        };
        let settled = rows(&note, 200.0, &normal);
        assert!(Rc::ptr_eq(&settled, &rows(&renamed, 200.0, &normal)));
        assert!(!Rc::ptr_eq(&settled, &rows(&other, 200.0, &normal)));
        assert!(!Rc::ptr_eq(&settled, &rows(&note, 220.0, &normal)));
        assert!(!Rc::ptr_eq(&settled, &rows(&note, 200.0, &larger)));
    }

    #[test]
    fn collapsed_preview_keeps_one_gap_across_a_long_blank_run() {
        let body = format!("Opening\n{}Closing\nMore", "\n".repeat(20_000));
        let card = CardText::reusing("Journal".into(), &body, None);
        let parsed = card.body.parse();
        let ((rows, height), truncated) = collapsed_measurement(&parsed, px(16.0), |_| None);
        let shown: Vec<_> = rows
            .iter()
            .map(|row| parsed.lines[row.source].text.as_str())
            .collect();
        assert_eq!(shown, ["Opening", "", "Closing"]);
        assert_eq!(height, px(48.0));
        assert!(truncated);
    }

    #[test]
    fn expanded_measurement_keeps_completed_rows_and_retries_only_one_batch() {
        let text = CardText::reusing("Journal".into(), "Long Note", None);
        let source: Vec<_> = (0..20_000)
            .map(|i| CardLine {
                text: if i < 128 {
                    String::new()
                } else {
                    i.to_string()
                },
                styles: Vec::new(),
                links: Vec::new(),
            })
            .collect();
        let mut measurement = ExpandedMeasurement {
            body: text.body.id,
            width: 240.0,
            settings: 0,
            rows: Vec::new(),
            total: px(0.0),
            batch: Vec::new(),
            settled: None,
        };
        assert!(
            measurement
                .advance(&source, px(16.0), |_| panic!(
                    "blank rows do not need layout"
                ))
                .is_none()
        );
        assert_eq!(measurement.rows.len(), 128);
        for retry in 0..3 {
            let mut requests = Vec::new();
            let ready = measurement.advance(&source, px(16.0), |line| {
                requests.push(source[line].text.as_str().parse::<usize>().unwrap());
                (line == 128).then_some(px(24.0))
            });
            assert!(ready.is_none());
            let first_pending = if retry == 0 { 128 } else { 129 };
            assert_eq!(requests, (first_pending..256).collect::<Vec<_>>());
            assert_eq!(
                measurement.rows.len(),
                128,
                "pending layouts must not rebuild committed rows"
            );
        }
    }

    #[test]
    fn an_empty_body_clip_does_not_select_a_scrolled_row() {
        let rows = [MeasuredLine {
            source: 0,
            laid: None,
            top: px(0.0),
            height: px(40.0),
            inline_text_end: None,
        }];
        let top = px(100.0);
        let scrolled_origin = top - px(12.0);
        assert_eq!(
            visible_card_lines(&rows, scrolled_origin, top, top + px(4.0)),
            0..1
        );
        assert!(
            visible_card_lines(&rows, scrolled_origin, top, top).is_empty(),
            "a fully clipped body must not look up a row even with a saved scroll offset"
        );
    }

    #[test]
    fn use_only_visible_body_height_for_scroll() {
        let clip = Bounds::new(point(px(0.0), px(15.0)), size(px(180.0), px(100.0)));
        assert_eq!(clipped_body(px(85.0), px(50.0), clip), (px(85.0), px(30.0)));
        assert_eq!(clipped_body(px(0.0), px(40.0), clip), (px(15.0), px(25.0)));
        assert_eq!(
            clipped_body(px(117.0), px(50.0), clip),
            (px(117.0), px(0.0))
        );
    }

    #[test]
    fn margin_cards_follow_reading_order_and_stay_apart() {
        let marker = |id: &str, x, y, at_verse_number| NoteMarker {
            id: id.into(),
            bounds: Bounds::new(point(px(x), px(y)), size(px(5.0), px(5.0))),
            at_verse_number,
        };
        let markers = [
            marker("right", 80.0, 85.0, false),
            marker("left", 20.0, 85.0, false),
            marker("verse", 10.0, 85.0, true),
            marker("right", 70.0, 89.0, false),
            marker("offscreen", 20.0, 100.0, false),
        ];
        let column = Bounds::new(point(px(100.0), px(0.0)), size(px(180.0), px(100.0)));
        for (rtl, order) in [
            (false, ["verse", "left", "right"]),
            (true, ["verse", "right", "left"]),
        ] {
            let cards = card_positions(&markers, column, rtl, px(0.0), |_| Some(px(20.0)));
            assert_eq!(
                cards
                    .iter()
                    .map(|c| c.marker.id.as_str())
                    .collect::<Vec<_>>(),
                order
            );
            for pair in cards.windows(2) {
                assert!(
                    pair[0].bounds.bottom() + px(obs_reading::note_margin::CARD_GAP)
                        <= pair[1].bounds.top()
                );
            }
            assert_eq!(cards[2].bounds.bottom(), column.bottom());
        }
    }
}
