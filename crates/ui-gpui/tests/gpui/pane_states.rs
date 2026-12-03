//! The empty, loading and error states of a Resource Tab and its Contents pane (#223) on
//! GPUI, ported from the egui `pane_states_tests.rs` under the same names. Only a Resource
//! Tab's states are here: the other surfaces' states (the Guides', the Tools', the Library's)
//! come with their tickets. #380 ported the Resource Tab's own: `tests/gpui/resource_tabs.rs`'s
//! `a_resource_with_nothing_to_read_offers_where_it_shows` and
//! `an_unreadable_resource_hides_its_error_until_details_and_retry_reads_it_again`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{AnyWindowHandle, AppContext as _, Bounds, Entity, TestAppContext, point, px, size};
use obs_engine::{TabId, TabKind};
use obs_ui_gpui::Shell;
use serde_json::json;
use support::Driver;

fn open(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (mut session, lab) = support::session(name);
    session.appearance.reduce_motion = true;
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(
                px(obs_ui_gpui::tokens::WINDOW_WIDTH),
                px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
            ),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    (handle, shell, lab)
}

fn close(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
) {
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    for _ in 0..4 {
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

/// A Resource Tab for `id` with its Contents pane open (the egui tests' `open_contents`).
fn open_contents(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    id: &str,
) -> TabId {
    let tab = cx.update(|cx| {
        shell.update(cx, |s, cx| {
            cx.notify();
            let out = s.run("resource.open", &json!({ "id": id, "split": true }));
            let tab = TabId(out.unwrap()["tab"].as_u64().unwrap());
            s.run("tab.contents", &json!({ "tab": tab.0, "on": true }));
            tab
        })
    });
    settle(cx, handle);
    tab
}

fn shows(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) -> bool {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .iter()
            .any(|e| e.label() == Some(label) && e.visible())
    })
    .unwrap()
}

/// Acceptance (#223): every empty state explains itself and offers one Button; clicking it
/// changes what the Tab shows. Here the Resource Tab's: "Resource: nothing to read" (TIPNR's
/// Show Abraham opens the Factbook), "Contents: empty" (Close Contents closes the pane) and
/// "Notes: empty" (Open the Library, #395).
#[gpui_kit::test]
fn empty_states_offer_a_button_that_fills_the_tab(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "states-empty");
    settle(cx, handle);
    let tab = open_contents(cx, handle, &shell, "tipnr");
    assert!(
        shows(cx, handle, obs_ui_gpui::contents::CLOSE),
        "the Contents pane is empty"
    );
    cx.update_window(handle, |_, window, cx| {
        window.click_label(obs_ui_gpui::contents::CLOSE, cx);
    })
    .unwrap();
    settle(cx, handle);
    let open = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(tab)
            .unwrap()
            .contents
    });
    assert!(!open, "the Contents pane is still open");
    assert!(!shows(cx, handle, obs_ui_gpui::contents::CLOSE));
    // The Resource itself has nothing to read: its Button goes where its data shows.
    cx.update_window(handle, |_, window, cx| {
        window.click_label("Show Abraham", cx)
    })
    .unwrap();
    settle(cx, handle);
    let focused = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.focused().and_then(|t| ws.tab(t)).map(|t| t.kind.clone())
    });
    assert_eq!(focused, Some(TabKind::Guide(obs_engine::Guide::Factbook)));
    // "Notes: empty" (#395): Open the Library opens it.
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.run("tool.notes", &serde_json::json!({ "split": true }));
            cx.notify();
        })
    });
    settle(cx, handle);
    assert!(
        shows(cx, handle, "Open the Library"),
        "the Notes Tool is empty"
    );
    cx.update_window(handle, |_, window, cx| {
        window.click_label("Open the Library", cx)
    })
    .unwrap();
    settle(cx, handle);
    let focused = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.focused().and_then(|t| ws.tab(t)).map(|t| t.kind.clone())
    });
    assert_eq!(focused, Some(TabKind::Library));
    close(cx, handle, shell, lab);
}

/// The gallery's "Contents: loading" state: while the Contents is being built, the pane says
/// so (the egui gallery holds the build the same way).
#[gpui_kit::test]
fn the_contents_pane_says_it_is_loading_while_it_is_built(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "states-contents-loading");
    settle(cx, handle);
    cx.update(|cx| shell.update(cx, |s, _| s.hold_contents(true)));
    open_contents(cx, handle, &shell, "kjv-strongs");
    assert!(shows(cx, handle, obs_ui_gpui::contents::LOADING));
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.hold_contents(false);
            cx.notify();
        })
    });
    settle(cx, handle);
    assert!(!shows(cx, handle, obs_ui_gpui::contents::LOADING));
    assert!(shows(cx, handle, "Genesis"));
    close(cx, handle, shell, lab);
}
