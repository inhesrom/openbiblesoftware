//! The Topic Guide Tab (#148), as the egui Shell's `shell/topic_guide_tab.rs` draws it: one
//! topic (a Headword) across the library's topical indexes (Nave's, Torrey's) and
//! Dictionaries. The header names the topic, then the Guide's sections through the shared
//! Guide page ([`crate::guide`]): Topical Bible entries (subtopics with their Passages, whose
//! text shows inline on request and in a popover on hover), Dictionary articles, Key Passages
//! and Search. Text typed into the box shows the chooser (the topic, longer headwords and
//! synonyms from the topical indexes) until one topic is chosen. Everything shown is engine
//! data ([`obs_engine::topic_guide`]); this file only draws it.

use gpui_kit::base::{Button, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Role, SharedString, Window, div, px};
use obs_engine::topic_guide::display_topic;
use obs_engine::{
    CitedPassage, DictionaryArticle, Guide, GuideSection, Subtopic, TabId, TopicChooser,
    TopicalEntry, WordStatus,
};
use obs_layout::ColorRole;
use obs_model::{Direction, Key, ResourceType};
use obs_scripture::Passage;
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::guide::{
    Action, PageScroll, hint, hint_for, hint_page, label, label_for, labelled, loading, new_tab,
    row_margin, small_button, wrapped,
};
use crate::icons::Icon;
use crate::passage_guide::short;
use crate::theme::Look;
use crate::tokens::{radius, rgba, size, space, text};

/// The Topic Guide's text with no topic yet.
pub const EMPTY_HINT: &str = "Type a topic in the box above (Forgiveness, Prayer, Faith), or put \
                              this Guide in a Dictionary's Link set to follow it.";
/// Its example's button.
pub const SHOW_EXAMPLE: &str = "Show Forgiveness";
/// A subtopic's preview toggle, to show its Passages' text.
pub const SHOW_PASSAGES: &str = "Show the Passages' text here";
/// … and to hide it.
pub const HIDE_PASSAGES: &str = "Hide the Passages' text";
/// Subtopic rows of one entry shown before "Show all".
const SUBTOPICS_SHOWN: usize = 12;
/// Passages of one subtopic whose text is shown inline.
const PREVIEWS_SHOWN: usize = 8;
/// Lines of a Dictionary article's excerpt (the egui Factbook's `ARTICLE_LINES`).
const ARTICLE_LINES: usize = 4;

/// One subtopic row of the Topical Bible entries: one topical index can have several entries
/// on a topic (Torrey's PRAYER and PRAYER, ANSWERS TO), so the headword is part of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SubtopicId {
    resource_id: String,
    headword: String,
    index: usize,
}

/// The topic a `See` target opens: the headword before its comma (`SIN, FORGIVENESS OF` →
/// Sin), where the subtopic is.
fn see_topic(target: &str) -> String {
    let head = target.split(',').next().unwrap_or(target);
    display_topic(head)
}

/// Whether a Topic Guide Tab's chooser can go back to a topic (Cancel, Esc).
pub fn can_stop_choosing_topic(session: &obs_engine::Session, tab: TabId) -> bool {
    session.topic_guides.choosing(tab).is_some()
        && session
            .workspace
            .tab(tab)
            .is_some_and(|t| t.entry_history.current().is_some())
}

impl Shell {
    /// The Topic Guide Tab's page: the chooser while text typed into the box names several
    /// topics, else the topic's sections.
    pub(crate) fn topic_guide_content(
        &mut self,
        tab: TabId,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(t) = self.session.topic_guides.choosing(tab).map(str::to_string) {
            self.tab_page(tab).chooser.begin(window, cx);
            return self.topic_chooser_page(tab, &t, look, window, cx);
        }
        let page = self.tab_page(tab);
        page.scroll.begin(window, cx);
        // A link's popup goes when the pointer leaves it, which a link not drawn (its subtopic
        // row out of view, #499) never hears: the popup of a link the last frame did not draw
        // does not come back with it.
        if (page.hover.as_ref()).is_some_and(|(id, _)| page.scroll.focus_of(id.as_ref()).is_none())
        {
            page.hover = None;
        }
        let key = (self.session.workspace.tab(tab)).and_then(|t| t.entry_history.current());
        let Some(Key::Headword(topic)) = key else {
            let run = ("tab.go", json!({ "tab": tab.0, "text": "Forgiveness" }));
            return hint_page(self, tab, EMPTY_HINT, SHOW_EXAMPLE, run, look, cx);
        };
        let key = Key::Headword(topic.clone());
        self.tab_page(tab).show_key(&key);
        let title: SharedString = match self.session.topic_directory() {
            WordStatus::Ready(d) => d
                .title(&topic)
                .map_or_else(|| display_topic(&topic), str::to_string),
            _ => display_topic(&topic),
        }
        .into();
        let head = components::title(title.clone(), look)
            .test_text(title)
            .into_any_element();
        self.guide_page(tab, Guide::TopicGuide, &key, head, look, window, cx)
    }

    /// The chooser: the topics the typed text names. Click one to show it (Ctrl/Cmd-click: a
    /// new Topic Guide); Cancel or Esc goes back.
    fn topic_chooser_page(
        &mut self,
        tab: TabId,
        typed: &str,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let status = self.session.topic_chooser(typed);
        let can_cancel = can_stop_choosing_topic(&self.session, tab);
        let title: SharedString = format!("“{typed}”").into();
        let head = wrapped(look)
            .child(components::title(title.clone(), look).test_text(title))
            .when(can_cancel, |row| {
                row.child(
                    small_button(("topic-chooser-cancel", tab.0), "Cancel", look)
                        .with_tip("Back to the topic shown before (Esc)")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.page_act(tab, Action::StopChoosingTopic, cx);
                        })),
                )
            });
        let body = match &status {
            WordStatus::Loading => loading(format!("Looking up “{typed}”…"), look),
            WordStatus::Failed(e) => {
                let message = format!("“{typed}” could not be looked up.");
                self.error_state(tab, &message, e, look, cx)
            }
            WordStatus::Ready(c) => self.topic_choices(tab, typed, c, look, cx),
        };
        let width = std::rc::Rc::clone(&self.tab_page(tab).width);
        let _ = window;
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

    /// The chooser's rows: the topic, the Dictionaries that have it, and for a synonym what
    /// its topical index sends the reader to.
    fn topic_choices(
        &mut self,
        tab: TabId,
        typed: &str,
        chooser: &TopicChooser,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        if chooser.choices.is_empty() {
            let has_dictionary = (self.session.library.of_type(ResourceType::Dictionary))
                .next()
                .is_some();
            if has_dictionary {
                return label_for(
                    ("topic-chooser-none", tab.0),
                    format!("No topic is called “{typed}”. Try a shorter word (forgive, pray)."),
                    ch.muted,
                    look.pt(text::BODY),
                )
                .into_any_element();
            }
            let missing = GuideSection::TopicalEntries.missing_resource(
                false,
                None,
                &self.session.library,
                self.session.starter.manifest(),
            );
            return self.missing_resource(
                tab,
                "No Dictionary in your library. Add a topical index (Nave's Topical Bible) or a \
                 Dictionary to look up topics.",
                &missing,
                look,
                cx,
            );
        }
        let scroll = self.tab_page(tab).chooser.clone();
        let mut list = self
            .page_scroll(("topic-chooser", tab.0), &scroll, cx)
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XS)));
        let ring = rgba(ch.lapis);
        for (i, c) in chooser.choices.iter().enumerate() {
            let topic = c.topic.clone();
            let id = SharedString::from(format!("topic-choice-{}-{i}", tab.0));
            let mut line =
                wrapped(look).child(label(c.topic.clone(), ch.lapis, look.pt(text::BODY)));
            if !c.see.is_empty() {
                line = line.child(
                    label(
                        format!("see {}", c.see.join("; ")),
                        ch.ink,
                        look.pt(text::BODY),
                    )
                    .italic(),
                );
            }
            let row = Button::new(id.clone())
                .role(Role::Link)
                .accessibility_label(format!("Topic Guide: {}", c.topic))
                .flex_col()
                .items_start()
                .justify_start()
                .w_full()
                .py(px(look.pt(space::XXS)))
                .rounded(px(look.pt(radius::S)))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .hover(move |s| s.border_color(rgba(ch.hover_rule)))
                .focus_visible(move |s| s.border_color(ring))
                .cursor_pointer()
                .with_tip("Click to open its Topic Guide · Ctrl/Cmd-click opens a new Tab")
                .child(line)
                .child(hint(c.sources.join(", "), look))
                .on_click(cx.listener(move |this, e, _, cx| {
                    this.page_click(tab, Action::Topic(topic.clone(), new_tab(e)), e, cx);
                }));
            list = list.child(scroll.keep(id, row, cx));
        }
        let list = list
            .child(scroll.follow())
            .child(scroll.bar(("topic-chooser-bar", tab.0), look));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .gap(px(look.pt(space::S)))
            .child(label_for(
                ("topic-chooser-intro", tab.0),
                format!(
                    "{} topics for “{typed}”. Choose one:",
                    chooser.choices.len()
                ),
                ch.muted,
                look.pt(text::BODY),
            ))
            .child(list)
            .into_any_element()
    }

    /// Topical Bible entries: each topical index's entry, its subtopics with their Passages
    /// (hover one to read it; ▶ shows their text inline) and `See` links to other topics.
    pub(crate) fn topical_entries_section(
        &mut self,
        tab: TabId,
        entries: &[TopicalEntry],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let width = self.page_width(tab);
        let page = self.tab_page(tab);
        let all = page.expanded.contains(&GuideSection::TopicalEntries);
        let open_previews = page.topic_previews.clone();
        let scroll = page.scroll.clone();
        page.topic_rows.begin(&scroll.handle, width, look);
        let places = page.topic_rows.clone();
        let margin = row_margin(look);
        let mut longest = 0;
        let mut out = div().flex().flex_col().gap(px(look.pt(space::XS)));
        for (e, entry) in entries.iter().enumerate() {
            longest = longest.max(entry.subtopics.len());
            let aid = SharedString::from(format!("topic-entry-{}-{e}", tab.0));
            out = out.child(
                wrapped(look)
                    .child(labelled(
                        SharedString::from(format!("topic-entry-title-{}-{e}", tab.0)),
                        entry.article.title.clone(),
                        label(entry.article.title.clone(), ch.ink, look.pt(text::BODY)),
                    ))
                    .child(self.article_link(tab, aid, &entry.article, look, cx)),
            );
            let shown = if all {
                entry.subtopics.len()
            } else {
                entry.subtopics.len().min(SUBTOPICS_SHOWN)
            };
            for (i, sub) in entry.subtopics[..shown].iter().enumerate() {
                let sid = SubtopicId {
                    resource_id: entry.article.resource_id.clone(),
                    headword: entry.article.headword.clone(),
                    index: i,
                };
                let open = open_previews.contains(&sid);
                // A long topic shown in full has thousands of Passage links: a row out of
                // view keeps its height without being built (#183, #499).
                if let Some(h) = places.skipped(&sid, &scroll.handle, margin) {
                    out = out.child(
                        div()
                            .h(px(h))
                            .flex_none()
                            .relative()
                            .child(places.record(sid.clone(), &scroll.handle)),
                    );
                } else {
                    let row =
                        self.subtopic_row(tab, e, i, &sid, sub, open, &scroll, look, window, cx);
                    out = out.child(
                        row.relative()
                            .child(places.record(sid.clone(), &scroll.handle)),
                    );
                }
                let rid = format!("{}-{e}-{i}", tab.0);
                if open {
                    let pad = look.pt(space::XL) * f32::from(sub.level);
                    for (j, p) in sub.passages.iter().take(PREVIEWS_SHOWN).enumerate() {
                        let preview = self.one_line_preview(
                            tab,
                            SharedString::from(format!("subtopic-preview-{rid}-{j}")),
                            Passage::verse(p.start()),
                            width,
                            look,
                            window,
                            cx,
                        );
                        out = out
                            .child(div().pl(px(pad)).child(hint(short(*p), look)))
                            .child(preview);
                    }
                    if sub.passages.len() > PREVIEWS_SHOWN {
                        out = out.child(hint_for(
                            SharedString::from(format!("subtopic-more-{rid}")),
                            format!(
                                "{} more: hover a reference to read it",
                                sub.passages.len() - PREVIEWS_SHOWN
                            ),
                            look,
                        ));
                    }
                }
            }
            out = out.child(div().h(px(look.pt(space::S))));
        }
        if longest > SUBTOPICS_SHOWN {
            let b = self.show_all_button(
                tab,
                GuideSection::TopicalEntries,
                format!("Show all {longest} subtopics"),
                look,
                cx,
            );
            out = out.child(div().flex().child(b));
        }
        out.into_any_element()
    }

    /// One subtopic row of entry `e`: its preview toggle, label, Passage links, where it was
    /// found and See topics (the egui `subtopic_row`).
    #[allow(clippy::too_many_arguments)]
    fn subtopic_row(
        &mut self,
        tab: TabId,
        entry: usize,
        i: usize,
        sid: &SubtopicId,
        sub: &Subtopic,
        open: bool,
        scroll: &PageScroll,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let ch = look.chrome;
        let rid = format!("{}-{entry}-{i}", tab.0);
        let indent = look.pt(space::XL) * f32::from(sub.level.saturating_sub(1));
        let mut row = wrapped(look).pl(px(indent));
        if !sub.passages.is_empty() {
            let (arrow, what) = if open {
                (Icon::ChevronDown, HIDE_PASSAGES)
            } else {
                (Icon::ChevronRight, SHOW_PASSAGES)
            };
            let id = SharedString::from(format!("subtopic-toggle-{rid}"));
            let toggled = sid.clone();
            let toggle = components::icon_button(id.clone(), arrow, what, look)
                .h(px(look.pt(size::CONTROL_COMPACT)))
                .w(px(look.pt(size::CONTROL_COMPACT)))
                .aria_expanded(open)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page_act(tab, Action::TogglePreview(toggled.clone()), cx);
                }));
            row = row.child(scroll.keep(id, toggle, cx));
        }
        if !sub.label.is_empty() {
            // egui strengthens a first-level label: `.strong()` with its ink, which
            // keeps the colour and the regular weight (#452).
            row = row.child(labelled(
                SharedString::from(format!("subtopic-label-{rid}")),
                sub.label.clone(),
                label(sub.label.clone(), ch.ink, look.pt(text::BODY)),
            ));
        }
        for (j, p) in sub.passages.iter().enumerate() {
            let p = *p;
            let id = SharedString::from(format!("subtopic-passage-{rid}-{j}"));
            row = row.child(self.passage_link(
                tab,
                id,
                p,
                None,
                move |n| Action::Passage(p, n),
                look,
                window,
                cx,
            ));
        }
        if let Some(via) = &sub.via {
            row = row.child(hint_for(
                SharedString::from(format!("subtopic-via-{rid}")),
                format!("(from {via})"),
                look,
            ));
        }
        if !sub.see.is_empty() {
            row = row.child(label("see", ch.muted, look.pt(text::BODY)).italic());
            for (j, target) in sub.see.iter().enumerate() {
                let topic = see_topic(target);
                let id = SharedString::from(format!("subtopic-see-{rid}-{j}"));
                let to = topic.clone();
                let see = scroll
                    .link(id.clone(), display_topic(target), look, cx)
                    .flex_none()
                    .whitespace_nowrap()
                    .with_tip(format!(
                        "Open the Topic Guide on {topic} · Ctrl/Cmd-click opens a new Tab"
                    ))
                    .on_click(cx.listener(move |this, e, _, cx| {
                        this.page_click(tab, Action::Topic(to.clone(), new_tab(e)), e, cx);
                    }));
                row = row.child(see);
            }
        }
        row
    }

    /// Dictionary articles: each Dictionary's article on the topic, its link and the start of
    /// its text (the egui Factbook's `factbook_articles`, which the Topic Guide shares).
    pub(crate) fn dictionary_articles_section(
        &mut self,
        tab: TabId,
        articles: &[DictionaryArticle],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let width = self.page_width(tab);
        let mut out = div().flex().flex_col().gap(px(look.pt(space::S)));
        for (i, a) in articles.iter().enumerate() {
            let aid = SharedString::from(format!("article-{}-{i}", tab.0));
            let mut block = div().flex().flex_col().gap(px(look.pt(space::XXS))).child(
                wrapped(look)
                    .child(labelled(
                        SharedString::from(format!("article-title-{}-{i}", tab.0)),
                        a.article.title.clone(),
                        label(a.article.title.clone(), ch.ink, look.pt(text::BODY)),
                    ))
                    .child(self.article_link(tab, aid, &a.article, look, cx)),
            );
            if !a.excerpt.is_empty() {
                let rtl = a.direction == Direction::Rtl;
                block = block.child(self.guide_snippet(
                    SharedString::from(format!("article-excerpt-{}-{i}", tab.0)),
                    &a.excerpt,
                    ColorRole::Ink,
                    rtl,
                    ARTICLE_LINES,
                    width,
                    look,
                    window,
                    cx,
                ));
            }
            out = out.child(block);
        }
        out.into_any_element()
    }

    /// Key Passages: the most cited first, each with how often and its first line of text.
    pub(crate) fn topic_passages_section(
        &mut self,
        tab: TabId,
        passages: &[CitedPassage],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = self.page_width(tab);
        let mut out = div().flex().flex_col().gap(px(look.pt(space::XXS)));
        for (i, c) in passages.iter().enumerate() {
            let p = c.passage;
            let id = SharedString::from(format!("key-passage-{}-{i}", tab.0));
            let link = self.passage_link(
                tab,
                id,
                p,
                None,
                move |n| Action::Passage(p, n),
                look,
                window,
                cx,
            );
            let times = if c.citations == 1 {
                "cited once".to_string()
            } else {
                format!("cited {}×", c.citations)
            };
            let preview = self.one_line_preview(
                tab,
                SharedString::from(format!("key-passage-preview-{}-{i}", tab.0)),
                Passage::verse(p.start()),
                width,
                look,
                window,
                cx,
            );
            out = out
                .child(wrapped(look).child(link).child(hint_for(
                    SharedString::from(format!("key-passage-cited-{}-{i}", tab.0)),
                    times,
                    look,
                )))
                .child(preview);
        }
        out.into_any_element()
    }

    /// Search: hand the topic to the Search Tool's Library mode.
    pub(crate) fn topic_search_section(
        &mut self,
        tab: TabId,
        query: &str,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scroll = self.tab_page(tab).scroll.clone();
        let id = SharedString::from(format!("topic-search-{}", tab.0));
        let q = query.to_string();
        let t: SharedString = format!("Search your library for “{query}”").into();
        let button =
            components::button_frame(Button::new(id.clone()).accessibility_label(t.clone()), look)
                .child(div().child(t.clone()).test_text(t))
                .with_tip(
                    "Search every Commentary, Lexicon and Dictionary in the Search Tool · Ctrl/Cmd \
                 opens it beside this Guide",
                )
                .on_click(cx.listener(move |this, e, _, cx| {
                    this.page_click(tab, Action::SearchTopic(q.clone(), new_tab(e)), e, cx);
                }));
        div()
            .flex()
            .child(scroll.keep(id, button, cx))
            .into_any_element()
    }

    /// Apply a Topic Guide action (the egui `topic_action`).
    pub(crate) fn topic_act(&mut self, tab: TabId, action: Action) {
        match action {
            Action::Topic(topic, true) => {
                self.run(
                    "guide.topic_guide",
                    &json!({ "topic": topic, "new_tab": true }),
                );
            }
            Action::Topic(topic, false) => {
                self.session.stop_choosing_topic(tab);
                self.session
                    .workspace
                    .navigate_entry(tab, Key::Headword(topic));
            }
            Action::TogglePreview(id) => {
                let previews = &mut self.tab_page(tab).topic_previews;
                if !previews.remove(&id) {
                    previews.insert(id);
                }
            }
            Action::SearchTopic(text_, new_tab) => {
                self.run(
                    "search.run",
                    &json!({ "text": text_, "mode": "library", "split": new_tab }),
                );
            }
            Action::StopChoosingTopic => self.session.stop_choosing_topic(tab),
            _ => {}
        }
    }
}
