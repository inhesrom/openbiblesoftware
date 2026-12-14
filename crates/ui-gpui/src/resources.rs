//! Get Resources (#91, #132–#134, #136, #244) and the Starter library (#131) on GPUI: the
//! egui `shell/get_bibles_tab.rs` and `shell/starter_tab.rs`, on the same engine data and
//! commands (`getbibles.*`, `starter.*`, `resource.open`, `import.cancel`).
//!
//! - **Get Resources:** the type filter (Bibles, Hebrew & Greek, Lexicons, Commentaries,
//!   Dictionaries, All), the licence filter, the search and the language filter (a searchable
//!   list of language names with how many Resources each has), then the Featured sections and
//!   the Open catalogue, then every Resource the filters let through. Each row: its title; its
//!   licence badge in its class's colour, its tag badges, type, abbreviation, language, size and
//!   source; what uses it; and its Download, progress and Cancel, Open, Update or Retry. Only
//!   the rows in view are drawn. Above: the catalog's state (loading, offline, not loaded) and
//!   the updates line with Update all.
//! - **The Starter library:** what it is, the Add or Download button for what is missing (or
//!   the download's progress with Cancel), why the last attempt failed with Retry, and each
//!   Starter Resource under Not in your Library or In your Library, with Open, Add back, Add,
//!   Download or Update.

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::base::{Button, FocusTrapElement as _, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Context, Div, ElementId, Entity, FocusHandle, Focusable,
    KeyDownEvent, Render, Role, ScrollHandle, SharedString, WeakEntity, Window, anchored, deferred,
    div, point, px,
};
use obs_engine::get_bibles::{
    LanguageChoice, ListingStatus, ResourceFilter, ResourceListing, TAG_MORPHOLOGY, TAG_STRONGS,
    UpdateCheck, UpdatesSummary,
};
use obs_engine::starter::{StarterRow, StarterStatus};
use obs_engine::{ImportPhase, LanguageName, LicenceFilter, TabId, TabKind, language};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::library::{
    licence_badge_text, licence_class_colour, selectable_chip, small_button, spdx_badge,
    type_singular,
};
use crate::theme::{self, Look};
use crate::tokens::{rgba, size, space, text};

/// Every Get Resources row is this tall, so the list can be virtualized.
const ROW_HEIGHT: f32 = size::ROW_TRIPLE;
/// Every Starter library row is this tall.
const STARTER_ROW_HEIGHT: f32 = size::ROW_DOUBLE;
/// The space above a Get Resources section's heading: a section gap, not a row's height.
const HEADER_GAP: f32 = space::XL;
/// The space between two lines of a list (egui's item spacing).
const ITEM_GAP: f32 = space::S;

/// The Starter library came with the app.
pub const INTRO_BUNDLED: &str = "Open Bibles, original-language texts, lexicons, commentaries and \
     reference data that come with the app. A Resource you remove stays removed until you add \
     it back here.";
/// Downloaded from the app's releases, and some of it is in the Library.
pub const INTRO_DOWNLOADED: &str = "Open Bibles, original-language texts, lexicons, commentaries \
     and reference data, downloaded from the app's releases and checked before anything was \
     added. A Resource you remove stays removed until you add it back here.";
/// Not bundled and none of it in the Library yet.
pub const INTRO_WITHOUT: &str = "This copy of the app came without the Starter library: open \
     Bibles, original-language texts, lexicons, commentaries and reference data. Download it \
     from the app's releases; every file is checked before anything is added.";

/// What the Starter library says when nothing is missing.
pub const STARTER_COMPLETE: &str =
    "Every Starter Resource you have not removed is in your Library.";

/// "4.5 MB".
pub fn megabytes(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let mb = bytes as f64 / 1_000_000.0;
    format!("{mb:.1} MB")
}

/// Whether any Starter Resource is (or was, until the user removed it) in the Library.
fn has_some(rows: &[StarterRow]) -> bool {
    rows.iter().any(|r| {
        matches!(
            r.status,
            StarterStatus::InLibrary | StarterStatus::Removed | StarterStatus::Outdated { .. }
        )
    })
}

/// The line under the Starter library's title: it says the Starter library is missing only
/// when none of it is in the Library (LIBRARY-6).
pub fn starter_intro(bundled: bool, rows: &[StarterRow]) -> &'static str {
    if bundled {
        INTRO_BUNDLED
    } else if has_some(rows) {
        INTRO_DOWNLOADED
    } else {
        INTRO_WITHOUT
    }
}

/// The button that adds the `missing` Starter Resources (`bytes` in all): from the bundle, the
/// whole Starter library when none of it is in the Library, else only what is missing.
pub fn starter_add_label(bundled: bool, rows: &[StarterRow], missing: usize, bytes: u64) -> String {
    let resources = format!(
        "{missing} missing Resource{}",
        if missing == 1 { "" } else { "s" }
    );
    let megabytes = bytes.div_ceil(1_000_000);
    if bundled {
        format!("Add {resources}")
    } else if has_some(rows) {
        format!("Download {resources} (≈{megabytes} MB)")
    } else {
        format!("Download Starter library (≈{megabytes} MB)")
    }
}

/// "Version 1.1 is available (you have 1.0)", on hover over Update available.
pub fn update_versions(installed: &str, available: &str) -> String {
    if installed.is_empty() {
        format!("Version {available} is available")
    } else {
        format!("Version {available} is available (you have {installed})")
    }
}

/// "3 hours ago".
pub fn ago(then: u64) -> String {
    let now = u64::try_from(obs_store::clock::now_secs()).unwrap_or(then);
    let s = now.saturating_sub(then);
    match s {
        0..120 => "just now".into(),
        120..7200 => format!("{} minutes ago", s / 60),
        7200..172_800 => format!("{} hours ago", s / 3600),
        _ => format!("{} days ago", s / 86400),
    }
}

/// On hover over a language's name: its code, and the other names a search finds it by.
pub fn language_hover(name: &LanguageName) -> String {
    let mut text = format!("Language code: {}", name.tag);
    if !name.also.is_empty() {
        text.push_str(&format!("\nAlso called {}", name.also.join(", ")));
    }
    text
}

/// What a tag badge means, on hover.
fn tag_hover(tag: &str) -> &'static str {
    match tag {
        TAG_STRONGS => {
            "Tagged with Strong's numbers: Word Info, Word Study and Key words work with this Bible."
        }
        TAG_MORPHOLOGY => {
            "Tagged with Morphology: Word Info shows each word's parsing in plain English, and \
             Word Study › Forms fills in."
        }
        _ => "",
    }
}

/// Run command `id` in the Shell later, with Tab `tab` focused.
fn run_later(shell: &WeakEntity<Shell>, tab: TabId, id: &'static str, params: Value, cx: &mut App) {
    let shell = shell.clone();
    cx.defer(move |cx| {
        if let Some(shell) = shell.upgrade() {
            shell.update(cx, |s, cx| {
                s.session_mut().workspace.user_focused(tab);
                s.run_in(cx, id, &params);
            });
        }
    });
}

/// A line of muted text, findable by tests.
fn muted(t: impl Into<SharedString>, look: &Look) -> AnyElement {
    let t: SharedString = t.into();
    components::hint(t.clone(), look)
        .test_text(t)
        .into_any_element()
}

/// A one-line text that ends in "…" when it does not fit.
fn line(t: impl Into<SharedString>, look: &Look) -> AnyElement {
    let t: SharedString = t.into();
    div()
        .min_w(px(0.0))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(px(look.pt(text::SMALL)))
        .text_color(rgba(look.chrome.muted))
        .child(t.clone())
        .test_text(t)
        .into_any_element()
}

/// A section's heading in a list: upper case, small and muted (the egui `section_header`).
pub fn caption_heading(id: impl Into<ElementId>, title: &str, look: &Look) -> AnyElement {
    let t = SharedString::from(title.to_uppercase());
    div()
        .id(id)
        .role(Role::Heading)
        .aria_label(t.clone())
        .text_size(px(look.pt(text::CAPTION)))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .text_color(rgba(look.chrome.muted))
        .child(t.clone())
        .test_text(t)
        .into_any_element()
}

/// An error in plain words with Retry, and the error itself after Details (the egui
/// `components::error_state`).
fn retry_error(
    id: &'static str,
    message: &str,
    details: &str,
    shown: bool,
    on_retry: impl Fn(&mut Window, &mut App) + 'static,
    on_details: impl Fn(&mut Window, &mut App) + 'static,
    look: &Look,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(look.pt(space::XS)))
        .child(components::error_state(message.to_string(), "", look).test_support())
        .when(shown, |d| d.child(muted(details.to_string(), look)))
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(look.pt(space::S)))
                .child(
                    components::button(SharedString::from(format!("{id}-retry")), "Retry", look)
                        .on_click(move |_, w, cx| on_retry(w, cx)),
                )
                .child(
                    components::button(
                        SharedString::from(format!("{id}-details")),
                        if shown { "Hide details" } else { "Details" },
                        look,
                    )
                    .on_click(move |_, w, cx| on_details(w, cx)),
                ),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------------------------
// The Starter library.

/// The Starter library Tab's page.
pub fn starter_content(
    shell: &Shell,
    this: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
) -> AnyElement {
    let s = shell.session();
    let starter = &s.starter;
    let bundled = starter.bundle().is_some();
    let rows = s.starter_rows();
    let wanted = s.starter_wanted();
    let run = |id: &'static str, params: Value| {
        let this = this.clone();
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            run_later(&this, tab, id, params.clone(), cx);
        }
    };
    let mut page = components::page(look)
        .id(("starter-library", tab.0))
        .size_full()
        // The scroll bar's room: rows' buttons stay clear of it (LIBRARY-14).
        .pr(px(look.pt(crate::tokens::inset::PAGE.0 + size::SCROLLBAR)))
        .overflow_y_scroll()
        .child(components::title("Starter library", look).test_support())
        .child(muted(starter_intro(bundled, &rows), look));
    if let Some(d) = starter.download() {
        #[allow(clippy::cast_precision_loss)]
        let fraction = if d.total > 0 {
            d.done as f32 / d.total as f32
        } else {
            0.0
        };
        page = page.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::M)))
                .child(
                    components::loading_state(
                        format!(
                            "Downloading {} of {}",
                            megabytes(d.done),
                            megabytes(d.total)
                        ),
                        Some(fraction),
                        look,
                    )
                    .test_support(),
                )
                .child(
                    components::button("starter-cancel", "Cancel", look)
                        .on_click(run("starter.cancel", json!({}))),
                ),
        );
    } else if starter.is_checking() {
        page = page.child(
            components::loading_state("Loading the Starter library list…", None, look)
                .test_support(),
        );
    } else if !wanted.is_empty() {
        let bytes: u64 = wanted.iter().map(|i| i.bytes).sum();
        let label = starter_add_label(bundled, &rows, wanted.len(), bytes);
        page = page.child(
            div().flex().child(
                components::primary_button("starter-add-missing", label, look)
                    .on_click(run("starter.add", json!({}))),
            ),
        );
    } else if starter.manifest().is_some() {
        page = page.child(muted(STARTER_COMPLETE, look));
    }
    if let Some(error) = starter.error()
        && starter.download().is_none()
        && !starter.is_checking()
    {
        let listed = starter.manifest().is_some();
        let message = if listed {
            "The Starter library could not be added."
        } else {
            "The Starter library list could not be loaded."
        };
        // The same attempt again: an Add back stays one.
        let retry_id = if listed {
            "starter.retry"
        } else {
            "starter.check"
        };
        let retry = this.clone();
        let toggle = this.clone();
        page = page.child(retry_error(
            "starter",
            message,
            error,
            shell.library.starter_details,
            move |_, cx| run_later(&retry, tab, retry_id, json!({}), cx),
            move |_, cx| {
                if let Some(shell) = toggle.upgrade() {
                    shell.update(cx, |s, cx| {
                        s.library.starter_details = !s.library.starter_details;
                        cx.notify();
                    });
                }
            },
            look,
        ));
    }
    if rows.is_empty() {
        return page.into_any_element();
    }
    // The ones that need the user first: removed, missing, outdated.
    let (have, need): (Vec<&StarterRow>, Vec<&StarterRow>) = rows
        .iter()
        .partition(|r| r.status == StarterStatus::InLibrary);
    for (title, group) in [("Not in your Library", &need), ("In your Library", &have)] {
        if group.is_empty() {
            continue;
        }
        page = page.child(caption_heading(
            SharedString::from(format!("starter-{title}")),
            &format!("{title} · {}", group.len()),
            look,
        ));
        let mut list = div().flex().flex_col().gap(px(look.pt(ITEM_GAP)));
        for row in group {
            list = list.child(starter_row(row, bundled, this, tab, look));
        }
        page = page.child(list);
    }
    page.into_any_element()
}

/// One Starter Resource: title; licence, type, abbreviation and size; what it powers; and its
/// control at the right.
fn starter_row(
    row: &StarterRow,
    bundled: bool,
    this: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
) -> AnyElement {
    let ch = look.chrome;
    let id = row.resource_id.clone();
    let click = |command: &'static str| {
        let this = this.clone();
        let params = json!({ "id": id });
        move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
            run_later(&this, tab, command, params.clone(), cx);
        }
    };
    let bid = |what: &str| SharedString::from(format!("starter-{what}-{}", row.resource_id));
    let (state, control): (AnyElement, Option<Button>) = match row.status {
        StarterStatus::InLibrary => (
            muted("In Library", look),
            Some(
                components::button(bid("open"), "Open", look)
                    .accessibility_label(format!("Open {}", row.title))
                    .on_click(click("resource.open")),
            ),
        ),
        StarterStatus::Removed => (
            div()
                .text_size(px(look.pt(text::SMALL)))
                .text_color(rgba(ch.warn))
                .child("Removed")
                .test_text("Removed")
                .into_any_element(),
            Some(
                components::button(bid("add-back"), "Add back", look)
                    .accessibility_label(format!("Add back {}", row.title))
                    .with_tip("You removed it; add it to your Library again")
                    .on_click(click("starter.add")),
            ),
        ),
        StarterStatus::Missing => {
            let label = if bundled { "Add" } else { "Download" };
            (
                muted("Not in Library", look),
                Some(
                    components::button(bid("add"), label, look)
                        .accessibility_label(format!("{label} {}", row.title))
                        .on_click(click("starter.add")),
                ),
            )
        }
        StarterStatus::Outdated { installed, offered } => (
            muted(format!("Revision {offered} (you have {installed})"), look),
            Some(
                components::button(bid("update"), "Update", look)
                    .accessibility_label(format!("Update {}", row.title))
                    .on_click(click("starter.add")),
            ),
        ),
        StarterStatus::Adding => (muted("Adding…", look), None),
    };
    let (badge, class) = spdx_badge(&row.license);
    let mut facts = Vec::new();
    if let Some(t) = row.resource_type {
        facts.push(type_singular(t).to_string());
    }
    if !row.abbreviation.is_empty() {
        facts.push(row.abbreviation.clone());
    }
    facts.push(megabytes(row.bytes));
    let licence_tip = if row.license.is_empty() {
        "No licence in the manifest".to_string()
    } else {
        row.license.clone()
    };
    div()
        .id(bid("row"))
        .h(px(look.pt(STARTER_ROW_HEIGHT)))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(look.pt(space::M)))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .font_weight(gpui_kit::FontWeight::BOLD)
                        .text_color(rgba(ch.ink))
                        .child(row.title.clone())
                        .test_text(row.title.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(look.pt(space::S)))
                        .min_w(px(0.0))
                        .child(
                            div()
                                .id(bid("licence"))
                                .flex_none()
                                .text_size(px(look.pt(text::SMALL)))
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(rgba(licence_class_colour(class, look)))
                                .child(badge)
                                .test_text(badge)
                                .tooltip(move |_, cx| {
                                    components::tip_view(licence_tip.clone(), cx)
                                }),
                        )
                        .child(line(facts.join(" · "), look)),
                )
                // What it powers: a plain hint, not a link; it opens nothing (LIBRARY-7).
                .when(!row.features.is_empty(), |d| {
                    d.child(line(row.features.join(" · "), look))
                }),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::S)))
                .child(state)
                .children(control),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------------------------
// Get Resources.

/// The Get Resources Tab's search, language filter and list (one for the app, as egui's).
pub struct GetResources {
    shell: WeakEntity<Shell>,
    /// The Tab it is drawn in.
    pub tab: TabId,
    /// The window its fields were made with ([`Self::show_in`]).
    window: AnyWindowHandle,
    focus: FocusHandle,
    query: Entity<InputState>,
    /// The language chosen (its key), and the language list while it is open.
    pub language: Option<String>,
    pub language_open: bool,
    language_search: Entity<InputState>,
    language_button: FocusHandle,
    scroll: ScrollHandle,
    #[cfg(feature = "bench")]
    paint_probe: Option<crate::library::LibraryPaintProbe>,
    /// The catalog error's Details are shown.
    details: bool,
}

/// One line of the Get Resources list.
enum Item {
    Header(String, usize),
    Listing(Box<(ResourceListing, ListingStatus)>),
}

/// The search field's accessible name, and the language filter's.
pub const SEARCH_LABEL: &str = "Search by name or abbreviation";
pub const LANGUAGE_LABEL: &str = "Language";
pub const LANGUAGE_SEARCH_LABEL: &str = "Search languages";
/// Nothing passes the filters, and the button that clears them.
pub const NOTHING_MATCHES: &str = "Nothing matches the search, type, language and licence.";
pub const SHOW_EVERYTHING: &str = "Show everything";

impl GetResources {
    pub fn new(
        shell: WeakEntity<Shell>,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (query, language_search) = Self::fields("", "", window, cx);
        Self {
            shell,
            tab,
            window: window.window_handle(),
            focus: cx.focus_handle(),
            query,
            language: None,
            language_open: false,
            language_search,
            language_button: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            #[cfg(feature = "bench")]
            paint_probe: None,
            details: false,
        }
    }

    /// The search field and the language list's, holding `query` and `languages`, made with
    /// `window`: their caret, focus events and Enter are that window's.
    fn fields(
        query: &str,
        languages: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Entity<InputState>) {
        let query_field = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(SEARCH_LABEL);
            s.set_value(query.to_string(), window, cx);
            s
        });
        let language_search = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("Search languages: name or code");
            s.set_value(languages.to_string(), window, cx);
            s
        });
        cx.subscribe_in(&query_field, window, |_, _, event, _, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(
            &language_search,
            window,
            |this, state, event, window, cx| {
                match event {
                    // Enter takes the first match.
                    InputEvent::PressEnter { .. } => {
                        let typed = state.read(cx).value().to_string();
                        if let Some(first) = this.matching_languages(&typed, cx).first() {
                            this.language = Some(first.code.clone());
                            this.close_languages(window, cx);
                        }
                    }
                    InputEvent::Change => cx.notify(),
                    _ => {}
                }
            },
        )
        .detach();
        (query_field, language_search)
    }

    /// Shown in `window` (its Tab floated or docked, #388): its fields are made again with that
    /// window, what is typed in them kept, and the language list closed.
    fn show_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = window.window_handle();
        if self.window == here {
            return;
        }
        let query = self.query.read(cx).value().to_string();
        let languages = self.language_search.read(cx).value().to_string();
        let (q, l) = Self::fields(&query, &languages, window, cx);
        self.query = q;
        self.language_search = l;
        self.language_open = false;
        self.window = here;
        cx.notify();
    }

    /// The catalog list's viewport and offset, for the headless benchmark.
    #[cfg(feature = "bench")]
    pub fn bench_viewport(&self) -> (gpui_kit::Bounds<gpui_kit::Pixels>, gpui_kit::Pixels) {
        (self.scroll.bounds(), self.scroll.offset().y)
    }

    #[cfg(feature = "bench")]
    pub(crate) fn observe_paint(
        &mut self,
        probe: Option<crate::library::LibraryPaintProbe>,
        cx: &mut Context<Self>,
    ) {
        self.paint_probe = probe;
        cx.notify();
    }

    #[cfg(feature = "bench")]
    pub(crate) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |s, cx| s.focus(window, cx));
    }

    /// The search as typed.
    pub fn query_text(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    /// The search field, made with the window showing the Tab ([`Self::show_in`]).
    pub fn query_field(&self) -> &Entity<InputState> {
        &self.query
    }

    /// The languages whose names or codes match `typed`, best matches first.
    fn matching_languages(&self, typed: &str, cx: &App) -> Vec<LanguageChoice> {
        let Some(shell) = self.shell.upgrade() else {
            return Vec::new();
        };
        let gb = &shell.read(cx).session().get_bibles;
        let choices = gb.languages(gb.filter(), gb.licence_filter());
        let mut found: Vec<(u8, &LanguageChoice)> = choices
            .iter()
            .filter_map(|c| Some((c.name.match_rank(typed)?, c)))
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        found.into_iter().map(|(_, c)| c.clone()).collect()
    }

    fn close_languages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.language_open = false;
        window.focus(&self.language_button, cx);
        cx.notify();
    }

    fn run(&self, cx: &mut App, id: &'static str, params: Value) {
        run_later(&self.shell, self.tab, id, params, cx);
    }

    fn set_filter(&self, f: Option<ResourceFilter>, l: Option<LicenceFilter>, cx: &mut App) {
        if let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |s, cx| {
                if let Some(f) = f {
                    s.session_mut().get_bibles.set_filter(f);
                }
                if let Some(l) = l {
                    s.session_mut().get_bibles.set_licence_filter(l);
                }
                cx.notify();
            });
        }
    }
}

impl Focusable for GetResources {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What a frame of Get Resources shows, read from the Session once.
struct Seen {
    refreshing: bool,
    offline: Option<(String, String)>,
    not_loaded: bool,
    summary: UpdatesSummary,
    names: Vec<(String, String)>,
    filter: ResourceFilter,
    licence: LicenceFilter,
    items: Vec<Item>,
    nothing: bool,
    #[cfg(feature = "bench")]
    matching_rows: usize,
    #[cfg(feature = "bench")]
    all_top: f32,
    total: f32,
}

impl Render for GetResources {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = theme::look(cx);
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let zoom = look.zoom;
        let header_h = HEADER_GAP + text::CAPTION_LINE + ITEM_GAP;
        let row_h = ROW_HEIGHT + ITEM_GAP;
        let offset = -f32::from(self.scroll.offset().y) / zoom;
        let bounds = self.scroll.bounds();
        let view_h = if bounds.size.height > px(0.0) {
            f32::from(bounds.size.height) / zoom
        } else {
            f32::from(window.viewport_size().height) / zoom
        };
        let query = self.query_text(cx);
        let seen = {
            let s = shell.read(cx).session();
            let gb = &s.get_bibles;
            let filter = gb.filter();
            let licence = gb.licence_filter();
            let offline = gb.offline().map(|why| {
                let msg = match gb.catalog() {
                    Some(c) => format!(
                        "Offline: showing the catalog from {}. Downloads need a connection.",
                        ago(c.fetched_at)
                    ),
                    None => "Offline: the Resource catalog could not be loaded, and there is \
                             no saved copy yet."
                        .to_string(),
                };
                (msg, why.to_string())
            });
            let summary = s.resource_updates();
            let names = summary
                .updates
                .iter()
                .map(|u| u.resource_id.clone())
                .chain(summary.unchecked.iter().cloned())
                .map(|id| {
                    let n = s.library.abbreviation_of(&id).unwrap_or(&id).to_string();
                    (id, n)
                })
                .collect();
            // The filter's sections, then every Resource the filters let through; only the
            // rows in view are read in full.
            let mut items = Vec::new();
            let mut top = 0.0;
            let push = |items: &mut Vec<Item>, b: &ResourceListing, top: f32| {
                if top + row_h > offset && top < offset + view_h {
                    items.push(Item::Listing(Box::new((b.clone(), s.listing_status(b)))));
                } else {
                    items.push(Item::Header(String::new(), usize::MAX));
                }
            };
            for (title, rows) in gb.sections(filter, licence) {
                items.push(Item::Header(title, rows.len()));
                top += header_h;
                for b in rows {
                    push(&mut items, b, top);
                    top += row_h;
                }
            }
            let all = gb.all_listings(&query, self.language.as_deref(), filter, licence);
            let all_title = match filter {
                ResourceFilter::All => "All Resources".to_string(),
                f => format!("All {}", f.label()),
            };
            let nothing = all.is_empty();
            #[cfg(feature = "bench")]
            let (matching_rows, all_top) = (all.len(), top);
            items.push(Item::Header(all_title, all.len()));
            top += header_h;
            for b in all {
                push(&mut items, b, top);
                top += row_h;
            }
            Seen {
                refreshing: gb.is_refreshing(),
                not_loaded: gb.catalog().is_none() && !gb.is_refreshing() && gb.offline().is_none(),
                offline,
                summary,
                names,
                filter,
                licence,
                items,
                nothing,
                #[cfg(feature = "bench")]
                matching_rows,
                #[cfg(feature = "bench")]
                all_top,
                total: (top - ITEM_GAP).max(0.0),
            }
        };
        let tab = self.tab;
        let mut top_part = div().flex().flex_col().gap(px(look.pt(space::S)));
        if seen.refreshing {
            top_part = top_part.child(
                components::loading_state(
                    "Checking SWORD repositories for Resources…",
                    None,
                    &look,
                )
                .test_support(),
            );
        } else if let Some((msg, why)) = &seen.offline {
            let me = cx.entity().downgrade();
            let me2 = me.clone();
            top_part = top_part.child(retry_error(
                "get-resources",
                msg,
                why,
                self.details,
                move |_, cx| {
                    if let Some(t) = me.upgrade() {
                        t.update(cx, |t, cx| t.run(cx, "getbibles.refresh", json!({})));
                    }
                },
                move |_, cx| {
                    if let Some(t) = me2.upgrade() {
                        t.update(cx, |t, cx| {
                            t.details = !t.details;
                            cx.notify();
                        });
                    }
                },
                &look,
            ));
        }
        top_part = top_part.children(self.updates_line(&seen, &look, cx));
        if seen.not_loaded {
            top_part = top_part.child(components::empty_state_row(
                "The SWORD repositories' catalog has not been loaded.",
                components::button("get-resources-load", "Load catalog", &look)
                    .on_click(cx.listener(|t, _, _, cx| t.run(cx, "getbibles.refresh", json!({})))),
                &look,
            ));
        }
        // Type filter, licence filter, then the search and the language filter.
        let mut types = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(look.pt(space::XS)));
        for f in ResourceFilter::CHOICES {
            let on = seen.filter == f;
            let mut chip = selectable_chip(
                SharedString::from(format!("get-resources-type-{}", f.label())),
                f.label(),
                on,
                &look,
            )
            .on_click(cx.listener(move |t, _, _, cx| {
                if !on {
                    t.set_filter(Some(f), None, cx);
                }
            }));
            if f == ResourceFilter::HebrewAndGreek {
                chip = chip.with_tip(
                    "Bibles in Hebrew, Aramaic and Greek. Those marked Strong's and Morphology \
                     fill in Word Info and Word Study › Forms.",
                );
            }
            types = types.child(chip);
        }
        let mut licences = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::XS)))
            .child(muted("Licence", &look));
        for l in LicenceFilter::CHOICES {
            let on = seen.licence == l;
            licences = licences.child(
                selectable_chip(
                    SharedString::from(format!("get-resources-licence-{}", l.label())),
                    l.label(),
                    on,
                    &look,
                )
                .with_tip(l.hover())
                .on_click(cx.listener(move |t, _, _, cx| {
                    if !on {
                        t.set_filter(None, Some(l), cx);
                    }
                })),
            );
        }
        let search_row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(components::search_field(
                "get-resources-search",
                &self.query,
                SEARCH_LABEL,
                &look,
                window,
                cx,
            ))
            .child(self.language_filter(&look, window, cx))
            .when(!seen.refreshing, |d| {
                d.child(
                    small_button("get-resources-refresh", "Refresh", &look)
                        .with_tip("Fetch the repositories' catalogs again")
                        .on_click(cx.listener(|t, _, _, cx| {
                            t.run(cx, "getbibles.refresh", json!({}));
                        })),
                )
            });
        let nothing = seen.nothing.then(|| {
            components::empty_state_row(
                NOTHING_MATCHES,
                components::button("get-resources-show-everything", SHOW_EVERYTHING, &look)
                    .with_tip("Clear the search and language, and show every type and licence")
                    .on_click(cx.listener(|t, _, window, cx| {
                        t.query.update(cx, |s, cx| s.set_value("", window, cx));
                        t.language = None;
                        t.set_filter(Some(ResourceFilter::All), Some(LicenceFilter::All), cx);
                    })),
                &look,
            )
        });
        // The rows in view.
        let show_type = seen.filter == ResourceFilter::All;
        let mut content = div().relative().w_full().h(px(seen.total * zoom));
        let mut top = 0.0;
        for (i, item) in seen.items.iter().enumerate() {
            let h = match item {
                Item::Header(_, n) if *n != usize::MAX => header_h,
                _ => row_h,
            };
            let in_view = top + h > offset && top < offset + view_h;
            if in_view {
                let el = match item {
                    Item::Header(title, n) if *n != usize::MAX => div()
                        .absolute()
                        .left_0()
                        .top(px((top + HEADER_GAP) * zoom))
                        .child(caption_heading(
                            SharedString::from(format!("get-resources-heading-{i}")),
                            &format!("{title} · {n}"),
                            &look,
                        ))
                        .into_any_element(),
                    Item::Listing(l) => div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(top * zoom))
                        .h(px(look.pt(ROW_HEIGHT)))
                        .child(self.listing_row(i, &l.0, &l.1, show_type, &look, cx))
                        .into_any_element(),
                    Item::Header(..) => div().into_any_element(),
                };
                content = content.child(el);
            }
            top += h;
        }
        let list = div()
            .id(("get-resources-list", tab.0))
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            // The scroll bar's room: rows' buttons stay clear of it (LIBRARY-14).
            .pr(px(look.pt(size::SCROLLBAR)))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(content);
        #[cfg(feature = "bench")]
        let wheel_reached_list = self
            .paint_probe
            .as_ref()
            .map(|_| std::rc::Rc::new(std::cell::Cell::new(false)));
        #[cfg(feature = "bench")]
        let list = list.when_some(wheel_reached_list.clone(), |list, reached| {
            list.on_scroll(move |_, _, _| reached.set(true))
        });
        #[cfg(feature = "bench")]
        let paint_probe = self.paint_probe.as_ref().map(|probe| {
            let probe = probe.clone();
            let first_row = seen.items.iter().find_map(|item| match item {
                Item::Listing(listing) => Some(listing.0.module.clone()),
                _ => None,
            });
            let matching_rows = seen.matching_rows;
            // Featured rows above All Resources don't change with the query. Observe
            // the All heading (when empty) or one of the filtered rows instead.
            let result_top = seen.all_top
                + if matching_rows == 0 {
                    HEADER_GAP
                } else {
                    header_h
                };
            let result_bottom = seen.all_top + header_h + matching_rows as f32 * row_h;
            let rendered_results = result_top < offset + view_h && result_bottom > offset;
            let scroll = self.scroll.clone();
            gpui_kit::canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    let list = scroll.bounds();
                    let bounds = list.intersect(&window.content_mask().bounds);
                    if bounds.size.width > px(0.0) && bounds.size.height > px(0.0) {
                        let origin = list.top() + scroll.offset().y;
                        let visible = rendered_results
                            && origin + px(result_top * zoom) < bounds.bottom()
                            && origin + px(result_bottom * zoom) > bounds.top();
                        probe.replace(Some(crate::library::LibraryPaint {
                            filter: query,
                            first_row,
                            matching_rows,
                            reveal_results: (!visible).then(|| px(seen.all_top * zoom)),
                            bounds,
                            scroll_offset: scroll.offset().y,
                            rendered_offset: px(-offset * zoom),
                            max_scroll: scroll.max_offset().y,
                            scroll,
                            wheel_reached_list,
                            at: std::time::Instant::now(),
                        }));
                    }
                },
            )
            .absolute()
            .inset_0()
        });
        let page = components::page(&look)
            .id(("get-resources", tab.0))
            .track_focus(&self.focus)
            .size_full()
            .gap(px(look.pt(space::S)))
            .child(top_part)
            .child(types)
            .child(licences)
            .child(search_row)
            .children(nothing)
            .child(list);
        #[cfg(feature = "bench")]
        let page = if let Some(probe) = paint_probe {
            page.relative().child(probe)
        } else {
            page
        };
        page.into_any_element()
    }
}

impl GetResources {
    /// The line about updates, with Update all when there are any. It says the downloaded
    /// Resources are up to date only when each was checked against a catalog fetched in this
    /// Session; offline it says they could not be checked.
    fn updates_line(&self, seen: &Seen, look: &Look, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let summary = &seen.summary;
        let names = |id: &str| {
            seen.names
                .iter()
                .find(|(i, _)| i == id)
                .map_or(id.to_string(), |(_, n)| n.clone())
        };
        let mut out = Vec::new();
        let n = summary.updates.len();
        if n > 0 {
            let what = if n == 1 {
                "1 update available".to_string()
            } else {
                format!("{n} updates available")
            };
            let list: Vec<String> = summary
                .updates
                .iter()
                .map(|u| format!("{} {}", names(&u.resource_id), u.available))
                .collect();
            let message = format!("{what}: {}", list.join(", "));
            out.push(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::S)))
                    .child(components::notice(message, look.chrome.verdigris, look).test_support())
                    .child(
                        components::button("get-resources-update-all", "Update all", look)
                            .with_tip(
                                "Download each newer version and replace the Resource with it; \
                                 Notes and Highlights move with their text",
                            )
                            .on_click(cx.listener(|t, _, _, cx| {
                                t.run(cx, "getbibles.update_all", json!({}));
                            })),
                    )
                    .into_any_element(),
            );
        }
        let line = match &summary.check {
            _ if summary.downloaded == 0 => None,
            UpdateCheck::Offline(_) => Some(
                "Updates to your downloaded Resources could not be checked while offline."
                    .to_string(),
            ),
            UpdateCheck::Saved { at } => Some(format!(
                "Updates to your downloaded Resources were last checked {}. Refresh to check \
                 again.",
                ago(*at)
            )),
            UpdateCheck::Checked { at } if summary.up_to_date() => Some(format!(
                "Your downloaded Resources are up to date (checked {}).",
                ago(*at)
            )),
            UpdateCheck::Checked { .. } if !summary.unchecked.is_empty() => {
                let list: Vec<String> = summary.unchecked.iter().map(|id| names(id)).collect();
                Some(format!(
                    "Could not check {} for updates: its repository did not answer or no \
                     longer lists it.",
                    list.join(", ")
                ))
            }
            _ => None,
        };
        out.extend(line.map(|l| muted(l, look)));
        out
    }

    /// The language filter: a button naming the chosen language, opening a searchable list of
    /// every language with how many Resources each has.
    fn language_filter(&mut self, look: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let shown = self
            .language
            .as_deref()
            .map_or("All languages".to_string(), |l| language(l).label());
        let tip = match self.language.as_deref() {
            Some(l) => language_hover(&language(l)),
            None => "Show Resources in one language".to_string(),
        };
        let open = self.language_open;
        let button = components::button("get-resources-language", shown, look)
            .accessibility_label(LANGUAGE_LABEL)
            .aria_expanded(open)
            .track_focus(&self.language_button)
            .with_tip(tip)
            .on_click(cx.listener(|t, _, window, cx| {
                if t.language_open {
                    t.close_languages(window, cx);
                } else {
                    t.language_open = true;
                    t.language_search.update(cx, |s, cx| {
                        s.set_value("", window, cx);
                        s.focus(window, cx);
                    });
                    cx.notify();
                }
            }));
        let menu = open.then(|| {
            let typed = self.language_search.read(cx).value().to_string();
            let found = self.matching_languages(&typed, cx);
            let mut list = div()
                .id("get-resources-languages")
                .flex()
                .flex_col()
                .max_h(px(look.pt(size::POPOVER)))
                .overflow_y_scroll();
            if typed.trim().is_empty() {
                list = list.child(
                    components::menu_item("language-all", "All languages", None, look)
                        .aria_selected(self.language.is_none())
                        .on_click(cx.listener(|t, _, window, cx| {
                            t.language = None;
                            t.close_languages(window, cx);
                        })),
                );
            }
            if found.is_empty() {
                list = list.child(muted("No language matches", look));
            }
            for c in found {
                let selected = self.language.as_deref() == Some(c.code.as_str());
                let label = format!("{} · {}", c.name.label(), c.count);
                let code = c.code.clone();
                list = list.child(
                    components::menu_item(
                        SharedString::from(format!("language-{}", c.code)),
                        label,
                        None,
                        look,
                    )
                    .aria_selected(selected)
                    .when(selected, |b| b.bg(rgba(look.chrome.selection)))
                    .with_tip(language_hover(&c.name))
                    .on_click(cx.listener(move |t, _, window, cx| {
                        t.language = Some(code.clone());
                        t.close_languages(window, cx);
                    })),
                );
            }
            let field = components::text_field(
                "get-resources-language-search",
                &self.language_search,
                LANGUAGE_SEARCH_LABEL,
                look,
                window,
                cx,
            );
            let focus = self.focus.clone();
            deferred(
                anchored()
                    .position_mode(gpui_kit::AnchoredPositionMode::Local)
                    .position(point(px(0.0), px(look.pt(size::CONTROL))))
                    .snap_to_window()
                    .child(
                        components::popover_frame("Languages", look)
                            .w(px(look.pt(size::COLUMN)))
                            .occlude()
                            .on_key_down(cx.listener(|t, ev: &KeyDownEvent, window, cx| {
                                if ev.keystroke.key == "escape" {
                                    t.close_languages(window, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .on_mouse_down_out(cx.listener(|t, _, _, cx| {
                                t.language_open = false;
                                cx.notify();
                            }))
                            .child(field)
                            .child(list)
                            .test_support()
                            .focus_trap("languages-trap", &focus),
                    ),
            )
            .with_priority(1)
        });
        div().relative().child(button).children(menu)
    }

    /// One listing: title, facts, what uses it, licence; and its control at the right.
    fn listing_row(
        &self,
        i: usize,
        b: &ResourceListing,
        status: &ListingStatus,
        show_type: bool,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let id = |what: &str| SharedString::from(format!("get-resources-{what}-{i}"));
        let download = {
            let (command, params) = if b.is_open() {
                ("getbibles.download_open", json!({ "id": b.module }))
            } else {
                ("getbibles.download", json!({ "module": b.module }))
            };
            cx.listener(move |t: &mut Self, _: &gpui_kit::ClickEvent, _, cx| {
                t.run(cx, command, params.clone());
            })
        };
        let mut controls = div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::S)));
        match status {
            ListingStatus::Available if b.refused.is_some() => {
                let why = b.refused.clone().unwrap_or_default();
                controls = controls
                    .child(
                        div()
                            .id(id("refused"))
                            .child(muted("Not supported yet", look))
                            .tooltip({
                                let why = why.clone();
                                move |_, cx| components::tip_view(why.clone(), cx)
                            }),
                    )
                    .child(
                        components::button(id("download"), "Download", look)
                            .accessibility_label(format!("Download {}", b.title))
                            .disabled(true)
                            .opacity(0.4)
                            .with_tip(format!("Import cannot read this module yet: {why}")),
                    );
            }
            ListingStatus::Available => {
                controls = controls.child(
                    components::button(id("download"), "Download", look)
                        .accessibility_label(format!("Download {}", b.title))
                        .with_tip(format!("Download {} {}", b.module, b.source_label()))
                        .on_click(download),
                );
            }
            ListingStatus::InProgress {
                resource_id,
                phase,
                done,
                total,
            } => {
                #[allow(clippy::cast_precision_loss)]
                let (fraction, what) = match phase {
                    ImportPhase::Download if *total > 0 => (
                        *done as f32 / *total as f32,
                        format!("{} of {}", megabytes(*done), megabytes(*total)),
                    ),
                    ImportPhase::Download => (0.0, "Downloading…".to_string()),
                    _ => (1.0, "Importing…".to_string()),
                };
                let rid = resource_id.clone();
                controls = controls
                    .child(components::loading_state(what, Some(fraction), look).test_support())
                    .child(
                        small_button(id("cancel"), "Cancel", look)
                            .accessibility_label(format!("Cancel {}", b.title))
                            .on_click(cx.listener(move |t, _, _, cx| {
                                t.run(cx, "import.cancel", json!({ "id": rid }));
                            })),
                    );
            }
            ListingStatus::Installed { resource_id } => {
                let rid = resource_id.clone();
                controls = controls.child(muted("Installed", look)).child(
                    components::button(id("open"), "Open", look)
                        .accessibility_label(format!("Open {}", b.title))
                        .on_click(cx.listener(move |t, _, _, cx| {
                            t.run(cx, "resource.open", json!({ "id": rid }));
                        })),
                );
            }
            ListingStatus::UpdateAvailable {
                resource_id,
                installed,
                available,
            } => {
                let rid = resource_id.clone();
                let module = b.module.clone();
                let versions = update_versions(installed, available);
                controls = controls
                    .child(
                        div()
                            .id(id("update-available"))
                            .text_size(px(look.pt(text::SMALL)))
                            .font_weight(gpui_kit::FontWeight::BOLD)
                            .text_color(rgba(ch.verdigris))
                            .child("Update available")
                            .test_text("Update available")
                            .tooltip(move |_, cx| components::tip_view(versions.clone(), cx)),
                    )
                    .child(
                        components::button(id("open"), "Open", look)
                            .accessibility_label(format!("Open {}", b.title))
                            .on_click(cx.listener(move |t, _, _, cx| {
                                t.run(cx, "resource.open", json!({ "id": rid }));
                            })),
                    )
                    .child(
                        components::button(id("update"), "Update", look)
                            .accessibility_label(format!("Update {}", b.title))
                            .with_tip(format!(
                                "Download version {available} {} and replace the Resource with \
                                 it; Notes and Highlights move with their text",
                                b.source_label()
                            ))
                            .on_click(cx.listener(move |t, _, _, cx| {
                                t.run(cx, "getbibles.update", json!({ "module": module }));
                            })),
                    );
            }
            ListingStatus::Failed { error, .. } => {
                let e = error.clone();
                controls = controls
                    .child(
                        div()
                            .id(id("failed"))
                            .text_color(rgba(ch.warn))
                            .child("Failed")
                            .test_text("Failed")
                            .tooltip(move |_, cx| components::tip_view(e.clone(), cx)),
                    )
                    .child(
                        components::button(id("retry"), "Retry", look)
                            .accessibility_label(format!("Retry {}", b.title))
                            .with_tip(error.clone())
                            .on_click(download),
                    );
            }
        }
        // Type, abbreviation, language (its code on hover), size, repository.
        let mut before = Vec::new();
        if show_type {
            before.push(type_singular(b.kind).to_string());
        }
        before.push(b.abbreviation.clone());
        let mut after = Vec::new();
        if let Some(size) = b.size {
            after.push(megabytes(size));
        }
        after.push(b.source_label());
        let name = language(&b.language);
        let badge = licence_badge_text(b.licence.as_deref());
        let class = b.licence_class();
        let licence_tip = format!(
            "{}: {}",
            class.label(),
            b.licence
                .as_deref()
                .unwrap_or("no DistributionLicense in the conf")
        );
        let mut facts = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::S)))
            .min_w(px(0.0))
            .overflow_hidden()
            .child(
                div()
                    .id(id("licence"))
                    .flex_none()
                    .text_size(px(look.pt(text::SMALL)))
                    .font_weight(gpui_kit::FontWeight::BOLD)
                    .text_color(rgba(licence_class_colour(class, look)))
                    .child(badge)
                    .test_text(badge)
                    .tooltip(move |_, cx| components::tip_view(licence_tip.clone(), cx)),
            );
        for tag in b.tags() {
            facts = facts.child(
                div()
                    .id(SharedString::from(format!("get-resources-tag-{tag}-{i}")))
                    .flex_none()
                    .text_size(px(look.pt(text::SMALL)))
                    .font_weight(gpui_kit::FontWeight::BOLD)
                    .text_color(rgba(ch.lapis))
                    .child(tag)
                    .test_text(tag)
                    .tooltip(move |_, cx| components::tip_view(tag_hover(tag), cx)),
            );
        }
        let hover = language_hover(&name);
        facts = facts.child(
            div()
                .flex()
                .flex_row()
                .min_w(px(0.0))
                .overflow_hidden()
                .child(
                    div()
                        .flex_none()
                        .child(line(format!("{} · ", before.join(" · ")), look)),
                )
                .child(
                    div()
                        .id(id("language"))
                        .flex_none()
                        .child(line(name.label(), look))
                        .tooltip(move |_, cx| components::tip_view(hover.clone(), cx)),
                )
                .child(line(format!(" · {}", after.join(" · ")), look)),
        );
        let notes: Vec<&str> = b
            .used_by()
            .into_iter()
            .chain(b.licence.as_deref())
            .collect();
        let notes_line = if let Some(url) = b.evidence_url.clone() {
            // Open catalogue rows: the archived licence evidence, one click away.
            let tip = url.clone();
            Some(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(look.pt(space::S)))
                    .min_w(px(0.0))
                    .child(
                        crate::components::link_underline(Button::new(id("evidence")), look)
                            .accessibility_label("Licence evidence")
                            .flex_none()
                            .text_size(px(look.pt(text::SMALL)))
                            .text_color(rgba(ch.lapis))
                            .hover(|s| s.underline())
                            .child("Licence evidence")
                            .with_tip(tip)
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                    .child(line(notes.join(" · "), look))
                    .into_any_element(),
            )
        } else {
            (!notes.is_empty()).then(|| line(notes.join(" · "), look).into_any_element())
        };
        div()
            .id(id("row"))
            .size_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::M)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(look.pt(space::XXS)))
                    .child(
                        div()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .font_weight(gpui_kit::FontWeight::BOLD)
                            .text_color(rgba(ch.ink))
                            .child(b.title.clone())
                            .test_text(b.title.clone()),
                    )
                    .child(facts)
                    .children(notes_line),
            )
            .child(controls)
            .into_any_element()
    }
}

impl Shell {
    /// Get Resources' search and list, once a Get Resources Tab has been open.
    pub fn get_resources(&self) -> Option<&Entity<GetResources>> {
        self.library.get_resources.as_ref()
    }

    /// Make Get Resources' view with the first Get Resources Tab, in the frame of window
    /// `in_window` (none: the main one) when that window shows the Tab, with `window` (that
    /// window); it is kept (its search and language) when the Tab closes, as egui keeps them.
    /// Shown in another window than its fields were made with, it makes them again there.
    pub(crate) fn sync_get_resources(
        &mut self,
        in_window: Option<obs_engine::WindowId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = (self.session().workspace.tabs())
            .find(|t| t.kind == TabKind::GetBibles)
            .map(|t| t.id)
        else {
            return;
        };
        if self.window_showing(tab) != in_window {
            return;
        }
        match &self.library.get_resources {
            Some(view) => {
                view.update(cx, |v, cx| {
                    v.tab = tab;
                    v.show_in(window, cx);
                });
            }
            None => {
                let shell = cx.weak_entity();
                self.library.get_resources =
                    Some(cx.new(|cx| GetResources::new(shell, tab, window, cx)));
            }
        }
    }
}
