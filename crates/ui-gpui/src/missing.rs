//! "None in your library" with a way out (#135, #223; the egui `shell/missing_resource.rs`):
//! an empty Guide section, the Cross-references Tool or the Word Study chooser says what is
//! missing and, from the engine's [`MissingResource`], offers what would fill it: Get
//! Resources at the right filter, the Starter library when it has the Resource, and Import a
//! file… as a secondary link. The Word Study's empty sections and chooser show it (#390,
//! `Shell::missing_resource` in `crate::guide`), and so does the interlinear lines' hint (#382,
//! `crate::interlinear::hint`); the other Tools come with their tickets; the empty Library's
//! own offer is the Library Tab's (`crate::library`).

use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Role, SharedString, WeakEntity, Window, div, px};
use obs_engine::{MissingResource, Session, StarterOffer, TabId};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::library::ADD_STARTER;
use crate::theme::Look;
use crate::tokens::{rgba, space, text};

/// The secondary Import link's label.
pub const IMPORT_FILE: &str = "Import a file…";

/// What the Starter library button would add, by abbreviation.
pub fn starter_hover(session: &Session, offer: &StarterOffer) -> String {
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

/// Run `command` in the Shell later, with Tab `tab` focused. Pressed from the keyboard, a
/// button that shows another Tab (Get Resources, the Starter library) takes the keyboard to
/// that Tab's tab, so the keys go on to the Tab that is focused, as egui's act on it (#391).
pub(crate) fn run_later(
    this: &WeakEntity<Shell>,
    tab: TabId,
    command: &'static str,
    params: Value,
) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    let this = this.clone();
    move |e, _, cx| {
        let this = this.clone();
        let params = params.clone();
        let keyboard = matches!(e, gpui_kit::ClickEvent::Keyboard(_));
        cx.defer(move |cx| {
            if let Some(shell) = this.upgrade() {
                shell.update(cx, |s, cx| {
                    s.session_mut().workspace.user_focused(tab);
                    s.run_in(cx, command, &params);
                    let ws = &mut s.session_mut().workspace;
                    if keyboard
                        && let Some(t) = ws.focused()
                        && t != tab
                    {
                        ws.push_effect(obs_engine::Effect::KeyboardToTab(t));
                    }
                });
            }
        });
    }
}

/// `message` and the buttons that would fill what is missing, in Tab `tab`; `id` keeps its
/// controls apart from another state's in the same Tab.
pub fn missing_resource(
    id: &str,
    message: &str,
    missing: &MissingResource,
    session: &Session,
    this: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
) -> AnyElement {
    let offers = offer_buttons(id, missing, session, this, tab, look);
    missing_state(id, message, offers.into_iter().map(|(_, b)| b), look)
}

/// The buttons that would fill what is missing, each with its id: Get Resources at the
/// right filter, the Starter library when it has the Resource, and Import a file…. A page
/// that keeps its focused control in view (a Guide's, `crate::guide::PageScroll`) takes
/// them by id before [`missing_state`] lays them out.
pub(crate) fn offer_buttons(
    id: &str,
    missing: &MissingResource,
    session: &Session,
    this: &WeakEntity<Shell>,
    tab: TabId,
    look: &Look,
) -> Vec<(SharedString, Button)> {
    let ch = look.chrome;
    let mut offers = Vec::new();
    if let (Some(label), Some(filter)) = (
        missing.get_label(),
        missing.get_resources.and_then(|f| f.id()),
    ) {
        let get = SharedString::from(format!("{id}-get"));
        let button = components::button(get.clone(), label, look)
            .with_tip("Open Get Resources: download one in a click")
            .on_click(run_later(
                this,
                tab,
                "library.get_resources",
                json!({ "type": filter }),
            ));
        offers.push((get, button));
    }
    if missing.offers_starter() {
        let starter = SharedString::from(format!("{id}-starter"));
        let button = components::button(starter.clone(), ADD_STARTER, look)
            .with_tip(starter_hover(session, &missing.starter))
            .on_click(run_later(this, tab, "library.starter", json!({})));
        offers.push((starter, button));
    }
    if missing.import && session.is_enabled("library.import") {
        // A link of its own, which a narrow row puts on the next line whole (#182).
        let ring = rgba(ch.lapis);
        let l = SharedString::from(IMPORT_FILE);
        let import = SharedString::from(format!("{id}-import"));
        let button = components::link_underline(Button::new(import.clone()), look)
            .role(Role::Link)
            .accessibility_label(l.clone())
            .flex_none()
            .text_size(px(look.pt(text::SMALL)))
            .text_color(rgba(ch.lapis))
            .hover(|s| s.underline())
            .border(px(look.focus_width()))
            .border_color(gpui_kit::transparent_black())
            .focus_visible(move |s| s.border_color(ring))
            .with_tip("Import a USFM or SWORD file you already have")
            .on_click(run_later(this, tab, "library.import", json!({})))
            .child(div().child(l.clone()).test_text(l));
        offers.push((import, button));
    }
    offers
}

/// `message` over `offers` (from [`offer_buttons`]), in a row that wraps.
pub(crate) fn missing_state(
    id: &str,
    message: &str,
    offers: impl IntoIterator<Item = Button>,
    look: &Look,
) -> AnyElement {
    let ch = look.chrome;
    let m: SharedString = message.to_string().into();
    let actions = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(look.pt(space::S)))
        .children(offers);
    div()
        .flex()
        .flex_col()
        .gap(px(look.pt(space::S)))
        .child(
            div()
                .id(SharedString::from(format!("{id}-message")))
                .role(Role::Label)
                .aria_label(m.clone())
                .text_color(rgba(ch.muted))
                .child(m.clone())
                .test_text(m)
                .test_support(),
        )
        .child(actions)
        .into_any_element()
}
