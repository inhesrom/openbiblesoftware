//! Cross-references and reference popups share asynchronous data and snippet caches: the
//! queries behind them run on a worker and are kept here, for the UI to draw.

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Weak};

use obs_engine::cross_references::{self, BiblePreview, ReferenceGroup};
use obs_engine::{JobEventKind, JobId, JobQueue, Library, TabId};
use obs_model::SpanKind;
use obs_scripture::{Passage, PassageList, Standard, Verse};

use crate::{ReadingDoc, SnippetCache};

/// How much of a laid preview `height` tall, its lines ending at `line_bottoms`, shows in at
/// most `max`: whole lines only, so the last line shown is never cut in half (#308); at least
/// the first line.
pub fn whole_lines_height(
    height: f32,
    line_bottoms: impl IntoIterator<Item = f32>,
    max: f32,
) -> f32 {
    if height <= max {
        return height;
    }
    let mut bottoms = line_bottoms.into_iter();
    let Some(first) = bottoms.next() else {
        return max;
    };
    bottoms
        .take_while(|bottom| *bottom <= max)
        .last()
        .unwrap_or(first)
}

/// Queries run one at a time on a worker (inline on wasm), each result kept by its key.
pub struct Queries<T, K = Passage> {
    jobs: JobQueue,
    pending: BTreeMap<JobId, K>,
    ready: HashMap<K, Result<Arc<T>, String>>,
    /// An inline queue runs nothing while held (tests: a query still pending).
    held: bool,
}

impl<T: Send + 'static, K> Default for Queries<T, K> {
    fn default() -> Self {
        Self {
            jobs: if cfg!(target_arch = "wasm32") {
                JobQueue::inline()
            } else {
                JobQueue::threaded(1)
            },
            pending: BTreeMap::new(),
            ready: HashMap::new(),
            held: false,
        }
    }
}

impl<T: Send + 'static, K: Clone + Eq + Hash + Send + 'static> Queries<T, K> {
    pub fn clear(&mut self) {
        for id in self.pending.keys() {
            self.jobs.cancel(*id);
        }
        self.pending.clear();
        self.ready.clear();
    }

    /// Forget the queries that failed, so the next ask runs them again (Retry, #223).
    pub fn forget_failures(&mut self) {
        self.ready.retain(|_, r| r.is_ok());
    }

    /// The result for `passage` when it is ready; otherwise `query` is run for it on the
    /// worker (once) and `None` is returned.
    pub fn get_key(
        &mut self,
        passage: K,
        query: impl FnOnce(K) -> Result<T, String> + Send + 'static,
    ) -> Option<Result<Arc<T>, String>> {
        if !self.jobs.is_threaded() && !self.held {
            self.jobs.pump(1);
        }
        for event in self.jobs.drain_events() {
            if !event.kind.is_terminal() {
                continue;
            }
            let Some(key) = self.pending.remove(&event.id) else {
                continue;
            };
            let result = match event.kind {
                JobEventKind::Finished(value) => value
                    .downcast::<T>()
                    .map(|v| Arc::new(*v))
                    .map_err(|_| "Unexpected reference result".into()),
                JobEventKind::Failed(e) => Err(e),
                _ => continue,
            };
            if self.ready.len() >= 256 {
                self.ready.clear();
            }
            self.ready.insert(key, result);
        }
        if let Some(result) = self.ready.get(&passage) {
            return Some(result.clone());
        }
        if self.pending.len() < 32 && !self.pending.values().any(|p| *p == passage) {
            let key = passage.clone();
            let id = self
                .jobs
                .submit_fn("Scripture references", move |_| query(key));
            self.pending.insert(id, passage);
        }
        None
    }
}

#[cfg(any(test, feature = "test-support"))]
impl<T: Send + 'static, K: Clone + Eq + Hash + Send + 'static> Queries<T, K> {
    /// Tests: run queries inline, and none until released (a query stays pending).
    fn hold(&mut self) {
        self.clear();
        self.jobs = JobQueue::inline();
        self.held = true;
    }

    /// Tests: whether a query is still running on the worker (a held queue runs none).
    fn is_running(&self) -> bool {
        !self.held && !self.pending.is_empty()
    }

    /// Tests: every pending query fails with `why`, as a worker reporting an error would.
    fn fail_pending(&mut self, why: &str) {
        for (id, key) in std::mem::take(&mut self.pending) {
            self.jobs.cancel(id);
            self.ready.insert(key, Err(why.to_string()));
        }
    }
}

impl<T: Send + 'static> Queries<T> {
    /// [`Self::get_key`] for a Passage, the query given the library.
    pub fn get(
        &mut self,
        library: &Library,
        passage: Passage,
        query: impl FnOnce(&Library, Passage) -> Result<T, String> + Send + 'static,
    ) -> Option<Result<Arc<T>, String>> {
        let library = library.clone();
        self.get_key(passage, move |p| query(&library, p))
    }
}

/// A Weak handle keeps the allocation's address reserved without retaining a closed
/// document's text: pointer reuse cannot return another revision's targets, and neither
/// hashing nor equality walks Resource text or Verse maps.
#[derive(Clone)]
pub struct TargetKey {
    doc: Weak<ReadingDoc>,
    unit: usize,
    span: usize,
}

impl TargetKey {
    pub fn new(doc: &Arc<ReadingDoc>, unit: usize, span: usize) -> Self {
        Self {
            doc: Arc::downgrade(doc),
            unit,
            span,
        }
    }
}

impl std::fmt::Debug for TargetKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TargetKey")
            .field("doc", &Weak::as_ptr(&self.doc))
            .field("unit", &self.unit)
            .field("span", &self.span)
            .finish()
    }
}

impl PartialEq for TargetKey {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.doc, &other.doc) && self.unit == other.unit && self.span == other.span
    }
}
impl Eq for TargetKey {}
impl Hash for TargetKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Weak::as_ptr(&self.doc).hash(state);
        self.unit.hash(state);
        self.span.hash(state);
    }
}

/// One group per written target, even when its map has gaps. Popup limits count groups,
/// not individual mapped Verses; separate written targets are never sorted or merged.
pub type Targets = Vec<PassageList>;

/// Each reference's targets in the Standard versification, worked out on a worker.
#[derive(Default)]
pub struct TargetCache {
    queries: Queries<Targets, TargetKey>,
}

impl TargetCache {
    /// Tests: a cache whose worker runs nothing until [`TargetCache::release`].
    #[cfg(any(test, feature = "test-support"))]
    pub fn held() -> Self {
        let mut cache = Self::default();
        cache.queries.jobs = JobQueue::inline();
        cache.queries.held = true;
        cache
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn release(&mut self) {
        self.queries.held = false;
    }

    pub fn get(&mut self, key: TargetKey) -> Option<Result<Arc<Targets>, String>> {
        self.queries.get_key(key, |key| {
            let doc = key.doc.upgrade().ok_or("The Resource was closed")?;
            Ok(targets(&doc, key.unit, key.span))
        })
    }
}

/// What the Cross-references Tool and the reference popups have asked for, and what came
/// back.
#[derive(Default)]
pub struct References {
    pub groups: Queries<Vec<ReferenceGroup>>,
    pub targets: TargetCache,
    pub pending_clicks: BTreeMap<TabId, (TargetKey, bool)>,
    pub previews: Queries<BiblePreview>,
    pub snippets: SnippetCache,
    pub preview_text: Arc<std::sync::Mutex<cross_references::BiblePreviewCache>>,
    library_key: Vec<(String, u32, String, std::path::PathBuf)>,
    pub pending_navigation: BTreeMap<TabId, Verse>,
    /// The Atlas's places, per Passage (#150).
    places: Queries<Vec<obs_engine::MapPlace>>,
    /// The Timeline's Eras, Lifespans and Events (#185): one for the library.
    timeline: Queries<obs_engine::Timeline, ()>,
}

impl References {
    /// Keep only the clicks and jumps still waiting for Tabs in `live`; the others' Tabs are
    /// gone, or the Workspace they were made in was replaced (a Layout or the Last session
    /// restored, whose Tabs may take the same ids, #259).
    pub fn retain_tabs(&mut self, live: &[TabId]) {
        self.pending_clicks.retain(|t, _| live.contains(t));
        self.pending_navigation.retain(|t, _| live.contains(t));
    }

    pub fn refresh(&mut self, library: &Library) {
        let key = library
            .entries()
            .iter()
            .map(|e| {
                (
                    e.manifest.resource_id.clone(),
                    e.manifest.revision,
                    e.manifest.content_hash.clone(),
                    e.path.clone(),
                )
            })
            .collect::<Vec<_>>();
        if key != self.library_key {
            self.library_key = key;
            self.groups.clear();
            self.previews.clear();
            self.places.clear();
            self.timeline.clear();
        }
    }

    /// Tests: hold the Cross-references, places and Timeline queries (#223's loading
    /// states).
    #[cfg(any(test, feature = "test-support"))]
    pub fn hold(&mut self) {
        self.groups.hold();
        self.places.hold();
        self.timeline.hold();
    }

    /// Tests: whether a Cross-references, preview, places or Timeline query is still
    /// running on its worker (held ones are not running).
    #[cfg(any(test, feature = "test-support"))]
    pub fn queries_running(&self) -> bool {
        self.groups.is_running()
            || self.previews.is_running()
            || self.places.is_running()
            || self.timeline.is_running()
    }

    /// Tests: fail the held queries with `why` (#223's error states).
    #[cfg(any(test, feature = "test-support"))]
    pub fn fail_held(&mut self, why: &str) {
        self.groups.fail_pending(why);
        self.places.fail_pending(why);
        self.timeline.fail_pending(why);
    }

    /// Retry (#223): forget the Cross-references, places and Timeline that failed to load.
    pub fn retry_failed(&mut self) {
        self.groups.forget_failures();
        self.previews.forget_failures();
        self.places.forget_failures();
        self.timeline.forget_failures();
    }

    /// The Timeline of the library's People & places indexes (#185); `None` while it is read
    /// on a worker.
    pub fn timeline(
        &mut self,
        library: &Library,
    ) -> Option<Result<Arc<obs_engine::Timeline>, String>> {
        let library = library.clone();
        self.timeline
            .get_key((), move |()| obs_engine::timeline::read_timeline(&library))
    }

    /// The places the library's People & places indexes list in `passage`, with their
    /// locations (the Atlas, #150); `None` while the query runs on a worker.
    pub fn places(
        &mut self,
        library: &Library,
        directory: Arc<obs_engine::factbook::DirectoryCache>,
        passage: Passage,
    ) -> Option<Result<Arc<Vec<obs_engine::MapPlace>>, String>> {
        self.places.get(library, passage, move |library, passage| {
            obs_engine::atlas::passage_places(library, &directory, passage)
        })
    }
}

/// Native translation runs only on the worker. Scan map entries once per written target,
/// rather than linearly searching the entire map for every Verse of a large Passage.
pub(crate) fn targets(doc: &ReadingDoc, unit: usize, span: usize) -> Targets {
    let Some(span) = doc.units.get(unit).and_then(|u| u.spans.get(span)) else {
        return vec![];
    };
    match &span.kind {
        SpanKind::Xref { targets } => standard_targets(doc, targets, false),
        SpanKind::ScriptureRef { targets } => standard_targets(doc, targets, true),
        _ => vec![],
    }
}

/// A reference's written targets in the Standard versification: `native` ones are read in
/// the Bible's own numbering and go through its Verse map (a Scripture reference in its
/// text, ADR 0002); others already are Standard (a Cross-reference).
pub fn standard_targets(doc: &ReadingDoc, written: &PassageList, native: bool) -> Targets {
    let map = if native { doc.verse_map.as_ref() } else { None };
    written
        .iter()
        .map(|p| {
            let Some(map) = map else {
                return vec![*p].into();
            };
            map.entries()
                .iter()
                .filter_map(|entry| {
                    let end = Verse::new(entry.verse.book, entry.verse.chapter, entry.last);
                    (entry.verse <= p.end() && p.start() <= end)
                        .then_some(entry.standard)
                        .flatten()
                })
                .collect::<PassageList>()
                .merged(&Standard)
        })
        .collect()
}

#[cfg(test)]
#[path = "reference_data_tests.rs"]
mod tests;
