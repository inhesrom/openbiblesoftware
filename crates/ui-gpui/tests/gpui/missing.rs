//! The missing-resource state on GPUI (#135, #389): what an empty Guide section, the
//! Cross-references Tool or the Word Study chooser offers, from the engine's
//! `MissingResource`. The egui `missing_resource_tests` drive it through those Tools, which
//! come with their own tickets; these tests drive the shared state itself, as their
//! `expect_get_resources`, `expect_starter_library` and `expect_import` check it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Context, Entity, IntoElement, Render, TestAppContext,
    WeakEntity, Window, WindowBounds, WindowOptions, point, px, size,
};
use obs_engine::get_bibles::ResourceFilter;
use obs_engine::{GuideSection, MissingResource, StarterOffer, TabId, TabKind};
use obs_scripture::StrongsLanguage;
use obs_ui_gpui::Shell;
use obs_ui_gpui::library::ADD_STARTER;
use obs_ui_gpui::missing::{IMPORT_FILE, missing_resource, starter_hover};
use support::Driver;

/// A window showing one missing-resource state over the Shell's Session.
struct Host {
    shell: WeakEntity<Shell>,
    missing: MissingResource,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = obs_ui_gpui::theme::look(cx);
        let Some(shell) = self.shell.upgrade() else {
            return gpui_kit::div().into_any_element();
        };
        missing_resource(
            "lexicon-entries",
            "No Lexicon entry for G26 yet.",
            &self.missing,
            shell.read(cx).session(),
            &self.shell,
            TabId(0),
            &look,
        )
    }
}

fn open(
    cx: &mut TestAppContext,
    name: &str,
    missing: impl FnOnce(&obs_engine::Session) -> MissingResource,
) -> (
    AnyWindowHandle,
    Entity<Shell>,
    AnyWindowHandle,
    support::Lab,
) {
    let (mut session, lab) = support::session(name);
    support::only(&mut session, &lab, &[]);
    let missing = missing(&session);
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(1280.), px(800.)),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    let weak = shell.downgrade();
    let (host, _) = cx.update(|cx| {
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(800.), px(300.)),
        };
        let (h, v) = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            |_, cx| {
                cx.new(|_| Host {
                    shell: weak,
                    missing,
                })
            },
        )
        .unwrap();
        (h, v)
    });
    for h in [handle, host] {
        cx.update_window(h, |_, w, cx| w.frame(cx)).unwrap();
    }
    cx.run_until_parked();
    (handle, shell, host, lab)
}

fn click(
    cx: &mut TestAppContext,
    host: AnyWindowHandle,
    shell_window: AnyWindowHandle,
    label: &str,
) {
    cx.update_window(host, |_, w, cx| w.click_label(label, cx))
        .unwrap();
    cx.run_until_parked();
    for _ in 0..3 {
        cx.update_window(shell_window, |_, w, cx| w.frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

fn has_tab(cx: &mut TestAppContext, shell: &Entity<Shell>, kind: &TabKind) -> bool {
    cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .any(|t| t.kind == *kind)
    })
}

/// An empty Library's Lexicon entries for a Greek word: Get Lexicons…, the Starter library and
/// Import a file…, each doing what it says (the egui missing_resource_tests'
/// `expect_get_resources`, `expect_starter_library` and `expect_import`).
#[gpui_kit::test]
fn a_missing_resource_offers_get_resources_the_starter_library_and_import(cx: &mut TestAppContext) {
    let (handle, shell, host, _lab) = open(cx, "missing-lexicon", |s| {
        GuideSection::LexiconEntries.missing_resource(
            false,
            Some(StrongsLanguage::Greek),
            &s.library,
            s.starter.manifest(),
        )
    });
    let labels: Vec<String> = cx
        .update_window(host, |_, w, cx| {
            w.frame(cx);
            w.elements()
                .into_iter()
                .filter_map(|e| e.label().map(str::to_string))
                .collect()
        })
        .unwrap();
    for want in [
        "No Lexicon entry for G26 yet.",
        "Get Lexicons…",
        ADD_STARTER,
        IMPORT_FILE,
    ] {
        assert!(labels.iter().any(|l| l == want), "{want:?}: {labels:?}");
    }
    click(cx, host, handle, "Get Lexicons…");
    assert!(
        has_tab(cx, &shell, &TabKind::GetBibles),
        "no Get Resources Tab"
    );
    let filter = cx.update(|cx| shell.read(cx).session().get_bibles.filter());
    assert_eq!(
        filter,
        ResourceFilter::Type(obs_model::ResourceType::Lexicon)
    );
    click(cx, host, handle, ADD_STARTER);
    assert!(
        has_tab(cx, &shell, &TabKind::StarterLibrary),
        "no Starter library Tab"
    );
    click(cx, host, handle, IMPORT_FILE);
    assert!(
        cx.update(|cx| shell.read(cx).library_ui().pick_import),
        "Import a file… did not ask for a file"
    );
}

/// A Cross-reference set: no Get Resources (the repositories offer none), the Starter library.
#[gpui_kit::test]
fn a_type_the_repositories_do_not_offer_has_no_get_resources_button(cx: &mut TestAppContext) {
    let (_, _, host, _lab) = open(cx, "missing-xrefs", |s| {
        GuideSection::CrossReferences.missing_resource(
            false,
            None,
            &s.library,
            s.starter.manifest(),
        )
    });
    let labels: Vec<String> = cx
        .update_window(host, |_, w, cx| {
            w.frame(cx);
            w.elements()
                .into_iter()
                .filter_map(|e| e.label().map(str::to_string))
                .collect()
        })
        .unwrap();
    assert!(!labels.iter().any(|l| l.starts_with("Get ")), "{labels:?}");
    assert!(labels.iter().any(|l| l == ADD_STARTER), "{labels:?}");
}

/// The Starter library button's tooltip names what it would add, by abbreviation.
#[gpui_kit::test]
fn the_starter_button_names_what_it_would_add(cx: &mut TestAppContext) {
    let (_, shell, _, _lab) = open(cx, "missing-hover", |s| {
        GuideSection::LexiconEntries.missing_resource(
            false,
            Some(StrongsLanguage::Greek),
            &s.library,
            s.starter.manifest(),
        )
    });
    let (unlisted, listed) = cx.update(|cx| {
        let s = shell.read(cx).session();
        (
            starter_hover(s, &StarterOffer::Unlisted),
            starter_hover(s, &StarterOffer::Resources(vec!["tbesg".into()])),
        )
    });
    assert_eq!(
        unlisted,
        "Open the Starter library: the open Resources made for this app"
    );
    // With no manifest known, the id stands in for the abbreviation.
    assert_eq!(listed, "Open the Starter library, which has tbesg for this");
}
