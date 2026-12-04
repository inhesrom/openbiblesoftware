//! The Atlas's places, the Timeline and the Cross-references Tool's groups, read on a worker
//! (#150, #185, #392, #468): the egui Shell's `References::places`, `References::timeline` and
//! `References::groups` query caches. A frame that asks for what is
//! not read yet only submits the read and draws the loading state; the result is kept until
//! the library changes (or, failed, until Retry). Not the Session's job queue, so the one
//! `poll_imports` a frame is untouched: each cache has its own queue, a worker thread when the
//! Session's jobs run on threads, else (the tests') inline, one read run an ask.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::sync::Arc;

use obs_engine::cross_references::ReferenceGroup;
use obs_engine::factbook::DirectoryCache;
use obs_engine::{JobEventKind, JobId, JobQueue, Library, MapPlace, Timeline};
use obs_scripture::Passage;

/// The most reads waiting at once (the egui query cache's).
const PENDING: usize = 32;
/// The most results kept: past it they are all forgotten (the egui query cache's).
const KEPT: usize = 256;

/// One query cache: results by key, read on its own queue (the egui `Queries`).
struct Queries<T, K> {
    jobs: Option<JobQueue>,
    pending: BTreeMap<JobId, K>,
    ready: HashMap<K, Result<Arc<T>, String>>,
    /// Tests and the gallery: an inline queue runs nothing (a query stays pending).
    held: bool,
    /// How many reads were submitted.
    reads: usize,
}

impl<T, K> Default for Queries<T, K> {
    fn default() -> Self {
        Self {
            jobs: None,
            pending: BTreeMap::new(),
            ready: HashMap::new(),
            held: false,
            reads: 0,
        }
    }
}

impl<T: Send + 'static, K: Clone + Eq + Hash + Send + 'static> Queries<T, K> {
    fn clear(&mut self) {
        if let Some(jobs) = &self.jobs {
            for id in self.pending.keys() {
                jobs.cancel(*id);
            }
        }
        self.pending.clear();
        self.ready.clear();
    }

    /// Forget the queries that failed, so the next ask runs them again (Retry, #223).
    fn forget_failures(&mut self) {
        self.ready.retain(|_, r| r.is_ok());
    }

    /// Whether a read is waiting.
    fn is_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// `key`'s result, or `None` while `query` runs for it (submitted here when it is not
    /// waiting already).
    fn get(
        &mut self,
        key: K,
        threaded: bool,
        query: impl FnOnce(K) -> Result<T, String> + Send + 'static,
    ) -> Option<Result<Arc<T>, String>> {
        let jobs = self.jobs.get_or_insert_with(|| {
            if threaded {
                JobQueue::threaded(1)
            } else {
                JobQueue::inline()
            }
        });
        if !jobs.is_threaded() && !self.held {
            jobs.pump(1);
        }
        for event in jobs.drain_events() {
            if !event.kind.is_terminal() {
                continue;
            }
            let Some(done) = self.pending.remove(&event.id) else {
                continue;
            };
            let result = match event.kind {
                JobEventKind::Finished(value) => value
                    .downcast::<T>()
                    .map(|v| Arc::new(*v))
                    .map_err(|_| "Unexpected result".to_string()),
                JobEventKind::Failed(e) => Err(e),
                _ => continue,
            };
            if self.ready.len() >= KEPT {
                self.ready.clear();
            }
            self.ready.insert(done, result);
        }
        if let Some(found) = self.ready.get(&key) {
            return Some(found.clone());
        }
        if self.pending.len() < PENDING && !self.pending.values().any(|k| *k == key) {
            let asked = key.clone();
            let id = jobs.submit_fn("Tool query", move |_| query(asked));
            self.pending.insert(id, key);
            self.reads += 1;
        }
        None
    }

    /// Tests and the gallery: run nothing until let go (a query stays pending).
    fn hold(&mut self, hold: bool) {
        self.held = hold;
    }

    /// Tests and the gallery: every waiting query fails with `why`, as a worker reporting an
    /// error would.
    fn fail_pending(&mut self, why: &str) {
        for (id, key) in std::mem::take(&mut self.pending) {
            if let Some(jobs) = &self.jobs {
                jobs.cancel(id);
            }
            self.ready.insert(key, Err(why.to_string()));
        }
    }
}

/// The Atlas's places per Passage, the library's Timeline and the Cross-references per Passage,
/// kept until the library changes.
#[derive(Default)]
pub struct ToolQueries {
    places: Queries<Vec<MapPlace>, Passage>,
    timeline: Queries<Timeline, ()>,
    /// The Cross-references Tool's groups (#468), by the Passage it shows.
    groups: Queries<Vec<ReferenceGroup>, Passage>,
    /// The library the results were read from.
    library_key: LibraryKey,
}

/// The library some results were read from: each Resource's id, revision, content and file
/// (the egui `References::refresh`'s key). Another means they are read again.
#[derive(Default)]
pub(crate) struct LibraryKey(Vec<(String, u32, String, std::path::PathBuf)>);

impl LibraryKey {
    /// Whether `library` is another than the one last seen; it is the one seen now.
    pub(crate) fn changed(&mut self, library: &Library) -> bool {
        let same = self.0.len() == library.entries().len()
            && (self.0.iter()).zip(library.entries()).all(|(k, e)| {
                k.0 == e.manifest.resource_id
                    && k.1 == e.manifest.revision
                    && k.2 == e.manifest.content_hash
                    && k.3 == e.path
            });
        if !same {
            self.0 = (library.entries().iter())
                .map(|e| {
                    (
                        e.manifest.resource_id.clone(),
                        e.manifest.revision,
                        e.manifest.content_hash.clone(),
                        e.path.clone(),
                    )
                })
                .collect();
        }
        !same
    }
}

impl ToolQueries {
    /// The places the library's People & places indexes list in `passage`, with their
    /// locations (the Atlas), or `None` while they are read.
    pub fn places(
        &mut self,
        library: &Library,
        directory: Arc<DirectoryCache>,
        passage: Passage,
        threaded: bool,
    ) -> Option<Result<Arc<Vec<MapPlace>>, String>> {
        let library = library.clone();
        self.places.get(passage, threaded, move |p| {
            obs_engine::atlas::passage_places(&library, &directory, p)
        })
    }

    /// The Timeline of the library's People & places indexes, or `None` while it is read.
    pub fn timeline(
        &mut self,
        library: &Library,
        threaded: bool,
    ) -> Option<Result<Arc<Timeline>, String>> {
        let library = library.clone();
        self.timeline.get((), threaded, move |()| {
            obs_engine::timeline::read_timeline(&library)
        })
    }

    /// The library's Cross-references from `passage`, grouped by source Verse (the
    /// Cross-references Tool, the egui `References::groups`), or `None` while they are read.
    pub fn cross_references(
        &mut self,
        library: &Library,
        passage: Passage,
        threaded: bool,
    ) -> Option<Result<Arc<Vec<ReferenceGroup>>, String>> {
        let library = library.clone();
        self.groups.get(passage, threaded, move |p| {
            obs_engine::cross_references::library_references(&library, p)
        })
    }

    /// The Timeline as last read, if it was read and not since forgotten (tests).
    pub fn timeline_read(&self) -> Option<Arc<Timeline>> {
        self.timeline
            .ready
            .get(&())
            .and_then(|r| r.as_ref().ok())
            .cloned()
    }

    /// Whether a read is waiting (a frame more picks it up).
    pub fn is_pending(&self) -> bool {
        self.places.is_pending() || self.timeline.is_pending() || self.groups.is_pending()
    }

    /// How many reads were submitted (tests: none once each is read).
    pub fn reads(&self) -> usize {
        self.places.reads + self.timeline.reads + self.groups.reads
    }

    /// Once a frame, after its job poll: start again if the library changed (a Resource added,
    /// removed or replaced; the egui `References::refresh`).
    pub(crate) fn begin_frame(&mut self, library: &Library) {
        if !self.library_key.changed(library) {
            return;
        }
        self.places.clear();
        self.timeline.clear();
        self.groups.clear();
    }

    /// Retry (#223): forget the places, the Timeline and the Cross-references that failed to
    /// load.
    pub fn forget_failures(&mut self) {
        self.places.forget_failures();
        self.timeline.forget_failures();
        self.groups.forget_failures();
    }

    /// Tests and the gallery: hold the queries (a loading state) or let them go.
    pub fn hold(&mut self, hold: bool) {
        self.places.hold(hold);
        self.timeline.hold(hold);
        self.groups.hold(hold);
    }

    /// Tests and the gallery: fail the held queries with `why` (an error state).
    pub fn fail_held(&mut self, why: &str) {
        self.places.fail_pending(why);
        self.timeline.fail_pending(why);
        self.groups.fail_pending(why);
    }
}

impl crate::Shell {
    /// The Atlas's, the Timeline's and the Cross-references Tool's reads (#392, #468).
    pub fn tool_queries(&self) -> &ToolQueries {
        &self.tool_queries
    }

    /// Tests and the gallery: the Atlas's, the Timeline's and the Cross-references Tool's
    /// reads, to hold or fail.
    pub fn tool_queries_mut(&mut self) -> &mut ToolQueries {
        &mut self.tool_queries
    }
}
