//! The Exegetical Guide's sections (#144), as the egui Shell's `shell/exegetical_guide.rs` draws
//! the engine's pure data ([`obs_engine::WordByWord`], [`obs_engine::LexiconSummary`],
//! [`obs_engine::GrammarNote`]). Original-language text goes through our text pipeline
//! ([`Shell::guide_snippet`]), as in Key words. A word or a Lexicon summary's Strong's number
//! opens a Word Study at its number (the open one moves; Ctrl/Cmd: a new one); a summary's
//! Lexicon name opens the Lexicon at the entry.
//!
//! The page itself (the Passage, then the sections) is the Passage Guide's
//! ([`Shell::passage_guide_content`]).

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use std::rc::Rc;

use gpui_kit::{AnyElement, Context, Role, SharedString, Window, canvas, div, px};
use obs_engine::{GrammarNote, GuideSection, LexiconSummary, TabId, WordByWord};
use obs_layout::ColorRole;
use obs_model::{Direction, MorphLanguage};
use obs_scripture::Passage;

use crate::Shell;
use crate::components::{LightButton, TipLine, WithTip as _};
use crate::guide::{Action, label, label_for, labelled, laid_offset, new_tab, row_margin, wrapped};
use crate::passage_guide::{ROWS_SHOWN, short};
use crate::theme::Look;
use crate::tokens::{radius, rgba, share, size, space, text};

/// Width of the column holding the word as written (and its Lemma under it).
const WORD_W: f32 = size::LABEL_COLUMN_WIDE;
/// Word rows drawn in all before any Verse's place is known (its first frame).
const FIRST_ROWS: usize = 40;

impl Shell {
    /// Word by word: each Verse's reference in the Bible read (with its Standard numbering
    /// when the Bible numbers it differently), then one two-line row per word: the word,
    /// transliteration and Gloss; its Lemma, Strong's number and Morphology in plain English.
    pub(crate) fn word_by_word_section(
        &mut self,
        tab: TabId,
        w: &WordByWord,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let width = self.page_width(tab);
        let page = self.tab_page(tab);
        let scroll = page.scroll.clone();
        let tops = Rc::clone(&page.word_rows);
        let settings = look.text(self.session.text);
        let row_h = (settings.size * settings.line_spacing).max(look.pt(size::CONTROL_COMPACT))
            + look.pt(space::XXS);
        // A row: two lines inside its focus ring's room.
        let row_total = 2.0 * row_h + 2.0 * look.focus_width();
        let column = look.pt(WORD_W).min(width * share::LABEL);
        let lemma_w = (column - look.pt(space::XL)).max(look.pt(space::XXL));
        let ring = rgba(ch.lapis);
        // A chapter has over a thousand words: only the rows near the viewport are drawn, the
        // rest keep their place (#183, as egui's), from where each Verse's rows were laid out in
        // the last frame, in the page's content (so a scroll since does not move them). A Verse
        // not laid out yet is placed after the one before it (its heading a row); before any
        // is, the first rows of the section are drawn. The rows out of view between two drawn
        // are one box (#499).
        let view = scroll.handle.bounds();
        let offset = laid_offset(&scroll.handle);
        let content_top = view.top().as_f32() + offset.as_f32();
        let (view_top, view_bottom) = (view.top().as_f32(), view.bottom().as_f32());
        let margin = row_margin(look);
        let known = tops.borrow().clone();
        let mut next_top: Option<f32> = None;
        let mut unplaced = FIRST_ROWS;
        let mut out = div().flex().flex_col();
        for (vi, verse) in w.verses.iter().enumerate() {
            let reference = verse.reference();
            let mut head = wrapped(look).child(labelled(
                SharedString::from(format!("exegetical-verse-{}-{vi}", tab.0)),
                reference.clone(),
                label(reference, ch.lapis, look.pt(text::BODY)),
            ));
            if verse.renumbered() {
                let standard = short(Passage::verse(verse.standard));
                let t = format!("{standard} in English Bibles");
                head = head.child(
                    div()
                        .id(SharedString::from(format!(
                            "exegetical-standard-{}-{vi}",
                            tab.0
                        )))
                        .role(Role::Label)
                        .aria_label(SharedString::from(t.clone()))
                        .child(label(t, ch.muted, look.pt(text::SMALL)))
                        .with_tip(
                            "This Bible numbers the verse differently; its Verse map leads here \
                             from the Standard versification.",
                        )
                        .test_support(),
                );
            }
            out = out.child(head);
            let verse_top = (known.get(vi).copied().filter(|t| !t.is_nan()))
                .map(|t| t + content_top)
                .or(next_top.map(|t| t + row_h));
            next_top = verse_top.map(|t| t + verse.words.len() as f32 * row_total);
            let record = Rc::clone(&tops);
            let handle = scroll.handle.clone();
            let mut rows = div().relative().flex().flex_col().child(
                canvas(
                    move |b, window, _| {
                        let mut t = record.borrow_mut();
                        if t.len() <= vi {
                            t.resize(vi + 1, f32::NAN);
                        }
                        let now = handle.bounds();
                        let top =
                            b.top().as_f32() - now.top().as_f32() - handle.offset().y.as_f32();
                        if t[vi].is_nan() || (t[vi] - top).abs() > 0.5 {
                            t[vi] = top;
                            window.request_animation_frame();
                        } else if now.size != view.size
                            || (handle.offset().y - offset).abs().as_f32() > 0.5
                        {
                            // The viewport or the offset the rows were chosen by is not this
                            // frame's (GPUI clamps the offset into shorter content as it lays
                            // it out).
                            #[cfg(feature = "test-support")]
                            crate::guide::observed::note_rechoose();
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
            let mut skipped = 0usize;
            for (i, word) in verse.words.iter().enumerate() {
                let near = match verse_top {
                    Some(top) => {
                        let y = top + i as f32 * row_total;
                        y + row_total >= view_top - margin && y <= view_bottom + margin
                    }
                    None => {
                        let first = unplaced > 0;
                        unplaced = unplaced.saturating_sub(1);
                        first
                    }
                };
                if !near {
                    skipped += 1;
                    continue;
                }
                if skipped > 0 {
                    rows = rows.child(div().h(px(row_total * skipped as f32)).flex_none());
                    skipped = 0;
                }
                let n = word.strongs;
                let wid = format!("{}-{vi}-{i}", tab.0);
                let written = self.guide_snippet(
                    SharedString::from(format!("exegetical-written-{wid}")),
                    &word.written,
                    ColorRole::Ink,
                    word.rtl,
                    1,
                    column,
                    look,
                    window,
                    cx,
                );
                let lemma = match &word.lemma {
                    Some(l) => self.guide_snippet(
                        SharedString::from(format!("exegetical-lemma-{wid}")),
                        l,
                        ColorRole::Accent,
                        word.rtl,
                        1,
                        lemma_w,
                        look,
                        window,
                        cx,
                    ),
                    None => label("—", ch.muted, look.pt(text::BODY)).into_any_element(),
                };
                let mut middle = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .gap(px(look.pt(space::S)));
                if let Some(t) = &word.transliteration {
                    middle = middle.child(label(t.clone(), ch.ink, look.pt(text::BODY)).italic());
                }
                if let Some(g) = &word.gloss {
                    middle = middle.child(
                        label(g.clone(), ch.ink, look.pt(text::BODY))
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis(),
                    );
                }
                let mut grammar = n.to_string();
                if let Some(m) = &word.morphology {
                    grammar.push_str(" · ");
                    grammar.push_str(m);
                }
                // egui's tooltip: the Strong's number `.strong()`, the Morphology, then hints
                // (`hint_text`).
                let mut tip = vec![(TipLine::Strong, SharedString::from(n.to_string()))];
                tip.extend(word.morphology.clone().map(|m| (TipLine::Plain, m.into())));
                tip.extend(
                    (word.morph_code.as_ref())
                        .map(|c| (TipLine::Hint, format!("Code: {c}").into())),
                );
                tip.push((
                    TipLine::Hint,
                    "Click for a Word Study · Ctrl/Cmd-click opens a new Tab".into(),
                ));
                let line = |d: gpui_kit::Div| {
                    d.flex()
                        .flex_row()
                        .items_center()
                        .h(px(row_h))
                        .w_full()
                        .gap(px(look.pt(space::M)))
                };
                let id = SharedString::from(format!("exegetical-word-{wid}"));
                let row = LightButton::new(id.clone())
                    .role(Role::Link)
                    .accessibility_label(format!("Word Study on {n} ({})", word.written))
                    .flex_col()
                    .items_start()
                    .w_full()
                    .h(px(row_total))
                    .flex_none()
                    .rounded(px(look.pt(radius::S)))
                    .border(px(look.focus_width()))
                    .border_color(gpui_kit::transparent_black())
                    .hover(move |s| s.border_color(rgba(ch.hover_rule)))
                    .focus_visible(move |s| s.border_color(ring))
                    .cursor_pointer()
                    .with_tip_lines(tip)
                    .child(
                        line(div())
                            .child(
                                div()
                                    .w(px(column))
                                    .flex_none()
                                    .overflow_hidden()
                                    .child(written),
                            )
                            .child(middle),
                    )
                    .child(
                        line(div())
                            .pl(px(look.pt(space::XL)))
                            .child(
                                div()
                                    .w(px(lemma_w))
                                    .flex_none()
                                    .overflow_hidden()
                                    .child(lemma),
                            )
                            .child(
                                label(grammar, ch.muted, look.pt(text::SMALL))
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis(),
                            ),
                    )
                    .on_click(cx.listener(move |this, e, _, cx| {
                        this.page_click(tab, Action::StudyWord(n, new_tab(e)), e, cx);
                    }));
                rows = rows.child(scroll.keep(id, row, cx));
            }
            if skipped > 0 {
                rows = rows.child(div().h(px(row_total * skipped as f32)).flex_none());
            }
            out = out.child(rows).child(div().h(px(look.pt(space::S))));
        }
        out.into_any_element()
    }

    /// Lexicon summaries: Lemma, transliteration and Strong's number, the Lexicon and its
    /// short entry, in order of first use; the first [`ROWS_SHOWN`] with Show all.
    pub(crate) fn lexicon_summaries_section(
        &mut self,
        tab: TabId,
        rows: &[LexiconSummary],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let width = self.page_width(tab);
        let page = self.tab_page(tab);
        let all = page.expanded.contains(&GuideSection::LexiconSummaries);
        let scroll = page.scroll.clone();
        let shown = if all {
            rows.len()
        } else {
            rows.len().min(ROWS_SHOWN)
        };
        let settings = look.text(self.session.text);
        let row_h = (settings.size * settings.line_spacing).max(look.pt(size::CONTROL_COMPACT))
            + look.pt(space::XXS);
        let column = look.pt(WORD_W).min(width * share::LABEL);
        let indent = look.pt(space::XL);
        let mut out = div().flex().flex_col().gap(px(look.pt(space::S)));
        for (r, row) in rows[..shown].iter().enumerate() {
            let n = row.strongs;
            let rid = format!("{}-{r}", tab.0);
            let lemma = match &row.lemma {
                Some(l) => self.guide_snippet(
                    SharedString::from(format!("summary-lemma-{rid}")),
                    l,
                    ColorRole::Ink,
                    row.rtl(),
                    1,
                    column,
                    look,
                    window,
                    cx,
                ),
                None => label(n.to_string(), ch.ink, look.pt(text::BODY)).into_any_element(),
            };
            let mut middle = div()
                .flex()
                .flex_row()
                .items_center()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .gap(px(look.pt(space::S)));
            if let Some(t) = &row.transliteration {
                middle = middle.child(label(t.clone(), ch.ink, look.pt(text::BODY)).italic());
            }
            let study_id = SharedString::from(format!("summary-study-{rid}"));
            let study = scroll
                .link(study_id.clone(), n.to_string(), look, cx)
                .text_size(px(look.pt(text::SMALL)))
                .with_tip("Word Study on this word · Ctrl/Cmd-click opens a new Tab")
                .on_click(cx.listener(move |this, e, _, cx| {
                    this.page_click(tab, Action::StudyWord(n, new_tab(e)), e, cx);
                }));
            let entry = row.entry.clone();
            let lexicon_id = SharedString::from(format!("summary-lexicon-{rid}"));
            let lexicon = scroll
                .link(lexicon_id.clone(), row.entry.abbreviation.clone(), look, cx)
                .text_size(px(look.pt(text::SMALL)))
                .with_tip(format!(
                    "Open {} at this entry · Ctrl/Cmd-click opens a new Tab",
                    row.entry.title
                ))
                .on_click(cx.listener(move |this, e, _, cx| {
                    let action = Action::OpenLexicon(Box::new(entry.clone()), new_tab(e));
                    this.page_click(tab, action, e, cx);
                }));
            middle = middle.child(study).child(lexicon);
            if row.in_passage > 1 {
                middle = middle.child(label_for(
                    SharedString::from(format!("summary-here-{rid}")),
                    format!("{}× here", row.in_passage),
                    ch.muted,
                    look.pt(text::SMALL),
                ));
            }
            let rtl = row.entry.direction == Direction::Rtl;
            let summary = self.guide_snippet(
                SharedString::from(format!("summary-text-{rid}")),
                &row.summary,
                ColorRole::Ink,
                rtl,
                3,
                (width - indent).max(0.0),
                look,
                window,
                cx,
            );
            out = out.child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .h(px(row_h))
                            .gap(px(look.pt(space::M)))
                            .child(
                                div()
                                    .w(px(column))
                                    .flex_none()
                                    .overflow_hidden()
                                    .child(lemma),
                            )
                            .child(middle),
                    )
                    .child(div().pl(px(indent)).child(summary)),
            );
        }
        let total = rows.len();
        if total > ROWS_SHOWN {
            let b = self.show_all_button(
                tab,
                GuideSection::LexiconSummaries,
                format!("Show all {total}"),
                look,
                cx,
            );
            out = out.child(div().flex().child(b));
        }
        out.into_any_element()
    }

    /// Grammatical notes: each term with what kind of term it is, its explanation and the
    /// words that use it.
    pub(crate) fn grammatical_notes_section(
        &mut self,
        tab: TabId,
        notes: &[GrammarNote],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let width = self.page_width(tab);
        let indent = look.pt(space::XL);
        let mut out = div().flex().flex_col().gap(px(look.pt(space::S)));
        for (i, note) in notes.iter().enumerate() {
            let nid = format!("{}-{i}", tab.0);
            let words = note.words.join("  ");
            let rtl = note.term.language != MorphLanguage::Greek;
            let in_ = label("In:", ch.muted, look.pt(text::SMALL));
            let in_w = look.pt(space::XXL);
            let snippet = self.guide_snippet(
                SharedString::from(format!("grammar-words-{nid}")),
                &words,
                ColorRole::Ink,
                rtl,
                2,
                (width - indent - in_w).max(0.0),
                look,
                window,
                cx,
            );
            out = out.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(look.pt(space::XXS)))
                    .child(
                        wrapped(look)
                            .child(labelled(
                                SharedString::from(format!("grammar-term-{nid}")),
                                note.term.name,
                                label(note.term.name, ch.ink, look.pt(text::BODY)),
                            ))
                            .child(label_for(
                                SharedString::from(format!("grammar-kind-{nid}")),
                                note.label,
                                ch.muted,
                                look.pt(text::SMALL),
                            )),
                    )
                    .child(
                        div()
                            .pl(px(indent))
                            .flex()
                            .flex_col()
                            .gap(px(look.pt(space::XXS)))
                            .child(label_for(
                                SharedString::from(format!("grammar-explanation-{nid}")),
                                note.explanation,
                                ch.ink,
                                look.pt(text::BODY),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_start()
                                    .child(div().w(px(in_w)).flex_none().child(in_))
                                    .child(snippet),
                            ),
                    ),
            );
        }
        out.into_any_element()
    }
}
