//! Visual filters (#211) in a GPUI reading pane: the words of each visible block that a Tab's
//! filters match, found on a worker thread and drawn in the filters' looks (the egui app's
//! `filters.rs`, without egui).
//!
//! On `master` the painter is in `obs-ui-egui`; `obs-reading` takes it over with #376 (PR
//! #438), and this copy then gives way to `obs_reading::filters`. A pane whose matches are
//! still being found asks for another frame ([`FilterPainter::is_pending`]) instead of being
//! woken by the worker.
//!
//! - Matching is [`obs_engine::block_hits`] (the Search query read Verse by Verse, or
//!   paragraph by paragraph outside Bibles, as the Search Tool reads it, on the block's text
//!   and Tagged words, with the documents around the block a `WITHIN n` query reads). A pane
//!   asks for the blocks it shows and a few on either side;
//!   each block is matched once per set of filters and kept while it is near the view.
//! - Each block's match rectangles are taken from its layout once (and again only when it is
//!   laid out again), so a scrolling frame only moves them.
//! - A match carries its filter's [`obs_engine::StyleAppearance`]: the painter resolves its
//!   colour from the Page tone's palette each frame, so a theme switch needs no relayout.
//! - Strong's alignment (ADR 0017): a Bible's Tagged words without the Morphology or Lemma a
//!   `@…` or `lemma:` term asks for (KJV+Strong's) take it from the first original-language
//!   Bible in Preferred order that has each Verse ([`OriginalBible`]), loaded on the worker
//!   the first time it is needed.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use obs_engine::{
    AlignedWords, DocumentSlice, FilterMatcher, StyleAppearance, VisualFilter, block_hits,
    paragraph_slices,
};
use obs_layout::LaidBlock;
use obs_model::{ResourceType, SpanKind};
use obs_scripture::{Passage, StrongsLanguage, Testament, Verse};

use obs_reading::{DocPos, ReadingDoc, ReadingView};

/// One Visual filter's matches in view: its look, and the rectangles of its words in text
/// coordinates (as [`obs_reading::range_rects`] gives them).
pub type FilterRects = (obs_engine::StyleAppearance, Vec<[f32; 4]>);

/// Blocks matched beyond each end of the view, so text scrolled into view is ready.
const READ_AHEAD_BLOCKS: usize = 4;

/// An original-language Bible the filters align through.
pub struct OriginalBible {
    pub language: StrongsLanguage,
    /// Its `.obr`, loaded on the worker when not given loaded.
    pub path: Option<PathBuf>,
    doc: OnceLock<Option<Arc<ReadingDoc>>>,
}

impl OriginalBible {
    pub fn new(
        language: StrongsLanguage,
        path: Option<PathBuf>,
        loaded: Option<Arc<ReadingDoc>>,
    ) -> Self {
        let doc = OnceLock::new();
        if loaded.is_some() {
            let _ = doc.set(loaded);
        }
        Self {
            language,
            path,
            doc,
        }
    }

    /// Its text, loaded the first time (none when it cannot be read).
    fn doc(&self) -> Option<&Arc<ReadingDoc>> {
        self.doc
            .get_or_init(|| {
                let path = self.path.as_ref()?;
                ReadingDoc::open(path).ok().map(Arc::new)
            })
            .as_ref()
    }

    /// The morphemes of each Tagged word of its Verses at a Standard Passage, in order, less
    /// those in the Verses' headings (which no term reads: [`obs_model::overlaps_heading`]):
    /// none when it lacks the Passage or tags none of it.
    fn words_at(&self, standard: Passage) -> AlignedWords {
        let Some(doc) = self.doc() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for i in doc.verses_for_standard(standard) {
            let (Some(v), Some(unit)) = (
                doc.verses.get(i),
                doc.verse_unit(i).and_then(|u| doc.units.get(u)),
            ) else {
                continue;
            };
            let headings = unit.heading_ranges();
            for s in &unit.spans {
                if let SpanKind::TaggedWord { parts } = &s.kind
                    && v.start <= s.start
                    && s.end <= v.end
                    && !parts.is_empty()
                    && !obs_model::overlaps_heading(&headings, &(s.start as usize..s.end as usize))
                {
                    out.push(parts.clone());
                }
            }
        }
        out
    }
}

/// What a pane's filters are matched with, shared by every job for one set of filters.
pub struct FilterSource {
    filters: Vec<VisualFilter>,
    /// Lexicons for `lemma:` terms typed in transliteration.
    lexicons: Vec<PathBuf>,
    /// Original-language Bibles in Preferred order.
    originals: Vec<OriginalBible>,
    matchers: OnceLock<Vec<FilterMatcher>>,
}

impl FilterSource {
    pub fn new(
        filters: Vec<VisualFilter>,
        lexicons: Vec<PathBuf>,
        originals: Vec<OriginalBible>,
    ) -> Self {
        Self {
            filters,
            lexicons,
            originals,
            matchers: OnceLock::new(),
        }
    }

    /// The filters compiled (a filter that no longer compiles is left out).
    fn matchers(&self) -> &[FilterMatcher] {
        self.matchers.get_or_init(|| {
            let lookup = LexiconLookup(&self.lexicons);
            self.filters
                .iter()
                .filter_map(|f| FilterMatcher::new(f, &lookup).ok())
                .collect()
        })
    }

    /// The original-language words at a Standard Passage: from the first Bible in Preferred
    /// order in its Testament's language that has them.
    fn aligned(&self, standard: Passage) -> AlignedWords {
        let language = match standard.start().book.testament() {
            Testament::Old => StrongsLanguage::Hebrew,
            Testament::New => StrongsLanguage::Greek,
        };
        for o in self.originals.iter().filter(|o| o.language == language) {
            let words = o.words_at(standard);
            if !words.is_empty() {
                return words;
            }
        }
        Vec::new()
    }
}

/// `lemma:` transliterations through the Lexicons' transliteration index.
struct LexiconLookup<'a>(&'a [PathBuf]);

impl obs_search::LemmaLookup for LexiconLookup<'_> {
    fn lemmas_for_transliteration(&self, translit: &str) -> Vec<String> {
        use obs_store::ResourceStore;
        let mut out = Vec::new();
        for path in self.0 {
            if let Ok(reader) = obs_store::ObrReader::open(path)
                && let Ok(found) = reader.lemmas_for_transliteration(translit)
            {
                out.extend(found);
            }
        }
        out
    }
}

/// Matching jobs, run one at a time on their own thread.
type Work = Box<dyn FnOnce() + Send>;

fn worker() -> Option<Sender<Work>> {
    static WORKER: OnceLock<Mutex<Option<Sender<Work>>>> = OnceLock::new();
    WORKER
        .get_or_init(|| Mutex::new(spawn_worker()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

fn spawn_worker() -> Option<Sender<Work>> {
    let (tx, rx) = channel::<Work>();
    std::thread::Builder::new()
        .name("obs-filters".into())
        .spawn(move || {
            while let Ok(work) = rx.recv() {
                work();
            }
        })
        .ok()
        .map(|_| tx)
}

fn submit(work: Work) {
    match worker() {
        Some(tx) => {
            if let Err(e) = tx.send(work) {
                (e.0)();
            }
        }
        None => work(),
    }
}

/// The documents a filter reads `bytes` of unit `unit` of `doc` against, and up to `context`
/// more of the unit's on either side (for `WITHIN n`), in order: in a Bible its Verses, with
/// their Standard Passages; elsewhere its paragraphs.
fn document_slices(
    doc: &ReadingDoc,
    unit: usize,
    bytes: &std::ops::Range<usize>,
    context: usize,
) -> Vec<DocumentSlice> {
    if doc.manifest.resource_type != ResourceType::Bible {
        return doc
            .units
            .get(unit)
            .map(|u| paragraph_slices(u, bytes.clone(), context))
            .unwrap_or_default();
    }
    let in_unit: Vec<usize> = (0..doc.verses.len())
        .filter(|&i| doc.verse_unit(i) == Some(unit))
        .collect();
    let inside = |i: usize| {
        let v = &doc.verses[i];
        (v.start as usize) < bytes.end && bytes.start < v.end as usize
    };
    let (Some(first), Some(last)) = (
        in_unit.iter().position(|&i| inside(i)),
        in_unit.iter().rposition(|&i| inside(i)),
    ) else {
        return Vec::new();
    };
    let wanted = first.saturating_sub(context)
        ..last
            .saturating_add(context)
            .saturating_add(1)
            .min(in_unit.len());
    let mut out = Vec::new();
    for &i in &in_unit[wanted] {
        let v = &doc.verses[i];
        let range = v.start as usize..v.end as usize;
        let standard = match &doc.verse_map {
            Some(map) => map.to_standard(v.verse),
            None => Passage::new(
                v.verse,
                Verse::new(v.verse.book, v.verse.chapter, v.last.max(v.verse.verse)),
            )
            .ok(),
        };
        out.push(DocumentSlice {
            range,
            standard,
            book: Some(v.verse.book),
        });
    }
    out
}

/// One match in a block: the look it is drawn in and the bytes it covers.
pub type BlockMatch = (StyleAppearance, DocPos, DocPos);

/// What `source`'s filters match in block `index` of `doc`: each match's look and bytes.
pub fn block_matches(doc: &ReadingDoc, index: usize, source: &FilterSource) -> Vec<BlockMatch> {
    let matchers = source.matchers();
    let Some(block) = doc.blocks.get(index) else {
        return Vec::new();
    };
    let Some(unit) = doc.units.get(block.unit) else {
        return Vec::new();
    };
    if matchers.is_empty() {
        return Vec::new();
    }
    let range = block.source.range.clone();
    let context = matchers
        .iter()
        .map(FilterMatcher::context_documents)
        .max()
        .unwrap_or(0);
    let documents = document_slices(doc, block.unit, &range, context);
    // Whatever its language: only its Tagged words that lack the Morphology or Lemma a term
    // asks for are aligned, the others read by their own tags.
    let align = doc.manifest.resource_type == ResourceType::Bible
        && !documents.is_empty()
        && matchers.iter().any(FilterMatcher::needs_alignment)
        && doc.has_tagged_words();
    let mut original = |p: Passage| source.aligned(p);
    block_hits(matchers, unit, range, &documents, align, &mut original)
        .into_iter()
        .filter_map(|h| {
            let m = matchers.get(h.filter)?;
            let at = |byte| DocPos {
                unit: block.unit,
                byte,
            };
            Some((m.appearance, at(h.range.start), at(h.range.end)))
        })
        .collect()
}

/// A block's matches, for one generation of a painter's filters.
type Reply = (u64, usize, Arc<Vec<BlockMatch>>);

/// One pane's Visual filters: the matches of each block found so far, and those being found.
pub struct FilterPainter {
    /// What the matches are for (the filters, the Bibles aligned through, the document).
    key: Option<u64>,
    source: Option<Arc<FilterSource>>,
    done: HashMap<usize, Arc<Vec<BlockMatch>>>,
    /// Each block's match rectangles (its top at 0), for the layout they were taken from. The
    /// `Weak` holds that layout's allocation, so a relayout (new width, Text settings or
    /// interlinear lines) can never be given its address and pass for it.
    rects: HashMap<usize, (Weak<LaidBlock>, Arc<Vec<FilterRects>>)>,
    pending: HashSet<usize>,
    /// Bumped by each new key, so replies for an older one are dropped.
    generation: u64,
    /// Blocks drawn last time [`Self::marks`] ran whose matches were not found yet.
    missing: usize,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
}

impl Default for FilterPainter {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            key: None,
            source: None,
            done: HashMap::new(),
            rects: HashMap::new(),
            pending: HashSet::new(),
            generation: 0,
            missing: 0,
            tx,
            rx,
        }
    }
}

impl std::fmt::Debug for FilterPainter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilterPainter")
            .field("key", &self.key)
            .field("done", &self.done.len())
            .field("pending", &self.pending.len())
            .finish()
    }
}

impl FilterPainter {
    /// Match with `wanted`'s source (none: no filters) when its key differs from the one
    /// matched so far; otherwise keep what was found.
    pub fn set(&mut self, wanted: Option<(u64, FilterSource)>) {
        let key = wanted.as_ref().map(|(k, _)| *k);
        if self.key == key {
            return;
        }
        self.key = key;
        self.generation += 1;
        self.done.clear();
        self.rects.clear();
        self.pending.clear();
        self.source = wanted.map(|(_, source)| Arc::new(source));
    }

    /// Whether some block's matches are still being found.
    pub fn is_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// How many blocks in view were drawn without their matches the last time.
    pub fn missing(&self) -> usize {
        self.missing
    }

    /// The rectangles of every match in the blocks in view (a viewport `height` tall), in
    /// text coordinates, asking for the matches of the blocks not matched yet and of a few
    /// beyond the view. While some are being found, [`Self::is_pending`] says so (the pane asks
    /// for another frame). A block's rectangles are worked out once for each layout of it, so
    /// scrolling only moves them.
    pub fn rects(&mut self, view: &ReadingView, height: f32) -> Vec<FilterRects> {
        for (generation, block, found) in self.rx.try_iter() {
            if generation == self.generation {
                self.pending.remove(&block);
                self.done.insert(block, found);
            }
        }
        self.missing = 0;
        let Some(source) = self.source.clone() else {
            return Vec::new();
        };
        let shown = view.laid_in_view(height);
        let (Some(first), Some(last)) = (shown.first().map(|s| s.0), shown.last().map(|s| s.0))
        else {
            return Vec::new();
        };
        let blocks = view.doc.blocks.len();
        let around =
            first.saturating_sub(READ_AHEAD_BLOCKS)..(last + 1 + READ_AHEAD_BLOCKS).min(blocks);
        // The blocks in view first, then the ones around them.
        let order = shown
            .iter()
            .map(|s| s.0)
            .chain(around.filter(|i| !(first..=last).contains(i)));
        for block in order {
            if self.done.contains_key(&block) || !self.pending.insert(block) {
                continue;
            }
            let doc = Arc::clone(&view.doc);
            let source = Arc::clone(&source);
            let tx = self.tx.clone();
            let generation = self.generation;
            submit(Box::new(move || {
                let found = Arc::new(block_matches(&doc, block, &source));
                let _ = tx.send((generation, block, found));
            }));
        }
        // Keep only the blocks near the view: a whole Bible's matches are never held.
        let keep = first.saturating_sub(4 * READ_AHEAD_BLOCKS)..last + 1 + 4 * READ_AHEAD_BLOCKS;
        self.done.retain(|i, _| keep.contains(i));
        self.rects.retain(|i, _| keep.contains(i));
        let mut out = Vec::new();
        for (index, top, laid) in &shown {
            let Some(found) = self.done.get(index) else {
                self.missing += 1;
                continue;
            };
            let rects = match self.rects.get(index) {
                Some((l, r)) if std::ptr::eq(l.as_ptr(), Arc::as_ptr(laid)) => Arc::clone(r),
                _ => {
                    let ranges: Vec<(DocPos, DocPos)> =
                        found.iter().map(|(_, a, b)| (*a, *b)).collect();
                    let rects =
                        obs_reading::selection::block_range_rects(&view.doc, *index, laid, &ranges);
                    let r: Arc<Vec<FilterRects>> = Arc::new(
                        found
                            .iter()
                            .zip(rects)
                            .map(|((look, _, _), rects)| (*look, rects))
                            .collect(),
                    );
                    self.rects
                        .insert(*index, (Arc::downgrade(laid), Arc::clone(&r)));
                    r
                }
            };
            out.extend(rects.iter().map(|(look, rects)| {
                (
                    *look,
                    rects
                        .iter()
                        .map(|[x0, y0, x1, y1]| [*x0, y0 + top, *x1, y1 + top])
                        .collect(),
                )
            }));
        }
        out
    }
}

/// What Tab `tab`'s Visual filters (#211) are matched with, and a key that changes when any
/// of it does (the filters, the Lexicons and the original-language Bibles, and their
/// revisions): none when the Tab shows no filter. The egui Shell's `filter_source`; the
/// original-language Bibles are read on the worker the first time a block needs them.
pub fn source_for(
    session: &obs_engine::Session,
    tab: obs_engine::TabId,
) -> Option<(u64, FilterSource)> {
    use std::hash::{Hash, Hasher};
    let filters = session.tab_visual_filters(tab);
    if filters.is_empty() {
        return None;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    session.visual_filters_revision().hash(&mut h);
    for f in &filters {
        f.id.hash(&mut h);
    }
    let library = &session.library;
    let mut lexicons = Vec::new();
    for e in library.of_type(ResourceType::Lexicon) {
        (&e.manifest.resource_id, e.manifest.revision).hash(&mut h);
        lexicons.push(e.path.clone());
    }
    let mut originals = Vec::new();
    for e in library.of_type(ResourceType::Bible) {
        let language = [StrongsLanguage::Hebrew, StrongsLanguage::Greek]
            .into_iter()
            .find(|l| obs_engine::key_words::is_original_language(&e.manifest.language, *l));
        let Some(language) = language else {
            continue;
        };
        (&e.manifest.resource_id, e.manifest.revision).hash(&mut h);
        originals.push(OriginalBible::new(language, Some(e.path.clone()), None));
    }
    Some((h.finish(), FilterSource::new(filters, lexicons, originals)))
}

/// What a filter finds, as its Filters menu row's tooltip says: its query or the marked text
/// (or both), and the Passages it is limited to (the egui `finds`).
pub fn finds(f: &obs_engine::VisualFilter) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !f.query.trim().is_empty() {
        parts.push(f.query.trim().to_string());
    }
    if let Some(m) = f.marked {
        parts.push(format!("text marked as {}", m.label()));
    }
    let mut out = parts.join(" or ");
    if !f.scope.trim().is_empty() {
        out.push_str(&format!(" · in {}", f.scope.trim()));
    }
    out
}

/// The Filters button's accessible name and its menu's heading.
pub const FILTERS_IN_TAB: &str = "Visual filters in this Tab";

/// Why the Filters menu's Visual filters cannot open yet.
pub const FILTERS_WINDOW_NOT_YET: &str = "The Visual filters window arrives with #396";

/// The Filters button's label: how many filters the Tab shows.
pub fn filters_label(shown: usize) -> String {
    match shown {
        0 => "Filters".to_string(),
        n => format!("Filters {n}"),
    }
}

impl crate::workspace::TabView {
    /// A Resource Tab's Filters button (#211), as the egui Shell's `filters_menu`: it reads how
    /// many filters the Tab shows, and opens [`Self::filters_menu`] under it. In a narrow Panel
    /// it wraps to the header's second line with the other controls (#303).
    pub(crate) fn filters_button(
        &mut self,
        look: &crate::theme::Look,
        cx: &mut gpui_kit::Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        use crate::components::WithTip as _;
        use gpui_kit::prelude::*;
        use gpui_kit::{FontWeight, deferred, div, px};
        let shell = self.shell.upgrade()?;
        let session = shell.read(cx).session();
        let t = session.workspace.tab(self.tab)?;
        if !matches!(t.kind, obs_engine::TabKind::Resource(_)) {
            return None;
        }
        let shown = session.tab_visual_filters(self.tab).len();
        let tab = self.tab;
        let button =
            crate::components::counting_button(("filters", tab.0), filters_label(shown), look)
                .accessibility_label(FILTERS_IN_TAB)
                .text_size(px(look.pt(crate::tokens::text::SMALL)))
                .when(shown > 0, |b| b.font_weight(FontWeight::SEMIBOLD))
                .with_tip("Visual filters: colour the words that match a search")
                .track_focus(&self.filters_opener)
                .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                    this.pressed_opener = Some(crate::workspace::HeaderMenu::Filters);
                }))
                .on_click(cx.listener(|this, _, window, cx| {
                    let opener = this.filters_opener.clone();
                    this.toggle_menu(crate::workspace::HeaderMenu::Filters, opener, window, cx);
                }));
        let menu = (self.open_menu() == Some(crate::workspace::HeaderMenu::Filters))
            .then(|| self.filters_menu(look, cx))
            .flatten();
        Some(
            div()
                .relative()
                .flex_none()
                .child(button)
                .children(menu.map(|m| {
                    div().absolute().top_full().left_0().child(
                        deferred(gpui_kit::anchored().snap_to_window().child(m)).with_priority(1),
                    )
                }))
                .into_any_element(),
        )
    }

    /// The Filters menu: each Visual filter with its swatch and a switch that shows or hides
    /// it in this Tab (`tab.visual_filter`), then Visual filters, which opens the window that
    /// makes and edits them (`view.visual_filters`, #396), as the egui Shell's `filters_items`.
    fn filters_menu(
        &mut self,
        look: &crate::theme::Look,
        cx: &mut gpui_kit::Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
        use gpui_kit::prelude::*;
        use gpui_kit::{SharedString, div, px};
        use serde_json::json;
        let shell = self.shell.upgrade()?;
        let (filters, shown, palette) = {
            let s = shell.read(cx);
            let session = s.session();
            let shown: Vec<String> = session
                .tab_visual_filters(self.tab)
                .into_iter()
                .map(|f| f.id)
                .collect();
            (
                session.visual_filters().to_vec(),
                shown,
                crate::reading::palette_for(session, look),
            )
        };
        let tab = self.tab;
        let ch = look.chrome;
        // Visual filters is unable until its window (#396): the keyboard goes round the
        // filters only.
        self.menu_len = filters.len();
        let mut m = crate::components::menu(FILTERS_IN_TAB, look)
            .occlude()
            .gap(px(look.pt(crate::tokens::space::XXS)))
            .child(
                div()
                    .px(px(look.pt(crate::tokens::space::M)))
                    .text_size(px(look.pt(crate::tokens::text::SMALL)))
                    .text_color(crate::tokens::rgba(ch.muted))
                    .child(FILTERS_IN_TAB),
            );
        for (i, f) in filters.iter().enumerate() {
            let on = shown.contains(&f.id);
            let id = f.id.clone();
            let focus = self.menu_item(i, cx);
            let tip: SharedString = finds(f).into();
            m = m.child(
                div()
                    .id(SharedString::from(format!("filter-row-{}-{}", tab.0, f.id)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(crate::tokens::space::S)))
                    .px(px(look.pt(crate::tokens::space::XS)))
                    .tooltip(move |_, cx| crate::components::tip_view(tip.clone(), cx))
                    // As wide as a large icon, as tall as an icon, as egui's.
                    .child(
                        crate::annotate::swatch(
                            &f.appearance(),
                            &palette,
                            (
                                look.pt(crate::tokens::size::ICON_LARGE),
                                look.pt(crate::tokens::size::ICON),
                            ),
                            look,
                        )
                        .test_alt_text(crate::annotate::SWATCH_ALT),
                    )
                    .child(
                        crate::components::toggle(
                            SharedString::from(format!("filter-{}-{}", tab.0, f.id)),
                            on,
                            f.name.clone(),
                            look,
                            {
                                let this = cx.entity().downgrade();
                                move |on, _, window, cx| {
                                    let id = id.clone();
                                    let _ = this.update(cx, |this, cx| {
                                        // Closes its menu, as the egui toggle does.
                                        this.close_menu(window, cx);
                                        this.run_focused(
                                            cx,
                                            "tab.visual_filter",
                                            json!({ "tab": tab.0, "id": id, "on": on }),
                                        );
                                    });
                                }
                            },
                        )
                        .track_focus(&focus),
                    ),
            );
        }
        if filters.is_empty() {
            m = m.child(
                div()
                    .px(px(look.pt(crate::tokens::space::M)))
                    .child("No Visual filters yet."),
            );
        }
        m = m
            .child(
                div()
                    .h(px(crate::tokens::stroke::HAIR))
                    .bg(crate::tokens::rgba(ch.rule)),
            )
            .child(crate::menus::why_disabled(
                crate::components::menu_item(
                    ("visual-filters", tab.0),
                    "Visual filters",
                    None,
                    look,
                )
                .disabled(true)
                .text_color(crate::tokens::rgba(ch.muted)),
                FILTERS_WINDOW_NOT_YET.to_string(),
            ));
        Some(self.menu_frame(m, cx).test_support().into_any_element())
    }
}
