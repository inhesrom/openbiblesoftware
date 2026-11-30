//! The Word Info Tab (#50, #18 rules 15–16; the egui Shell's `shell/word_info_tab.rs`): the
//! Tagged word the pointer rests on (sticky) or the one clicked (pinned), fed by the reading
//! pane's dwell ([`crate::word_info`]). It shows the word as written, its transliteration and
//! contextual gloss, and its reference; the main Lemma card (Strong's number, gloss, Lemma,
//! plain-English Morphology, the Lexicon's gloss); Word Study of this word, Search this word,
//! the Factbook on the people and places the number names (#149) and Copy; and the prefixes and
//! suffixes under Parts. The word and the Lemmas are Resource text, laid out by our pipeline.
//!
//! Its header shows "Pinned" (a click, or Esc, unpins) or "Follows hover" in place of a box
//! ([`crate::workspace`]).

use gpui_kit::base::{TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, Role, SharedString, Window, div, px};
use obs_engine::{LemmaCard, TabId};
use obs_layout::TextSettings;
use obs_scripture::StrongsLanguage;
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::guide::{
    SnippetAsk, hint_for, label, label_for, labelled, link, measure, new_tab, wrapped,
};
use crate::icons::Icon;
use crate::theme::Look;
use crate::tokens::{inset, radius, rgba, scale, size, space, stroke, text};

/// The Word Info Tab's text with no word shown yet.
pub const EMPTY_HINT: &str = "Rest the pointer on a word in a Bible with Strong's numbers to see \
                              its Lemma, Strong's number, Morphology and Gloss here. Click a \
                              word to pin it.";
/// The header's chip while a word is pinned, and its line while Word Info follows hover.
pub const PINNED: &str = "Pinned";
pub const FOLLOWS_HOVER: &str = "Follows hover";
/// A Morphology code the app cannot put in plain English (its code is in a tooltip).
pub const MORPHOLOGY_NOT_READ: &str = "Morphology not read";
/// Parts' heading (the egui caption).
pub const PARTS: &str = "PARTS";

/// Why a Word Info button is disabled (the egui Shell's `not_yet`).
fn not_yet(id: &str) -> &'static str {
    match id {
        "word_info.word_study" => "Rest the pointer on a word with a Strong's number first",
        _ => "Not available yet",
    }
}

impl Shell {
    /// The Word Info Tab's page.
    pub(crate) fn word_info_content(
        &mut self,
        tab: TabId,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let scroll = self.tab_page(tab).scroll.clone();
        scroll.begin();
        let page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .size_full()
            .px(px(look.pt(inset::PAGE.0)))
            .py(px(look.pt(inset::PAGE.1)))
            .bg(rgba(ch.field))
            .text_color(rgba(ch.ink))
            .text_size(px(look.pt(text::BODY)));
        let Some(word) = self.session.word_info.shown.clone() else {
            return page
                .child(
                    div()
                        .id(("word-info-empty", tab.0))
                        .role(Role::Label)
                        .aria_label(EMPTY_HINT)
                        .child(label(EMPTY_HINT, ch.muted, look.pt(text::BODY)))
                        .test_support(),
                )
                .into_any_element();
        };
        let width = self.page_width(tab);
        let measured = std::rc::Rc::clone(&self.tab_page(tab).width);
        let settings = self.session.text;
        let strongs = word.strongs();
        // People and places this Strong's number names (#149): a Factbook link.
        let named = self.session.factbook_entities_for(strongs);
        let big = TextSettings {
            size: settings.size * scale::HEADWORD,
            ..settings
        };
        let written = self.snippet(
            SnippetAsk {
                settings: big,
                on_page: false,
                ..SnippetAsk::page(("word-info-written", tab.0), &word.written, word.rtl, width)
            },
            look,
            window,
            cx,
        );
        let mut line = Vec::new();
        if let Some(t) = &word.transliteration {
            line.push(t.clone());
        }
        if let Some(g) = &word.gloss {
            line.push(format!("“{g}”"));
        }
        let mut column = div()
            .relative()
            .flex()
            .flex_col()
            .child(written)
            .when(!line.is_empty(), |c| {
                c.child(label_for(
                    ("word-info-gloss", tab.0),
                    line.join("  ·  "),
                    ch.ink,
                    look.pt(text::BODY),
                ))
            })
            .child(label_for(
                ("word-info-reference", tab.0),
                word.reference.clone(),
                ch.muted,
                look.pt(text::BODY),
            ))
            .child(div().h(px(look.pt(space::L))))
            .child(self.lemma_card(tab, &word.main, None, &settings, width, look, window, cx))
            .child(div().h(px(look.pt(space::M))));
        let mut buttons = wrapped(look);
        for (id, icon) in [
            ("word_info.word_study", Icon::WordStudy),
            ("word_info.search", Icon::Search),
        ] {
            let title = self.session.commands().get(id).map_or(id, |c| c.label);
            let enabled = self.session.is_enabled(id);
            let ink = rgba(if enabled { ch.ink } else { ch.muted });
            let key = SharedString::from(format!("{id}-{}", tab.0));
            let button = gpui_kit::base::Button::new(key.clone())
                .accessibility_label(title)
                .disabled(!enabled);
            let button = components::button_frame(button, look)
                .gap(px(look.pt(space::S)))
                .child(icon.element(look.pt(size::ICON), ink))
                .child(div().text_color(ink).child(title).test_text(title));
            let button = if enabled {
                button.on_click(cx.listener(move |this, _, _, cx| {
                    this.run_in(cx, id, &json!({}));
                }))
            } else {
                // Why, to a screen reader as well as on hover (#390 review N7).
                crate::menus::why_disabled(button, not_yet(id).to_string())
            };
            buttons = buttons.child(scroll.keep(key, button, cx));
        }
        if let Some(first) = named.first() {
            let (text_, tip) = match named.len() {
                1 => (
                    format!("Factbook: {}", first.name),
                    format!("Open the Factbook on {}", first.title()),
                ),
                n => (
                    format!("Factbook: {} ({n})", first.name),
                    format!("Choose among the {n} people and places with {strongs}"),
                ),
            };
            let key = SharedString::from(format!("word-info-factbook-{}", tab.0));
            let factbook = components::button(key.clone(), text_, look)
                .with_tip(format!("{tip} · Ctrl/Cmd-click opens a new Tab"))
                .on_click(cx.listener(move |this, e, _, cx| {
                    let params = json!({ "strongs": strongs.to_string(), "new_tab": new_tab(e) });
                    this.run_in(cx, "guide.factbook", &params);
                }));
            buttons = buttons.child(scroll.keep(key, factbook, cx));
        }
        let key = SharedString::from(format!("word-info-copy-{}", tab.0));
        let copy = components::button(key.clone(), "Copy", look)
            .with_tip("Copy the word, its reference and its cards")
            .on_click(cx.listener(|this, _, _, cx| {
                // Copy's text reaches the clipboard as an Effect, as from a key.
                this.run_in(cx, "word_info.copy", &json!({}));
            }));
        buttons = buttons.child(scroll.keep(key, copy, cx));
        column = column.child(buttons);
        if !word.parts.is_empty() {
            column = column.child(div().h(px(look.pt(space::L)))).child(labelled(
                ("word-info-parts", tab.0),
                PARTS,
                label(PARTS, ch.muted, look.pt(text::CAPTION)).font_weight(FontWeight::BOLD),
            ));
            for (i, p) in word.parts.iter().enumerate() {
                column = column
                    .child(div().h(px(look.pt(space::XS))))
                    .child(self.lemma_card(
                        tab,
                        &p.card,
                        Some((i, p.role.name())),
                        &settings,
                        width,
                        look,
                        window,
                        cx,
                    ));
            }
        }
        page.child(
            self.page_scroll(("word-info-scroll", tab.0), &scroll, cx)
                .flex_1()
                .min_h(px(0.0))
                .child(column.child(measure(measured)))
                .child(scroll.follow()),
        )
        .into_any_element()
    }

    /// One Lemma card: its role (a part's), Strong's number and gloss; the Lemma (Resource
    /// text); the Morphology (its code in a tooltip); and the Lexicon's gloss, or, for an entry
    /// with no gloss to cut, the Lexicon's name with Open in …, which opens that Lexicon at the
    /// entry (`lexicon.open` with its `resource`: the Preferred order may have changed since).
    #[allow(clippy::too_many_arguments)]
    fn lemma_card(
        &mut self,
        tab: TabId,
        card: &LemmaCard,
        role: Option<(usize, &str)>,
        settings: &TextSettings,
        width: f32,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let key = role.map_or_else(|| "main".to_string(), |(i, _)| format!("part-{i}"));
        let id = |what: &str| SharedString::from(format!("word-info-{what}-{}-{key}", tab.0));
        let inner = (width - 2.0 * look.pt(inset::CARD.0) - 2.0 * stroke::HAIR).max(0.0);
        let lemma = card.lemma.as_ref().map(|lemma| {
            let rtl = card.strongs.language() == StrongsLanguage::Hebrew;
            let big = TextSettings {
                size: settings.size * scale::SUBHEAD,
                ..*settings
            };
            self.snippet(
                SnippetAsk {
                    settings: big,
                    on_page: false,
                    ..SnippetAsk::page(id("lemma"), lemma, rtl, inner)
                },
                look,
                window,
                cx,
            )
        });
        let strongs = card.strongs;
        let head =
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::S)))
                .children(role.map(|(_, r)| hint_for(id("role"), r.to_string(), look)))
                .child(labelled(
                    id("strongs"),
                    strongs.to_string(),
                    label(strongs.to_string(), ch.lapis, look.pt(text::BODY))
                        .font_weight(FontWeight::BOLD),
                ))
                .children(card.gloss.as_ref().map(|g| {
                    label_for(id("gloss"), format!("“{g}”"), ch.muted, look.pt(text::BODY))
                }));
        let morphology = match (&card.morphology, &card.morph_code) {
            (Some(m), code) => Some(
                div()
                    .id(id("morphology"))
                    .role(Role::Label)
                    .aria_label(SharedString::from(m.clone()))
                    .child(label(m.clone(), ch.ink, look.pt(text::BODY)))
                    .when_some(code.clone(), |d, c| {
                        d.with_tip(format!("Morphology code: {c}"))
                    })
                    .test_support(),
            ),
            (None, Some(c)) => Some(
                div()
                    .id(id("morphology"))
                    .role(Role::Label)
                    .aria_label(MORPHOLOGY_NOT_READ)
                    .child(label(MORPHOLOGY_NOT_READ, ch.muted, look.pt(text::BODY)))
                    .with_tip(format!("Morphology code: {c}"))
                    .test_support(),
            ),
            (None, None) => None,
        };
        let lexicon = match &card.lexicon {
            Some(l) => match &l.text {
                Some(t) => wrapped(look)
                    .child(hint_for(
                        id("lexicon"),
                        format!("{}:", l.abbreviation),
                        look,
                    ))
                    .child(label_for(
                        id("lexicon-gloss"),
                        t.clone(),
                        ch.ink,
                        look.pt(text::BODY),
                    )),
                // An entry with no gloss line to cut: name its Lexicon and open it there.
                None => {
                    let resource = l.resource_id.clone();
                    let scroll = self.tab_page(tab).scroll.clone();
                    let open_in = link(id("open-in"), format!("Open in {}", l.abbreviation), look)
                        .with_tip("Open the Lexicon at this entry · Ctrl/Cmd-click: a new Tab")
                        .on_click(cx.listener(move |this, e, _, cx| {
                            let params = json!({
                                "strongs": strongs.to_string(),
                                "resource": resource,
                                "new_tab": new_tab(e),
                            });
                            this.run_in(cx, "lexicon.open", &params);
                        }));
                    wrapped(look)
                        .child(hint_for(
                            id("lexicon"),
                            format!("{}: no short gloss", l.abbreviation),
                            look,
                        ))
                        .child(scroll.keep(id("open-in"), open_in, cx))
                }
            },
            None => wrapped(look).child(hint_for(id("lexicon"), "No Lexicon entry", look)),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XS)))
            .w_full()
            .p(px(look.pt(inset::CARD.0)))
            .rounded(px(look.pt(radius::M)))
            .border(px(stroke::HAIR))
            .border_color(rgba(ch.rule))
            .bg(rgba(ch.surface))
            .child(head)
            .children(lemma)
            .children(morphology)
            .child(lexicon)
            .into_any_element()
    }
}
