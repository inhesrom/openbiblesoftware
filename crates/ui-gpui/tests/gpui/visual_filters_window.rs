//! View → Visual filters (#211) on GPUI (#396): the window part of the egui
//! `visual_filters_tests.rs`, by the same name, on GPUI's TestPlatform. The window lists the
//! built-in filters, makes one from its form, and says why it refuses one. Whether the
//! reading pane paints the new filter's matches is the egui test's other half, ported with
//! the pane's Visual filters (#382).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::TestAppContext;
use obs_ui_gpui::visual_filters::TITLE;
use serde_json::json;
use support::Driver;
use support::windows::*;

/// Open the View menu from the menu bar, as the user would.
fn open_view_menu(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle) {
    let at = with_window(cx, handle, |w, _| {
        (w.elements().into_iter())
            .find(|e| {
                e.visible()
                    && e.label() == Some("View")
                    && format!("{:?}", e.path()).contains("menu-View")
            })
            .expect("the View menu in the menu bar")
            .bounds()
            .center()
    });
    click_at(cx, handle, at);
}

/// Click the field named `name`, select what it holds, type `text` over it.
fn type_into(cx: &mut TestAppContext, handle: gpui_kit::AnyWindowHandle, name: &str, text: &str) {
    click_label(cx, handle, name);
    press(cx, handle, "secondary-a");
    press(cx, handle, "backspace");
    type_text(cx, handle, text);
}

/// The window makes a filter from its form (name, query, Passages, On in all Tabs) and, for
/// Passages it cannot read, says why under the form and saves nothing.
#[gpui_kit::test]
fn the_visual_filters_window_makes_a_filter_and_says_why_it_refuses_one(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "filters-window");
    run(cx, &shell, "resource.open", json!({ "id": "kjv-strongs" }));
    settle(cx, handle);
    // View → Visual filters, from the menu bar.
    open_view_menu(cx, handle);
    let item = with_window(cx, handle, |w, _| {
        (w.elements().into_iter())
            .find(|e| {
                e.visible()
                    && e.label() == Some("Visual filters")
                    && e.role() == Some(gpui_kit::Role::MenuItem)
            })
            .expect("View → Visual filters")
            .bounds()
            .center()
    });
    click_at(cx, handle, item);
    assert!(shows(cx, handle, TITLE), "{:?}", all_shown(cx, handle));
    for name in ["Words of Christ", "Divine names", "Imperatives"] {
        assert!(
            shows(cx, handle, name),
            "{name}: {:?}",
            all_shown(cx, handle)
        );
    }
    let before = cx.update(|cx| shell.read(cx).session().visual_filters().len());
    click_label(cx, handle, "New filter…");
    type_into(cx, handle, "Filter name", "Blessing");
    type_into(cx, handle, "Filter search query", "strong:G2127");
    type_into(cx, handle, "Filter Passages", "Hezekiah 3");
    click_label(cx, handle, "On in all Tabs");
    click_label(cx, handle, "Save");
    assert!(
        all_shown(cx, handle)
            .iter()
            .any(|t| t.starts_with("Passages:")),
        "the refusal shows under the form: {:?}",
        all_shown(cx, handle)
    );
    assert_eq!(
        cx.update(|cx| shell.read(cx).session().visual_filters().len()),
        before,
        "nothing saved"
    );
    type_into(cx, handle, "Filter Passages", "Rom 12");
    click_label(cx, handle, "Save");
    let saved = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .visual_filters()
            .last()
            .unwrap()
            .clone()
    });
    assert_eq!(
        (
            saved.name.as_str(),
            saved.query.as_str(),
            saved.scope.as_str()
        ),
        ("Blessing", "strong:G2127", "Rom 12")
    );
    assert!(saved.all_tabs);
    assert!(!shows(cx, handle, "Save"), "the form closed");
    // Esc closes the window.
    press(cx, handle, "escape");
    assert!(!shows(cx, handle, "New filter…"));
    assert!(cx.update(|cx| shell.read(cx).filters_window().is_none()));
    close(cx, handle, shell, lab);
}
