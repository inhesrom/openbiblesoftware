//! Scripture references in a reading pane (#381): what a reference span points at in the
//! Standard versification, and the preview shown while the pointer is on it (the egui Shell's
//! `references.rs`, `reference_popup`). Every preview (a reading pane's, a Guide's or Tool's
//! link, a Footnote popover's link, a Note card's reference) is read from the ★ Bible on a
//! worker ([`PassagePreviews`]) and laid out by our text pipeline on the layout workers
//! (`obs_reading::SnippetCache`), then painted with `paint_glyph`
//! ([`crate::reading::SnippetElement`]), as ADR 0004 asks of hover popups: a faint bar shows
//! where the text goes until it is read and laid out.

use gpui_kit::{Pixels, Point};
use obs_engine::TabId;
use obs_engine::cross_references::{self, BiblePreview, BiblePreviewCache};
use obs_model::SpanKind;
use obs_reading::ReadingDoc;
use obs_scripture::{Passage, PassageList, RefStyle, Standard, Verse, format_passage};

/// The line under a preview that leaves text out (the egui `preview_body`'s): a click on the
/// reference or link previewed goes there, a reference in a Resource's text too (#504).
pub const PREVIEW_SHORTENED: &str = "Preview shortened — click the reference to read";

/// The most written targets a preview shows.
const PREVIEW_TARGETS: usize = 3;

/// How much of a laid preview `height` tall, its lines ending at `line_bottoms`, shows in at
/// most `max`: whole lines only, so the last line shown is never cut in half (#308); at least
/// the first line (the egui `whole_lines_height`).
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

/// A reference span's written targets in the Standard versification (the egui
/// `standard_targets`): a Scripture reference in a Bible's text is read in the Bible's own
/// numbering and goes through its Verse map (ADR 0002); a Cross-reference already is
/// Standard.
pub fn reference_targets(doc: &ReadingDoc, unit: usize, span: usize) -> Vec<PassageList> {
    let Some(span) = doc.units.get(unit).and_then(|u| u.spans.get(span)) else {
        return Vec::new();
    };
    match &span.kind {
        SpanKind::Xref { targets } => standard_targets(doc, targets, false),
        SpanKind::ScriptureRef { targets } => standard_targets(doc, targets, true),
        _ => Vec::new(),
    }
}

/// `written`'s Passages in the Standard versification, one list each (the egui
/// `standard_targets`): read in the Resource's own numbering through its Verse map when
/// `native`, else Standard already.
pub fn standard_targets(doc: &ReadingDoc, written: &PassageList, native: bool) -> Vec<PassageList> {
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

/// One target's part of a preview: its reference and the ★ Bible's text of it.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewPart {
    pub label: String,
    pub preview: Result<BiblePreview, String>,
    /// The Passage whose worker read is still to come in; none once it has.
    queued: Option<Passage>,
}

/// The preview of the reference under the pointer in one Tab's pane.
#[derive(Debug, Clone, PartialEq)]
pub struct ReferencePreview {
    pub tab: TabId,
    /// The reference: unit and span indexes.
    pub span: (usize, usize),
    /// Where the pointer is, in window points.
    pub at: Point<Pixels>,
    pub parts: Vec<PreviewPart>,
    /// More Passages than it shows, or text left out.
    pub shortened: bool,
    /// The reference has no Standard equivalent.
    pub unmapped: bool,
}

/// The span of a Guide's or the Cross-references Tool's Passage link's preview
/// ([`crate::Shell::passage_link_preview`]): no reading pane's reference has it.
const PASSAGE_LINK_SPAN: (usize, usize) = (usize::MAX, usize::MAX);

/// The span of the preview of a Footnote popover's link `i`: no reading pane's reference has
/// it either.
pub(crate) fn footnote_link_span(i: usize) -> (usize, usize) {
    (usize::MAX, i)
}

/// The unit of a Note card's Bible reference's preview span ([`note_link_span`]).
const NOTE_LINK_UNIT: usize = usize::MAX - 1;

/// The span of the preview of a Note card's Bible reference `key`
/// ([`crate::Shell::notes_frame`]): no reading pane's reference has it.
pub(crate) fn note_link_span(key: usize) -> (usize, usize) {
    (NOTE_LINK_UNIT, key)
}

impl ReferencePreview {
    /// A reading pane's targets. Only resolved once per hover; the text is read by workers.
    pub(crate) fn reading(
        tab: TabId,
        doc: &ReadingDoc,
        span: (usize, usize),
        at: Point<Pixels>,
    ) -> Self {
        let targets = reference_targets(doc, span.0, span.1);
        let (passages, shortened) = preview_passages(&targets);
        Self {
            tab,
            span,
            at,
            parts: passages.map(PreviewPart::queued).collect(),
            shortened,
            unmapped: targets.iter().all(|t| t.is_empty()),
        }
    }

    /// Submit or collect the outstanding reads, leaving already painted parts alone.
    pub(crate) fn poll_parts(
        &mut self,
        previews: &mut PassagePreviews,
        library: &obs_engine::Library,
        threaded: bool,
    ) {
        for part in &mut self.parts {
            if let Some(passage) = part.queued
                && let Some(result) = previews.get(library, passage, threaded)
            {
                part.queued = None;
                part.preview = result.map(|text| (*text).clone());
                self.shortened |= part.preview.as_ref().is_ok_and(|p| p.truncated);
            }
        }
    }

    /// The preview of `targets` (Standard Passage lists), known as `span` in Tab `tab` (a
    /// Footnote popover's link, a Note card's reference): its parts read on a worker as a
    /// reading pane's are, which the popover collects ([`Self::poll_parts`]).
    pub fn of_targets(
        tab: TabId,
        span: (usize, usize),
        at: Point<Pixels>,
        targets: &[PassageList],
    ) -> Self {
        let (passages, shortened) = preview_passages(targets);
        Self {
            tab,
            span,
            at,
            parts: passages.map(PreviewPart::queued).collect(),
            shortened,
            unmapped: targets.iter().all(|t| t.is_empty()),
        }
    }
}

impl PreviewPart {
    fn queued(passage: Passage) -> Self {
        Self {
            label: format_passage(passage, &Standard, RefStyle::Short),
            preview: Err(String::new()),
            queued: Some(passage),
        }
    }
}

fn preview_passages(targets: &[PassageList]) -> (impl Iterator<Item = Passage> + '_, bool) {
    let passages = || {
        targets
            .iter()
            .take(PREVIEW_TARGETS)
            .flat_map(|t| t.iter().copied())
    };
    let shortened = targets.len() > PREVIEW_TARGETS || passages().nth(PREVIEW_TARGETS).is_some();
    (passages().take(PREVIEW_TARGETS), shortened)
}

/// The ★ Bible's name over a full preview, its tooltip saying why it is that one (the egui
/// `preview_body`'s `icons::label`).
fn preferred_bible(
    id: gpui_kit::ElementId,
    abbreviation: String,
    look: &crate::theme::Look,
) -> impl gpui_kit::IntoElement {
    use gpui_kit::base::{TestSupportExt, TestTextExt};
    use gpui_kit::prelude::*;
    use gpui_kit::{div, px};

    use crate::components::WithTip;
    use crate::icons::Icon;
    use crate::tokens::{self, size, space};
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(look.pt(space::XS)))
        .child(
            Icon::StarFilled
                .element_with_alt(look.pt(size::ICON_SMALL), tokens::rgba(look.chrome.gilt)),
        )
        .child(div().test_text(abbreviation.clone()).child(abbreviation))
        .with_tip("The first Bible in your Preferred order")
        .test_support()
}

/// The first Verse a reference points at in the Standard versification, with its label.
pub fn first_target(doc: &ReadingDoc, unit: usize, span: usize) -> Option<(Passage, String)> {
    let targets = reference_targets(doc, unit, span);
    let passage = targets.iter().flat_map(|l| l.iter()).next().copied()?;
    Some((passage, format_passage(passage, &Standard, RefStyle::Short)))
}

impl crate::Shell {
    /// The preview of the reference under the pointer, beside it and kept inside the window:
    /// each target's reference and the ★ Bible's text of it, laid out by the layout workers
    /// (a faint bar, and another frame asked for, until they have).
    pub(crate) fn reference_preview_popover(
        &mut self,
        look: &crate::theme::Look,
        window: &mut gpui_kit::Window,
        cx: &gpui_kit::App,
    ) -> Option<gpui_kit::AnyElement> {
        use gpui_kit::prelude::*;
        use gpui_kit::{anchored, point, px};

        use crate::tokens::space;
        let mut p = self.reference_preview.take()?;
        p.poll_parts(
            &mut self.passage_previews,
            &self.session.library,
            self.session.jobs().is_threaded(),
        );
        let body = self.preview_popover(&mut p, None, look, window, cx);
        let at = point(
            p.at.x + px(look.pt(space::M)),
            p.at.y + px(look.pt(space::L)),
        );
        self.reference_preview = Some(p);
        Some(
            anchored()
                .position(at)
                .snap_to_window()
                .child(body)
                .into_any_element(),
        )
    }

    /// A reference preview's popover: `lead` (a hint line, as a Guide's link puts its tooltip
    /// first), then each target's reference and the ★ Bible's text of it.
    pub(crate) fn preview_popover(
        &mut self,
        p: &mut ReferencePreview,
        lead: Option<&str>,
        look: &crate::theme::Look,
        window: &mut gpui_kit::Window,
        cx: &gpui_kit::App,
    ) -> gpui_kit::AnyElement {
        use gpui_kit::base::{TestSupportExt, TestTextExt};
        use gpui_kit::prelude::*;
        use gpui_kit::{div, px};
        use obs_layout::ColorRole;

        use crate::tokens::{self, size, space, text};
        let ch = look.chrome;
        let palette = crate::reading::palette_for(&self.session, look);
        let settings = look.text(self.session.text);
        let width = look.pt(size::POPOVER) - 2.0 * look.pt(space::M);
        // Each part's text shows in whole lines up to a popover's height, as egui's does.
        let max_height = look.pt(size::POPOVER);
        let mut body = crate::components::popover_frame("Reference preview", look)
            .w(px(look.pt(size::POPOVER)))
            .p(px(look.pt(space::M)))
            .bg(tokens::rgba(palette.page))
            .test_support();
        if let Some(lead) = lead {
            body = body
                .child(crate::components::hint(lead.to_string(), look).test_text(lead.to_string()));
        }
        let mut pending = false;
        // Where the text goes until it is read and laid out.
        let bar = || {
            div()
                .w(px(width))
                .h(px(settings.size * settings.line_spacing))
                .bg(crate::reading::role_color(&palette, ColorRole::Ink).opacity(0.06))
        };
        for (i, part) in p.parts.iter().enumerate() {
            // egui's `ui.strong`: the strong text colour, lapis, in the regular weight (#452).
            body = body.child(
                div()
                    .text_color(tokens::rgba(ch.lapis))
                    .child(part.label.clone())
                    .test_text(part.label.clone()),
            );
            if part.queued.is_some() {
                pending = true;
                body = body.child(bar());
                continue;
            }
            body = match &part.preview {
                Ok(preview) => {
                    // egui's `preview_body` names the ★ Bible on a row of its own above the
                    // text, in every full preview.
                    body = body.child(preferred_bible(
                        ("preview-preferred-bible", i).into(),
                        preview.abbreviation.clone(),
                        look,
                    ));
                    let rtl = preview.direction == obs_model::Direction::Rtl;
                    match self
                        .snippets
                        .get(&preview.text, ColorRole::Ink, rtl, width, &settings)
                    {
                        Some(laid) => {
                            let snippet =
                                crate::reading::SnippetElement::from_laid(laid, palette, cx)
                                    .within(max_height);
                            p.shortened |= snippet.is_cut();
                            body.child(snippet)
                        }
                        None => {
                            pending = true;
                            body.child(bar())
                        }
                    }
                }
                Err(e) => body.child(self.preview_failed(i, e, look)),
            };
        }
        if pending {
            window.request_animation_frame();
        }
        if p.unmapped {
            body = body.child("No Standard equivalent");
        }
        if p.shortened {
            body = body.child(
                div()
                    .id("preview-shortened")
                    .role(gpui_kit::Role::Label)
                    .aria_label(PREVIEW_SHORTENED)
                    .test_support()
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(tokens::rgba(ch.muted))
                    .child(PREVIEW_SHORTENED),
            );
        }
        body.into_any_element()
    }

    /// A Passage's full preview on a page (the egui `preview(ui, passage, false)`, Home's Verse
    /// of the day): the ★ Bible's name on a row of its own, then its text, `width` wide, in
    /// whole lines up to a popover's height, on the Page tone, and [`PREVIEW_SHORTENED`] under
    /// it when text is left out. Read on a worker ([`PassagePreviews`]) and laid out by the
    /// layout workers, so no frame reads a Resource: a faint bar, and another frame asked for,
    /// until it is.
    pub(crate) fn passage_preview(
        &mut self,
        id: &'static str,
        passage: Passage,
        width: f32,
        look: &crate::theme::Look,
        window: &mut gpui_kit::Window,
        cx: &gpui_kit::App,
    ) -> gpui_kit::AnyElement {
        use gpui_kit::base::{TestSupportExt, TestTextExt};
        use gpui_kit::prelude::*;
        use gpui_kit::{SharedString, div, px};
        use obs_layout::ColorRole;

        use crate::guide::placeholder_line;
        use crate::tokens::{self, size, space, text};
        let ch = look.chrome;
        let settings = look.text(self.session.text);
        let room = width.max(look.pt(size::TEXT_MIN));
        let column = div().flex().flex_col().gap(px(look.pt(space::XS)));
        let got = (width > 0.0)
            .then(|| {
                self.passage_previews.get(
                    &self.session.library,
                    passage,
                    self.session.jobs().is_threaded(),
                )
            })
            .flatten();
        let preview = match got {
            None => {
                window.request_animation_frame();
                return column
                    .child(placeholder_line(room, &settings, look))
                    .into_any_element();
            }
            Some(Err(e)) => {
                return column
                    .child(self.preview_failed(0, &e, look))
                    .into_any_element();
            }
            Some(Ok(preview)) => preview,
        };
        let column = column.child(preferred_bible(
            gpui_kit::ElementId::Name(format!("{id}-bible").into()),
            preview.abbreviation.clone(),
            look,
        ));
        let rtl = preview.direction == obs_model::Direction::Rtl;
        let Some(laid) = self
            .snippets
            .get(&preview.text, ColorRole::Ink, rtl, room, &settings)
        else {
            window.request_animation_frame();
            return column
                .child(placeholder_line(room, &settings, look))
                .into_any_element();
        };
        let palette = crate::reading::palette_for(&self.session, look);
        let snippet = crate::reading::SnippetElement::from_laid(laid, palette, cx)
            .within(look.pt(size::POPOVER));
        let shortened = preview.truncated || snippet.is_cut();
        let text_: SharedString = preview.text.clone().into();
        column
            .child(
                div()
                    .id(id)
                    .role(gpui_kit::Role::Label)
                    .aria_label(text_.clone())
                    .bg(tokens::rgba(palette.page))
                    .child(snippet)
                    .test_support()
                    .test_text(text_),
            )
            .when(shortened, |d| {
                d.child(
                    div()
                        .id("preview-shortened")
                        .role(gpui_kit::Role::Label)
                        .aria_label(PREVIEW_SHORTENED)
                        .test_support()
                        .text_size(px(look.pt(text::SMALL)))
                        .text_color(tokens::rgba(ch.muted))
                        .child(PREVIEW_SHORTENED),
                )
            })
            .into_any_element()
    }

    /// A popover's part whose text could not be read, `e` why (the egui `preview_body`'s
    /// `Some(Err(e))` arm, as a Guide row's [`crate::Shell::one_line_preview`]): with no Bible
    /// in the library, to add one; else the plain message in the warn colour, the error itself
    /// on hover (#223).
    fn preview_failed(
        &self,
        part: usize,
        e: &str,
        look: &crate::theme::Look,
    ) -> gpui_kit::AnyElement {
        use gpui_kit::base::TestSupportExt;
        use gpui_kit::div;
        use gpui_kit::prelude::*;

        use crate::components::WithTip;
        use crate::passage_guide::{NO_BIBLE_PREVIEW, PREVIEW_FAILED};
        use crate::tokens::text;
        let no_bible = (self.session.library.of_type(obs_model::ResourceType::Bible))
            .next()
            .is_none();
        if no_bible {
            return crate::guide::hint(NO_BIBLE_PREVIEW, look).into_any_element();
        }
        div()
            .id(("preview-failed", part))
            .role(gpui_kit::Role::Label)
            .aria_label(PREVIEW_FAILED)
            .aria_description(e.to_string())
            .child(crate::guide::label(
                PREVIEW_FAILED,
                look.chrome.warn,
                look.pt(text::SMALL),
            ))
            .with_tip(e.to_string())
            .test_support()
            .into_any_element()
    }

    /// A Passage's preview for a Guide's or the Cross-references Tool's link (a
    /// Cross-reference, a Parallel passage, a topic's Passage): the ★ Bible's text of it, read
    /// on a worker as the rows' one-line previews are ([`PassagePreviews`], the egui
    /// `reference_popup`'s `preview_body`), so no frame reads a Resource; `pending` until it is.
    pub(crate) fn passage_link_preview(
        &mut self,
        tab: TabId,
        passage: Passage,
        at: Point<Pixels>,
    ) -> ReferencePreview {
        let mut preview = ReferencePreview {
            tab,
            span: PASSAGE_LINK_SPAN,
            at,
            shortened: false,
            parts: vec![PreviewPart::queued(passage)],
            unmapped: false,
        };
        preview.poll_parts(
            &mut self.passage_previews,
            &self.session.library,
            self.session.jobs().is_threaded(),
        );
        preview
    }
}

impl crate::Shell {
    /// The Guides' one-line Passage previews.
    pub fn passage_previews(&self) -> &PassagePreviews {
        &self.passage_previews
    }
}

/// The one-line previews of a Guide's or the Cross-references Tool's rows (a Cross-reference,
/// a Parallel passage, a Key Passage), and their links' popovers: the ★ Bible's text of a
/// Passage, read on a worker (the egui `References::previews` query cache): a cache miss only
/// submits the read, so no frame reads a Resource. Results are kept until the library
/// changes.
#[derive(Default)]
pub struct PassagePreviews {
    jobs: Option<obs_engine::JobQueue>,
    pending: std::collections::BTreeMap<obs_engine::JobId, Passage>,
    ready: std::collections::HashMap<Passage, Result<std::sync::Arc<BiblePreview>, String>>,
    /// The Bibles' text read so far, shared with the reads.
    text: std::sync::Arc<std::sync::Mutex<BiblePreviewCache>>,
    /// The library the results were read from.
    library_key: crate::tool_queries::LibraryKey,
    /// Tests and the gallery: reads wait, so a preview stays loading.
    pub hold: bool,
    /// How many reads were submitted.
    reads: usize,
    /// The Passages asked for since the frame began ([`Self::begin_frame`]).
    asked: std::collections::HashSet<Passage>,
}

/// The most reads waiting at once (the egui query cache's).
const PREVIEWS_PENDING: usize = 32;
/// The most previews kept: beyond it, those not asked for in the last frame are forgotten.
const PREVIEWS_KEPT: usize = 256;

impl PassagePreviews {
    /// The ★ Bible's text of `passage`, or `None` while a worker reads it (`threaded`: on a
    /// worker thread; else here, one read an ask, as the tests' inline jobs).
    pub fn get(
        &mut self,
        library: &obs_engine::Library,
        passage: Passage,
        threaded: bool,
    ) -> Option<Result<std::sync::Arc<BiblePreview>, String>> {
        use obs_engine::{JobEventKind, JobQueue};
        self.asked.insert(passage);
        let jobs = self.jobs.get_or_insert_with(|| {
            if threaded {
                JobQueue::threaded(1)
            } else {
                JobQueue::inline()
            }
        });
        if !jobs.is_threaded() && !self.hold {
            jobs.pump(1);
        }
        for event in jobs.drain_events() {
            if !event.kind.is_terminal() {
                continue;
            }
            let Some(key) = self.pending.remove(&event.id) else {
                continue;
            };
            let result = match event.kind {
                JobEventKind::Finished(value) => value
                    .downcast::<BiblePreview>()
                    .map(|v| std::sync::Arc::new(*v))
                    .map_err(|_| "Unexpected preview".to_string()),
                JobEventKind::Failed(e) => Err(e),
                _ => continue,
            };
            self.ready.insert(key, result);
        }
        if let Some(found) = self.ready.get(&passage) {
            return Some(found.clone());
        }
        if self.pending.len() < PREVIEWS_PENDING && !self.pending.values().any(|p| *p == passage) {
            let library = library.clone();
            let cache = std::sync::Arc::clone(&self.text);
            let id = jobs.submit_fn("Passage preview", move |_| {
                let mut cache = cache.lock().unwrap_or_else(|p| p.into_inner());
                cross_references::preferred_preview_cached(&library, passage, &mut cache)
            });
            self.pending.insert(id, passage);
            self.reads += 1;
        }
        None
    }

    /// How many reads were submitted so far (tests: none once every row asked for has one).
    pub fn reads(&self) -> usize {
        self.reads
    }

    /// Once a frame, before the Guides draw: start again if the library changed, and past
    /// [`PREVIEWS_KEPT`] forget the previews the last frame did not ask for (the egui query
    /// cache keeps those in use; clearing them all would read the rows on screen again, and
    /// again, on a page with more).
    pub(crate) fn begin_frame(&mut self, library: &obs_engine::Library) -> bool {
        let changed = self.refresh(library);
        if self.ready.len() > PREVIEWS_KEPT {
            let asked = &self.asked;
            self.ready.retain(|p, _| asked.contains(p));
        }
        self.asked.clear();
        changed
    }

    /// Forget the reads that failed, so the next ask reads again (Retry, #223).
    pub fn forget_failures(&mut self) {
        self.ready.retain(|_, r| r.is_ok());
    }

    /// Tests and the gallery: every waiting read fails with `why`, as a worker reporting an
    /// error would.
    pub fn fail_pending(&mut self, why: &str) {
        for (id, passage) in std::mem::take(&mut self.pending) {
            if let Some(jobs) = &self.jobs {
                jobs.cancel(id);
            }
            self.ready.insert(passage, Err(why.to_string()));
        }
    }

    /// Start again when the library changed (a Resource added, removed or updated).
    fn refresh(&mut self, library: &obs_engine::Library) -> bool {
        if !self.library_key.changed(library) {
            return false;
        }
        if let Some(jobs) = &self.jobs {
            for id in self.pending.keys() {
                jobs.cancel(*id);
            }
        }
        self.pending.clear();
        self.ready.clear();
        // A worker may still be reading the old library while holding its cache. Do not
        // wait for it on the UI thread or let it populate the new library's cache.
        self.text = Default::default();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use obs_scripture::Book;

    /// More previews asked for every frame than are kept (a Guide with 300 rows on screen):
    /// each is read once, not again and again (the #391 review's B2).
    #[test]
    fn more_previews_than_kept_are_each_read_once() {
        let library = obs_engine::Library::new();
        let mut previews = PassagePreviews::default();
        let rows: Vec<Passage> = (1..=50u16)
            .flat_map(|c| (1..=6u16).map(move |v| Passage::verse(Verse::new(Book::Genesis, c, v))))
            .collect();
        assert!(rows.len() > PREVIEWS_KEPT);
        let mut all_read = false;
        for _ in 0..100 {
            previews.begin_frame(&library);
            all_read = true;
            for p in &rows {
                all_read &= previews.get(&library, *p, false).is_some();
            }
        }
        assert!(all_read, "some rows still read");
        assert_eq!(previews.reads(), rows.len());
    }

    /// Past [`PREVIEWS_KEPT`] kept previews, those the last frame did not ask for are dropped
    /// (the memory bound, the #391 review's N-e); at or under it, none are.
    #[test]
    fn previews_not_asked_for_are_dropped_past_the_kept_count() {
        let library = obs_engine::Library::new();
        let mut previews = PassagePreviews::default();
        let rows: Vec<Passage> = (1..=50u16)
            .flat_map(|c| (1..=6u16).map(move |v| Passage::verse(Verse::new(Book::Genesis, c, v))))
            .collect();
        let read_all = |previews: &mut PassagePreviews, rows: &[Passage]| {
            for _ in 0..100 {
                previews.begin_frame(&library);
                let mut all = true;
                for p in rows {
                    all &= previews.get(&library, *p, false).is_some();
                }
                if all {
                    return;
                }
            }
            panic!("the rows were never read");
        };
        // At the kept count: a frame asking for a few keeps the rest.
        read_all(&mut previews, &rows[..PREVIEWS_KEPT]);
        previews.begin_frame(&library);
        previews.get(&library, rows[0], false);
        previews.begin_frame(&library);
        assert_eq!(previews.ready.len(), PREVIEWS_KEPT);
        // Past it: only the few the last frame asked for stay.
        read_all(&mut previews, &rows);
        assert_eq!(previews.ready.len(), rows.len());
        previews.begin_frame(&library);
        let few = &rows[..10];
        for p in few {
            assert!(previews.get(&library, *p, false).is_some(), "{p:?} kept");
        }
        previews.begin_frame(&library);
        assert_eq!(previews.ready.len(), few.len());
        assert!(few.iter().all(|p| previews.ready.contains_key(p)));
        // A dropped row asked for again is read again.
        let reads = previews.reads();
        assert!(previews.get(&library, rows[200], false).is_none());
        assert_eq!(previews.reads(), reads + 1);
    }
}
