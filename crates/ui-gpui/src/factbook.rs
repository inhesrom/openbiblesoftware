//! The Factbook Tab (#149), as the egui Shell's `shell/factbook_tab.rs` draws it: a hub page
//! for one person, people group or place. The header (name, what tells it from others of that
//! name, kind, where the Bible names it), then the Guide's sections through the shared Guide
//! page ([`crate::guide`]): Summary, Map (#150), Key Passages, Dictionary articles (shared with
//! the Topic Guide) and Related people and places. A name typed into the box shows the chooser
//! instead, until one entity is chosen; the People & places directory it needs is loaded on the
//! Session's job queue (`Session::people_directory`), so a chooser opened first thing loads it
//! by itself, the tick's one poll picking it up. Everything shown is engine data
//! ([`obs_engine::factbook`]); this file only draws it.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::base::{Button, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Role, SharedString, Window, div, px};
use obs_engine::{
    EntityCard, EntityLink, FactbookChooser, FactbookSummary, Guide, GuideSection, MapPlace,
    RelatedEntity, TabId, WordStatus,
};
use obs_model::{Key, ResourceType};
use obs_scripture::{Book, Passage, RefStyle, Standard, format_passage};
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::guide::{
    Action, hint, hint_for, hint_page, label, label_for, loading, new_tab, small_button, wrapped,
};
use crate::map::{Fit, LOCATIONS_SPAN, MINI_MAP_SPAN, MapScene, map_element};
use crate::theme::Look;
use crate::tokens::{chart, radius, rgba, space, text};

/// The Factbook's text with no person or place yet.
pub const EMPTY_HINT: &str = "Type the name of a person or place in the box above (Abraham, \
                              John, Bethel), or click a name in a Passage Guide's People & \
                              places.";
/// Its example's button.
pub const SHOW_EXAMPLE: &str = "Show Abraham";
/// A chooser row's and a Related row's tooltip.
const CARD_TIP: &str = "Click to open its Factbook · Ctrl/Cmd-click opens a new Tab";
/// Key Passages shown before "Show all".
const PASSAGES_SHOWN: usize = 40;

/// Whether a Factbook Tab's chooser can go back to the person or place shown before (Cancel,
/// Esc).
pub fn can_stop_choosing_factbook(session: &obs_engine::Session, tab: TabId) -> bool {
    session.factbooks.choosing(tab).is_some()
        && session
            .workspace
            .tab(tab)
            .is_some_and(|t| t.entry_history.current().is_some())
}

/// What the chooser lists: those called `name`, then those whose names start with it (#261).
pub fn chooser_heading(chooser: &FactbookChooser, name: &str) -> String {
    let all = chooser.choices.len();
    let more = all - chooser.exact.min(all);
    match (chooser.exact, more) {
        (_, 0) => format!("{all} people and places called “{name}”. Choose one:"),
        (0, _) => format!("{all} people and places whose names start with “{name}”. Choose one:"),
        (exact, more) => {
            format!("{exact} called “{name}”, then {more} whose names start with it. Choose one:")
        }
    }
}

/// A Passage without its book, to sit beside the book name: `Gen 12:1` → `12:1`, `1 Sam
/// 17:45` → `17:45`. A whole single-chapter book keeps its name.
pub fn in_book(p: Passage) -> String {
    let short = format_passage(p, &Standard, RefStyle::Short);
    let book = p.start().book.abbrev();
    short
        .strip_prefix(book)
        .and_then(|rest| rest.strip_prefix(' '))
        .map_or_else(|| short.clone(), str::to_string)
}

impl Shell {
    /// What Factbook Tab `tab`'s Map drew in its last frame (tests).
    pub fn factbook_map(&self, tab: TabId) -> Option<crate::map::MapDrawn> {
        (self.tab_pages.get(&tab)).map(|p| p.map.borrow().drawn.clone())
    }

    /// The Factbook Tab's page: the chooser while a name typed into the box names several,
    /// else the person or place and its sections.
    pub(crate) fn factbook_content(
        &mut self,
        tab: TabId,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(name) = self.session.factbooks.choosing(tab).map(str::to_string) {
            self.tab_page(tab).chooser.begin(window, cx);
            return self.factbook_chooser_page(tab, &name, look, window, cx);
        }
        self.tab_page(tab).scroll.begin(window, cx);
        let key = (self.session.workspace.tab(tab)).and_then(|t| t.entry_history.current());
        let Some(Key::Headword(id)) = key else {
            let run = ("tab.go", json!({ "tab": tab.0, "text": "Abraham" }));
            return hint_page(self, tab, EMPTY_HINT, SHOW_EXAMPLE, run, look, cx);
        };
        let key = Key::Headword(id.clone());
        self.tab_page(tab).show_entity(&key);
        let card = self.session.factbook_card(&id);
        let head = self.factbook_header(tab, &id, &card, look, window, cx);
        self.guide_page(tab, Guide::Factbook, &key, head, look, window, cx)
    }

    /// The header: name, what tells it apart, and its kind, region and where it is named; its
    /// loading or error state while the directory loads or when it failed.
    fn factbook_header(
        &mut self,
        tab: TabId,
        id: &str,
        card: &WordStatus<EntityCard>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let name = obs_engine::people_places::display_name(id);
        let title = |t: String| {
            let t: SharedString = t.into();
            components::title(t.clone(), look).test_text(t)
        };
        match card {
            WordStatus::Ready(c) => div()
                .flex()
                .flex_col()
                .gap(px(look.pt(space::XXS)))
                .child(wrapped(look).child(title(c.name.clone())).children(
                    c.distinction.as_ref().map(|d| {
                        label_for(
                            ("factbook-distinction", tab.0),
                            d.clone(),
                            ch.ink,
                            look.pt(text::BODY),
                        )
                    }),
                ))
                .child(label_for(
                    ("factbook-details", tab.0),
                    c.details(),
                    ch.muted,
                    look.pt(text::BODY),
                ))
                .into_any_element(),
            // The directory loads on the Session's queue: frames come until it has (the egui
            // `background_repaint` while `factbooks.is_busy()`).
            WordStatus::Loading => {
                window.request_animation_frame();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(look.pt(space::XS)))
                    .child(title(name.clone()))
                    .child(loading(format!("Loading {name}…"), look))
                    .into_any_element()
            }
            WordStatus::Failed(e) => {
                let message = format!("{name} could not be loaded.");
                div()
                    .flex()
                    .flex_col()
                    .gap(px(look.pt(space::XS)))
                    .child(title(name))
                    .child(self.error_state(tab, &message, e, look, cx))
                    .into_any_element()
            }
        }
    }

    /// The chooser: every person or place with the typed name, each told apart by its facts.
    /// Click one to show it (Ctrl/Cmd-click: a new Factbook); Cancel or Esc goes back.
    fn factbook_chooser_page(
        &mut self,
        tab: TabId,
        name: &str,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let status = self.session.factbook_chooser(name);
        let can_cancel = can_stop_choosing_factbook(&self.session, tab);
        let title: SharedString = format!("“{name}”").into();
        let head = wrapped(look)
            .child(components::title(title.clone(), look).test_text(title))
            .when(can_cancel, |row| {
                row.child(
                    small_button(("factbook-chooser-cancel", tab.0), "Cancel", look)
                        .with_tip("Back to the person or place shown before (Esc)")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.page_act(tab, Action::StopChoosingFactbook, cx);
                        })),
                )
            });
        let body = match &status {
            // The directory loads on the Session's queue: frames come until it has (the egui
            // `background_repaint` while `factbooks.is_busy()`), the first one too.
            WordStatus::Loading => {
                window.request_animation_frame();
                loading(format!("Looking up “{name}”…"), look)
            }
            WordStatus::Failed(e) => {
                let message = format!("“{name}” could not be looked up.");
                self.error_state(tab, &message, e, look, cx)
            }
            WordStatus::Ready(c) => self.factbook_choices(tab, name, c, look, cx),
        };
        let width = Rc::clone(&self.tab_page(tab).width);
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

    /// The chooser's rows, or why there are none.
    fn factbook_choices(
        &mut self,
        tab: TabId,
        name: &str,
        chooser: &FactbookChooser,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        if chooser.choices.is_empty() {
            let has_index = (self.session.library.of_type(ResourceType::PeopleAndPlaces))
                .next()
                .is_some();
            if has_index {
                return label_for(
                    ("factbook-chooser-none", tab.0),
                    format!(
                        "No person or place is called “{name}”. Try another spelling (Abram, \
                         Jacob, Bethlehem)."
                    ),
                    ch.muted,
                    look.pt(text::BODY),
                )
                .into_any_element();
            }
            // The index the Factbook's sections read is what the chooser needs too (#135).
            let missing = GuideSection::Summary.missing_resource(
                false,
                None,
                &self.session.library,
                self.session.starter.manifest(),
            );
            return self.missing_resource(
                tab,
                "No People & places index in your library. Add one (TIPNR) to look up people \
                 and places.",
                &missing,
                look,
                cx,
            );
        }
        let scroll = self.tab_page(tab).chooser.clone();
        let mut list = self
            .page_scroll(("factbook-chooser", tab.0), &scroll, cx)
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .gap(px(look.pt(space::XS)));
        for (i, c) in chooser.choices.iter().enumerate() {
            let id = SharedString::from(format!("factbook-choice-{}-{i}", tab.0));
            let row = card_row(id.clone(), c, None, look);
            let entity = c.entity.clone();
            let row = row.on_click(cx.listener(move |this, e, _, cx| {
                let action = Action::FactbookEntity(entity.clone(), new_tab(e));
                this.page_click(tab, action, e, cx);
            }));
            list = list.child(scroll.keep(id, row, cx));
        }
        let list = list
            .child(scroll.follow())
            .child(scroll.bar(("factbook-chooser-bar", tab.0), look));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .gap(px(look.pt(space::S)))
            .child(label_for(
                ("factbook-chooser-intro", tab.0),
                chooser_heading(chooser, name),
                ch.muted,
                look.pt(text::BODY),
            ))
            .child(list)
            .into_any_element()
    }

    /// Summary: other names, what the name means, and family (each relative a link).
    pub(crate) fn factbook_summary_section(
        &mut self,
        tab: TabId,
        sum: &FactbookSummary,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let scroll = self.tab_page(tab).scroll.clone();
        let mut out = div().flex().flex_col().gap(px(look.pt(space::XS)));
        if !sum.other_names.is_empty() {
            let names = sum.other_names.join(", ");
            out = out.child(
                wrapped(look)
                    .child(hint_for(("factbook-also", tab.0), "Also called", look))
                    .child(label_for(
                        ("factbook-other-names", tab.0),
                        names,
                        ch.ink,
                        look.pt(text::BODY),
                    )),
            );
        }
        if let Some(m) = &sum.meaning {
            let article = m.article.clone();
            let id = SharedString::from(format!("factbook-meaning-link-{}", tab.0));
            let source = scroll
                .link(
                    id.clone(),
                    format!("— {}", m.article.abbreviation),
                    look,
                    cx,
                )
                .text_size(px(look.pt(text::SMALL)))
                .with_tip(format!(
                    "Open {} at “{}” · Ctrl/Cmd-click opens a new Tab",
                    m.article.title, m.article.headword
                ))
                .on_click(cx.listener(move |this, e, _, cx| {
                    this.page_click(tab, Action::Article(article.clone(), new_tab(e)), e, cx);
                }));
            out = out.child(
                wrapped(look)
                    .child(hint_for(("factbook-means", tab.0), "Name means", look))
                    .child(label_for(
                        ("factbook-meaning", tab.0),
                        format!("“{}”", m.text),
                        ch.ink,
                        look.pt(text::BODY),
                    ))
                    .child(source),
            );
        }
        for (f, fact) in sum.family.iter().enumerate() {
            let mut row = wrapped(look).gap(px(look.pt(space::XS))).child(hint_for(
                SharedString::from(format!("factbook-fact-{}-{f}", tab.0)),
                fact.label,
                look,
            ));
            let n = fact.people.len();
            for (i, p) in fact.people.iter().enumerate() {
                let id = SharedString::from(format!("factbook-relative-{}-{f}-{i}", tab.0));
                let item = self.entity_link(tab, id, p, look, cx);
                // `Nahor, Haran`: the comma right after its item, never alone on a line
                // (#261).
                row = row.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .child(item)
                        .when(i + 1 < n, |d| {
                            d.child(label(",", ch.muted, look.pt(text::BODY)))
                        }),
                );
            }
            out = out.child(row);
        }
        out.into_any_element()
    }

    /// A relative's name as a link to their Factbook (plain text when there is none).
    fn entity_link(
        &mut self,
        tab: TabId,
        id: SharedString,
        p: &EntityLink,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let text_ = if p.uncertain {
            format!("{} (?)", p.name)
        } else {
            p.name.clone()
        };
        if !p.known {
            return label_for(id, text_, look.chrome.ink, look.pt(text::BODY)).into_any_element();
        }
        let tip = if p.uncertain {
            format!(
                "The source is unsure of this link · Open the Factbook on {} · Ctrl/Cmd-click \
                 opens a new Tab",
                p.name
            )
        } else {
            format!(
                "Open the Factbook on {} · Ctrl/Cmd-click opens a new Tab",
                p.name
            )
        };
        let scroll = self.tab_page(tab).scroll.clone();
        let entity = p.entity.clone();
        let button = scroll
            .link(id.clone(), text_, look, cx)
            .with_tip(tip)
            .on_click(cx.listener(move |this, e, _, cx| {
                let action = Action::FactbookEntity(entity.clone(), new_tab(e));
                this.page_click(tab, action, e, cx);
            }));
        button.into_any_element()
    }

    /// Key Passages: every Passage that mentions them, by Bible book; click one to read it.
    pub(crate) fn key_passages_section(
        &mut self,
        tab: TabId,
        passages: &[Passage],
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let mut by_book: BTreeMap<Book, Vec<Passage>> = BTreeMap::new();
        for p in passages {
            by_book.entry(p.start().book).or_default().push(*p);
        }
        let page = self.tab_page(tab);
        let expanded = page.expanded.contains(&GuideSection::KeyPassages);
        let scroll = page.scroll.clone();
        let mut left = if expanded {
            passages.len()
        } else {
            PASSAGES_SHOWN
        };
        let mut out = div().flex().flex_col().gap(px(look.pt(space::XXS)));
        for (book, list) in &by_book {
            if left == 0 {
                break;
            }
            let shown = &list[..list.len().min(left)];
            left -= shown.len();
            let heading = format!("{} · {}", book.name(), list.len());
            let mut row = wrapped(look).child(crate::guide::labelled(
                SharedString::from(format!("factbook-book-{}-{}", tab.0, book.abbrev())),
                heading.clone(),
                label(heading, ch.ink, look.pt(text::BODY)),
            ));
            for (i, p) in shown.iter().enumerate() {
                let id =
                    SharedString::from(format!("factbook-passage-{}-{}-{i}", tab.0, book.abbrev()));
                let passage = *p;
                let short = format_passage(*p, &Standard, RefStyle::Short);
                let button = scroll
                    .link(id.clone(), in_book(*p), look, cx)
                    .with_tip(format!("Read {short} · Ctrl/Cmd-click opens a new Tab"))
                    .on_click(cx.listener(move |this, e, _, cx| {
                        this.page_click(tab, Action::Passage(passage, new_tab(e)), e, cx);
                    }));
                row = row.child(button);
            }
            out = out.child(row);
        }
        if passages.len() > PASSAGES_SHOWN {
            let all = format!("Show all {}", passages.len());
            out = out.child(self.show_all_button(tab, GuideSection::KeyPassages, all, look, cx));
        }
        out.into_any_element()
    }

    /// Related people and places: each as a chooser-like row, with how they relate.
    pub(crate) fn related_section(
        &mut self,
        tab: TabId,
        rows: &[RelatedEntity],
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.tab_page(tab);
        let all = page.expanded.contains(&GuideSection::Related);
        let scroll = page.scroll.clone();
        let shown = if all {
            rows.len()
        } else {
            rows.len().min(crate::passage_guide::ROWS_SHOWN)
        };
        let mut out = div().flex().flex_col().gap(px(look.pt(space::XXS)));
        for (i, r) in rows[..shown].iter().enumerate() {
            let id = SharedString::from(format!("factbook-related-{}-{i}", tab.0));
            let entity = r.card.entity.clone();
            let row = card_row(id.clone(), &r.card, Some(&r.why), look).on_click(cx.listener(
                move |this, e, _, cx| {
                    let action = Action::FactbookEntity(entity.clone(), new_tab(e));
                    this.page_click(tab, action, e, cx);
                },
            ));
            out = out.child(scroll.keep(id, row, cx));
        }
        if rows.len() > crate::passage_guide::ROWS_SHOWN {
            let label_all = format!("Show all {}", rows.len());
            out = out.child(self.show_all_button(tab, GuideSection::Related, label_all, look, cx));
        }
        out.into_any_element()
    }

    /// The Map (#150): a place at every location it may have had, each with how confident
    /// that is; for a person, the places they lived in (click one for its Factbook). `subject`
    /// is the Factbook's entity: when the map shows only it, it is a place's own map.
    pub(crate) fn factbook_map_section(
        &mut self,
        tab: TabId,
        places: &[MapPlace],
        subject: &str,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let one_place = matches!(places, [p] if p.entity == subject);
        // A place's several locations fill the map; one location, or a person's places, show
        // with the land around them.
        let span = if one_place && places.iter().any(|p| p.points.len() > 1) {
            LOCATIONS_SPAN
        } else {
            MINI_MAP_SPAN
        };
        let description = format!(
            "Map: {}",
            places
                .iter()
                .map(MapPlace::describe)
                .collect::<Vec<_>>()
                .join("; ")
        );
        let scene = Rc::new(MapScene {
            places: places.to_vec(),
            selected: None,
            current: None,
            all_points: one_place,
            interactive: false,
            description,
            fit_to: places.to_vec(),
            fit: Some(Fit {
                all_points: one_place,
                min_span: span,
            }),
        });
        let page = self.tab_page(tab);
        let state = Rc::clone(&page.map);
        let scroll = page.scroll.clone();
        // Fitted again in every frame, as egui's: the map is not moved by the user.
        state.borrow_mut().refit = true;
        let this = cx.weak_entity();
        let on_place: Option<crate::map::OnPlace> = (!one_place).then(|| {
            let open: crate::map::OnPlace = Rc::new(move |entity, new_tab, _, cx| {
                let _ = this.update(cx, |s, cx| {
                    s.page_act(tab, Action::FactbookEntity(entity, new_tab), cx);
                });
            });
            open
        });
        let map_id = SharedString::from(format!("factbook-map-{}", tab.0));
        let focus = scroll.handle_for(&map_id, cx);
        let map = map_element(
            ("factbook-map", tab.0),
            state,
            scene,
            on_place,
            focus.clone(),
            look,
        );
        let mut out = div().flex().flex_col().gap(px(look.pt(space::XXS))).child(
            div()
                .relative()
                .w_full()
                .h(px(look.pt(chart::MINI_MAP)))
                .mb(px(look.pt(space::XS)))
                .overflow_hidden()
                .child(map)
                .child(scroll.note(map_id, focus)),
        );
        for (i, place) in places.iter().enumerate() {
            if one_place {
                for (j, point) in place.points.iter().enumerate() {
                    out = out.child(label_for(
                        SharedString::from(format!("factbook-location-{}-{i}-{j}", tab.0)),
                        format!("{} · {}", point.location, point.confidence.label()),
                        ch.muted,
                        look.pt(text::BODY),
                    ));
                }
            } else {
                let id = SharedString::from(format!("factbook-place-{}-{i}", tab.0));
                let entity = place.entity.clone();
                let button = scroll
                    .link(id.clone(), place.describe(), look, cx)
                    .with_tip(format!("Open {}'s Factbook", place.name))
                    .on_click(cx.listener(move |this, e, _, cx| {
                        let action = Action::FactbookEntity(entity.clone(), new_tab(e));
                        this.page_click(tab, action, e, cx);
                    }));
                out = out.child(div().flex().child(button));
            }
        }
        out.into_any_element()
    }

    /// Apply a Factbook's own action (the egui `factbook_action`).
    pub(crate) fn factbook_act(&mut self, tab: TabId, action: Action) {
        match action {
            Action::FactbookEntity(id, true) => {
                self.run("guide.factbook", &json!({ "entity": id, "new_tab": true }));
            }
            Action::FactbookEntity(id, false) => {
                self.run("tab.go", &json!({ "tab": tab.0, "text": id }));
            }
            Action::StopChoosingFactbook => self.session.stop_choosing_factbook(tab),
            _ => {}
        }
    }
}

/// One person or place as a clickable row: `John (son of Zebedee)`, its details, and `why`
/// (Related) or what else it is called (chooser). A Link named "Factbook: <title>".
fn card_row(id: SharedString, c: &EntityCard, why: Option<&str>, look: &Look) -> Button {
    let ch = look.chrome;
    let ring = rgba(ch.lapis);
    let mut line = wrapped(look).child(label(c.title(), ch.lapis, look.pt(text::BODY)));
    if let Some(why) = why {
        line = line.child(label(why.to_string(), ch.ink, look.pt(text::BODY)));
    }
    if let Some(also) = &c.also_called {
        line =
            line.child(label(format!("also called {also}"), ch.ink, look.pt(text::BODY)).italic());
    }
    Button::new(id)
        .role(Role::Link)
        .accessibility_label(format!("Factbook: {}", c.title()))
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
        .with_tip(CARD_TIP)
        .child(line)
        .child(hint(c.details(), look))
}

#[cfg(test)]
mod tests {
    use obs_scripture::Verse;

    use super::*;

    /// #261 GUIDES-13: the chooser says which are called the name and which only start
    /// with it (the egui test of the same name).
    #[test]
    fn the_chooser_heading_tells_exact_names_from_longer_ones() {
        let card = |name: &str| EntityCard {
            entity: format!("{name}@Gen.1.1"),
            name: name.into(),
            distinction: None,
            kind: obs_model::EntityKind::Place,
            region: None,
            passages: 1,
            first: None,
            last: None,
            also_called: None,
        };
        let chooser = |exact, names: &[&str]| FactbookChooser {
            query: "Beth".into(),
            choices: names.iter().map(|n| card(n)).collect(),
            exact,
        };
        assert_eq!(
            chooser_heading(&chooser(1, &["Beth-eked", "Bethel", "Bethlehem"]), "Beth"),
            "1 called “Beth”, then 2 whose names start with it. Choose one:"
        );
        assert_eq!(
            chooser_heading(&chooser(0, &["Bethel", "Bethlehem"]), "Beth"),
            "2 people and places whose names start with “Beth”. Choose one:"
        );
        assert_eq!(
            chooser_heading(&chooser(2, &["Antioch", "Antioch"]), "Antioch"),
            "2 people and places called “Antioch”. Choose one:"
        );
    }

    #[test]
    fn in_book_drops_the_whole_book_abbreviation() {
        let at = |b, c, v| in_book(Passage::verse(Verse::new(b, c, v)));
        assert_eq!(at(Book::Genesis, 12, 1), "12:1");
        assert_eq!(at(Book::FirstSamuel, 17, 45), "17:45");
        assert_eq!(at(Book::SongOfSongs, 1, 1), "1:1");
    }
}
