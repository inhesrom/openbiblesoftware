//! The Word Study Guide (#55, #56; decision #15), as the egui Shell's `shell/word_study_tab.rs`
//! and `shell/word_sections_view.rs` draw it: the header (Strong's number and part of speech,
//! the Lemma, its transliteration and Gloss, the total occurrences), then the Guide's sections
//! through the shared Guide page ([`crate::guide`]): Lexicon entries (the first expanded, the
//! rest collapsed until clicked), Translated as, Occurrences and Forms. English words typed
//! into the box show the chooser instead, until a Strong's number is chosen. Everything shown
//! comes from the engine as pure data computed on the job queue; this file only draws it.
//!
//! - **Translated as:** each rendering with its count; a click hands Search the Verses with
//!   that rendering (`search.run`, `strong:G5485 "favour"`).
//! - **Occurrences:** a bar per Bible book, then the first [`OCCURRENCE_ROWS`] Verses, each
//!   with an English preview (Resource text) and the word highlighted; Show all in Search runs
//!   `strong:G5485`. A click opens the Verse in its Bible.
//! - **Forms:** each form with its count; a click filters Occurrences (again: clears it). The
//!   filter is per Tab and starts again when the Word Study moves to another number.

use std::sync::Arc;

use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, Role, SharedString, Window, div, px};
use obs_engine::{
    Chooser, Effect, Forms, Guide, GuideSection, LexiconEntry, OCCURRENCE_ROWS, OccurrenceList,
    OccurrenceVerse, TabId, TabKind, TranslatedAs, WordStatus, WordStudyHeader,
};
use obs_layout::TextSettings;
use obs_model::{Direction, Key};
use obs_scripture::{Passage, RefStyle, Standard, StrongsLanguage, StrongsNumber, Verse};
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::guide::{
    Action, SnippetAsk, hint, hint_for, hint_page, label, label_for, labelled, link, loading,
    new_tab, placeholder_line, small_button, wrapped,
};
use crate::icons::Icon;
use crate::theme::Look;
use crate::tokens::{alpha, chart, radius, rgba, scale, size, space, text, with_alpha};

/// The Word Study's text with no Strong's number yet.
pub const EMPTY_HINT: &str = "Type a Strong's number (G5485, H1254A) or an English word (love) \
                              in the box above, or click Word Study in Word Info.";
/// Its example's button.
pub const SHOW_EXAMPLE: &str = "Show G26 (love)";
/// The width of the chooser's Lemma column (the egui `size::LABEL_COLUMN_WIDE`).
const LEMMA_WIDTH: f32 = size::LABEL_COLUMN_WIDE;
/// Most lines of one Lexicon entry paragraph.
const ENTRY_LINES: usize = 400;
/// Renderings shown before Show all.
const RENDERINGS_SHOWN: usize = 16;
/// The width of a book's label in the bar list (the egui `chart::CELL.x`).
const BOOK_LABEL: f32 = chart::CELL.0;
/// The width of a count beside its bar.
const COUNT_WIDTH: f32 = size::TEXT_MIN;
/// Lines of a Verse preview.
const PREVIEW_LINES: usize = 4;

fn verse_reference(v: Verse) -> String {
    obs_scripture::format_passage(Passage::verse(v), &Standard, RefStyle::Short)
}

/// `"1 occurrence"`, `"3 occurrences"`.
fn occurrences(n: u32) -> String {
    if n == 1 {
        "1 occurrence".to_string()
    } else {
        format!("{n} occurrences")
    }
}

impl Shell {
    /// The Word Study Tab's page.
    pub(crate) fn word_study_content(
        &mut self,
        tab: TabId,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(words) = self.session.word_study.choosing(tab).map(str::to_string) {
            self.tab_page(tab).chooser.begin();
            return self.chooser_page(tab, &words, look, window, cx);
        }
        self.tab_page(tab).scroll.begin();
        let key = (self.session.workspace.tab(tab)).and_then(|t| t.entry_history.current());
        let Some(Key::StrongsNumber(number)) = key else {
            let run = ("tab.go", json!({ "tab": tab.0, "text": "G26" }));
            return hint_page(self, tab, EMPTY_HINT, SHOW_EXAMPLE, run, look, cx);
        };
        let page = self.tab_page(tab);
        if page.lexicon_entries_for != Some(number) {
            page.lexicon_entries_for = Some(number);
            page.lexicon_open.clear();
            page.occurrence_form = None;
            page.renderings_all = false;
        }
        let status = self.session.word_study_header(number);
        let head = self.word_study_head(tab, number, &status, look, window, cx);
        self.guide_page(
            tab,
            Guide::WordStudy,
            &Key::StrongsNumber(number),
            head,
            look,
            window,
            cx,
        )
    }

    /// The header: Strong's number and part of speech, the Lemma (Resource text), its
    /// transliteration and Gloss, and the total occurrences.
    fn word_study_head(
        &mut self,
        tab: TabId,
        number: StrongsNumber,
        status: &WordStatus<WordStudyHeader>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let h = match status {
            WordStatus::Ready(h) => Arc::clone(h),
            WordStatus::Loading => {
                return div()
                    .flex()
                    .flex_col()
                    .child(strongs_line(tab, number, None, look))
                    .child(loading(format!("Loading {number}…"), look))
                    .into_any_element();
            }
            WordStatus::Failed(e) => {
                let message = format!("{number} could not be loaded.");
                let error = self.error_state(tab, &message, e, look, cx);
                return div()
                    .flex()
                    .flex_col()
                    .child(strongs_line(tab, number, None, look))
                    .child(error)
                    .into_any_element();
            }
        };
        let width = self.page_width(tab);
        let lemma = h.lemma.as_ref().map(|lemma| {
            let settings = self.session.text;
            let big = TextSettings {
                size: settings.size * scale::HEADWORD,
                ..settings
            };
            let rtl = number.language() == StrongsLanguage::Hebrew;
            self.snippet(
                SnippetAsk {
                    settings: big,
                    on_page: false,
                    ..SnippetAsk::page(("word-study-lemma", tab.0), lemma, rtl, width)
                },
                look,
                window,
                cx,
            )
        });
        let id = |what: &str| SharedString::from(format!("word-study-{what}-{}", tab.0));
        let mut line = wrapped(look);
        if let Some(t) = &h.transliteration {
            line = line.child(labelled(
                id("transliteration"),
                t.clone(),
                label(t.clone(), ch.ink, look.pt(text::BODY)).italic(),
            ));
        }
        if let Some(g) = &h.gloss {
            line = match &g.text {
                Some(t) => line
                    .child(label_for(
                        id("gloss"),
                        format!("“{t}”"),
                        ch.ink,
                        look.pt(text::BODY),
                    ))
                    .child(hint_for(
                        id("gloss-from"),
                        format!("— {}", g.abbreviation),
                        look,
                    )),
                // The entry is below, under Lexicon entries.
                None => line.child(hint_for(
                    id("gloss-from"),
                    format!("No short gloss — {}", g.abbreviation),
                    look,
                )),
            };
        }
        let total = match &h.occurrences {
            Some(o) => {
                let base = if o.counted == number {
                    String::new()
                } else {
                    format!(" (as {})", o.counted)
                };
                format!("{} in {}{base}", occurrences(o.count), o.abbreviation)
            }
            None => "No occurrences in a Strong's-tagged Bible in your library".into(),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XS)))
            .child(strongs_line(tab, number, h.part_of_speech.as_deref(), look))
            .children(lemma)
            .child(line)
            .child(label_for(
                id("occurrences"),
                total,
                ch.muted,
                look.pt(text::BODY),
            ))
            .into_any_element()
    }

    /// The English-word chooser: the Strong's numbers a tagged English Bible renders with the
    /// typed words, most frequent first. Click one to study it (Ctrl/Cmd-click: a new Word
    /// Study); Cancel or Esc goes back to the number shown before.
    fn chooser_page(
        &mut self,
        tab: TabId,
        words: &str,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let status = self.session.word_chooser(words);
        let can_cancel = can_stop_choosing(&self.session, tab);
        let title: SharedString = format!("“{words}”").into();
        let head = wrapped(look)
            .child(components::title(title.clone(), look).test_text(title))
            .when(can_cancel, |row| {
                row.child(
                    small_button(("chooser-cancel", tab.0), "Cancel", look)
                        .with_tip("Back to the Strong's number shown before (Esc)")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.guide_act(tab, Guide::WordStudy, Action::StopChoosing, cx);
                        })),
                )
            });
        let body = match &status {
            WordStatus::Loading => loading(format!("Looking up “{words}”…"), look),
            WordStatus::Failed(e) => {
                let message = format!("“{words}” could not be looked up.");
                self.error_state(tab, &message, e, look, cx)
            }
            WordStatus::Ready(c) => self.chooser_rows(tab, c, look, window, cx),
        };
        let width = std::rc::Rc::clone(&self.tab_page(tab).width);
        self.guide_frame(look)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .gap(px(look.pt(space::S)))
                    .child(head)
                    .child(body)
                    .child(crate::guide::measure(width)),
            )
            .into_any_element()
    }

    fn chooser_rows(
        &mut self,
        tab: TabId,
        c: &Chooser,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let Some((_, bible)) = &c.bible else {
            if c.has_tagged_bible {
                let message = format!(
                    "No Strong's number is translated “{}” in your Strong's-tagged Bibles. \
                     Try another form of the word (love, loved, loveth), or a Strong's number.",
                    c.words
                );
                return label_for(
                    ("chooser-none", tab.0),
                    message,
                    ch.muted,
                    look.pt(text::BODY),
                )
                .into_any_element();
            }
            // The Bible Translated as reads is what the chooser needs too (#135).
            let missing = GuideSection::TranslatedAs.missing_resource(
                false,
                None,
                &self.session.library,
                self.session.starter.manifest(),
            );
            return self.missing_resource(
                tab,
                "No English Bible in your library has Strong's numbers. Add one (the KJV with \
                 Strong's) to look up English words, or type a Strong's number.",
                &missing,
                look,
                cx,
            );
        };
        let intro = format!(
            "Strong's numbers translated “{}” in the {bible}. Choose one to study:",
            c.words
        );
        let settings = self.session.text;
        let scroll = self.tab_page(tab).chooser.clone();
        let mut list = self
            .page_scroll(("word-chooser", tab.0), &scroll, cx)
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XS)));
        let ring = rgba(ch.lapis);
        for choice in &c.choices {
            let n = choice.strongs;
            // The Lemma column keeps its width when a number has none, so the counts line up.
            let lemma = match &choice.lemma {
                Some(lemma) => {
                    let big = TextSettings {
                        size: settings.size * scale::LEMMA,
                        ..settings
                    };
                    let rtl = n.language() == StrongsLanguage::Hebrew;
                    let id = SharedString::from(format!("chooser-lemma-{}-{n}", tab.0));
                    self.snippet(
                        SnippetAsk {
                            settings: big,
                            on_page: false,
                            ..SnippetAsk::page(id, lemma, rtl, LEMMA_WIDTH)
                        },
                        look,
                        window,
                        cx,
                    )
                }
                None => div().into_any_element(),
            };
            let name = format!("Study {n} ({} times)", choice.count);
            let id = SharedString::from(format!("choose-{}-{n}", tab.0));
            let row = Button::new(id.clone())
                .role(Role::Link)
                .accessibility_label(name)
                .justify_start()
                .gap(px(look.pt(space::S)))
                .py(px(look.pt(space::XXS)))
                .rounded(px(look.pt(radius::S)))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .hover(move |s| s.border_color(rgba(ch.hover_rule)))
                .focus_visible(move |s| s.border_color(ring))
                .cursor_pointer()
                .with_tip("Click to study this word · Ctrl/Cmd-click opens a new Tab")
                .child(
                    div().w(px(look.pt(size::LABEL_COLUMN))).flex_none().child(
                        label(n.to_string(), ch.lapis, look.pt(text::BODY))
                            .font_weight(FontWeight::BOLD),
                    ),
                )
                .child(div().w(px(LEMMA_WIDTH)).flex_none().child(lemma))
                .child(label(
                    format!("×{}", choice.count),
                    ch.ink,
                    look.pt(text::BODY),
                ))
                .children(choice.gloss.as_ref().map(|g| {
                    label(format!("“{g}”"), ch.muted, look.pt(text::BODY))
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                }))
                .on_click(cx.listener(move |this, e, _, cx| {
                    let action = Action::Choose(n, new_tab(e));
                    this.guide_act(tab, Guide::WordStudy, action, cx);
                }));
            list = list.child(scroll.keep(id, row, cx));
        }
        let list = list.child(scroll.follow());
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .gap(px(look.pt(space::S)))
            .child(label_for(
                ("chooser-intro", tab.0),
                intro,
                ch.muted,
                look.pt(text::BODY),
            ))
            .child(list)
            .into_any_element()
    }

    /// The Lexicon entries section: one block per entry in Preferred order, the first expanded
    /// and the rest collapsed until clicked. Strong's links in an entry open their Word Study.
    pub(crate) fn lexicon_entries(
        &mut self,
        tab: TabId,
        entries: &[LexiconEntry],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let page = self.tab_page(tab);
        let open_state = page.lexicon_open.clone();
        let scroll = page.scroll.clone();
        let width = self.page_width(tab);
        let ring = rgba(ch.lapis);
        let mut out = div().flex().flex_col().gap(px(look.pt(space::S)));
        for (i, e) in entries.iter().enumerate() {
            let id = e.id();
            let open = open_state.get(&id).copied().unwrap_or(i == 0);
            let name = format!(
                "{}, {}",
                e.title,
                if open { "expanded" } else { "collapsed" }
            );
            // The title is the entry's one keyboard stop and its name; the chevron is in it.
            let toggle = {
                let id = id.clone();
                let toggle_id = SharedString::from(format!("entry-{}-{id}", tab.0));
                let toggle = Button::new(toggle_id.clone())
                    .accessibility_label(name)
                    .aria_expanded(open)
                    .justify_start()
                    .gap(px(look.pt(space::S)))
                    .rounded(px(look.pt(radius::S)))
                    .border(px(look.focus_width()))
                    .border_color(gpui_kit::transparent_black())
                    .focus_visible(move |s| s.border_color(ring))
                    .cursor_pointer()
                    .with_tip(if open {
                        "Collapse this entry"
                    } else {
                        "Expand this entry"
                    })
                    .child(
                        if open {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        }
                        .element(look.pt(size::ICON), rgba(ch.lapis)),
                    )
                    .child(label(e.key.to_string(), ch.muted, look.pt(text::BODY)))
                    .child(
                        label(e.title.clone(), ch.lapis, look.pt(text::BODY))
                            .font_weight(FontWeight::BOLD)
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis(),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let action = Action::ToggleEntry(id.clone(), !open);
                        this.guide_act(tab, Guide::WordStudy, action, cx);
                    }));
                scroll.keep(toggle_id, toggle, cx)
            };
            let mut block = div().flex().flex_col().child(toggle);
            if open {
                let rtl = e.direction == Direction::Rtl;
                for (p, para) in e
                    .text
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .enumerate()
                {
                    let sid = SharedString::from(format!("entry-text-{}-{id}-{p}", tab.0));
                    let snippet = self.snippet(
                        SnippetAsk {
                            settings: self.session.text,
                            lines: Some(ENTRY_LINES),
                            ..SnippetAsk::page(sid, para, rtl, width)
                        },
                        look,
                        window,
                        cx,
                    );
                    block = block.child(snippet).child(div().h(px(look.pt(space::XXS))));
                }
                let entry = e.clone();
                let open_id = SharedString::from(format!("open-in-{}-{id}", tab.0));
                let open_in =
                    small_button(open_id.clone(), format!("Open in {}", e.abbreviation), look)
                        .with_tip("Open the Lexicon at this entry · Ctrl/Cmd-click: a new Tab")
                        .on_click(cx.listener(move |this, ev, _, cx| {
                            let action = Action::OpenLexicon(Box::new(entry.clone()), new_tab(ev));
                            this.guide_act(tab, Guide::WordStudy, action, cx);
                        }));
                let mut row = wrapped(look).child(scroll.keep(open_id, open_in, cx));
                if !e.links.is_empty() {
                    let sid = SharedString::from(format!("see-label-{}-{id}", tab.0));
                    row = row.child(hint_for(sid, "See", look));
                    for n in e.links.iter().copied() {
                        let see_id = SharedString::from(format!("see-{}-{id}-{n}", tab.0));
                        let see = link(see_id.clone(), n.to_string(), look)
                            .with_tip("Word Study · Ctrl/Cmd-click opens a new Tab")
                            .on_click(cx.listener(move |this, ev, _, cx| {
                                let action = Action::WordStudy(n, new_tab(ev));
                                this.guide_act(tab, Guide::WordStudy, action, cx);
                            }));
                        row = row.child(scroll.keep(see_id, see, cx));
                    }
                }
                block = block.child(row);
            }
            out = out.child(block);
        }
        out.into_any_element()
    }

    /// Translated as: the renderings as links, most frequent first.
    pub(crate) fn translated_as_section(
        &mut self,
        tab: TabId,
        t: &TranslatedAs,
        number: StrongsNumber,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.tab_page(tab);
        let all = page.renderings_all;
        let scroll = page.scroll.clone();
        let counted = t
            .counted
            .filter(|c| *c != number)
            .map(|c| format!(" (as {c})"))
            .unwrap_or_default();
        let intro = format!(
            "How the {}{counted} translates it, {} times:",
            t.bible_abbreviation,
            t.total()
        );
        let shown = if all {
            t.renderings.len()
        } else {
            RENDERINGS_SHOWN
        };
        let mut row = wrapped(look).gap(px(look.pt(space::L)));
        for (i, r) in t.renderings.iter().take(shown).enumerate() {
            let tip = format!(
                "Search the {} for {} translated “{}” · Ctrl/Cmd-click: a new Search Tab",
                t.bible_abbreviation,
                t.counted.unwrap_or(number),
                r.rendering
            );
            let query = t.search_query(&r.rendering);
            let bibles = t.bible_id.clone();
            let id = SharedString::from(format!("rendering-{}-{i}", tab.0));
            let rendering = link(id.clone(), format!("{} ×{}", r.rendering, r.count), look)
                .with_tip(tip)
                .on_click(cx.listener(move |this, e, _, cx| {
                    if let Some(text) = query.clone() {
                        let action = Action::Search {
                            text,
                            bibles: bibles.clone(),
                            new_tab: new_tab(e),
                        };
                        this.guide_act(tab, Guide::WordStudy, action, cx);
                    }
                }));
            row = row.child(scroll.keep(id, rendering, cx));
        }
        if t.renderings.len() > RENDERINGS_SHOWN {
            let text_ = if all {
                "Show fewer".to_string()
            } else {
                format!("Show all {}", t.renderings.len())
            };
            let id = SharedString::from(format!("renderings-all-{}", tab.0));
            let more = small_button(id.clone(), text_, look).on_click(cx.listener(
                move |this, _, _, cx| {
                    let action = Action::ShowAllRenderings(!all);
                    this.guide_act(tab, Guide::WordStudy, action, cx);
                },
            ));
            row = row.child(scroll.keep(id, more, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XS)))
            .child(hint_for(("renderings-intro", tab.0), intro, look))
            .child(row)
            .into_any_element()
    }

    /// Occurrences: per-book bars, then the first Verses with their previews, as the Tab's
    /// form filter leaves them.
    pub(crate) fn occurrences_section(
        &mut self,
        tab: TabId,
        o: &OccurrenceList,
        number: StrongsNumber,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let page = self.tab_page(tab);
        let form = page.occurrence_form.clone();
        let scroll = page.scroll.clone();
        let width = self.page_width(tab);
        let filtered = o.filtered(form.as_deref());
        let verses_word = |n: usize| if n == 1 { "Verse" } else { "Verses" };
        let counted = o
            .counted
            .filter(|c| *c != number)
            .map(|c| format!(" (as {c})"))
            .unwrap_or_default();
        let summary = format!(
            "{} in {} {} of the {}{counted}",
            occurrences(filtered.count),
            filtered.verses.len(),
            verses_word(filtered.verses.len()),
            o.bible_abbreviation
        );
        let clear_id = SharedString::from(format!("form-clear-{}", tab.0));
        let clear = small_button(clear_id.clone(), "Clear", look)
            .with_tip("Show every form again")
            .on_click(cx.listener(move |this, _, _, cx| {
                let action = Action::FilterForm(None);
                this.guide_act(tab, Guide::WordStudy, action, cx);
            }));
        let clear = scroll.keep(clear_id, clear, cx);
        let head = wrapped(look)
            .child(label_for(
                ("occurrences-summary", tab.0),
                summary,
                ch.muted,
                look.pt(text::BODY),
            ))
            .when_some(form.clone(), |row, f| {
                let t = format!("Form: {f}");
                row.child(labelled(
                    ("occurrences-form", tab.0),
                    t.clone(),
                    label(t, ch.ink, look.pt(text::BODY)).font_weight(FontWeight::BOLD),
                ))
                .child(clear)
            });
        // One bar per Bible book, scaled to the largest.
        let max = filtered
            .books
            .iter()
            .map(|(_, n)| *n)
            .max()
            .unwrap_or(1)
            .max(1);
        let track = (width - BOOK_LABEL - COUNT_WIDTH).max(space::XXL);
        let mut bars = div().flex().flex_col();
        for (book, n) in &filtered.books {
            let bar = track * (*n as f32 / max as f32);
            bars = bars.child(
                div()
                    .id(SharedString::from(format!(
                        "bar-{}-{}",
                        tab.0,
                        book.abbrev()
                    )))
                    .role(Role::Label)
                    .aria_label(SharedString::from(format!("{}: {n}", book.name())))
                    .flex()
                    .flex_row()
                    .items_center()
                    .h(px(chart::ROW))
                    .child(div().w(px(BOOK_LABEL)).flex_none().child(label(
                        book.abbrev(),
                        ch.ink,
                        look.pt(text::LABEL),
                    )))
                    .child(
                        div()
                            .w(px(bar.max(space::XXS)))
                            .h(px(chart::ROW - 2.0 * chart::BAR_INSET))
                            .flex_none()
                            .rounded(px(look.pt(radius::XS)))
                            .bg(with_alpha(ch.lapis, alpha::STRONG)),
                    )
                    .child(
                        label(n.to_string(), ch.muted, look.pt(text::SMALL))
                            .ml(px(look.pt(space::S))),
                    )
                    .test_support(),
            );
        }
        // The first Verses, each with its preview.
        let shown: Vec<&OccurrenceVerse> = filtered
            .verses
            .iter()
            .take(OCCURRENCE_ROWS)
            .copied()
            .collect();
        let previews = match &o.preview {
            Some(bible) => {
                let verses: Vec<Verse> = shown
                    .iter()
                    .filter(|r| !r.unmapped)
                    .map(|r| r.verse)
                    .collect();
                let got = self.session.occurrence_previews(bible, &verses);
                verses.into_iter().zip(got).collect::<Vec<_>>()
            }
            None => Vec::new(),
        };
        let rtl = o.preview.as_ref().is_some_and(|p| p.rtl);
        // A preview is laid out inside its row's border, on both sides.
        let inner = (width - 2.0 * look.focus_width()).max(0.0);
        let preview_abbreviation = o
            .preview
            .as_ref()
            .map_or(o.bible_abbreviation.clone(), |p| p.abbreviation.clone());
        let mut rows = div().flex().flex_col().gap(px(look.pt(space::S)));
        let ring = rgba(ch.lapis);
        for (i, row) in shown.into_iter().enumerate() {
            let preview = previews
                .iter()
                .find(|(v, _)| !row.unmapped && *v == row.verse)
                .and_then(|(_, p)| p.clone());
            let reference = if row.unmapped {
                format!("{} ({})", verse_reference(row.native), o.bible_abbreviation)
            } else {
                verse_reference(row.verse)
            };
            let line = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::S)))
                .child(
                    label(reference.clone(), ch.lapis, look.pt(text::BODY))
                        .font_weight(FontWeight::BOLD),
                )
                .when(row.forms.len() > 1, |l| {
                    l.child(hint(format!("×{}", row.forms.len()), look))
                });
            let text_: Option<AnyElement> = match &preview {
                Some(p) if !p.text.is_empty() => {
                    let sid = SharedString::from(format!("occurrence-text-{}-{i}", tab.0));
                    Some(self.snippet(
                        SnippetAsk {
                            settings: self.session.text,
                            lines: Some(PREVIEW_LINES),
                            highlights: &p.highlights,
                            ..SnippetAsk::page(sid, &p.text, rtl, inner)
                        },
                        look,
                        window,
                        cx,
                    ))
                }
                Some(p) if p.error.is_some() => {
                    // A row of a list: the plain message, the error itself on hover (#223).
                    let e = p.error.clone().unwrap_or_default();
                    Some(
                        div()
                            .id(SharedString::from(format!(
                                "occurrence-error-{}-{i}",
                                tab.0
                            )))
                            .child(label(
                                format!("Could not read the {preview_abbreviation}."),
                                ch.warn,
                                look.pt(text::SMALL),
                            ))
                            .with_tip(e)
                            .into_any_element(),
                    )
                }
                Some(_) => Some(
                    label(
                        format!("Not in the {preview_abbreviation}"),
                        ch.muted,
                        look.pt(text::SMALL),
                    )
                    .into_any_element(),
                ),
                None if row.unmapped => None,
                None => {
                    window.request_animation_frame();
                    Some(placeholder_line(
                        inner.max(size::TEXT_MIN),
                        &self.session.text,
                        look,
                    ))
                }
            };
            // In the preview Bible where it has the Verse, else in the counted Bible.
            let (bible, verse) = match (&o.preview, preview.as_ref().and_then(|p| p.native)) {
                (Some(b), Some(native)) => (b.id.clone(), native),
                _ => (o.bible_id.clone(), row.native),
            };
            let id = SharedString::from(format!("occurrence-{}-{i}", tab.0));
            let open = Button::new(id.clone())
                .role(Role::Link)
                .accessibility_label(format!("Open {reference}"))
                .flex_col()
                .items_start()
                .justify_start()
                .rounded(px(look.pt(radius::S)))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .hover(move |s| s.border_color(rgba(ch.hover_rule)))
                .focus_visible(move |s| s.border_color(ring))
                .cursor_pointer()
                .with_tip("Click to open this Verse · Ctrl/Cmd-click opens a new Tab")
                .child(line)
                .children(text_)
                .on_click(cx.listener(move |this, e, _, cx| {
                    let action = Action::OpenVerse {
                        bible: bible.clone(),
                        verse,
                        new_tab: new_tab(e),
                    };
                    this.guide_act(tab, Guide::WordStudy, action, cx);
                }));
            rows = rows.child(scroll.keep(id, open, cx));
        }
        let mut footer = wrapped(look);
        if filtered.verses.len() > OCCURRENCE_ROWS {
            footer = footer.child(label_for(
                ("occurrences-first", tab.0),
                format!(
                    "Showing the first {OCCURRENCE_ROWS} of {} Verses.",
                    filtered.verses.len()
                ),
                ch.muted,
                look.pt(text::BODY),
            ));
        }
        let tip = if form.is_some() {
            "Every occurrence of every form, in Search · Ctrl/Cmd-click: a new Search Tab"
        } else {
            "Every occurrence, in Search · Ctrl/Cmd-click: a new Search Tab"
        };
        let (query, bibles) = (o.search_query(number), o.search_bibles(number));
        let id = SharedString::from(format!("show-all-in-search-{}", tab.0));
        let show_all = components::button(id.clone(), "Show all in Search", look)
            .with_tip(tip)
            .on_click(cx.listener(move |this, e, _, cx| {
                let action = Action::Search {
                    text: query.clone(),
                    bibles: bibles.clone(),
                    new_tab: new_tab(e),
                };
                this.guide_act(tab, Guide::WordStudy, action, cx);
            }));
        footer = footer.child(scroll.keep(id, show_all, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XS)))
            .child(head)
            .child(bars)
            .child(div().h(px(look.pt(space::S))))
            .child(rows)
            .child(footer)
            .into_any_element()
    }

    /// Forms: each form with its count; a click filters Occurrences.
    pub(crate) fn forms_section(
        &mut self,
        tab: TabId,
        f: &Forms,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let page = self.tab_page(tab);
        let selected = page.occurrence_form.clone();
        let scroll = page.scroll.clone();
        let ring = rgba(ch.lapis);
        let mut out = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(look.pt(space::XXS)))
            .child(hint_for(
                ("forms-intro", tab.0),
                format!(
                    "In the {}. Click a form to list only its occurrences.",
                    f.bible_abbreviation
                ),
                look,
            ));
        for (i, form) in f.forms.iter().enumerate() {
            let on = selected.as_deref() == Some(form.label.as_str());
            let t = format!("{} ×{}", form.label, form.count);
            let tip = format!(
                "{} ({}) · Click to {}",
                form.long,
                form.codes.join(", "),
                if on {
                    "show every form again"
                } else {
                    "list only these occurrences"
                }
            );
            let picked = (!on).then(|| form.label.clone());
            let id = SharedString::from(format!("form-{}-{i}", tab.0));
            let toggle = Button::new(id.clone())
                .accessibility_label(t.clone())
                .aria_toggled(if on {
                    gpui_kit::Toggled::True
                } else {
                    gpui_kit::Toggled::False
                })
                .selected(on)
                .px(px(look.pt(space::XS)))
                .rounded(px(look.pt(radius::S)))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .when(on, |b| b.bg(rgba(ch.selection)))
                .hover(move |s| s.bg(rgba(ch.hover)))
                .focus_visible(move |s| s.border_color(ring))
                .with_tip(tip)
                .child(
                    label(t, if on { ch.ink } else { ch.lapis }, look.pt(text::BODY))
                        .when(on, |l| l.font_weight(FontWeight::BOLD)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let action = Action::FilterForm(picked.clone());
                    this.guide_act(tab, Guide::WordStudy, action, cx);
                }));
            out = out.child(scroll.keep(id, toggle, cx));
        }
        if f.without_form > 0 {
            out = out.child(hint_for(
                ("forms-without", tab.0),
                format!("{} without Morphology", f.without_form),
                look,
            ));
        }
        out.into_any_element()
    }

    /// Apply a Word Study action from its page (the egui `word_study_action`).
    pub(crate) fn word_study_act(&mut self, tab: TabId, action: Action, cx: &App) {
        match action {
            Action::WordStudy(n, new_tab) | Action::Choose(n, new_tab @ true) => {
                self.run(
                    "word_study.open",
                    &json!({ "strongs": n.to_string(), "new_tab": new_tab }),
                );
            }
            Action::Choose(n, false) => {
                self.run("tab.go", &json!({ "tab": tab.0, "text": n.to_string() }));
            }
            Action::StopChoosing => self.session.stop_choosing(tab),
            Action::ToggleEntry(id, open) => {
                self.tab_page(tab).lexicon_open.insert(id, open);
            }
            Action::OpenLexicon(entry, new_tab) => self.open_lexicon(tab, &entry, new_tab, cx),
            Action::Search {
                text,
                bibles,
                new_tab,
            } => {
                self.run(
                    "search.run",
                    &json!({ "text": text, "mode": "bible", "bibles": bibles, "split": new_tab }),
                );
            }
            Action::FilterForm(form) => self.tab_page(tab).occurrence_form = form,
            Action::ShowAllRenderings(all) => self.tab_page(tab).renderings_all = all,
            Action::OpenVerse {
                bible,
                verse,
                new_tab,
            } => {
                let verse = verse_reference(verse);
                self.run(
                    "word_study.open_verse",
                    &json!({ "bible": bible, "verse": verse, "new_tab": new_tab }),
                );
            }
            // The page's own, and the other Guides' (`Shell::guide_act`).
            Action::Toggle(_)
            | Action::Hide(_)
            | Action::Show(_)
            | Action::Move(..)
            | Action::Retry
            | Action::Passage(..)
            | Action::Commentary(..)
            | Action::CompareParallel(..)
            | Action::StudyWord(..)
            | Action::Article(..)
            | Action::Factbook(..)
            | Action::ShowAll(..)
            | Action::ShowAllReferences(..)
            | Action::Topic(..)
            | Action::TogglePreview(_)
            | Action::SearchTopic(..)
            | Action::StopChoosingTopic
            | Action::Command(..) => {}
        }
    }

    /// Open a Lexicon at an entry: its open Tab if there is one (Ctrl/Cmd-click: always a new
    /// Tab), otherwise a new Tab in the usual place. The Word Study and its Link set stay where
    /// they are.
    fn open_lexicon(&mut self, guide: TabId, entry: &LexiconEntry, new_tab: bool, cx: &App) {
        let unit = obs_model::UnitId::new(entry.unit.clone()).ok();
        // The entry's Key in the Lexicon's own navigation: from a pane that reads it, else
        // read once for this click.
        let doc = self
            .panes
            .values()
            .find_map(|p| match p {
                crate::workspace::ResourcePane::Reading(pane) => {
                    let doc = &pane.read(cx).view().doc;
                    (doc.manifest.resource_id == entry.resource_id).then(|| Arc::clone(doc))
                }
                crate::workspace::ResourcePane::Failed { .. } => None,
            })
            .or_else(|| {
                crate::reading::open_doc(&self.session, &entry.resource_id)
                    .ok()
                    .map(|(d, _)| d)
            });
        let key = doc
            .and_then(|d| {
                unit.as_ref()
                    .and_then(|u| d.navigation.entry_for_unit(u))
                    .map(|k| k.key.clone())
            })
            .unwrap_or_else(|| entry.key.clone());
        let link = self.session.workspace.tab(guide).and_then(|t| t.link);
        let kind = TabKind::Resource(entry.resource_id.clone());
        let existing = (!new_tab)
            .then(|| {
                let ws = &self.session.workspace;
                ws.tabs()
                    .filter(|t| t.kind == kind)
                    .max_by_key(|t| (link.is_some() && t.link == link, t.id))
                    .map(|t| t.id)
            })
            .flatten();
        let tab = match existing {
            Some(tab) => tab,
            None => {
                self.session.workspace.focus(guide);
                let Some(tab) = self
                    .run("resource.open", &json!({ "id": entry.resource_id }))
                    .and_then(|out| out["tab"].as_u64())
                else {
                    return;
                };
                TabId(tab)
            }
        };
        // Without moving the Link set: a base-number entry must not move the Word Study.
        let ws = &mut self.session.workspace;
        if let Some(t) = ws.tab_mut(tab) {
            t.visit_entry(key.clone(), None);
        }
        ws.push_effect(Effect::NavigateEntry { tab, key });
        ws.focus(tab);
    }
}

/// Whether a Word Study Tab's chooser can go back to a number (Cancel, Esc).
pub fn can_stop_choosing(session: &obs_engine::Session, tab: TabId) -> bool {
    session.word_study.choosing(tab).is_some()
        && session
            .workspace
            .tab(tab)
            .is_some_and(|t| t.entry_history.current().is_some())
}

/// `H1254A · verb`: the Strong's number, large, and the part of speech.
fn strongs_line(
    tab: TabId,
    number: StrongsNumber,
    part_of_speech: Option<&str>,
    look: &Look,
) -> AnyElement {
    let ch = look.chrome;
    let n: SharedString = number.to_string().into();
    wrapped(look)
        .child(
            components::title(n.clone(), look)
                .text_color(rgba(ch.lapis))
                .test_text(n),
        )
        .children(part_of_speech.map(|p| {
            label_for(
                ("word-study-part-of-speech", tab.0),
                p.to_string(),
                ch.muted,
                look.pt(text::BODY),
            )
        }))
        .into_any_element()
}
