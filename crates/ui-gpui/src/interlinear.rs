//! Interlinear lines in a GPUI Bible Tab (#143, #243 on GPUI #382), as the egui Shell's
//! `sync_interlinear`, `interlinear_hint` and `interlinear_controls`:
//!
//! - **The lines:** a Bible Tab with Tagged words shows, when its Interlinear toggle is on, the
//!   lines it has chosen under each Tagged word, read from the word's own tagging, the
//!   library's Lexicons in Preferred order, then the built-in Strong's index (ADR 0015), on the
//!   layout workers (`obs_reading::InterlinearSource`). They are built again only when the
//!   lines, or the Lexicons they are looked up in (or their revisions), change, or when a
//!   Lexicon is replaced in place; the Lexicons are read once each, not every frame.
//! - **The header controls:** the lines menu (⏷, a switch per line; the last line picked stays)
//!   and the Interlinear toggle, both running `tab.interlinear`.
//! - **The hint (#243):** over the text, when some line it shows has had nothing to show under
//!   any word: what is missing, the buttons that would fill it (#135), and Close, which keeps
//!   it closed on this Tab.
//! - A click on a line opens its Tagged word's right-click menu (`ReadingPane::release`), and
//!   Copy takes the lines along (`ReadingView::copy_text`).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::base::{Button, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Role, SharedString, WeakEntity, Window, deferred, div, px,
};
use obs_engine::{InterlinearKind, InterlinearLine, MissingResource, Session, StarterOffer, TabId};
use obs_model::ResourceType;
use obs_reading::{InterlinearSource, ReadingDoc};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::icons::Icon;
use crate::theme::Look;
use crate::tokens::{radius, rgba, space, text};
use crate::workspace::{HeaderMenu, ResourcePane, TabView};

/// The Lexicons the lines are looked up in, read once each, and the Tabs whose lines look
/// their words up again.
#[derive(Default)]
pub struct InterlinearDocs {
    /// By resource id: the file and revision read, and its text.
    lexicons: HashMap<String, (PathBuf, u32, Arc<ReadingDoc>)>,
    /// Tabs whose lines are built again in the next frame (a Lexicon they use was replaced).
    rebuild: HashSet<TabId>,
}

/// The hint's Close button's name, and what its tooltip adds.
pub const CLOSE_HINT: &str = "Close this hint";

/// The Starter library button's label, and the Import link's (the egui
/// `shell/missing_resource.rs`).
pub const ADD_STARTER: &str = "Add the Starter library…";
pub const IMPORT_FILE: &str = "Import a file…";

impl Shell {
    /// The interlinear kind and lines a Bible Tab shows: none when they are off, or when its
    /// Bible has no Tagged words.
    fn interlinear_lines(
        &self,
        tab: TabId,
        doc: &ReadingDoc,
    ) -> Option<(InterlinearKind, Vec<InterlinearLine>)> {
        let kind = obs_engine::interlinear::tab_kind(&self.session, tab)?;
        let lines = self.session.workspace.tab(tab)?.interlinear.shown(kind);
        (!lines.is_empty() && doc.has_tagged_words()).then_some((kind, lines))
    }

    /// The interlinear lines Tab `tab`'s pane (over `doc`, showing `current`) is to show, when
    /// they change: `Some(None)` turns them off, `None` leaves them as they are.
    pub(crate) fn interlinear_for(
        &mut self,
        tab: TabId,
        doc: &ReadingDoc,
        current: Option<&Arc<InterlinearSource>>,
    ) -> Option<Option<Arc<InterlinearSource>>> {
        let rebuild = self.interlinear.rebuild.remove(&tab);
        let Some((kind, lines)) = self.interlinear_lines(tab, doc) else {
            return current.is_some().then_some(None);
        };
        let lexicons: Vec<(String, u32)> = if InterlinearSource::needs_lexicons(kind, &lines) {
            self.session
                .library
                .of_type(ResourceType::Lexicon)
                .map(|e| (e.manifest.resource_id.clone(), e.manifest.revision))
                .collect()
        } else {
            Vec::new()
        };
        if !rebuild && current.is_some_and(|s| s.is_for(kind, &lines, &lexicons)) {
            return None;
        }
        // A Lexicon that cannot be read is left out.
        let docs = lexicons
            .iter()
            .filter_map(|(id, _)| self.lexicon_doc(id))
            .collect();
        Some(InterlinearSource::new(kind, lines, lexicons, docs).map(Arc::new))
    }

    /// Lexicon `id`'s text, read once for as long as the library has the same file and
    /// revision of it.
    fn lexicon_doc(&mut self, id: &str) -> Option<Arc<ReadingDoc>> {
        let entry = self.session.library.get(id)?;
        let (path, revision) = (entry.path.clone(), entry.manifest.revision);
        if let Some((p, r, doc)) = self.interlinear.lexicons.get(id)
            && *p == path
            && *r == revision
        {
            return Some(Arc::clone(doc));
        }
        let doc = Arc::new(ReadingDoc::open(&path).ok()?);
        self.interlinear
            .lexicons
            .insert(id.to_string(), (path, revision, Arc::clone(&doc)));
        Some(doc)
    }

    /// Resource `id` was replaced in place (`Effect::Replaced`): its Marks are made again, and
    /// every Tab whose interlinear lines look words up in it looks them up again, its lines
    /// staying on (the egui Shell's `lexicon_replaced`).
    pub(crate) fn resource_replaced(&mut self, id: &str, cx: &App) {
        self.marks.forget(id);
        self.interlinear.lexicons.remove(id);
        for (tab, pane) in &self.panes {
            if let ResourcePane::Reading(p) = pane
                && p.read(cx)
                    .view()
                    .interlinear()
                    .is_some_and(|s| s.looks_up_in(id))
            {
                self.interlinear.rebuild.insert(*tab);
            }
        }
    }
}

/// The hint over a Bible Tab's text when some of the interlinear lines it shows have shown
/// nothing under any word (#243): what is missing, the buttons that would fill it (#135),
/// and Close, which keeps it closed on this Tab.
pub fn hint(
    shell: &Shell,
    this: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
    cx: &App,
) -> Option<AnyElement> {
    let session = shell.session();
    let kind = obs_engine::interlinear::tab_kind(session, tab)?;
    let t = session.workspace.tab(tab)?;
    if !t.interlinear.on || t.interlinear.hint_dismissed {
        return None;
    }
    let empty = shell
        .pane(tab)
        .and_then(|p| p.read(cx).view().interlinear().map(|s| s.empty_lines()))
        .unwrap_or_default();
    let h = obs_engine::interlinear::missing_lines_hint(session, kind, &empty)?;
    let ch = look.chrome;
    let message: SharedString = h.message.into();
    let close = components::icon_button_with_tip(
        ("interlinear-hint-close", tab.0),
        Icon::Close,
        CLOSE_HINT,
        "Close this hint (it stays closed on this Tab)",
        look,
    )
    .on_click(run_later(
        this,
        tab,
        "tab.interlinear",
        json!({ "tab": tab.0, "dismiss_hint": true }),
    ));
    Some(
        components::card(look)
            .id(("interlinear-hint", tab.0))
            .role(Role::Status)
            .aria_label(message.clone())
            .flex_none()
            .m(px(look.pt(space::S)))
            .rounded(px(look.pt(radius::S)))
            .flex()
            .flex_row()
            .items_start()
            .gap(px(look.pt(space::S)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(look.pt(space::S)))
                    .child(div().text_color(rgba(ch.muted)).child(message))
                    .child(missing_buttons(&h.missing, session, this, tab, look)),
            )
            .child(close)
            .test_support()
            .into_any_element(),
    )
}

/// Run `command` in the Shell later, with Tab `tab` focused.
fn run_later(
    this: &WeakEntity<Shell>,
    tab: TabId,
    command: &'static str,
    params: Value,
) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    let this = this.clone();
    move |_, _, cx| {
        let this = this.clone();
        let params = params.clone();
        cx.defer(move |cx| {
            if let Some(shell) = this.upgrade() {
                shell.update(cx, |s, cx| {
                    s.session_mut().workspace.user_focused(tab);
                    s.run_in(cx, command, &params);
                });
            }
        });
    }
}

/// What the Starter library button would add, by abbreviation.
fn starter_hover(session: &Session, offer: &StarterOffer) -> String {
    let StarterOffer::Resources(ids) = offer else {
        return "Open the Starter library: the open Resources made for this app".into();
    };
    let manifest = session.starter.manifest();
    let names: Vec<&str> = ids
        .iter()
        .map(|id| {
            manifest
                .and_then(|m| m.get(id))
                .map(|i| i.abbreviation.as_str())
                .filter(|a| !a.is_empty())
                .unwrap_or(id)
        })
        .collect();
    format!(
        "Open the Starter library, which has {} for this",
        names.join(", ")
    )
}

/// The buttons that would fill what is missing (#135): Get Resources at the right filter, the
/// Starter library when it has the Resource, and Import a file… as a link (the egui
/// `missing_resource_ui`).
fn missing_buttons(
    missing: &MissingResource,
    session: &Session,
    this: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
) -> AnyElement {
    let ch = look.chrome;
    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(look.pt(space::S)));
    if let (Some(label), Some(filter)) = (
        missing.get_label(),
        missing.get_resources.and_then(|f| f.id()),
    ) {
        row = row.child(
            components::button(("interlinear-hint-get", tab.0), label, look)
                .with_tip("Open Get Resources: download one in a click")
                .on_click(run_later(
                    this,
                    tab,
                    "library.get_resources",
                    json!({ "type": filter }),
                )),
        );
    }
    if missing.offers_starter() {
        row = row.child(
            components::button(("interlinear-hint-starter", tab.0), ADD_STARTER, look)
                .with_tip(starter_hover(session, &missing.starter))
                .on_click(run_later(this, tab, "library.starter", json!({}))),
        );
    }
    if missing.import && session.is_enabled("library.import") {
        let ring = rgba(ch.lapis);
        row = row.child(
            Button::new(("interlinear-hint-import", tab.0))
                .role(Role::Link)
                .accessibility_label(IMPORT_FILE)
                .flex_none()
                .text_size(px(look.pt(text::SMALL)))
                .text_color(rgba(ch.lapis))
                .underline()
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .focus_visible(move |s| s.border_color(ring))
                .with_tip("Import a USFM or SWORD file you already have")
                .on_click(run_later(this, tab, "library.import", json!({})))
                .child(IMPORT_FILE),
        );
    }
    row.into_any_element()
}

impl TabView {
    /// A Bible Tab's interlinear controls (#143): the Interlinear toggle and the lines menu
    /// (⌄) after it, as egui shows them. Only for a Bible with Tagged words.
    pub(crate) fn interlinear_controls(
        &mut self,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shell = self.shell.upgrade()?;
        let (kind, on) = {
            let s = shell.read(cx);
            let kind = obs_engine::interlinear::tab_kind(s.session(), self.tab)?;
            if !s
                .pane(self.tab)
                .is_some_and(|p| p.read(cx).view().doc.has_tagged_words())
            {
                return None;
            }
            (kind, s.session().workspace.tab(self.tab)?.interlinear.on)
        };
        let tab = self.tab;
        let what = match kind {
            InterlinearKind::Reverse => "the Hebrew or Greek under each word",
            InterlinearKind::Interlinear => "English and grammar under each word",
        };
        let ch = look.chrome;
        let lines = components::icon_button(
            ("interlinear-lines", tab.0),
            Icon::ChevronDown,
            "Choose the interlinear lines",
            look,
        )
        .track_focus(&self.lines_opener)
        .capture_any_mouse_down(cx.listener(|this, _, _, _| {
            this.pressed_opener = Some(HeaderMenu::InterlinearLines);
        }))
        .on_click(cx.listener(|this, _, window, cx| {
            let opener = this.lines_opener.clone();
            this.toggle_menu(HeaderMenu::InterlinearLines, opener, window, cx);
        }));
        let toggle = components::button(("interlinear", tab.0), "Interlinear", look)
            .text_size(px(look.pt(text::SMALL)))
            .selected(on)
            .when(on, |b| {
                b.bg(rgba(ch.selection)).border_color(rgba(ch.lapis))
            })
            .with_tip(format!("Interlinear lines: {what}"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.run_focused(cx, "tab.interlinear", json!({ "tab": tab.0, "on": !on }));
            }));
        let menu = (self.open_menu() == Some(HeaderMenu::InterlinearLines))
            .then(|| self.interlinear_menu(kind, look, cx))
            .flatten();
        Some(
            div()
                .relative()
                .flex()
                .flex_row()
                .flex_none()
                .items_center()
                .gap(px(look.pt(space::XXS)))
                .child(toggle)
                .child(lines)
                .children(menu.map(|m| {
                    div().absolute().top_full().left_0().child(
                        deferred(gpui_kit::anchored().snap_to_window().child(m)).with_priority(1),
                    )
                }))
                .into_any_element(),
        )
    }

    /// The lines menu: a switch per line of the Bible's kind; the last line picked stays.
    fn interlinear_menu(
        &mut self,
        kind: InterlinearKind,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shell = self.shell.upgrade()?;
        let lines = shell
            .read(cx)
            .session()
            .workspace
            .tab(self.tab)?
            .interlinear
            .clone();
        let tab = self.tab;
        let ch = look.chrome;
        let all = kind.lines();
        self.menu_len = all.len();
        let mut m = components::menu("Interlinear lines", look)
            .occlude()
            .gap(px(look.pt(space::XXS)))
            .child(
                div()
                    .px(px(look.pt(space::M)))
                    .text_size(px(look.pt(text::SMALL)))
                    .text_color(rgba(ch.muted))
                    .child("Interlinear lines"),
            );
        for (i, line) in all.iter().copied().enumerate() {
            let chosen = lines.is_chosen(kind, line);
            // The last line picked stays.
            let last = chosen && lines.shown(kind).len() <= 1 && lines.on;
            let focus = self.menu_item(i, cx);
            let this = cx.entity().downgrade();
            m = m.child(
                div().px(px(look.pt(space::XS))).child(
                    components::toggle(
                        SharedString::from(format!("interlinear-line-{}-{}", tab.0, line.id())),
                        chosen,
                        line.name(),
                        look,
                        move |shown, _, _, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.run_focused(
                                    cx,
                                    "tab.interlinear",
                                    json!({ "tab": tab.0, "line": line.id(), "shown": shown }),
                                );
                            });
                        },
                    )
                    .disabled(last)
                    .when(last, |s| s.opacity(0.5))
                    .track_focus(&focus),
                ),
            );
        }
        Some(self.menu_frame(m, cx).test_support().into_any_element())
    }
}
