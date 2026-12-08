//! A Resource's About Tab, Help → About and Help → Credits on GPUI (#46, #67, #153,
//! LIBRARY-8, LIBRARY-12; the egui `shell/library_tab.rs`'s `about_body`, the Shell's text
//! window and `shell/credits_tab.rs`).
//!
//! - **About a Resource:** its title, abbreviation, type and language; its manifest fields
//!   (the licence in words, its SPDX id on hover; a Source's web address a link); its Tags
//!   (saved when the field loses the keyboard); its Attribution, verbatim, drawn by our text
//!   pipeline (a reading pane over the text, ADR 0004); the changes we made and, for a CC BY
//!   Starter Resource, its published change record; the source file; how many Annotations
//!   refer to it; Open, Latest Import report and Remove…. What it reads from disk and the User
//!   database (the change record's file, the Annotations' count) is read once, when the Tab is
//!   first drawn, never each frame.
//! - **Help → About:** the engine's titled text window (`Effect::Show`).
//! - **Credits:** every Starter Resource, the open Resources downloaded, the data built into
//!   the app, the fonts with their licence texts, the test data, and the third-party crates
//!   with theirs (`obs_engine::credits`). Web addresses in a credit are links.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::base::{Button, FocusTrapElement as _, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, ClickEvent, Context, Entity, HighlightStyle, InteractiveText,
    KeyDownEvent, Role, SharedString, StyledText, UnderlineStyle, WeakEntity, Window, div, px,
};
use obs_engine::credits::{
    Credit, OPEN_RESOURCES_INTRO, OPEN_RESOURCES_TITLE, ThirdParty, changes_record_url, credits,
    published_changes_url,
};
use obs_engine::{TabId, TabKind, annotations_phrase, language_name};
use obs_reading::ReadingDoc;
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::library::{about_fields, licence_name, type_singular};
use crate::reading::ReadingPane;
use crate::resources::caption_heading;
use crate::theme::{self, Look};
use crate::tokens::{rgba, size, space, stroke, text};

/// The About Tab's licence field: its value is the SPDX id, shown in words.
const LICENCE: &str = "Licence";
/// The About Tab's source field: a web address in it is a link.
const SOURCE: &str = "Source";

/// An About Tab: its Resource, its Tags field, and what it read once (the change record's
/// address, how many Annotations refer to the Resource) and its Attribution's pane.
pub struct AboutView {
    shell: WeakEntity<Shell>,
    pub tab: TabId,
    pub resource: String,
    pub tags: Entity<InputState>,
    /// The window the Tags field was made with ([`Shell::sync_about_tabs`]).
    window: AnyWindowHandle,
    annotations: u64,
    changes_url: Option<String>,
    attribution: Option<Entity<ReadingPane>>,
}

/// Split `text` into (segment, is a URL), in order. A URL runs to the next whitespace, less
/// trailing punctuation.
pub fn split_urls(text: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = ["https://", "http://"]
        .iter()
        .filter_map(|p| rest.find(p))
        .min()
    {
        let tail = &rest[at..];
        let end = tail.find(char::is_whitespace).unwrap_or(tail.len());
        let url = tail[..end].trim_end_matches(['.', ',', ';', ':', ')', '"', '\'']);
        if at > 0 {
            out.push((&rest[..at], false));
        }
        out.push((url, true));
        rest = &tail[url.len()..];
    }
    if !rest.is_empty() || out.is_empty() {
        out.push((rest, false));
    }
    out
}

/// `text` with every `http(s)://` address in it a link: one wrapped text, a click on an address
/// opens it, and from the keyboard (Enter or Space on the focused text) the first opens. The
/// whole text is one `Link` for a screen reader, as the egui label is.
pub fn linked_text(id: impl Into<SharedString>, text: &str, look: &Look) -> AnyElement {
    let id: SharedString = id.into();
    let parts = split_urls(text);
    let t: SharedString = text.to_string().into();
    if !parts.iter().any(|(_, is_url)| *is_url) {
        return div().child(t.clone()).test_text(t).into_any_element();
    }
    let mut urls: Vec<(Range<usize>, String)> = Vec::new();
    let mut at = 0;
    for (part, is_url) in &parts {
        if *is_url {
            urls.push((at..at + part.len(), (*part).to_string()));
        }
        at += part.len();
    }
    let lapis = rgba(look.chrome.lapis);
    let highlights = urls.iter().map(|(r, _)| {
        (
            r.clone(),
            HighlightStyle {
                color: Some(lapis.into()),
                underline: Some(UnderlineStyle {
                    thickness: px(stroke::HAIR),
                    color: Some(lapis.into()),
                    wavy: false,
                }),
                ..Default::default()
            },
        )
    });
    let styled = StyledText::new(t.clone()).with_highlights(highlights);
    let ranges: Vec<Range<usize>> = urls.iter().map(|(r, _)| r.clone()).collect();
    let targets: Vec<String> = urls.iter().map(|(_, u)| u.clone()).collect();
    let first = targets.first().cloned().unwrap_or_default();
    let interactive = InteractiveText::new(SharedString::from(format!("{id}-text")), styled)
        .on_click(ranges, move |ix, _, cx| {
            if let Some(url) = targets.get(ix) {
                cx.open_url(url);
            }
        });
    let ring = rgba(look.chrome.lapis);
    Button::new(id)
        .role(Role::Link)
        .accessibility_label(t.clone())
        .justify_start()
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |s| s.border_color(ring))
        // A click is the text's (its addresses' ranges); Enter or Space opens the first.
        .on_click(move |e: &ClickEvent, _, cx| {
            if matches!(e, ClickEvent::Keyboard(_)) {
                cx.open_url(&first);
            }
        })
        .child(div().child(interactive).test_text(t))
        .into_any_element()
}

/// A link: `label`, opening `url`, the address on hover.
fn hyperlink(id: impl Into<SharedString>, label: &str, url: &str, look: &Look) -> AnyElement {
    let url = url.to_string();
    let tip = url.clone();
    let ring = rgba(look.chrome.lapis);
    let l: SharedString = label.to_string().into();
    Button::new(id.into())
        .role(Role::Link)
        .accessibility_label(l.clone())
        .flex_none()
        .text_color(rgba(look.chrome.lapis))
        .underline()
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |s| s.border_color(ring))
        .with_tip(tip)
        .on_click(move |_, _, cx| cx.open_url(&url))
        .child(div().child(l.clone()).test_text(l))
        .into_any_element()
}

/// A muted field name, then its value.
fn field(label: &str, value: AnyElement, look: &Look) -> AnyElement {
    let l: SharedString = label.to_string().into();
    div()
        .flex()
        .flex_row()
        .items_start()
        .gap(px(look.pt(space::L)))
        .child(
            div()
                .flex_none()
                .w(px(look.pt(size::LABEL_COLUMN_WIDE)))
                .text_color(rgba(look.chrome.muted))
                .child(l.clone())
                .test_text(l),
        )
        .child(div().flex_1().min_w(px(0.0)).child(value))
        .into_any_element()
}

fn plain(t: impl Into<SharedString>) -> AnyElement {
    let t: SharedString = t.into();
    div().child(t.clone()).test_text(t).into_any_element()
}

fn muted(t: impl Into<SharedString>, look: &Look) -> AnyElement {
    let t: SharedString = t.into();
    div()
        .text_color(rgba(look.chrome.muted))
        .child(t.clone())
        .test_text(t)
        .into_any_element()
}

/// The Resource's source file: its name and format.
fn source_file(m: &obs_model::Manifest) -> String {
    match (&m.source_file, m.source_format.is_empty()) {
        (Some(f), false) => format!("{f} ({})", m.source_format),
        (Some(f), true) => f.clone(),
        (None, false) => m.source_format.clone(),
        (None, true) => "Not recorded.".to_string(),
    }
}

impl Render for AboutView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        self.content(&look, window, cx)
    }
}

impl AboutView {
    /// The Attribution's reading pane (none when it is empty).
    pub fn attribution(&self) -> Option<&Entity<ReadingPane>> {
        self.attribution.as_ref()
    }

    /// About the Resource, in its Tab.
    fn content(&mut self, look: &Look, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let this = &self.shell;
        let tab = self.tab;
        let id = self.resource.as_str();
        let (manifest, has_report) = {
            let s = shell.read(cx).session();
            (
                s.library.get(id).map(|e| e.manifest.clone()),
                s.imports.report(id).is_some(),
            )
        };
        let Some(m) = manifest else {
            return components::page(look)
                .size_full()
                .child(
                    div()
                        .text_color(rgba(look.chrome.warn))
                        .child(format!("{id} is not in the library")),
                )
                .into_any_element();
        };
        let state = &*self;
        let ch = look.chrome;
        let run = |command: &'static str| {
            let this = this.clone();
            let id = id.to_string();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let this = this.clone();
                let id = id.clone();
                cx.defer(move |cx| {
                    if let Some(shell) = this.upgrade() {
                        shell.update(cx, |s, cx| {
                            s.session_mut().workspace.user_focused(tab);
                            s.run_in(cx, command, &json!({ "id": id }));
                        });
                    }
                });
            }
        };
        let mut fields = div().flex().flex_col().gap(px(look.pt(space::XS)));
        for (label, value) in about_fields(&m) {
            let el = match label {
                // In words; the SPDX id on hover (LIBRARY-8).
                LICENCE => {
                    let name: SharedString = licence_name(&value).into();
                    div()
                        .id("about-licence")
                        .child(name.clone())
                        .test_text(name)
                        .tooltip(move |_, cx| components::tip_view(value.clone(), cx))
                        .into_any_element()
                }
                // Its web address a link, as Credits shows it (LIBRARY-12).
                SOURCE => linked_text("about-source", &value, look),
                _ => plain(value),
            };
            fields = fields.child(field(label, el, look));
        }
        // Resource tags (#153): the user's own labels, for a Collection's tag: rules.
        fields = fields.child(field(
            "Tags",
            div()
                .id("about-tags")
                .child(components::text_field(
                    ("about-tags-field", tab.0),
                    &state.tags,
                    "Tags",
                    look,
                    window,
                    cx,
                ))
                .tooltip(|_, cx| {
                    components::tip_view(
                        "Your own labels for this Resource, comma-separated; a Collection's tag: \
                     rule matches them",
                        cx,
                    )
                })
                .into_any_element(),
            look,
        ));
        let attribution: AnyElement = match &state.attribution {
            None => plain("None recorded."),
            Some(pane) => {
                let pane = pane.clone();
                // As tall as the text once laid out, so the page scrolls rather than a box inside
                // it; only a very long Attribution scrolls itself.
                let total = pane.update(cx, |p, _| p.view_mut().position().1);
                #[allow(clippy::cast_possible_truncation)]
                let height = (total as f32 + space::XL).clamp(size::FIELD_NUMBER, size::DIALOG.0);
                // Not shrunk when the page is taller than its Panel (#399: a long Attribution
                // in a side Panel was squeezed to nothing).
                div()
                    .w_full()
                    .h(px(look.pt(height)))
                    .flex_shrink_0()
                    .child(pane.clone())
                    .into_any_element()
            }
        };
        let mut page = components::page(look)
            .id(("about", tab.0))
            .size_full()
            .overflow_y_scroll()
            .child(components::title(m.title.clone(), look).test_support())
            .child(muted(
                format!(
                    "{} · {} · {}",
                    m.abbreviation,
                    type_singular(m.resource_type),
                    language_name(&m.language)
                ),
                look,
            ))
            .child(fields)
            .child(caption_heading("about-attribution", "Attribution", look))
            .child(attribution)
            .child(caption_heading("about-changes", "Changes we made", look))
            .child(plain(
                m.changes
                    .clone()
                    .unwrap_or_else(|| "None recorded.".to_string()),
            ));
        // CC BY Starter Resources: the record published with each release (#67).
        if let Some(url) = &state.changes_url {
            page = page.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(look.pt(space::S)))
                    .child(muted("Published change record:", look))
                    .child(hyperlink(
                        "about-change-record",
                        &obs_model::changes_record_file(&m.resource_id),
                        url,
                        look,
                    )),
            );
        }
        page = page
            .child(caption_heading("about-source-file", "Source file", look))
            .child(plain(source_file(&m)))
            .child(caption_heading("about-annotations", "Annotations", look))
            .child(plain(format!(
                "{} to this Resource.",
                annotations_phrase(state.annotations)
            )))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(look.pt(space::S)))
                    .child(
                        components::button(("about-open", tab.0), "Open", look)
                            .on_click(run("resource.open")),
                    )
                    .when(has_report, |d| {
                        d.child(
                            components::button(
                                ("about-report", tab.0),
                                "Latest Import report",
                                look,
                            )
                            .on_click(run("import.report")),
                        )
                    })
                    .child(
                        components::button(("about-remove", tab.0), "Remove…", look)
                            .on_click(run("library.remove")),
                    ),
            );
        let _ = ch;
        page.into_any_element()
    }
}

/// Help → Credits.
pub fn credits_content(
    shell: &Shell,
    this: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
) -> AnyElement {
    let c = credits();
    let downloaded = shell.session().open_resource_credits();
    let mut page = components::page(look)
        .id(("credits", tab.0))
        .size_full()
        .overflow_y_scroll()
        .child(components::title("Credits", look).test_support())
        .child(muted(
            format!(
                "Open Bible Software {} is built on open texts, open data, open fonts and \
                 open-source software. Thank you to everyone credited here.",
                obs_engine::updates::APP_VERSION
            ),
            look,
        ));
    for p in &c.problems {
        page = page.child(div().text_color(rgba(look.chrome.warn)).child(p.clone()));
    }
    for (i, s) in c.sections.iter().enumerate() {
        page = page
            .child(caption_heading(
                SharedString::from(format!("credits-section-{i}")),
                s.title,
                look,
            ))
            .child(muted(s.intro, look));
        for (j, credit) in s.credits.iter().enumerate() {
            page = page.child(credit_row(shell, this, &format!("{i}-{j}"), credit, look));
        }
        // Downloaded open Resources (#134) follow the Starter library.
        if i == 0 && !downloaded.is_empty() {
            page = page
                .child(caption_heading("credits-open", OPEN_RESOURCES_TITLE, look))
                .child(muted(OPEN_RESOURCES_INTRO, look));
            for (j, credit) in downloaded.iter().enumerate() {
                page = page.child(credit_row(shell, this, &format!("open-{j}"), credit, look));
            }
        }
    }
    page.children(third_party(shell, this, &c.third_party, look))
        .into_any_element()
}

/// One credited work: name, licence, source, credit, edition, use, changes and texts.
fn credit_row(
    shell: &Shell,
    this: &WeakEntity<Shell>,
    key: &str,
    c: &Credit,
    look: &Look,
) -> AnyElement {
    let ch = look.chrome;
    let name: SharedString = c.name.clone().into();
    let licence_tip = c.license.clone();
    let licence: SharedString = licence_name(&c.license).into();
    let mut licence_row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(look.pt(space::S)))
        .child(
            div()
                .id(SharedString::from(format!("credit-licence-{key}")))
                .child(licence.clone())
                .test_text(licence)
                .tooltip(move |_, cx| components::tip_view(licence_tip.clone(), cx)),
        );
    if let Some(url) = &c.license_url {
        licence_row = licence_row.child(hyperlink(
            format!("credit-deed-{key}"),
            "licence deed",
            url,
            look,
        ));
    }
    let mut row = div()
        .flex()
        .flex_col()
        .gap(px(look.pt(space::XXS)))
        .pt(px(look.pt(space::S)))
        .child(
            div()
                .font_weight(gpui_kit::FontWeight::BOLD)
                .text_color(rgba(ch.ink))
                .child(name.clone())
                .test_text(name),
        )
        .child(field("Licence", licence_row.into_any_element(), look))
        .child(field(
            "Source",
            linked_text(format!("credit-source-{key}"), &c.source, look),
            look,
        ))
        .child(field(
            "Attribution",
            linked_text(format!("credit-attribution-{key}"), &c.credit, look),
            look,
        ));
    if let Some(e) = &c.edition {
        row = row.child(field("Edition", plain(e.clone()), look));
    }
    if let Some(n) = &c.note {
        row = row.child(field("Used for", plain(n.clone()), look));
    }
    if let Some(changes) = &c.changes {
        row = row.child(field("Changes we made", plain(changes.clone()), look));
    }
    if let Some(id) = &c.changes_record {
        let url = shell
            .library
            .record_urls
            .get(id)
            .cloned()
            .flatten()
            .unwrap_or_else(|| published_changes_url(id));
        row = row.child(field(
            "Change record",
            hyperlink(
                format!("credit-record-{key}"),
                &obs_model::changes_record_file(id),
                &url,
                look,
            ),
            look,
        ));
    }
    for (title, body) in &c.texts {
        let open_key = format!("{key}:{title}");
        row = row.child(collapsing(
            shell,
            this,
            open_key,
            title.clone(),
            || vec![mono(body, look)],
            look,
        ));
    }
    row.into_any_element()
}

/// A licence text: small, monospaced, as written.
fn mono(t: &str, look: &Look) -> AnyElement {
    let t: SharedString = t.to_string().into();
    div()
        .font_family("Menlo")
        .text_size(px(look.pt(text::CAPTION)))
        .child(t.clone())
        .test_text(t)
        .into_any_element()
}

/// Third-party crates and their licence texts, generated by `cargo xtask licenses`.
fn third_party(
    shell: &Shell,
    this: &WeakEntity<Shell>,
    t: &ThirdParty,
    look: &Look,
) -> Vec<AnyElement> {
    let ch = look.chrome;
    let mut out = vec![
        caption_heading("credits-third-party", "Third-party software", look),
        muted(
            format!(
                "The app is built with {} open-source Rust crates. Each is listed with the \
                 licence it declares, followed by every licence text that covers them.",
                t.crates.len()
            ),
            look,
        ),
    ];
    out.push(collapsing(
        shell,
        this,
        "crates".into(),
        format!("Crates ({})", t.crates.len()),
        || {
            t.crates
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let name = match &c.repository {
                        Some(r) => hyperlink(format!("crate-{i}"), &c.name, r, look),
                        None => plain(c.name.clone()),
                    };
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(look.pt(space::L)))
                        .when(i % 2 == 1, |d| d.bg(rgba(ch.hover)))
                        .child(div().w(px(look.pt(size::FIELD))).child(name))
                        .child(
                            div()
                                .w(px(look.pt(size::LABEL_COLUMN)))
                                .child(muted(c.version.clone(), look)),
                        )
                        .child(plain(c.license.clone()))
                        .into_any_element()
                })
                .collect()
        },
        look,
    ));
    let licences: Vec<AnyElement> = t
        .licenses
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let users = match l.used_by.as_slice() {
                [one] => one.clone(),
                [first, rest @ ..] => format!("{first} and {} more", rest.len()),
                [] => String::new(),
            };
            collapsing(
                shell,
                this,
                format!("licence-{i}"),
                format!("{} · {users}", l.name),
                || {
                    vec![
                        muted(format!("Covers: {}", l.used_by.join(", ")), look),
                        mono(&l.text, look),
                    ]
                },
                look,
            )
        })
        .collect();
    out.push(collapsing(
        shell,
        this,
        "licence-texts".into(),
        format!("Licence texts ({})", t.licenses.len()),
        move || licences,
        look,
    ));
    if !t.generator.is_empty() {
        out.push(
            div()
                .text_size(px(look.pt(text::CAPTION)))
                .text_color(rgba(ch.muted))
                .child(format!("Generated by {}.", t.generator))
                .into_any_element(),
        );
    }
    out
}

/// A heading that shows or hides what `body` makes under it (egui's `CollapsingHeader`);
/// `body` is made only while it is open.
fn collapsing(
    shell: &Shell,
    this: &WeakEntity<Shell>,
    key: String,
    title: String,
    body: impl FnOnce() -> Vec<AnyElement>,
    look: &Look,
) -> AnyElement {
    let open = shell.library.credits_open.contains(&key);
    let this = this.clone();
    let chevron = if open {
        crate::icons::Icon::ChevronDown
    } else {
        crate::icons::Icon::ChevronRight
    };
    let ch = look.chrome;
    let t: SharedString = title.into();
    div()
        .flex()
        .flex_col()
        .gap(px(look.pt(space::XXS)))
        .child(
            Button::new(SharedString::from(format!("credits-open-{key}")))
                .accessibility_label(t.clone())
                .aria_expanded(open)
                .self_start()
                .justify_start()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .rounded(px(look.pt(crate::tokens::radius::S)))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .focus_visible(move |s| s.border_color(rgba(ch.lapis)))
                .child(chevron.element(look.pt(size::ICON_SMALL), rgba(ch.muted)))
                .child(div().child(t.clone()).test_text(t))
                .on_click(move |_, _, cx| {
                    if let Some(shell) = this.upgrade() {
                        let key = key.clone();
                        shell.update(cx, |s, cx| {
                            if !s.library.credits_open.remove(&key) {
                                s.library.credits_open.insert(key);
                            }
                            cx.notify();
                        });
                    }
                }),
        )
        .when(open, |d| {
            d.child(
                div()
                    .pl(px(look.pt(space::XL)))
                    .flex()
                    .flex_col()
                    .children(body()),
            )
        })
        .into_any_element()
}

impl Shell {
    /// About Tab `tab`'s view, while it is open.
    pub fn about_view(&self, tab: TabId) -> Option<&Entity<AboutView>> {
        self.library.about.get(&tab)
    }

    /// Resource `id`'s file was replaced: its About Tabs read it again, with the record's
    /// address and the change record, in the next frame.
    pub(crate) fn forget_about(&mut self, id: &str, cx: &App) {
        self.library.about.retain(|_, v| v.read(cx).resource != id);
        self.library.record_urls.clear();
    }

    /// Make the state of each open About Tab window `in_window` (none: the main one) shows (its
    /// Tags field and what it reads once), drop those of closed Tabs, and read the change
    /// records' addresses Credits links, once. The Tags field is made with `window` (that
    /// window): its caret, focus events and Enter are that window's. A Tab floated or docked
    /// gets one made with its new window, what is typed kept (#388).
    pub(crate) fn sync_about_tabs(
        &mut self,
        in_window: Option<obs_engine::WindowId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let abouts: Vec<(TabId, String)> = (self.session().workspace.tabs())
            .filter_map(|t| match &t.kind {
                TabKind::About(id) => Some((t.id, id.clone())),
                _ => None,
            })
            .collect();
        self.library
            .about
            .retain(|t, _| abouts.iter().any(|(a, _)| a == t));
        let here = window.window_handle();
        for (tab, id) in abouts {
            if self.window_showing(tab) != in_window {
                continue;
            }
            if let Some(view) = self.library.about.get(&tab).cloned() {
                if view.read(cx).window != here {
                    let typed = view.read(cx).tags.read(cx).value().to_string();
                    let tags = self.about_tags_field(&id, typed, window, cx);
                    view.update(cx, |v, cx| {
                        v.tags = tags;
                        v.window = here;
                        cx.notify();
                    });
                }
                continue;
            }
            let Some(entry) = self.session().library.get(&id).cloned() else {
                continue;
            };
            let current = self.session().library.tags_of(&id).join(", ");
            let tags = self.about_tags_field(&id, current, window, cx);
            let m = &entry.manifest;
            let attribution = (!m.attribution.is_empty()).then(|| {
                let doc = Arc::new(ReadingDoc::from_text(m.clone(), &m.attribution));
                let settings = self.session().text;
                cx.new(|cx| {
                    let mut p = ReadingPane::with_doc(doc, settings, cx);
                    // Text dragged out of it comes from the About Tab, as in egui (#216).
                    p.set_tab(tab);
                    p
                })
            });
            let annotations = self.session().annotations_referring(&id);
            let changes_url = changes_record_url(&entry);
            let shell = cx.weak_entity();
            let view = cx.new(|_| AboutView {
                shell,
                tab,
                resource: id.clone(),
                tags,
                window: here,
                annotations,
                changes_url,
                attribution,
            });
            self.library.about.insert(tab, view);
        }
        let credits_open = self
            .session()
            .workspace
            .tabs()
            .any(|t| t.kind == TabKind::Credits);
        if credits_open && self.library.record_urls.is_empty() {
            let library = &self.session().library;
            let urls: BTreeMap<String, Option<String>> = credits()
                .all()
                .filter_map(|c| c.changes_record.clone())
                .map(|id| {
                    let url = library.get(&id).and_then(changes_record_url);
                    (id, url)
                })
                .collect();
            self.library.record_urls = urls;
        } else if !credits_open {
            self.library.record_urls.clear();
        }
    }

    /// About Tab's Tags field for Resource `id`, holding `value`, made with `window`: saved
    /// with `resource.tags` when it loses the keyboard.
    fn about_tags_field(
        &mut self,
        id: &str,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let tags = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("older, reformed");
            s.set_value(value, window, cx);
            s
        });
        let rid = id.to_string();
        cx.subscribe_in(&tags, window, move |s: &mut Shell, state, ev, _, cx| {
            if let InputEvent::Blur = ev {
                let typed = state.read(cx).value().to_string();
                if typed != s.session().library.tags_of(&rid).join(", ") {
                    s.run_in(cx, "resource.tags", &json!({ "id": rid, "tags": typed }));
                }
            }
        })
        .detach();
        tags
    }

    /// Keep the About Tabs' Attribution panes in step with the Text settings and the Look.
    pub(crate) fn sync_about_panes(&mut self, look: &Look, cx: &mut Context<Self>) {
        let palette = crate::reading::palette_for(self.session(), look);
        let reduce = look.reduce_motion;
        let panes: Vec<Entity<ReadingPane>> = (self.library.about.values())
            .filter_map(|a| a.read(cx).attribution.clone())
            .collect();
        for pane in panes {
            let session = self.session();
            pane.update(cx, |p, _| p.sync(session, palette, reduce));
        }
    }

    /// Help → About: the engine's titled text window (`Effect::Show`).
    pub(crate) fn text_window(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (title, body) = self.library.window.clone()?;
        let focus = self
            .library
            .window_focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        self.dialog_keyboard
            .take("text-window", None, &focus, window, cx);
        let body: SharedString = body.into();
        // egui's window has Close in its title band (`Window::open`) and no other button.
        let close =
            components::window_close_button("text-window-close", format!("Close {title}"), look)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.library.window = None;
                    cx.notify();
                }));
        let dialog = components::dialog_with_close(title, close, look)
            .track_focus(&focus)
            .occlude()
            .on_key_down(cx.listener(|s, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    s.library.window = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(
                div()
                    .max_w(px(look.pt(size::PROSE)))
                    .child(body.clone())
                    .test_text(body),
            )
            .test_support()
            .focus_trap("text-window-trap", &focus);
        Some(
            div()
                .id("text-window")
                .absolute()
                .size_full()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .child(dialog)
                .into_any_element(),
        )
    }
}
