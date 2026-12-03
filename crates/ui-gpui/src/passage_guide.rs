//! The Passage Guide (#53) and the Exegetical Guide's page (#144), as the egui Shell's
//! `shell/guide_tab.rs` (`passage_keyed_guide_body`), `guide_words.rs`, `guide_parallels.rs`
//! and `references.rs` (`reference_groups`, `preview`) draw them: the Guide's Passage, then its
//! sections through the shared Guide page ([`crate::guide`]). Everything shown is the engine's
//! pure data, computed on the job queue; this file only draws it and opens what a row links
//! to.
//!
//! - **Commentaries:** one row per Commentary, its title and section, the section's heading
//!   and first lines (Resource text); hovering shows more of it, a click opens the Commentary
//!   at the section (its open Tab, else a new one in the Guide's Link set; Ctrl/Cmd: a new
//!   Tab).
//! - **Cross-references:** grouped by source Verse, the top targets of each (Show all / Show
//!   less), each a link with the ★ Bible's first line under it; hovering one reads it in a
//!   popover, a click moves the Guide's Link set there.
//! - **Parallel passages (#212):** grouped by the part of the Passage they are parallel to,
//!   with their heading and the ★ Bible's first line; a click compares one in Text
//!   Comparison.
//! - **Key words (#54):** rarest first, Lemma, transliteration, Gloss and counts; a click
//!   opens a Word Study (the open one moves; Ctrl/Cmd: a new one).
//! - **People & places (#54):** the name as the Passage gives it (its Factbook, #149), kind and
//!   region, facts, the Verses that mention them and Dictionary article links.
//!
//! A Passage link's preview is read from the ★ Bible as a reference in the text is
//! ([`crate::references`]); a row's one-line preview is read on a worker
//! ([`crate::references::PassagePreviews`]) and laid out by our pipeline.

use std::rc::Rc;

use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, FontWeight, Pixels, Point, Role, SharedString, Window, canvas, div,
    point, px,
};
use obs_engine::cross_references::{ReferenceGroup, TOP_REFERENCES};
use obs_engine::{
    ArticleLink, CommentaryRow, Guide, GuideSection, KeyWords, ParallelPassages, PersonOrPlace,
    TabId, TabKind,
};
use obs_layout::{ColorRole, TextSettings};
use obs_model::{Direction, Key, ResourceType};
use obs_scripture::{Passage, RefStyle, Standard, StrongsNumber, format_passage};
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::guide::{
    Action, SnippetAsk, hint, hint_for, hint_page, label, label_for, labelled, link, new_tab,
    placeholder_line, small_button, wrapped,
};
use crate::theme::Look;
use crate::tokens::{radius, rgba, share, size, space, stroke, text};

/// The Passage and Exegetical Guides' text with no Passage yet.
pub const EMPTY_HINT: &str = "Type a Passage in the box above (for example “Jn 3:16-18”), or put \
                              this Guide in a Bible's Link set to follow it.";
/// Its example's button.
pub const SHOW_EXAMPLE: &str = "Show John 3:16-18";
/// The hint in a Commentary row's popup.
pub const COMMENTARY_HINT: &str = "Click to open this section · Ctrl/Cmd-click opens a new Tab";
/// What the hint under a Parallel passage's link says.
pub const COMPARE_HINT: &str =
    "Click to compare it in Text Comparison · Ctrl/Cmd-click opens a new one";
/// A preview with no Bible to read it from.
pub const NO_BIBLE_PREVIEW: &str = "Add a Bible to your library to see previews.";
/// A preview that could not be read.
pub const PREVIEW_FAILED: &str = "The preview could not be read.";
/// Rows shown before "Show all" (the egui `ROWS_SHOWN`).
pub const ROWS_SHOWN: usize = 12;
/// Lines of a Commentary row's excerpt (#15: "the first ~3 lines").
const ROW_LINES: usize = 3;
/// Lines of excerpt in a Commentary row's hover popup.
const POPUP_LINES: usize = 14;
/// Width of the Lemma column of a Key word row.
const LEMMA_W: f32 = size::LABEL_COLUMN_WIDE;
/// Values of one fact shown before "+N".
const FACT_VALUES: usize = 5;

/// `John 3:16`.
pub(crate) fn short(p: Passage) -> String {
    format_passage(p, &Standard, RefStyle::Short)
}

/// A thin rule between groups (the egui `separator`).
pub(crate) fn separator(look: &Look) -> Div {
    div()
        .h(px(stroke::HAIR))
        .w_full()
        .my(px(look.pt(space::XS)))
        .bg(rgba(look.chrome.rule))
}

/// A popup beside the pointer at `at`, kept inside the window (the egui `Tooltip` at the
/// pointer).
pub(crate) fn popup_at(at: Point<Pixels>, look: &Look, body: AnyElement) -> AnyElement {
    gpui_kit::deferred(
        gpui_kit::anchored()
            .position(point(
                at.x + px(look.pt(space::M)),
                at.y + px(look.pt(space::L)),
            ))
            .snap_to_window()
            .child(body),
    )
    .with_priority(2)
    .into_any_element()
}

impl Shell {
    /// A Passage Guide's or Exegetical Guide's page: the Passage, then the Guide's sections.
    pub(crate) fn passage_guide_content(
        &mut self,
        tab: TabId,
        guide: Guide,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.tab_page(tab).scroll.begin();
        let passage = (self.session.workspace.tab(tab)).and_then(|t| t.shown_passage());
        let Some(passage) = passage else {
            let run = ("tab.go", json!({ "tab": tab.0, "text": "Jn 3:16-18" }));
            return hint_page(self, tab, EMPTY_HINT, SHOW_EXAMPLE, run, look, cx);
        };
        let key = Key::Passage(passage);
        self.tab_page(tab).show_key(&key);
        let title: SharedString = format_passage(passage, &Standard, RefStyle::Long).into();
        let head = components::title(title.clone(), look)
            .test_text(title)
            .into_any_element();
        self.guide_page(tab, guide, &key, head, look, window, cx)
    }

    /// Apply what the user did on any Guide's page: `guide_act` with the Tab's own kind of
    /// Guide.
    pub(crate) fn page_act(&mut self, tab: TabId, action: Action, cx: &mut Context<Self>) {
        let guide = match self.session.workspace.tab(tab).map(|t| &t.kind) {
            Some(TabKind::Guide(g)) => *g,
            _ => Guide::PassageGuide,
        };
        self.guide_act(tab, guide, action, cx);
    }

    /// [`Self::page_act`] for a click `e` on a control of Tab `tab`'s page. A click from the
    /// keyboard (Enter, Space) that shows another Tab takes the keyboard there, to that Tab's
    /// tab: the keys go on to the Tab that is focused, as egui's act on it (Ctrl+W closes the
    /// Word Study a word opened, not the Guide). One that replaces the page (a topic chosen)
    /// takes it to this Tab's tab, so Tab goes on from there.
    pub(crate) fn page_click(
        &mut self,
        tab: TabId,
        action: Action,
        e: &gpui_kit::ClickEvent,
        cx: &mut Context<Self>,
    ) {
        // A topic chosen in the chooser, or a person or place in a Factbook, replaces the page,
        // and the control with it.
        let replaces = matches!(
            action,
            Action::Topic(_, false) | Action::FactbookEntity(_, false)
        );
        self.page_act(tab, action, cx);
        if !matches!(e, gpui_kit::ClickEvent::Keyboard(_)) {
            return;
        }
        // The action focuses this Tab first, so another focused after it is the one it showed,
        // even if it was focused before (Tab moves the keyboard without focusing).
        let to = match self.session.workspace.focused() {
            Some(t) if t != tab => Some(t),
            _ => replaces.then_some(tab),
        };
        if let Some(t) = to {
            self.session
                .workspace
                .push_effect(obs_engine::Effect::KeyboardToTab(t));
        }
    }

    /// `button`, control `id` of Tab `tab`'s page, noting while the pointer is on it (its hover
    /// popup shows, [`Self::hovered_at`]).
    pub(crate) fn hoverable(
        &mut self,
        tab: TabId,
        id: SharedString,
        button: Button,
        cx: &mut Context<Self>,
    ) -> Button {
        button.on_hover(cx.listener(move |this, on: &bool, window, cx| {
            let page = this.tab_page(tab);
            let mine = page.hover.as_ref().is_some_and(|(h, _)| *h == id);
            if *on && !mine {
                page.hover = Some((id.clone(), window.mouse_position()));
                page.hover_preview = None;
                cx.notify();
            } else if !*on && mine {
                page.hover = None;
                page.hover_preview = None;
                cx.notify();
            }
        }))
    }

    /// Where the pointer came onto control `id` of Tab `tab`'s page, while it is on it.
    pub(crate) fn hovered_at(&mut self, tab: TabId, id: &str) -> Option<Point<Pixels>> {
        let page = self.tab_page(tab);
        page.hover
            .as_ref()
            .filter(|(h, _)| h.as_ref() == id)
            .map(|(_, at)| *at)
    }

    /// A Passage as a link in Tab `tab`'s page: hovering it reads it in a popover (`lead`, the
    /// egui link's tooltip, first), a click does `act` (with whether Ctrl/Cmd was held).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn passage_link(
        &mut self,
        tab: TabId,
        id: SharedString,
        passage: Passage,
        lead: Option<String>,
        act: impl Fn(bool) -> Action + 'static,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Button {
        let scroll = self.tab_page(tab).scroll.clone();
        let button = link(id.clone(), short(passage), look)
            .flex_none()
            .whitespace_nowrap()
            .on_click(cx.listener(move |this, e, _, cx| {
                this.page_click(tab, act(new_tab(e)), e, cx);
            }));
        let button = self.hoverable(tab, id.clone(), button, cx);
        let popup = self.hovered_at(tab, &id).map(|at| {
            let page = self.tab_page(tab);
            // Kept from the frame before once read; asked again while it is read.
            let mut preview = match page.hover_preview.take() {
                Some((h, p)) if h == id && !p.pending => p,
                _ => self.passage_link_preview(tab, passage, at),
            };
            let body = self.preview_popover(&mut preview, lead.as_deref(), look, window, cx);
            self.tab_page(tab).hover_preview = Some((id.clone(), preview));
            popup_at(at, look, body)
        });
        scroll.keep(id, button, cx).children(popup)
    }

    /// Resource text on a Guide's page, at most `lines` lines, `width` wide.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn guide_snippet(
        &mut self,
        id: impl Into<gpui_kit::ElementId>,
        text_: &str,
        role: ColorRole,
        rtl: bool,
        lines: usize,
        width: f32,
        look: &Look,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        self.snippet(
            SnippetAsk {
                role,
                settings: self.session.text,
                lines: Some(lines),
                ..SnippetAsk::page(id, text_, rtl, width)
            },
            look,
            window,
            cx,
        )
    }

    /// A Passage's first line in the ★ Bible, read on a worker and laid out by our pipeline
    /// (the egui `preview`, one line): a faint bar until it is, or what kept it from being
    /// read. Only a row of Tab `tab`'s page drawn near its viewport in the last frame is read
    /// (the egui `preview_body` skips the rows not in view): a page may have hundreds.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn one_line_preview(
        &mut self,
        tab: TabId,
        id: SharedString,
        passage: Passage,
        width: f32,
        look: &Look,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let settings = self.session.text;
        let page = self.tab_page(tab);
        let handle = page.scroll.handle.clone();
        let view = handle.bounds();
        let (view_top, view_bottom) = (view.top().as_f32(), view.bottom().as_f32());
        let margin = (view_bottom - view_top).max(look.pt(size::LIST_TALL));
        let tops = Rc::clone(&page.preview_tops);
        let line = settings.size * settings.line_spacing;
        let near = (tops.borrow().get(&id))
            .is_some_and(|top| top + line >= view_top - margin && *top <= view_bottom + margin);
        let shown = if near {
            self.one_line_preview_read(id.clone(), passage, width, look, window, cx)
        } else {
            placeholder_line(width.max(size::TEXT_MIN), &settings, look)
        };
        // Where it is drawn, for the next frame; a frame more when it moved, or when the
        // viewport it was decided by is not this frame's (a Panel below closed: the page is
        // taller, its rows where they were).
        let record = canvas(
            move |b, window, _| {
                let top = b.top().as_f32();
                let mut t = tops.borrow_mut();
                if t.get(&id).is_none_or(|was| (was - top).abs() > 0.5) {
                    t.insert(id, top);
                    window.request_animation_frame();
                } else if handle.bounds() != view {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        div()
            .relative()
            .child(record)
            .child(shown)
            .into_any_element()
    }

    /// [`Self::one_line_preview`] of a row near the viewport: the read asked for (a frame
    /// more while it is waited for).
    fn one_line_preview_read(
        &mut self,
        id: SharedString,
        passage: Passage,
        width: f32,
        look: &Look,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let threaded = self.session.jobs().is_threaded();
        let settings = self.session.text;
        let got = self
            .passage_previews
            .get(&self.session.library, passage, threaded);
        let preview = match got {
            None => {
                window.request_animation_frame();
                return placeholder_line(width.max(size::TEXT_MIN), &settings, look);
            }
            Some(Err(e)) => {
                // A row of a list: the plain message, the error itself on hover (#223).
                let no_bible = (self.session.library.of_type(ResourceType::Bible))
                    .next()
                    .is_none();
                if no_bible {
                    return hint(NO_BIBLE_PREVIEW, look).into_any_element();
                }
                return div()
                    .id(id)
                    .child(label(PREVIEW_FAILED, ch.warn, look.pt(text::SMALL)))
                    .with_tip(e)
                    .into_any_element();
            }
            Some(Ok(p)) => p,
        };
        let rtl = preview.direction == Direction::Rtl;
        self.snippet(
            SnippetAsk {
                settings,
                lines: Some(1),
                ..SnippetAsk::page(id, &preview.text, rtl, width)
            },
            look,
            window,
            cx,
        )
    }

    /// "Show all N" / "Show fewer" under a section longer than [`ROWS_SHOWN`].
    pub(crate) fn show_all_button(
        &mut self,
        tab: TabId,
        section: GuideSection,
        label_all: String,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = self.tab_page(tab);
        let all = page.expanded.contains(&section);
        let scroll = page.scroll.clone();
        let id = SharedString::from(format!("show-all-{}-{}", tab.0, section.id()));
        let t = if all {
            "Show fewer".to_string()
        } else {
            label_all
        };
        let button =
            small_button(id.clone(), t, look).on_click(cx.listener(move |this, _, _, cx| {
                this.page_act(tab, Action::ShowAll(section, !all), cx);
            }));
        scroll.keep(id, button, cx).into_any_element()
    }

    /// Commentaries: one row per Commentary.
    pub(crate) fn commentaries_section(
        &mut self,
        tab: TabId,
        rows: &[CommentaryRow],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut out = div().flex().flex_col().gap(px(look.pt(space::S)));
        for row in rows {
            out = out.child(self.commentary_row(tab, row, look, window, cx));
        }
        out.into_any_element()
    }

    /// One Commentary row: title and section reference, the section heading and the first
    /// lines of its text (Resource text, through the pipeline). Hovering shows more of it.
    fn commentary_row(
        &mut self,
        tab: TabId,
        row: &CommentaryRow,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let width = self.page_width(tab);
        let inner = (width - 2.0 * look.focus_width()).max(0.0);
        let reference = short(row.section);
        let rtl = row.direction == Direction::Rtl;
        let rid = &row.resource_id;
        let mut texts: Vec<AnyElement> = Vec::new();
        if let Some(h) = &row.heading {
            let id = SharedString::from(format!("commentary-heading-{}-{rid}", tab.0));
            texts.push(self.guide_snippet(
                id,
                h,
                ColorRole::Accent,
                rtl,
                2,
                inner,
                look,
                window,
                cx,
            ));
        }
        if !row.excerpt.is_empty() {
            let id = SharedString::from(format!("commentary-excerpt-{}-{rid}", tab.0));
            texts.push(self.guide_snippet(
                id,
                &row.excerpt,
                ColorRole::Ink,
                rtl,
                ROW_LINES,
                inner,
                look,
                window,
                cx,
            ));
        }
        let id = SharedString::from(format!("commentary-{}-{rid}", tab.0));
        let ring = rgba(ch.lapis);
        let commentary = row.clone();
        let button = Button::new(id.clone())
            .role(Role::Link)
            .accessibility_label(format!("Open {} at {reference}", row.title))
            .flex_col()
            .items_start()
            .justify_start()
            .w_full()
            .rounded(px(look.pt(radius::S)))
            .border(px(look.focus_width()))
            .border_color(gpui_kit::transparent_black())
            .hover(move |s| s.border_color(rgba(ch.hover_rule)))
            .focus_visible(move |s| s.border_color(ring))
            .cursor_pointer()
            .child(
                wrapped(look)
                    .child(
                        label(row.title.clone(), ch.lapis, look.pt(text::BODY))
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(label(reference.clone(), ch.muted, look.pt(text::BODY))),
            )
            .children(texts)
            .on_click(cx.listener(move |this, e, _, cx| {
                let action = Action::Commentary(Box::new(commentary.clone()), new_tab(e));
                this.page_click(tab, action, e, cx);
            }));
        let button = self.hoverable(tab, id.clone(), button, cx);
        let popup = self.hovered_at(tab, &id).map(|at| {
            let width = look.pt(size::POPOVER) - 2.0 * look.pt(space::M);
            let mut body = components::popover_frame("Commentary preview", look)
                .w(px(look.pt(size::POPOVER)))
                .p(px(look.pt(space::M)))
                .bg(rgba(crate::reading::palette_for(&self.session, look).page))
                .child(
                    label(
                        format!("{} · {reference}", row.abbreviation),
                        ch.lapis,
                        look.pt(text::BODY),
                    )
                    .font_weight(FontWeight::BOLD),
                );
            if let Some(h) = &row.heading {
                let sid = SharedString::from(format!("commentary-popup-heading-{}-{rid}", tab.0));
                body = body.child(self.guide_snippet(
                    sid,
                    h,
                    ColorRole::Accent,
                    rtl,
                    3,
                    width,
                    look,
                    window,
                    cx,
                ));
            }
            let sid = SharedString::from(format!("commentary-popup-excerpt-{}-{rid}", tab.0));
            body = body
                .child(self.guide_snippet(
                    sid,
                    &row.excerpt,
                    ColorRole::Ink,
                    rtl,
                    POPUP_LINES,
                    width,
                    look,
                    window,
                    cx,
                ))
                .child(hint(COMMENTARY_HINT, look).test_text(COMMENTARY_HINT));
            popup_at(at, look, body.into_any_element())
        });
        let scroll = self.tab_page(tab).scroll.clone();
        scroll
            .keep(id, button, cx)
            .children(popup)
            .into_any_element()
    }

    /// Cross-references grouped by source Verse: the top [`TOP_REFERENCES`] targets of each
    /// (Show all / Show less per Verse), each with its hover popover and a one-line preview
    /// from the ★ Bible (the egui `reference_groups`).
    pub(crate) fn reference_groups(
        &mut self,
        tab: TabId,
        groups: &[ReferenceGroup],
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let width = self.page_width(tab);
        let page = self.tab_page(tab);
        let expanded_all = page.expanded_references.clone();
        let scroll = page.scroll.clone();
        let mut out = div().flex().flex_col().gap(px(look.pt(space::XXS)));
        for group in groups {
            let v = group.verse;
            let heading = short(Passage::verse(v));
            // The egui `ui.strong`: the strong text colour, lapis.
            out = out.child(labelled(
                SharedString::from(format!("xref-group-{}-{v}", tab.0)),
                heading.clone(),
                label(heading, ch.lapis, look.pt(text::BODY)).font_weight(FontWeight::BOLD),
            ));
            let expanded = expanded_all.contains(&v);
            let count = if expanded {
                group.rows.len()
            } else {
                group.rows.len().min(TOP_REFERENCES)
            };
            for (i, row) in group.rows[..count].iter().enumerate() {
                let id = SharedString::from(format!("xref-{}-{v}-{i}", tab.0));
                let lead = format!("{} · {} votes", row.source_title, row.votes);
                let target = row.target;
                let link = self.passage_link(
                    tab,
                    id,
                    target,
                    Some(lead),
                    move |n| Action::Passage(target, n),
                    look,
                    window,
                    cx,
                );
                let pid = SharedString::from(format!("xref-preview-{}-{v}-{i}", tab.0));
                let preview = self.one_line_preview(
                    tab,
                    pid,
                    Passage::verse(target.start()),
                    width,
                    look,
                    window,
                    cx,
                );
                out = out.child(div().flex().child(link)).child(preview);
            }
            if group.rows.len() > TOP_REFERENCES {
                let id = SharedString::from(format!("xref-all-{}-{v}", tab.0));
                let button = components::button(
                    id.clone(),
                    if expanded { "Show less" } else { "Show all" },
                    look,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page_act(tab, Action::ShowAllReferences(v, !expanded), cx);
                }));
                out = out.child(div().flex().child(scroll.keep(id, button, cx)));
            }
            out = out.child(separator(look));
        }
        out.into_any_element()
    }

    /// Parallel passages (#212): with several parts, every parallel in all first; then each
    /// part's rows, with the heading that pairs them and the ★ Bible's first line.
    pub(crate) fn parallel_passages_section(
        &mut self,
        tab: TabId,
        found: &ParallelPassages,
        shown: Passage,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let width = self.page_width(tab);
        let mut out = div().flex().flex_col().gap(px(look.pt(space::XS)));
        // With several parts, a line naming every parallel in all comes first: 2 Samuel 24 is
        // parallel to "1 Chr 21" across four sections.
        if found.groups.len() > 1 {
            let mut row = wrapped(look)
                .child(label("In all:", ch.ink, look.pt(text::BODY)).font_weight(FontWeight::BOLD));
            for (i, p) in found.all.iter().enumerate() {
                if i > 0 {
                    row = row.child(label("·", ch.muted, look.pt(text::BODY)));
                }
                let p = *p;
                let id = SharedString::from(format!("parallel-all-{}-{i}", tab.0));
                row = row.child(self.passage_link(
                    tab,
                    id,
                    p,
                    Some(COMPARE_HINT.to_string()),
                    move |n| Action::CompareParallel(p, n),
                    look,
                    window,
                    cx,
                ));
            }
            out = out.child(row).child(div().h(px(look.pt(space::S))));
        }
        for (g, group) in found.groups.iter().enumerate() {
            // The part of the Guide's Passage the rows are parallel to, when it is not the
            // whole of it.
            if group.passage != shown {
                out = out.child(hint_for(
                    SharedString::from(format!("parallel-beside-{}-{g}", tab.0)),
                    format!("Beside {}", short(group.passage)),
                    look,
                ));
            }
            for (i, row) in group.rows.iter().enumerate() {
                let p = row.passage;
                let id = SharedString::from(format!("parallel-{}-{g}-{i}", tab.0));
                let lead = format!("{} · {}\n{COMPARE_HINT}", row.title, row.source_title);
                let link = self.passage_link(
                    tab,
                    id,
                    p,
                    Some(lead),
                    move |n| Action::CompareParallel(p, n),
                    look,
                    window,
                    cx,
                );
                let pid = SharedString::from(format!("parallel-preview-{}-{g}-{i}", tab.0));
                let preview = self.one_line_preview(
                    tab,
                    pid,
                    Passage::verse(p.start()),
                    width,
                    look,
                    window,
                    cx,
                );
                out = out
                    .child(
                        wrapped(look)
                            .gap(px(look.pt(space::M)))
                            .child(link)
                            .child(label(row.title.clone(), ch.muted, look.pt(text::BODY))),
                    )
                    .child(preview);
            }
            out = out.child(separator(look));
        }
        out.into_any_element()
    }

    /// Key words: Lemma, transliteration, Gloss, and how often the word is in the Passage and
    /// in the Bible; rarest first. Click: Word Study.
    pub(crate) fn key_words_section(
        &mut self,
        tab: TabId,
        k: &KeyWords,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let width = self.page_width(tab);
        let page = self.tab_page(tab);
        let all = page.expanded.contains(&GuideSection::KeyWords);
        let scroll = page.scroll.clone();
        let shown = if all {
            k.words.len()
        } else {
            k.words.len().min(ROWS_SHOWN)
        };
        let settings: TextSettings = self.session.text;
        let row_h = (settings.size * settings.line_spacing).max(look.pt(size::CONTROL_COMPACT))
            + look.pt(space::XS);
        let lemma_w = LEMMA_W.min(width * share::LABEL);
        let ring = rgba(ch.lapis);
        let mut out = div().flex().flex_col();
        for w in &k.words[..shown] {
            let n = w.strongs;
            let lemma = match &w.lemma {
                Some(lemma) => {
                    let id = SharedString::from(format!("key-word-lemma-{}-{n}", tab.0));
                    self.guide_snippet(
                        id,
                        lemma,
                        ColorRole::Ink,
                        w.rtl(),
                        1,
                        lemma_w,
                        look,
                        window,
                        cx,
                    )
                }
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
            if let Some(t) = &w.transliteration {
                middle = middle.child(label(t.clone(), ch.ink, look.pt(text::BODY)).italic());
            }
            if let Some(g) = &w.gloss {
                middle = middle.child(
                    label(g.clone(), ch.muted, look.pt(text::BODY))
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis(),
                );
            }
            let counts = format!(
                "{}× · {} in {}",
                w.in_passage, w.in_bible, k.bible_abbreviation
            );
            let mut head = n.to_string();
            if let Some(p) = w.part_of_speech {
                head.push_str(&format!(" · {p}"));
            }
            let mut tip = vec![head];
            tip.extend(w.gloss.clone());
            tip.push("Click for a Word Study · Ctrl/Cmd-click opens a new Tab".into());
            let id = SharedString::from(format!("key-word-{}-{n}", tab.0));
            let row = Button::new(id.clone())
                .role(Role::Link)
                .accessibility_label(format!("Word Study on {n}"))
                .w_full()
                .h(px(row_h))
                .justify_start()
                .gap(px(look.pt(space::S)))
                .rounded(px(look.pt(radius::S)))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .hover(move |s| s.border_color(rgba(ch.hover_rule)))
                .focus_visible(move |s| s.border_color(ring))
                .cursor_pointer()
                .with_tip(tip.join("\n"))
                .child(
                    div()
                        .w(px(lemma_w))
                        .flex_none()
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .child(lemma),
                )
                .child(middle)
                .child(
                    label(counts, ch.muted, look.pt(text::SMALL))
                        .flex_none()
                        .pr(px(look.pt(space::L))),
                )
                .on_click(cx.listener(move |this, e, _, cx| {
                    this.page_click(tab, Action::StudyWord(n, new_tab(e)), e, cx);
                }));
            out = out.child(scroll.keep(id, row, cx));
        }
        let total = k.words.len();
        if total > ROWS_SHOWN {
            let b = self.show_all_button(
                tab,
                GuideSection::KeyWords,
                format!("Show all {total}"),
                look,
                cx,
            );
            out = out.child(div().flex().child(b));
        }
        if k.function_words > 0 {
            out = out.child(hint_for(
                SharedString::from(format!("function-words-{}", tab.0)),
                format!(
                    "{} function word{} left out (articles, conjunctions, prepositions, \
                     particles, pronouns)",
                    k.function_words,
                    if k.function_words == 1 { "" } else { "s" }
                ),
                look,
            ));
        }
        out.into_any_element()
    }

    /// People & places: the name as the Passage gives it, kind and region, relations, the
    /// Verses that mention them (for a range) and Dictionary article links.
    pub(crate) fn people_section(
        &mut self,
        tab: TabId,
        rows: &[PersonOrPlace],
        passage: Passage,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let page = self.tab_page(tab);
        let all = page.expanded.contains(&GuideSection::PeopleAndPlaces);
        let scroll = page.scroll.clone();
        let shown = if all {
            rows.len()
        } else {
            rows.len().min(ROWS_SHOWN)
        };
        let mut out = div().flex().flex_col().gap(px(look.pt(space::S)));
        for (r, row) in rows[..shown].iter().enumerate() {
            let usual = row.usual_name.as_deref().unwrap_or(&row.name).to_string();
            let entity = row.entity.clone();
            let id = SharedString::from(format!("person-{}-{r}", tab.0));
            let name = link(id.clone(), row.name.clone(), look)
                .accessibility_label(format!("Factbook: {usual}"))
                .font_weight(FontWeight::BOLD)
                .with_tip(format!(
                    "Open the Factbook on {usual} · Ctrl/Cmd-click opens a new Tab"
                ))
                .on_click(cx.listener(move |this, e, _, cx| {
                    this.page_click(tab, Action::Factbook(entity.clone(), new_tab(e)), e, cx);
                }));
            let mut line = wrapped(look).child(scroll.keep(id, name, cx));
            if let Some(u) = &row.usual_name {
                line = line.child(label_for(
                    SharedString::from(format!("person-usual-{}-{r}", tab.0)),
                    format!("({u})"),
                    ch.ink,
                    look.pt(text::BODY),
                ));
            }
            line = line.child(hint_for(
                SharedString::from(format!("person-summary-{}-{r}", tab.0)),
                row.summary(),
                look,
            ));
            let mut block = div()
                .flex()
                .flex_col()
                .gap(px(look.pt(space::XXS)))
                .child(line);
            if !row.facts.is_empty() {
                let mut facts = wrapped(look).gap(px(look.pt(space::XS)));
                for (i, f) in row.facts.iter().enumerate() {
                    if i > 0 {
                        facts = facts.child(label("·", ch.muted, look.pt(text::BODY)));
                    }
                    facts = facts.child(hint(f.label, look));
                    let mut values = (f.values.iter().take(FACT_VALUES).cloned())
                        .collect::<Vec<_>>()
                        .join(", ");
                    if f.values.len() > FACT_VALUES {
                        values.push_str(&format!(" +{}", f.values.len() - FACT_VALUES));
                    }
                    facts = facts.child(
                        div()
                            .id(SharedString::from(format!("person-fact-{}-{r}-{i}", tab.0)))
                            .role(Role::Label)
                            .aria_label(SharedString::from(format!("{}: {values}", f.label)))
                            .child(label(values, ch.ink, look.pt(text::BODY)))
                            .with_tip(f.values.join(", "))
                            .test_support(),
                    );
                }
                block = block.child(facts);
            }
            if !passage.is_single_verse() && !row.verses.is_empty() {
                let verses: Vec<String> = row
                    .verses
                    .iter()
                    .map(|v| short(Passage::verse(*v)))
                    .collect();
                block = block.child(hint_for(
                    SharedString::from(format!("person-verses-{}-{r}", tab.0)),
                    format!("Mentioned in {}", verses.join(", ")),
                    look,
                ));
            }
            let mut articles = wrapped(look);
            if row.articles.is_empty() {
                articles = articles.child(hint_for(
                    SharedString::from(format!("person-no-article-{}-{r}", tab.0)),
                    "No Dictionary article",
                    look,
                ));
            }
            for (i, a) in row.articles.iter().enumerate() {
                let id = SharedString::from(format!("person-article-{}-{r}-{i}", tab.0));
                articles = articles.child(self.article_link(tab, id, a, look, cx));
            }
            out = out.child(block.child(articles));
        }
        let total = rows.len();
        if total > ROWS_SHOWN {
            let b = self.show_all_button(
                tab,
                GuideSection::PeopleAndPlaces,
                format!("Show all {total}"),
                look,
                cx,
            );
            out = out.child(div().flex().child(b));
        }
        out.into_any_element()
    }

    /// A link to a Dictionary article, `Easton: Abraham`: opens it there.
    pub(crate) fn article_link(
        &mut self,
        tab: TabId,
        id: SharedString,
        a: &ArticleLink,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Button {
        let scroll = self.tab_page(tab).scroll.clone();
        let article = a.clone();
        let button = link(
            id.clone(),
            format!("{}: {}", a.abbreviation, a.headword),
            look,
        )
        .with_tip(format!(
            "Open {} at “{}” · Ctrl/Cmd-click opens a new Tab",
            a.title, a.headword
        ))
        .on_click(cx.listener(move |this, e, _, cx| {
            this.page_click(tab, Action::Article(article.clone(), new_tab(e)), e, cx);
        }));
        scroll.keep(id, button, cx)
    }

    /// Apply a Passage, Exegetical or Topic Guide row's action (the egui guide page's, and
    /// `words_action`).
    pub(crate) fn passage_guide_act(&mut self, tab: TabId, action: Action, cx: &mut Context<Self>) {
        match action {
            Action::Passage(p, new_tab) => self.reference_navigate(tab, p, new_tab, cx),
            Action::Commentary(row, new_tab) => self.open_commentary(tab, &row, new_tab),
            Action::CompareParallel(p, new_tab) => {
                self.run(
                    "compare.parallel",
                    &json!({ "passage": short(p), "new_tab": new_tab }),
                );
            }
            Action::StudyWord(n, new_tab) => self.open_word_study(tab, n, new_tab),
            Action::Article(a, new_tab) => self.open_article(tab, &a, new_tab),
            Action::Factbook(entity, new_tab) => {
                self.session.workspace.focus(tab);
                self.run(
                    "guide.factbook",
                    &json!({ "entity": entity, "new_tab": new_tab }),
                );
            }
            Action::ShowAll(section, all) => {
                let expanded = &mut self.tab_page(tab).expanded;
                if all {
                    expanded.insert(section);
                } else {
                    expanded.remove(&section);
                }
            }
            Action::ShowAllReferences(v, all) => {
                let expanded = &mut self.tab_page(tab).expanded_references;
                if all {
                    expanded.insert(v);
                } else {
                    expanded.remove(&v);
                }
            }
            Action::Command(id, params) => {
                self.run(id, &params);
            }
            _ => {}
        }
    }

    /// Open a Commentary at a row's section: its Tab if one is open (Ctrl/Cmd-click: always a
    /// new Tab), otherwise a new Tab in the usual place that joins the Guide's Link set. The
    /// Guide and its Link set stay where they are.
    fn open_commentary(&mut self, guide: TabId, row: &CommentaryRow, new_tab: bool) {
        let link = self.session.workspace.tab(guide).and_then(|t| t.link);
        let kind = TabKind::Resource(row.resource_id.clone());
        let existing = (!new_tab)
            .then(|| {
                let ws = &self.session.workspace;
                ws.tabs()
                    .filter(|t| t.kind == kind)
                    .max_by_key(|t| (link.is_some() && t.link == link, t.id))
                    .map(|t| (t.id, t.link))
            })
            .flatten();
        let start = row.section.start();
        match existing {
            Some((tab, tab_link)) => {
                // A member of the Guide's own Link set already shows this section (it follows
                // the Guide's Passage); anything else jumps there.
                if tab_link.is_none() || tab_link != link {
                    self.session.workspace.navigate(tab, start);
                }
                self.session.workspace.focus(tab);
            }
            None => {
                self.session.workspace.focus(guide);
                if let Some(out) = self.run("resource.open", &json!({ "id": row.resource_id }))
                    && let Some(tab) = out["tab"].as_u64()
                {
                    // Placed by `opened` without moving the Link set.
                    self.session
                        .workspace
                        .scrolled(obs_engine::TabId(tab), start);
                }
            }
        }
    }

    /// A Word Study at `number`: the open Word Study Tab moves there (Ctrl/Cmd: a new one).
    fn open_word_study(&mut self, guide: TabId, number: StrongsNumber, new_tab: bool) {
        let kind = TabKind::Guide(Guide::WordStudy);
        let existing = (!new_tab)
            .then(|| {
                let ws = &self.session.workspace;
                ws.tabs().filter(|t| t.kind == kind).map(|t| t.id).max()
            })
            .flatten();
        // Both ways go through the command, so whatever Word Study adds to it applies to a
        // reused Tab too.
        let params = match existing {
            Some(tab) => json!({ "strongs": number.to_string(), "tab": tab.0 }),
            None => {
                self.session.workspace.focus(guide);
                json!({ "strongs": number.to_string() })
            }
        };
        self.run("guide.word_study", &params);
    }

    /// A Dictionary at an article: its open Tab moves there (Ctrl/Cmd: always a new Tab).
    fn open_article(&mut self, guide: TabId, a: &ArticleLink, new_tab: bool) {
        let kind = TabKind::Resource(a.resource_id.clone());
        let key = Key::Headword(a.headword.clone());
        let existing = (!new_tab)
            .then(|| {
                let ws = &self.session.workspace;
                ws.tabs().filter(|t| t.kind == kind).map(|t| t.id).max()
            })
            .flatten();
        match existing {
            Some(tab) => {
                self.session.workspace.navigate_entry(tab, key);
                self.session.workspace.focus(tab);
            }
            None => {
                self.session.workspace.focus(guide);
                if let Some(out) = self.run("resource.open", &json!({ "id": a.resource_id }))
                    && let Some(tab) = out["tab"].as_u64()
                {
                    // A new Tab opens at its entry history's current Key.
                    self.session
                        .workspace
                        .navigate_entry(obs_engine::TabId(tab), key);
                }
            }
        }
    }
}
