//! Find in Resource (#175) on GPUI (#381): a Resource Tab's Find bar finds every match of what
//! is typed in the whole Resource on a worker thread, with `obs-search`'s [`Finder`] (the
//! Search normalizer, so Hebrew typed without points and Greek without accents match), and the
//! reading pane paints them over the laid-out clusters, so they follow scrolling, text size and
//! width exactly like the selection does.
//!
//! The egui app's `find.rs` without egui: the bar's state, the worker and stepping are the same;
//! the pane asks for frames while the worker runs instead of being repainted by it. A Text
//! Comparison's bar finds in its rows (#393): each match is its Verse block, row and bytes.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use obs_reading::{DocPos, ReadingDoc, ReadingView};
use obs_search::{FindOptions, Finder};

/// What the empty field says (the egui Find bar's `FIND_HINT`).
pub const FIND_HINT: &str = "Find in this Resource";

/// A selection longer than this (or over several lines) is not put in the Find bar.
pub const SELECTION_LIMIT: usize = 100;

/// One match: in a Resource Tab, `unit` is an index into the document's units and `row` is
/// 0; in a Text Comparison, `unit` is the Verse block and `row` its Bible's row (#393).
/// `range` is bytes of that text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindMatch {
    pub unit: usize,
    pub row: usize,
    pub range: Range<usize>,
}

impl FindMatch {
    pub fn start(&self) -> DocPos {
        DocPos {
            unit: self.unit,
            byte: self.range.start,
        }
    }

    pub fn end(&self) -> DocPos {
        DocPos {
            unit: self.unit,
            byte: self.range.end,
        }
    }
}

/// The texts a Find bar searches (the egui `FindSource`).
enum FindSource {
    /// A Resource's text units.
    Doc(Arc<ReadingDoc>),
    /// A Text Comparison's rows: (Verse block, row, text).
    Rows(Vec<(usize, usize, String)>),
}

impl FindSource {
    /// Every match, in order; stops early (with what it has) once `cancel` is set.
    fn find(&self, finder: &Finder, cancel: &AtomicBool) -> Vec<FindMatch> {
        let mut out = Vec::new();
        match self {
            FindSource::Doc(doc) => {
                for (unit, u) in doc.units.iter().enumerate() {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    out.extend(finder.find(&u.text).into_iter().map(|range| FindMatch {
                        unit,
                        row: 0,
                        range,
                    }));
                }
            }
            FindSource::Rows(rows) => {
                for (unit, row, text) in rows {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    out.extend(finder.find(text).into_iter().map(|range| FindMatch {
                        unit: *unit,
                        row: *row,
                        range,
                    }));
                }
            }
        }
        out
    }
}

/// Finding in progress, on its own thread.
struct FindJob {
    rx: Receiver<Vec<FindMatch>>,
    cancel: Arc<AtomicBool>,
}

impl Drop for FindJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// What [`FindBar::update`] did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FindUpdate {
    /// The matches, the current match or whether it is finding changed: the bar's count and
    /// its Previous and Next buttons show something new.
    pub changed: bool,
    /// The view scrolled to the current match.
    pub scrolled: bool,
}

/// What the Find bar shows beside its field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindStatus {
    /// Nothing typed.
    Empty,
    Finding,
    Found {
        current: Option<usize>,
        total: usize,
    },
}

/// The count beside the field (the egui Find bar's `status_text`).
pub fn status_text(status: FindStatus) -> String {
    match status {
        FindStatus::Empty => String::new(),
        FindStatus::Finding => "Finding…".into(),
        FindStatus::Found { total: 0, .. } => "No matches".into(),
        FindStatus::Found {
            current: Some(c),
            total,
        } => format!("{} of {total}", c + 1),
        FindStatus::Found {
            current: None,
            total,
        } => format!("{total} matches"),
    }
}

/// One Tab's Find bar (Ctrl+F): what is typed, its options and the matches.
#[derive(Default)]
pub struct FindBar {
    pub text: String,
    pub options: FindOptions,
    /// Matches of `searched`, in document order.
    matches: Arc<Vec<FindMatch>>,
    /// Bumped each time `matches` is replaced, so [`Self::update`] tells new matches from old
    /// (an `Arc`'s address can be reused once the old one is freed).
    generation: u64,
    pub current: Option<usize>,
    /// What `matches` (or the job) are for: the text, the options and the source's key (the
    /// document's address, or a Text Comparison's generation of Verse blocks).
    searched: Option<(String, FindOptions, u64)>,
    job: Option<FindJob>,
    /// Put the keyboard in the field (and select its text) when the Tab next draws.
    pub focus: bool,
    /// Step to the next (true) or previous match when the pane next draws.
    pub step: Option<bool>,
}

impl FindBar {
    /// Every match, in document order.
    pub fn matches(&self) -> &[FindMatch] {
        &self.matches
    }

    pub fn status(&self) -> FindStatus {
        if self.text.trim().is_empty() {
            FindStatus::Empty
        } else if self.job.is_some() {
            FindStatus::Finding
        } else {
            FindStatus::Found {
                current: self.current,
                total: self.matches.len(),
            }
        }
    }

    /// The worker is still finding.
    pub fn is_finding(&self) -> bool {
        self.job.is_some()
    }

    /// The indexes of the matches of `unit` that reach into its bytes `bytes`.
    pub fn within(&self, unit: usize, bytes: Range<usize>) -> Range<usize> {
        self.within_row(unit, 0, bytes)
    }

    /// The indexes of the matches of `unit` and `row` that reach into its bytes `bytes` (a
    /// Text Comparison's Verse block and row, #393).
    pub fn within_row(&self, unit: usize, row: usize, bytes: Range<usize>) -> Range<usize> {
        let from = self
            .matches
            .partition_point(|m| (m.unit, m.row, m.range.end) <= (unit, row, bytes.start));
        let to = self
            .matches
            .partition_point(|m| (m.unit, m.row, m.range.start) < (unit, row, bytes.end));
        from..to.max(from)
    }

    /// Find again if what is typed, the options or the source (`key`) changed since the last
    /// search, on a new thread.
    fn refresh(&mut self, key: u64, source: impl FnOnce() -> FindSource) {
        let wanted = (self.text.clone(), self.options, key);
        if self.searched.as_ref() == Some(&wanted) {
            return;
        }
        self.searched = Some(wanted);
        self.job = None;
        self.set_matches(Vec::new());
        self.current = None;
        let Some(finder) = Finder::new(&self.text, self.options) else {
            return;
        };
        let source = source();
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let flag = Arc::clone(&cancel);
        // Should the thread not start, its sender is dropped and nothing is found.
        let _ = std::thread::Builder::new()
            .name("obs-find".into())
            .spawn(move || {
                let found = source.find(&finder, &flag);
                if !flag.load(Ordering::Relaxed) {
                    let _ = tx.send(found);
                }
            });
        self.job = Some(FindJob { rx, cancel });
    }

    /// Take the matches once the worker has them. True when they arrived just now.
    fn poll(&mut self) -> bool {
        let Some(job) = &self.job else {
            return false;
        };
        match job.rx.try_recv() {
            Ok(found) => {
                self.set_matches(found);
                self.job = None;
                true
            }
            Err(TryRecvError::Disconnected) => {
                self.job = None;
                true
            }
            Err(TryRecvError::Empty) => false,
        }
    }

    /// The match `forward` (or back) from the current one, wrapping around; with none
    /// current, the first at or after `from` (or the last before it).
    fn stepped(&self, forward: bool, from: (usize, usize, usize)) -> Option<usize> {
        let n = self.matches.len();
        if n == 0 {
            return None;
        }
        Some(match self.current {
            Some(c) if forward => (c + 1) % n,
            Some(c) => (c + n - 1) % n,
            None => {
                let at = self.first_from(from);
                if forward { at } else { (at + n - 1) % n }
            }
        })
    }

    /// The first match at or after `(unit, row, byte)`, wrapping to the first of all.
    fn first_from(&self, (unit, row, byte): (usize, usize, usize)) -> usize {
        let i = self
            .matches
            .partition_point(|m| (m.unit, m.row, m.range.start) < (unit, row, byte));
        if i < self.matches.len() { i } else { 0 }
    }

    /// Find in the view's text, then show the current match: the first at or after the top of
    /// the view when new matches arrive, the next or previous one on a step. A match out of
    /// view is scrolled to the top of a viewport `viewport` tall.
    pub fn update(&mut self, view: &mut ReadingView, viewport: f32) -> FindUpdate {
        let before = self.shown();
        let scrolled = self.find_and_step(view, viewport);
        FindUpdate {
            changed: self.shown() != before,
            scrolled,
        }
    }

    /// What the bar shows: the matches (by generation), the current one and whether it is
    /// finding.
    fn shown(&self) -> (u64, Option<usize>, bool) {
        (self.generation, self.current, self.job.is_some())
    }

    fn set_matches(&mut self, matches: Vec<FindMatch>) {
        self.matches = Arc::new(matches);
        self.generation += 1;
    }

    /// [`Self::update`]'s work. True when the view moved.
    fn find_and_step(&mut self, view: &mut ReadingView, viewport: f32) -> bool {
        let doc = Arc::clone(&view.doc);
        self.refresh(Arc::as_ptr(&doc) as usize as u64, || FindSource::Doc(doc));
        let mut top = || {
            let at = view.text_anchor();
            at.map_or((0, 0, 0), |a| (a.unit, 0, a.byte))
        };
        let arrived = self.poll();
        let show = if arrived && !self.matches.is_empty() {
            Some(self.first_from(top()))
        } else if let Some(forward) = self.step.take() {
            self.stepped(forward, top())
        } else {
            None
        };
        let Some(i) = show else {
            return false;
        };
        self.current = Some(i);
        let Some(m) = self.matches.get(i) else {
            return false;
        };
        let size = view.settings().size;
        let shown = view
            .text_top(m.unit, m.range.start, viewport)
            .is_some_and(|y| y >= 0.0 && y + 2.0 * size <= viewport);
        !shown && view.jump_to_text(m.unit, m.range.start)
    }
}

impl FindBar {
    /// [`Self::update`] for a Text Comparison (#393, the egui `update_comparison`): its rows
    /// are found again only when its Verse blocks (`generation`) are made again; the current
    /// match is shown by [`crate::comparison::ComparisonView::reveal_match`].
    pub fn update_comparison(
        &mut self,
        view: &mut crate::comparison::ComparisonView,
    ) -> FindUpdate {
        let before = self.shown();
        self.refresh(view.generation(), || FindSource::Rows(view.find_rows()));
        let top = (view.top_block(), 0, 0);
        let arrived = self.poll();
        let show = if arrived && !self.matches.is_empty() {
            Some(self.first_from(top))
        } else if let Some(forward) = self.step.take() {
            self.stepped(forward, top)
        } else {
            None
        };
        let scrolled = match show {
            Some(i) => {
                self.current = Some(i);
                self.matches
                    .get(i)
                    .is_some_and(|m| view.reveal_match(m.unit))
            }
            None => false,
        };
        FindUpdate {
            changed: self.shown() != before,
            scrolled,
        }
    }
}

/// What a Tab's Find bar row works on (the Tab view's `find_row`): a reading pane's bar, or a
/// Text Comparison's (#393).
pub trait FindHost: 'static {
    fn find_bar(&self) -> Option<&FindBar>;
    fn find_bar_mut(&mut self) -> Option<&mut FindBar>;
    fn step_find_bar(&mut self, forward: bool);
    fn close_find_bar(&mut self);
    /// Where the keyboard goes back to when the bar closes.
    fn find_focus(&self) -> gpui_kit::FocusHandle;
}

impl FindHost for crate::reading::ReadingPane {
    fn find_bar(&self) -> Option<&FindBar> {
        self.find()
    }

    fn find_bar_mut(&mut self) -> Option<&mut FindBar> {
        self.find_mut()
    }

    fn step_find_bar(&mut self, forward: bool) {
        self.step_find(forward);
    }

    fn close_find_bar(&mut self) {
        self.close_find();
    }

    fn find_focus(&self) -> gpui_kit::FocusHandle {
        self.focus_handle().clone()
    }
}

/// What Ctrl+F puts in the bar from the selection: its text when it is short and on one line.
pub fn selection_text(view: &ReadingView) -> Option<String> {
    // A double-clicked word is a selection too: its anchor and head are one point, widened
    // to the word.
    let sel = view
        .selection
        .filter(|s| !s.is_empty() || s.granularity != obs_reading::Granularity::Grapheme)?;
    let text = obs_reading::selected_text(&view.doc, &sel);
    let text = text.trim().to_string();
    (!text.is_empty() && !text.contains('\n') && text.chars().count() <= SELECTION_LIMIT)
        .then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the bar shows changes whenever its matches are replaced, even when the new list's
    /// allocation lands where a freed one was (a search and its results in one frame:
    /// `refresh` frees the old matches, `poll` allocates the new ones).
    #[test]
    fn replaced_matches_are_new_even_at_a_reused_address() {
        let m = |unit| FindMatch {
            unit,
            row: 0,
            range: 0..1,
        };
        let mut bar = FindBar::default();
        bar.set_matches(vec![m(0)]);
        bar.current = Some(0);
        let before = bar.shown();
        bar.set_matches(Vec::new());
        bar.set_matches(vec![m(0), m(1)]);
        assert_ne!(bar.shown(), before);
    }

    /// The egui `a_superseded_comparison_search_stops_at_the_next_row`: Text Comparison rows
    /// (#393) are found row by row, and a cancelled search stops at the next row.
    #[test]
    fn a_superseded_comparison_search_stops_at_the_next_row() {
        let finder = Finder::new("love", FindOptions::default()).unwrap();
        let rows = FindSource::Rows(vec![
            (0, 0, "God so loved the world".into()),
            (0, 1, "love is patient".into()),
        ]);
        assert_eq!(rows.find(&finder, &AtomicBool::new(false)).len(), 2);
        assert!(rows.find(&finder, &AtomicBool::new(true)).is_empty());
    }
}
