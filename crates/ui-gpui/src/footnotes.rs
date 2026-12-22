//! Footnote popovers (#208) on GPUI: the egui Shell's `footnotes.rs`. Resting the pointer on
//! a Footnote marker for Word Info's dwell (or reaching it with Tab) shows the Footnote beside
//! it; clicking the marker (or Enter, or Space) pins it until Esc, its ×, a click elsewhere or
//! another click on the marker. The note is Resource text, laid out by our pipeline on the
//! layout workers and painted with `paint_glyph` ([`crate::reading::SnippetElement`]); each
//! Bible reference in it is a link whose hover (or keyboard focus) previews the Passage and
//! whose click goes there.
//!
//! The reading pane finds the markers in view and gives each one its keyboard focus
//! (`ReadingPane::footnote_markers`); the Shell turns what the pointer, the keyboard and the
//! text did into events for each Tab's popover ([`next`], the same state machine as the egui
//! app's) and draws the one shown.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::base::TestSupportExt;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, Context, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Pixels,
    Role, ScrollHandle, SharedString, Task, Window, anchored, canvas, div, point, px,
};
use obs_engine::{TabId, TabKind, WindowId};
use obs_layout::{LaidBlock, UnitPos};
use obs_model::{Direction, NoteKind, ResourceType, Span, SpanKind, TextUnit, UnitId};
use obs_reading::ReadingDoc;
use obs_scripture::{
    Book, Passage, PassageList, RefStyle, Standard, Verse, Versification, format_passage,
};

use crate::Shell;
use crate::components::WithTip;
use crate::references::{ReferencePreview, standard_targets};
use crate::theme::Look;
use crate::tokens::{self, alpha, mark, size, space, stroke, text};
use crate::workspace::ResourcePane;

/// A reference's Standard Passage lists, one per Passage written.
pub type Targets = Vec<PassageList>;

/// What the popover's × is called, to a screen reader and in its tooltip.
pub const CLOSE: &str = "Close footnote";
/// The line under a popover shown on hover.
pub const KEEP_OPEN: &str = "Click the marker to keep this open";

/// A Footnote marker the pointer or the keyboard is on (#208): which Resource and note, where
/// its marker is in the unit, its label as drawn and its box in the window (the egui pane's
/// `FootnoteHit`; its keyboard focus is the pane's, by the same place).
#[derive(Debug, Clone, PartialEq)]
pub struct FootnoteHit {
    /// The Resource whose note it is: two Resources can share unit, anchor and note id.
    pub resource: String,
    pub unit: usize,
    pub anchor: usize,
    pub note: UnitId,
    pub kind: NoteKind,
    pub label: String,
    pub rect: Bounds<Pixels>,
}

impl FootnoteHit {
    /// What the marker is called, to a screen reader and in its popover.
    pub fn name(&self) -> String {
        match self.kind {
            NoteKind::Footnote => format!("Footnote {}", self.label),
            NoteKind::CrossReference => "Cross-reference note".to_string(),
        }
    }
}

/// A Footnote as its popover shows it: the note's text unit, with each Bible reference in it
/// a link to its Standard Passages, and the line naming it ("Footnote a · John 1:5").
#[derive(Debug)]
pub struct FootnoteBody {
    pub unit: TextUnit,
    pub links: Vec<(Range<usize>, Targets)>,
    pub header: String,
    pub direction: Direction,
}

/// Where a Tab's Footnote popover stands.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum FootnotePhase {
    #[default]
    Closed,
    /// The pointer (or keyboard focus) rests on the marker; its popover shows once Word
    /// Info's dwell has passed since `since` (seconds on the executor's clock).
    Dwelling { marker: FootnoteHit, since: f64 },
    /// Shown on hover: it closes once the pointer and focus leave the marker and popover.
    Open { marker: FootnoteHit },
    /// Clicked (or Enter): it stays until Esc, its ×, a click elsewhere or another click on
    /// the marker.
    Pinned { marker: FootnoteHit },
}

impl FootnotePhase {
    pub fn marker(&self) -> Option<&FootnoteHit> {
        match self {
            Self::Closed => None,
            Self::Dwelling { marker, .. } | Self::Open { marker } | Self::Pinned { marker } => {
                Some(marker)
            }
        }
    }

    fn marker_mut(&mut self) -> Option<&mut FootnoteHit> {
        match self {
            Self::Closed => None,
            Self::Dwelling { marker, .. } | Self::Open { marker } | Self::Pinned { marker } => {
                Some(marker)
            }
        }
    }

    /// Whether `hit` is this phase's marker.
    fn on(&self, hit: &FootnoteHit) -> bool {
        self.marker().is_some_and(|m| same_marker(m, hit))
    }

    pub fn shown(&self) -> bool {
        matches!(self, Self::Open { .. } | Self::Pinned { .. })
    }

    pub fn pinned(&self) -> bool {
        matches!(self, Self::Pinned { .. })
    }
}

/// A Tab's Footnote popover: its phase, and the markers it was dismissed from. Every change
/// goes through [`next`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FootnoteState {
    pub phase: FootnotePhase,
    /// Markers whose popover was dismissed (Esc, another click on the marker, a click
    /// elsewhere, its × or a link followed): none shows for them while the pointer or focus
    /// stays on them, so the dwell cannot bring one back, even after another marker's
    /// popover has shown meanwhile. A click (Enter) on one pins it again. At most two in
    /// practice: one under the pointer, one with the keyboard focus.
    pub dismissed: Vec<FootnoteHit>,
}

impl FootnoteState {
    /// The markers it follows: its phase's and the dismissed ones.
    pub fn markers(&self) -> impl Iterator<Item = &FootnoteHit> {
        self.phase.marker().into_iter().chain(&self.dismissed)
    }

    fn markers_mut(&mut self) -> impl Iterator<Item = &mut FootnoteHit> {
        self.phase
            .marker_mut()
            .into_iter()
            .chain(&mut self.dismissed)
    }

    fn dismiss(&mut self, marker: FootnoteHit) {
        if !self.dismissed.iter().any(|m| same_marker(m, &marker)) {
            self.dismissed.push(marker);
        }
    }

    fn forget(&mut self, marker: &FootnoteHit) {
        self.dismissed.retain(|m| !same_marker(m, marker));
    }

    fn is_dismissed(&self, marker: &FootnoteHit) -> bool {
        self.dismissed.iter().any(|m| same_marker(m, marker))
    }
}

/// What a reading pane tells its Footnote popover.
#[derive(Debug, Clone, PartialEq)]
pub enum FootnoteEvent {
    /// The pointer (or keyboard focus) is on a marker, at time `at`; sent every frame it is.
    PointerEnter {
        marker: FootnoteHit,
        at: f64,
    },
    /// The pointer and focus have left the marker (and its popover, when one is shown).
    PointerLeave(FootnoteHit),
    /// Word Info's dwell has passed since the pointer came to rest.
    DwellElapsed,
    /// A click on a marker, or Enter (Space, a screen reader's click) on the focused one.
    Click(FootnoteHit),
    /// A click outside the marker and its popover.
    ClickAway,
    Esc,
    /// The popover's × clicked, or one of its links followed.
    Close,
    /// The marker is no longer in the Tab's text (scrolled away, markers hidden).
    MarkerGone(FootnoteHit),
    TabClosed,
    /// The Tab now shows another Resource.
    ResourceChanged,
}

/// A Tab's Footnote popover after `event` (the egui `footnotes::next`).
pub fn next(mut state: FootnoteState, event: FootnoteEvent) -> FootnoteState {
    use FootnoteEvent as E;
    use FootnotePhase as P;
    let pinned = state.phase.pinned();
    match event {
        E::TabClosed | E::ResourceChanged => return FootnoteState::default(),
        E::MarkerGone(marker) => {
            state.forget(&marker);
            if state.phase.on(&marker) {
                state.phase = P::Closed;
            }
        }
        E::Click(marker) => {
            if pinned && state.phase.on(&marker) {
                state.phase = P::Closed;
                state.dismiss(marker);
            } else {
                state.forget(&marker);
                state.phase = P::Pinned { marker };
            }
        }
        E::PointerEnter { marker, at } => {
            if pinned || state.phase.on(&marker) {
                return state;
            }
            state.phase = if state.is_dismissed(&marker) {
                // Resting on a dismissed marker: another marker's popover gives way to it.
                P::Closed
            } else {
                P::Dwelling { marker, since: at }
            };
        }
        E::PointerLeave(marker) => {
            state.forget(&marker);
            if !pinned && state.phase.on(&marker) {
                state.phase = P::Closed;
            }
        }
        E::DwellElapsed => {
            if let P::Dwelling { marker, .. } = state.phase {
                state.phase = P::Open { marker };
            }
        }
        E::ClickAway | E::Esc | E::Close => {
            let phase = std::mem::take(&mut state.phase);
            if let Some(marker) = phase.marker() {
                state.dismiss(marker.clone());
            }
        }
    }
    state
}

/// A Tab's Footnote popover: its state and what it drew last frame.
#[derive(Default)]
pub struct TabFootnote {
    pub state: FootnoteState,
    /// Pinned from the keyboard: focus moves into it once it is drawn. Kept until a link (or
    /// its ×) has been given focus, which waits for the note's text to be laid out.
    focus_inside: bool,
    /// Where it was drawn last frame, in window points: the pointer may rest on it without
    /// closing it, and only a popover on screen takes Esc ahead of the keyboard shortcuts.
    pub bounds: Option<Bounds<Pixels>>,
    /// The note built for a marker: used only while that marker (of that Resource) is the
    /// phase's, so a hover's note serves its pin and never another Resource's marker.
    body: Option<(FootnoteHit, Arc<FootnoteBody>)>,
    /// Each link's keyboard focus, in its body's `links` order, and the ×'s.
    links: Vec<FocusHandle>,
    close: Option<FocusHandle>,
    /// The note's scroll, and the link last scrolled into view when it took the keyboard
    /// ([`follow_focused_link`]).
    scroll: ScrollHandle,
    shown_link: Rc<Cell<Option<usize>>>,
}

impl TabFootnote {
    /// A popover for `state`, with nothing drawn yet.
    pub fn with_state(state: FootnoteState) -> Self {
        Self {
            state,
            ..Self::default()
        }
    }

    pub fn body(&self) -> Option<&Arc<FootnoteBody>> {
        let (hit, body) = self.body.as_ref()?;
        self.state.phase.on(hit).then_some(body)
    }

    /// Tests: give it the note built for `hit`.
    pub fn set_body(&mut self, hit: FootnoteHit, body: Arc<FootnoteBody>) {
        self.body = Some((hit, body));
    }

    /// The link focus handles, in its body's `links` order.
    pub fn link_focus(&self) -> &[FocusHandle] {
        &self.links
    }
}

/// Every Tab's Footnote popover, and what the popovers share.
#[derive(Default)]
pub struct Footnotes {
    pub tabs: BTreeMap<TabId, TabFootnote>,
    snippets: obs_reading::SnippetCache,
    /// The executor's clock at the first frame: dwell times are seconds from it.
    epoch: Option<Instant>,
    /// Wakes the Shell when a dwell is over, for the dwell it was set for.
    timer: Option<(f64, Task<()>)>,
    /// A link under the pointer: its Tab and index.
    hovered_link: Option<(TabId, usize)>,
    /// The preview of the link hovered or focused, read once per link.
    preview: Option<((TabId, usize), ReferencePreview)>,
    /// New Tabs a link opened, and the Standard Verse each goes to once its Resource is read
    /// (the egui Shell's `references.pending_navigation`).
    pub pending_navigation: BTreeMap<TabId, Verse>,
    /// The Tabs whose panes were drawn last frame: only theirs show a popover.
    drawn: Vec<TabId>,
}

impl Footnotes {
    /// Send `event` to `tab`'s popover. One popover is pinned at a time: pinning one closes
    /// every other Tab's, and while one is pinned a marker in another Tab shows none on
    /// hover (only a click replaces it).
    pub fn send(&mut self, tab: TabId, event: FootnoteEvent) {
        let pinned_elsewhere = self
            .tabs
            .iter()
            .any(|(t, f)| *t != tab && f.state.phase.pinned());
        if pinned_elsewhere && matches!(event, FootnoteEvent::PointerEnter { .. }) {
            return;
        }
        let closed = event == FootnoteEvent::TabClosed;
        let f = self.tabs.entry(tab).or_default();
        f.state = next(std::mem::take(&mut f.state), event);
        let pinned = f.state.phase.pinned();
        if !f.state.phase.shown() {
            f.bounds = None;
            f.focus_inside = false;
        }
        if closed {
            self.tabs.remove(&tab);
        }
        if pinned {
            for (_, f) in self.tabs.iter_mut().filter(|(t, _)| **t != tab) {
                if f.state.phase != FootnotePhase::Closed {
                    // Its dismissed markers stay dismissed.
                    let dismissed = std::mem::take(&mut f.state.dismissed);
                    *f = TabFootnote::default();
                    f.state.dismissed = dismissed;
                }
            }
        }
    }

    /// A Tab closed: its popover goes with it (pinned, it would otherwise keep every other
    /// marker from showing one).
    pub fn tab_closed(&mut self, tab: TabId) {
        self.send(tab, FootnoteEvent::TabClosed);
    }

    /// Only these Tabs are left (a Tab closed, a Layout loaded, the Workspace rebuilt): the
    /// popovers of `live`, the Tabs with a pane, and the links followed into `open`, the
    /// Workspace's Tabs (the egui `References::retain_tabs`), as a Tab a link just opened has
    /// no pane until the next frame.
    pub fn retain_tabs(&mut self, live: &[TabId], open: &[TabId]) {
        self.tabs.retain(|t, _| live.contains(t));
        self.pending_navigation.retain(|t, _| open.contains(t));
    }

    /// The Workspace was rebuilt (a Layout restored): every popover goes, and so do the links
    /// followed into Tabs whose ids the restored ones may reuse (the egui Shell's `rebuild`).
    pub fn workspace_rebuilt(&mut self) {
        self.tabs.clear();
        self.pending_navigation.clear();
    }

    /// The popover drawn (open on hover or pinned), with its Tab.
    pub fn shown(&self) -> Option<(TabId, &TabFootnote)> {
        self.tabs
            .iter()
            .find(|(_, f)| f.state.phase.shown())
            .map(|(t, f)| (*t, f))
    }

    /// The marker whose popover shows or waits for its dwell, in any Tab.
    pub fn pending(&self) -> Option<(TabId, &FootnoteHit)> {
        self.tabs
            .iter()
            .find_map(|(t, f)| f.state.phase.marker().map(|m| (*t, m)))
    }
}

/// A Bible's own numbering for the books it has, the Standard for the others: how a
/// reference written in its Footnote is read, item by item, so a list naming both ("Ps 3:9;
/// Rom 3:4" in a Hebrew Psalter) keeps every item.
struct OwnElseStandard<'a>(&'a dyn Versification);

impl OwnElseStandard<'_> {
    fn has(&self, book: Book) -> bool {
        self.0.chapter_count(book) > 0
    }
}

impl Versification for OwnElseStandard<'_> {
    fn chapter_count(&self, book: Book) -> u16 {
        if self.has(book) {
            self.0.chapter_count(book)
        } else {
            Standard.chapter_count(book)
        }
    }

    fn last_verse(&self, book: Book, chapter: u16) -> Option<u16> {
        if self.has(book) {
            self.0.last_verse(book, chapter)
        } else {
            Standard.last_verse(book, chapter)
        }
    }

    fn has_title(&self, book: Book, chapter: u16) -> bool {
        if self.has(book) {
            self.0.has_title(book, chapter)
        } else {
            Standard.has_title(book, chapter)
        }
    }
}

/// A Footnote's text with its Bible references as links (the egui `footnote_body`).
/// References the importer marked are kept; the rest of the text is searched for written
/// references ("Cited in Hebrews 4:4"), which are read in the Bible's own numbering and go
/// through its Verse map, like a reference in its text (ADR 0002). A reference to a book the
/// Bible does not have (an Old Testament verse cited in a New Testament) has no own
/// numbering: it is read in the Standard, item by item within a list that also names the
/// Bible's books.
pub fn footnote_body(doc: &ReadingDoc, hit: &FootnoteHit) -> Option<FootnoteBody> {
    let mut unit = doc.footnote(&hit.note)?.clone();
    let numbering = OwnElseStandard(&doc.versification);
    // Item by item: a book the Bible has goes through its Verse map, another is Standard.
    let own_else_standard = |list: &PassageList| -> Targets {
        list.iter()
            .flat_map(|p| {
                let native = numbering.has(p.start().book);
                standard_targets(doc, &vec![*p].into(), native)
            })
            .collect()
    };
    let mut links: Vec<(Range<usize>, Targets)> = Vec::new();
    for s in &unit.spans {
        let range = s.range();
        match &s.kind {
            SpanKind::ScriptureRef { targets } if !range.is_empty() => {
                links.push((range, own_else_standard(targets)));
            }
            SpanKind::Xref { targets } if !range.is_empty() => {
                links.push((range, standard_targets(doc, targets, false)));
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for (range, list) in obs_engine::body_references_in(&unit.text, &numbering) {
        if links
            .iter()
            .any(|(r, _)| r.start < range.end && range.start < r.end)
        {
            continue;
        }
        found.push(Span {
            start: u32::try_from(range.start).ok()?,
            end: u32::try_from(range.end).ok()?,
            kind: SpanKind::ScriptureRef {
                targets: list.clone(),
            },
        });
        links.push((range, own_else_standard(&list)));
    }
    if !found.is_empty() {
        unit.spans.extend(found);
        unit.spans
            .sort_by_key(|s| (s.start, std::cmp::Reverse(s.end)));
    }
    links.sort_by_key(|(r, _)| r.start);
    let place = doc
        .verse_containing(hit.unit, hit.anchor)
        .map(|v| format_passage(Passage::verse(v), &doc.versification, RefStyle::Short));
    let header = match place {
        Some(place) => format!("{} · {place}", hit.name()),
        None => hit.name(),
    };
    Some(FootnoteBody {
        unit,
        links,
        header,
        direction: doc.direction(),
    })
}

/// Whether two hits are the same marker: Resource, unit, anchor and note.
pub fn same_marker(a: &FootnoteHit, b: &FootnoteHit) -> bool {
    a.resource == b.resource && a.unit == b.unit && a.anchor == b.anchor && a.note == b.note
}

/// The rectangles a byte range of a laid snippet covers, one per run of a line, in the
/// snippet's own points (the egui `compare_view::range_rects`).
pub fn range_rects(laid: &LaidBlock, range: &Range<usize>) -> Vec<[f32; 4]> {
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

impl Shell {
    /// The Footnote popovers.
    pub fn footnotes(&self) -> &Footnotes {
        &self.footnotes
    }

    /// Follow each reading pane's Footnote markers this frame (the egui Shell's
    /// `footnote_frame`): turn what the pointer, keyboard and text did into events for its
    /// Tab's popover, start the note's layout, move the keyboard into a popover pinned from
    /// the keyboard, and preview the link under the pointer or the keyboard. Each window does
    /// this for the panes it shows (`in_window`; none: the main window), before it draws them,
    /// with its own pointer and keyboard (#388).
    pub(crate) fn footnotes_frame(
        &mut self,
        in_window: Option<WindowId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let live: Vec<TabId> = self.panes.keys().copied().collect();
        let open: Vec<TabId> = self.session.workspace.tabs().map(|t| t.id).collect();
        self.footnotes.retain_tabs(&live, &open);
        let clock = cx.background_executor().now();
        let epoch = *self.footnotes.epoch.get_or_insert(clock);
        let now = clock.saturating_duration_since(epoch).as_secs_f64();
        let mouse = window.mouse_position();
        // Only a pane drawn last frame: a Tab behind another keeps its popover's state, and
        // shows none, until it is shown again (the egui Shell follows a pane as it draws it).
        let here = |s: &Self, t: TabId| s.window_showing(t) == in_window;
        let panes: Vec<_> = (self.panes.iter())
            .filter_map(|(t, p)| match p {
                ResourcePane::Reading(p) if p.read(cx).was_drawn() && here(self, *t) => {
                    Some((*t, p.clone()))
                }
                _ => None,
            })
            .collect();
        let elsewhere: Vec<TabId> = (self.footnotes.drawn.iter().copied())
            .filter(|t| !here(self, *t))
            .collect();
        self.footnotes.drawn = elsewhere;
        (self.footnotes.drawn).extend(panes.iter().map(|(t, _)| *t));
        for (tab, pane) in panes {
            let (markers, resource, hovered, focused, clicked, doc) = pane.update(cx, |p, _| {
                (
                    p.footnote_markers().to_vec(),
                    p.resource().to_string(),
                    p.hovered_footnote().cloned(),
                    p.focused_footnote(window).cloned(),
                    p.take_clicked_footnote(),
                    Arc::clone(&p.view().doc),
                )
            });
            self.footnote_follow(tab, &resource, &markers);
            let send = |s: &mut Self, e| s.footnotes.send(tab, e);
            if let Some((hit, by_keyboard)) = clicked.clone() {
                send(self, FootnoteEvent::Click(hit));
                if let Some(f) = self.footnotes.tabs.get_mut(&tab)
                    && f.state.phase.pinned()
                {
                    f.focus_inside = by_keyboard;
                }
            } else if let Some(hit) = hovered.as_ref().or(focused.as_ref()).filter(|_| {
                // The pointer on the shown popover rests on its marker: a focused marker
                // under it does not take over.
                !(self.footnotes.tabs.get(&tab)).is_some_and(|f| {
                    f.state.phase.shown() && f.bounds.is_some_and(|b| b.contains(&mouse))
                })
            }) {
                send(
                    self,
                    FootnoteEvent::PointerEnter {
                        marker: hit.clone(),
                        at: now,
                    },
                );
            }
            // Each marker it follows that neither the pointer nor the focus is on any more
            // (nor, for a shown popover's, the pointer on the popover) has been left.
            if let Some(f) = self.footnotes.tabs.get(&tab) {
                let left: Vec<FootnoteHit> = f
                    .state
                    .markers()
                    .filter(|m| {
                        let pointed = m.rect.dilate(px(space::S)).contains(&mouse)
                            || (f.state.phase.on(m)
                                && f.bounds
                                    .is_some_and(|b| b.dilate(px(space::S)).contains(&mouse)));
                        let resting = [&hovered, &focused]
                            .into_iter()
                            .flatten()
                            .any(|h| same_marker(h, m));
                        !pointed && !resting
                    })
                    .cloned()
                    .collect();
                for m in left {
                    send(self, FootnoteEvent::PointerLeave(m));
                }
            }
            if let Some(FootnotePhase::Dwelling { since, .. }) =
                self.footnotes.tabs.get(&tab).map(|f| f.state.phase.clone())
            {
                let dwell = crate::word_info::HOVER_DWELL.as_secs_f64();
                let rested = now - since;
                if rested < dwell {
                    // Wake when the dwell is over, so the popover follows a pointer that rests.
                    if self
                        .footnotes
                        .timer
                        .as_ref()
                        .is_none_or(|(s, _)| *s != since)
                    {
                        let left = std::time::Duration::from_secs_f64(dwell - rested);
                        let task = cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(left).await;
                            let _ = this.update(cx, |_, cx| cx.notify());
                        });
                        self.footnotes.timer = Some((since, task));
                    }
                } else {
                    send(self, FootnoteEvent::DwellElapsed);
                }
            }
            self.footnote_prepare(tab, &doc, window, cx);
        }
        // The link previewed is the shown popover's, in the window showing it.
        if (self.footnotes.shown()).is_none_or(|(t, _)| here(self, t)) {
            self.footnote_link_preview(window);
        }
        // Where each popover is drawn is recorded again as this frame draws it: one not drawn
        // takes no Esc.
        let tabs: Vec<TabId> = (self.footnotes.tabs.keys().copied())
            .filter(|t| here(self, *t))
            .collect();
        for t in tabs {
            if let Some(f) = self.footnotes.tabs.get_mut(&t) {
                f.bounds = None;
            }
        }
    }

    /// The text may have moved under the markers the popover follows (its own and the
    /// dismissed ones): each follows its place, and goes with it.
    fn footnote_follow(&mut self, tab: TabId, resource: &str, in_view: &[FootnoteHit]) {
        let Some(f) = self.footnotes.tabs.get_mut(&tab) else {
            return;
        };
        let mut gone = Vec::new();
        for m in f.state.markers_mut() {
            let moved = in_view.iter().find(|n| {
                resource == m.resource
                    && n.unit == m.unit
                    && n.anchor == m.anchor
                    && n.note == m.note
            });
            match moved {
                Some(n) => m.rect = n.rect,
                None => gone.push(m.clone()),
            }
        }
        for m in gone {
            self.footnotes.send(tab, FootnoteEvent::MarkerGone(m));
        }
    }

    /// A shown popover's note: built once for its marker, laid out by the workers; once it
    /// is, a popover pinned from the keyboard takes the keyboard on its first link (or its ×,
    /// with no link).
    fn footnote_prepare(
        &mut self,
        tab: TabId,
        doc: &ReadingDoc,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let look = crate::theme::look(cx);
        let settings = look.text(self.session.text);
        let Some(f) = self.footnotes.tabs.get_mut(&tab) else {
            return;
        };
        let Some(marker) = f.state.phase.marker().filter(|_| f.state.phase.shown()) else {
            return;
        };
        if f.body().is_none() {
            let body = footnote_body(doc, marker).map(Arc::new);
            f.links = body
                .iter()
                .flat_map(|b| b.links.iter())
                .map(|_| cx.focus_handle().tab_stop(true))
                .collect();
            f.body = body.map(|b| (marker.clone(), b));
        }
        if f.state.phase.pinned() && f.close.is_none() {
            f.close = Some(cx.focus_handle().tab_stop(true));
        }
        if !f.focus_inside {
            return;
        }
        let Some(body) = f.body().cloned() else {
            return;
        };
        let width = look.pt(size::POPOVER_TEXT);
        let laid = self
            .footnotes
            .snippets
            .get_unit(&body.unit, body.direction, width, &settings);
        if laid.is_none() {
            return;
        }
        let Some(f) = self.footnotes.tabs.get_mut(&tab) else {
            return;
        };
        let target = f.links.first().or(f.close.as_ref()).cloned();
        if let Some(target) = target {
            window.focus(&target, cx);
            f.focus_inside = false;
        }
    }

    /// The preview of the popover's link under the pointer, else of the one with the
    /// keyboard: read once per link, shown as a reference in the text shows its preview.
    fn footnote_link_preview(&mut self, window: &Window) {
        let shown = self.footnotes.shown().and_then(|(tab, f)| {
            let body = f.body()?.clone();
            let focused = f.links.iter().position(|h| h.is_focused(window));
            let hovered = (self.footnotes.hovered_link)
                .filter(|(t, _)| *t == tab)
                .map(|(_, i)| i);
            let i = hovered.or(focused)?;
            let at = f.bounds.map_or_else(
                || window.mouse_position(),
                |b| point(b.origin.x, b.origin.y + b.size.height),
            );
            Some((
                tab,
                i,
                body,
                if hovered.is_some() {
                    window.mouse_position()
                } else {
                    at
                },
            ))
        });
        let Some((tab, i, body, at)) = shown else {
            self.footnotes.preview = None;
            return;
        };
        let Some((_, targets)) = body.links.get(i) else {
            return;
        };
        if self
            .footnotes
            .preview
            .as_ref()
            .is_none_or(|(k, _)| *k != (tab, i))
        {
            let preview = ReferencePreview::of_targets(
                tab,
                crate::references::footnote_link_span(i),
                at,
                targets,
            );
            self.footnotes.preview = Some(((tab, i), preview));
        }
        if let Some((_, p)) = self.footnotes.preview.as_mut() {
            p.at = at;
            self.reference_preview = Some(p.clone());
        }
    }

    /// Esc on a popover on screen closes it before anything else bound to Esc (Word Info's
    /// pin, the Find bar): a pinned one gives the keyboard back to its marker. True when it
    /// took the key. With none on screen, a marker only waiting for its dwell in a pane drawn
    /// last frame is dismissed (the egui Shell sends Esc to any phase with a marker), and the
    /// key goes on. Only the popovers and markers of the Tabs in the window the key was
    /// pressed in (`in_window`; none: the main one) see it, as egui reads Esc per viewport.
    pub(crate) fn footnote_escape(
        &mut self,
        in_window: Option<WindowId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let shown = (self.footnotes.tabs.iter()).find(|(t, f)| {
            f.state.phase.shown() && f.bounds.is_some() && self.window_showing(**t) == in_window
        });
        let Some((&tab, f)) = shown else {
            let dwelling: Vec<TabId> = (self.footnotes.tabs.iter())
                .filter(|(t, f)| {
                    self.window_showing(**t) == in_window
                        && self.footnotes.drawn.contains(t)
                        && matches!(f.state.phase, FootnotePhase::Dwelling { .. })
                })
                .map(|(t, _)| *t)
                .collect();
            for t in &dwelling {
                self.footnotes.send(*t, FootnoteEvent::Esc);
            }
            if !dwelling.is_empty() {
                cx.notify();
            }
            return false;
        };
        if f.state.phase.pinned()
            && let Some(marker) = f.state.phase.marker()
            && let Some(ResourcePane::Reading(pane)) = self.panes.get(&tab)
            && let Some(focus) = pane.read(cx).marker_focus(marker)
        {
            window.focus(&focus, cx);
        }
        self.footnotes.send(tab, FootnoteEvent::Esc);
        cx.notify();
        true
    }

    /// Go to a Passage clicked in Tab `opener` (the egui Shell's `reference_navigate`): the
    /// opener's Link set follows it; else, from a Guide or Tool, the most recent Bible goes
    /// there; else a new Tab of the ★ Bible opens there once its Resource is read. Ctrl or Cmd
    /// (`new_tab`) opens a new Tab. A Footnote's links, a Guide's or Tool's Passage links and
    /// a reference in a Resource's text (#504) go this way.
    pub fn reference_navigate(
        &mut self,
        opener: TabId,
        passage: Passage,
        new_tab: bool,
        cx: &mut Context<Self>,
    ) {
        let ws = &self.session.workspace;
        let (linked, from_text) = ws.tab(opener).map_or((false, false), |t| {
            (t.link.is_some(), matches!(t.kind, TabKind::Resource(_)))
        });
        if linked && !new_tab {
            self.session
                .workspace
                .navigate_standard(opener, passage.start());
            return;
        }
        let library = &self.session.library;
        let recent_bible = (!new_tab && !from_text)
            .then(|| {
                ws.most_recent(|t| match &t.kind {
                    TabKind::Resource(id) => library
                        .get(id)
                        .is_some_and(|e| e.manifest.resource_type == ResourceType::Bible),
                    _ => false,
                })
            })
            .flatten();
        if let Some(bible) = recent_bible {
            self.session.workspace.focus(bible);
            self.session
                .workspace
                .navigate_standard(bible, passage.start());
            return;
        }
        let id = (self.session.library.of_type(ResourceType::Bible).next())
            .map(|e| e.manifest.resource_id.clone());
        let Some(id) = id else {
            self.show_toast(
                "Add a Bible to your library to open this Passage".into(),
                cx,
            );
            return;
        };
        self.session.workspace.focus(opener);
        if let Some(result) = self.run("resource.open", &serde_json::json!({ "id": id }))
            && let Some(id) = result["tab"].as_u64()
        {
            self.footnotes
                .pending_navigation
                .insert(TabId(id), passage.start());
        }
    }

    /// Popover link `i` of Tab `tab` followed (a click, Enter or Space): the popover closes
    /// and the link's first Passage is shown.
    fn footnote_follow_link(
        &mut self,
        tab: TabId,
        i: usize,
        new_tab: bool,
        cx: &mut Context<Self>,
    ) {
        let passage = (self.footnotes.tabs.get(&tab))
            .and_then(|f| f.body())
            .and_then(|b| b.links.get(i))
            .and_then(|(_, targets)| targets.iter().flat_map(PassageList::iter).next().copied());
        self.footnotes.send(tab, FootnoteEvent::Close);
        self.footnotes.hovered_link = None;
        if let Some(passage) = passage {
            self.reference_navigate(tab, passage, new_tab, cx);
        }
    }

    /// The shown popover, beside its marker and kept inside the window: the line naming the
    /// Footnote (and, pinned, its ×), the note through our text pipeline with its references
    /// as links, scrolling when it is taller than the room, and, shown on hover, how to keep
    /// it open.
    pub(crate) fn footnote_popover(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (tab, f) = self.footnotes.shown()?;
        if !self.footnotes.drawn.contains(&tab) {
            return None;
        }
        let marker = f.state.phase.marker()?.clone();
        let body = f.body()?.clone();
        let pinned = f.state.phase.pinned();
        let links = f.links.clone();
        let close_focus = f.close.clone();
        let scroll = f.scroll.clone();
        let shown_link = Rc::clone(&f.shown_link);
        // Where the link with the keyboard is drawn this frame, for `follow_focused_link`.
        let focused_link = FocusedLink::default();
        let at = point(
            marker.rect.origin.x - px(look.pt(space::M)),
            marker.rect.bottom() + px(look.pt(space::XXS)),
        );
        let ch = look.chrome;
        let palette = crate::reading::palette_for(&self.session, look);
        let settings = look.text(self.session.text);
        let width = look.pt(size::POPOVER_TEXT);
        let room = f32::from(window.viewport_size().height);
        let max_body = (room - look.pt(size::POPOVER_ROOM))
            .clamp(look.pt(size::POPOVER_BODY_MIN), look.pt(size::POPOVER));
        let this = cx.entity().downgrade();
        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(tokens::rgba(ch.muted))
                    .child(body.header.clone()),
            );
        if pinned && let Some(focus) = close_focus {
            let shell = this.clone();
            let close = move |cx: &mut gpui_kit::App| {
                if let Some(s) = shell.upgrade() {
                    s.update(cx, |s, cx| {
                        s.footnotes.send(tab, FootnoteEvent::Close);
                        cx.notify();
                    });
                }
            };
            let on_key = close.clone();
            header = header.child(
                div()
                    .id(("footnote-close", tab.0))
                    .role(Role::Button)
                    .aria_label(CLOSE)
                    .with_tip(format!("Close ({})", crate::workspace::key_label("Escape")))
                    .test_support()
                    .track_focus(&focus)
                    .size(px(look.pt(size::CONTROL_COMPACT)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(look.pt(tokens::radius::S)))
                    .border(px(look.focus_width()))
                    .border_color(gpui_kit::transparent_black())
                    .focus_visible(|s| s.border_color(tokens::rgba(ch.lapis)))
                    .cursor_pointer()
                    .child(
                        crate::icons::Icon::Close
                            .element(look.pt(size::ICON_SMALL), tokens::rgba(ch.muted)),
                    )
                    .on_click(move |_, _, cx| close(cx))
                    .on_key_down(move |ev: &KeyDownEvent, _, cx| {
                        if activates(ev) {
                            cx.stop_propagation();
                            on_key(cx);
                        }
                    }),
            );
        }
        let laid = self
            .footnotes
            .snippets
            .get_unit(&body.unit, body.direction, width, &settings);
        let text_el = match laid {
            Some(laid) => {
                let height = laid.lines.last().map_or(laid.height, |l| l.bottom);
                let link_color = crate::reading::role_color(&palette, obs_layout::ColorRole::Link)
                    .opacity(alpha::SOFT);
                let mut el = div()
                    .id(("footnote-text", tab.0))
                    .role(Role::Label)
                    .aria_label(SharedString::from(body.unit.text.clone()))
                    .test_support()
                    .relative()
                    .w(px(width))
                    .h(px(height))
                    .child(crate::reading::SnippetElement::from_laid(
                        Arc::clone(&laid),
                        palette,
                        cx,
                    ));
                for (i, (range, _)) in body.links.iter().enumerate() {
                    let written: String =
                        body.unit.text.get(range.clone()).unwrap_or_default().into();
                    for (j, [x0, y0, x1, y1]) in range_rects(&laid, range).into_iter().enumerate() {
                        let shell = this.clone();
                        let hover = this.clone();
                        let on_key = this.clone();
                        let link = div()
                            .id(SharedString::from(format!(
                                "footnote-link-{}-{i}-{j}",
                                tab.0
                            )))
                            .absolute()
                            .left(px(x0))
                            .top(px(y0))
                            .w(px(x1 - x0))
                            .h(px(y1 - y0))
                            .cursor_pointer()
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .bottom(px(look.pt(space::XXS)))
                                    .h(px(stroke::HAIR))
                                    .bg(link_color),
                            )
                            .on_hover(move |on: &bool, _, cx| {
                                if let Some(s) = hover.upgrade() {
                                    s.update(cx, |s, cx| {
                                        if *on {
                                            s.footnotes.hovered_link = Some((tab, i));
                                        } else if s.footnotes.hovered_link == Some((tab, i)) {
                                            s.footnotes.hovered_link = None;
                                        }
                                        cx.notify();
                                    });
                                }
                            })
                            .on_click(move |ev, _, cx| {
                                let new_tab = crate::workspace::command_held(&ev.modifiers());
                                if let Some(s) = shell.upgrade() {
                                    s.update(cx, |s, cx| {
                                        s.footnote_follow_link(tab, i, new_tab, cx);
                                        cx.notify();
                                    });
                                }
                            });
                        // One element per line the link wraps over; only the first takes the
                        // keyboard, so a wrapped link's box never covers the links beside it.
                        let link = if j == 0
                            && let Some(focus) = links.get(i)
                        {
                            let noted = Rc::clone(&focused_link);
                            let has_it = focus.clone();
                            link.child(
                                canvas(
                                    move |b, window, _| {
                                        if has_it.is_focused(window) {
                                            noted.set(Some((i, b)));
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                            )
                            .role(Role::Link)
                            .aria_label(SharedString::from(written.clone()))
                            .test_support()
                            .track_focus(focus)
                            .rounded(px(look.pt(tokens::radius::XS)))
                            .focus_visible(|s| {
                                s.border(px(look.focus_width()))
                                    .border_color(tokens::rgba(ch.lapis))
                            })
                            .on_key_down(move |ev: &KeyDownEvent, _, cx| {
                                if activates(ev) {
                                    cx.stop_propagation();
                                    let new_tab =
                                        crate::workspace::command_held(&ev.keystroke.modifiers);
                                    if let Some(s) = on_key.upgrade() {
                                        s.update(cx, |s, cx| {
                                            s.footnote_follow_link(tab, i, new_tab, cx);
                                            cx.notify();
                                        });
                                    }
                                }
                            })
                            .into_any_element()
                        } else {
                            link.into_any_element()
                        };
                        el = el.child(link);
                    }
                }
                el.into_any_element()
            }
            None => {
                // With the layout workers: a faint bar where the note goes, and another frame.
                window.request_animation_frame();
                div()
                    .w(px(width))
                    .h(px(settings.size * settings.line_spacing))
                    .bg(
                        crate::reading::role_color(&palette, obs_layout::ColorRole::Ink)
                            .opacity(0.06),
                    )
                    .into_any_element()
            }
        };
        let record = this.clone();
        let away = this.clone();
        let slop = mark::HIT_SLOP;
        // The text's width inside the frame's padding and border, as the egui popover's
        // `set_width`.
        let frame = crate::components::popover_frame(body.header.clone(), look)
            .w(px(width + 2.0 * (look.pt(space::M) + stroke::HAIR)))
            .p(px(look.pt(space::M)))
            .occlude()
            .test_support()
            .on_mouse_down_out(move |ev: &MouseDownEvent, _, cx| {
                if ev.button != MouseButton::Left
                    || marker.rect.dilate(px(slop)).contains(&ev.position)
                {
                    return;
                }
                if let Some(s) = away.upgrade() {
                    s.update(cx, |s, cx| {
                        if s.footnotes
                            .tabs
                            .get(&tab)
                            .is_some_and(|f| f.state.phase.shown())
                        {
                            s.footnotes.send(tab, FootnoteEvent::ClickAway);
                            cx.notify();
                        }
                    });
                }
            })
            .child(header)
            .child(
                div()
                    .id(("footnote-body", tab.0))
                    .relative()
                    .max_h(px(max_body))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    // The page-coloured box reaches `XS` past the text into the frame's
                    // padding (the egui popover's page fill, `rect.expand(XS)`), so the text
                    // fits inside it.
                    .mx(px(-look.pt(space::XS)))
                    .p(px(look.pt(space::XS)))
                    .rounded(px(look.pt(tokens::radius::S)))
                    .bg(tokens::rgba(palette.page))
                    .child(text_el)
                    .child(follow_focused_link(
                        scroll.clone(),
                        focused_link,
                        shown_link,
                    )),
            )
            .when(!pinned, |d| {
                d.child(
                    div()
                        .text_size(px(look.pt(text::SMALL)))
                        .text_color(tokens::rgba(ch.muted))
                        .child(KEEP_OPEN),
                )
            })
            .child(
                canvas(
                    move |bounds, _, cx| {
                        if let Some(s) = record.upgrade() {
                            s.update(cx, |s, _| {
                                if let Some(f) = s.footnotes.tabs.get_mut(&tab) {
                                    f.bounds = Some(bounds);
                                }
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        Some(
            anchored()
                .position(at)
                .snap_to_window()
                .child(frame)
                .into_any_element(),
        )
    }
}

/// The popover link with the keyboard this frame and where it is drawn, noted as it is laid
/// out for [`follow_focused_link`].
type FocusedLink = Rc<Cell<Option<(usize, Bounds<Pixels>)>>>;

/// The last child of a popover's scrolled note: once it is laid out, a link that has just
/// taken the keyboard (Tab, or Enter on the marker) outside the note's view is scrolled into it
/// the least distance, as egui's scroll area brings a focused widget into view. Only once per
/// link, so the wheel still moves the note while the link keeps the keyboard.
fn follow_focused_link(
    scroll: ScrollHandle,
    focused: FocusedLink,
    shown: Rc<Cell<Option<usize>>>,
) -> impl IntoElement {
    canvas(
        move |_, window, _| {
            let Some((i, b)) = focused.take() else {
                shown.set(None);
                return;
            };
            if shown.replace(Some(i)) == Some(i) {
                return;
            }
            // A little room round it, for its focus ring.
            let b = b.dilate(px(space::XS));
            let view = scroll.bounds();
            let dy = if b.top() < view.top() || b.size.height > view.size.height {
                view.top() - b.top()
            } else if b.bottom() > view.bottom() {
                view.bottom() - b.bottom()
            } else {
                return;
            };
            let offset = scroll.offset();
            let y = (offset.y + dy).clamp(-scroll.max_offset().y, px(0.0));
            if y != offset.y {
                scroll.set_offset(point(offset.x, y));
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

/// Enter or Space with no modifier: a control's activation keys.
fn activates(ev: &KeyDownEvent) -> bool {
    let m = &ev.keystroke.modifiers;
    matches!(ev.keystroke.key.as_str(), "enter" | "space")
        && !(m.control || m.alt || m.platform || m.shift)
}
