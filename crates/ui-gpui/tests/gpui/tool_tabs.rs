//! Accessibility of the Tabs #397 brings, driven headlessly: the egui `a11y_audit_tests`
//! unnamed-node audit over Favorites, History, Reading plans (with its form and a plan), the
//! User guide, Back up & restore and Report a problem's windows: no visible button, link, menu
//! item, switch, radio button or field without a name. Also: these Tabs work in a floating
//! window (#388), each window's text fields their own.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{AnyWindowHandle, AppContext as _, Role, TestAppContext};
use obs_engine::testing::bibles::{bible, v, write_library};
use obs_engine::{TabId, TabKind, Tool};
use obs_scripture::Book;
use obs_ui_gpui::floating::{DesktopUnits, WindowOrigins};
use serde_json::json;
use support::Driver as _;
use support::tool_tabs::*;

/// The roles a screen reader announces as something to act on.
const ACTIONABLE: [Role; 8] = [
    Role::Button,
    Role::CheckBox,
    Role::Link,
    Role::MenuItem,
    Role::Switch,
    Role::RadioButton,
    Role::TextInput,
    Role::ListItem,
];

fn unnamed(cx: &mut TestAppContext, t: &T) -> Vec<String> {
    elements(cx, t)
        .into_iter()
        .filter(|e| e.visible())
        .filter(|e| e.role().is_some_and(|r| ACTIONABLE.contains(&r)))
        .filter(|e| e.label().is_none_or(|l| l.trim().is_empty()))
        .map(|e| format!("{:?} at {:?}", e.role(), e.path()))
        .collect()
}

#[gpui_kit::test]
fn every_control_of_the_397_tabs_has_a_name(cx: &mut TestAppContext) {
    let root = scratch("a11y-397");
    write_library(
        &root.join("library"),
        &[bible(
            "bsb",
            "BSB",
            &[
                (v(Book::Genesis, 1, 1), "In the beginning."),
                (v(Book::Genesis, 1, 2), "And the earth."),
            ],
            None,
            &[],
        )],
    );
    std::fs::create_dir_all(root.join("logs")).unwrap();
    let mut s = session_at(&root, &["bsb"]);
    s.set_log_dir(root.join("logs"));
    let t = open(cx, s, &root);
    let bsb = run_ok(cx, &t, "resource.open", json!({ "id": "bsb" }))["tab"]
        .as_u64()
        .unwrap();
    run_ok(
        cx,
        &t,
        "favorite.add",
        json!({ "tab": bsb, "folder": "Sermons" }),
    );
    let mut checked = Vec::new();
    let mut audit = |cx: &mut TestAppContext, what: &str| {
        frames(cx, &t, 2);
        let missing = unnamed(cx, &t);
        assert!(missing.is_empty(), "{what}: unnamed {missing:?}");
        checked.push(what.to_string());
    };
    run_ok(cx, &t, "tool.favorites", json!({ "split": true }));
    audit(cx, "Favorites");
    right_click(cx, &t, "Genesis 1:1 · BSB");
    click(cx, &t, obs_ui_gpui::favorites::MOVE_TO_FOLDER);
    audit(cx, "Favorites, Move to folder");
    press(cx, &t, "escape");
    run_ok(cx, &t, "tool.history", json!({ "split": true }));
    audit(cx, "History");
    run_ok(cx, &t, "tool.reading_plans", json!({ "split": true }));
    audit(cx, "Reading plans, New plan");
    click(cx, &t, obs_ui_gpui::reading_plans::CUSTOM_LABEL);
    audit(cx, "Reading plans, Custom");
    run_ok(
        cx,
        &t,
        "reading_plan.create",
        json!({ "template": "bible-canonical" }),
    );
    audit(cx, "Reading plans, a plan");
    run_ok(cx, &t, "help.user_guide", json!({}));
    audit(cx, "User guide");
    run_ok(cx, &t, "data.backups", json!({ "split": true }));
    audit(cx, "Back up & restore");
    run_ok(cx, &t, "help.report_problem", json!({}));
    audit(cx, "Report a problem");
    press(cx, &t, "escape");
    run_ok(cx, &t, "help.save_diagnostics_zip", json!({}));
    audit(cx, "Save diagnostics as zip");
    assert_eq!(checked.len(), 10);
    close(cx, t);
}

/// Every window's frame: the main one, then each floating one.
fn all_frames(cx: &mut TestAppContext, t: &T) {
    frame(cx, t);
    for h in floating_handles(cx, t) {
        let _ = cx.update_window(h, |_, window, cx| window.frame(cx));
        cx.run_until_parked();
    }
}

fn floating_handles(cx: &mut TestAppContext, t: &T) -> Vec<AnyWindowHandle> {
    cx.update(|cx| {
        let s = t.shell.read(cx);
        (s.floating_windows().into_iter())
            .filter_map(|w| s.floating_window(w))
            .collect()
    })
}

/// In floating window `h`: click the element labelled `label`, or type `text` into what has
/// the keyboard.
fn in_floating(
    cx: &mut TestAppContext,
    t: &T,
    h: AnyWindowHandle,
    f: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App),
) {
    cx.update_window(h, |_, window, cx| f(window, cx)).unwrap();
    cx.run_until_parked();
    for _ in 0..3 {
        all_frames(cx, t);
    }
}

/// Favorites and Reading plans floated into a window of their own (#388): their rows open
/// places, and the New plan form's field is typed into there.
#[gpui_kit::test]
fn the_397_tabs_work_in_a_floating_window(cx: &mut TestAppContext) {
    let root = scratch("float-397");
    write_library(
        &root.join("library"),
        &[bible(
            "bsb",
            "BSB",
            &[
                (v(Book::Genesis, 1, 1), "In the beginning."),
                (v(Book::Genesis, 1, 2), "And the earth."),
            ],
            None,
            &[],
        )],
    );
    let t = launch(cx, &root, &["bsb"]);
    cx.update(|cx| {
        t.shell.update(cx, |s, _| {
            s.set_desktop_units(DesktopUnits::Points);
            s.set_window_origins(WindowOrigins::Global);
        })
    });
    let bsb = TabId(
        run_ok(cx, &t, "resource.open", json!({ "id": "bsb" }))["tab"]
            .as_u64()
            .unwrap(),
    );
    run_ok(cx, &t, "tab.go", json!({ "tab": bsb.0, "text": "Gen 1:2" }));
    run_ok(cx, &t, "favorite.add", json!({ "tab": bsb.0 }));
    run_ok(cx, &t, "tool.favorites", json!({}));
    let favorites = tab_of(cx, &t, &TabKind::Tool(Tool::Favorites)).unwrap();
    run_ok(cx, &t, "tab.float", json!({ "tab": favorites.0 }));
    for _ in 0..3 {
        all_frames(cx, &t);
    }
    let windows = floating_handles(cx, &t);
    assert_eq!(windows.len(), 1, "the Favorites Tab floated");
    let fw = windows[0];
    // Its row is drawn there, and a click there opens the place.
    run_ok(cx, &t, "tab.go", json!({ "tab": bsb.0, "text": "Gen 1:1" }));
    in_floating(cx, &t, fw, |w, cx| w.click_label("Genesis 1:2 · BSB", cx));
    let at = cx.update(|cx| {
        (t.shell.read(cx).session().workspace.tab(bsb)).and_then(|t| t.history.current())
    });
    assert_eq!(at, Some(v(Book::Genesis, 1, 2)));

    // Reading plans in that window: its form's Start field takes what is typed there.
    let panel = cx.update(|cx| {
        t.shell
            .read(cx)
            .session()
            .workspace
            .panel_of(favorites)
            .unwrap()
    });
    run_ok(cx, &t, "tool.reading_plans", json!({ "panel": panel.0 }));
    for _ in 0..3 {
        all_frames(cx, &t);
    }
    in_floating(cx, &t, fw, |w, cx| {
        w.frame(cx);
        let field = (w.elements().into_iter())
            .find(|e| {
                e.label() == Some(obs_ui_gpui::reading_plans::START_LABEL)
                    && e.role() == Some(Role::TextInput)
            })
            .expect("the Start field, in the floating window")
            .bounds()
            .center();
        w.pointer_move(field, cx);
        w.pointer_down(field, cx);
        w.pointer_up(field, cx);
        w.type_text("2026-12-01", cx);
        w.click_label(obs_ui_gpui::reading_plans::START_PLAN, cx);
    });
    let starts: Vec<String> = cx.update(|cx| {
        (t.shell.read(cx).session().reading_plans().iter())
            .map(|p| p.start.to_string())
            .collect()
    });
    assert_eq!(starts, ["2026-12-01"]);
    for h in floating_handles(cx, &t) {
        let _ = cx.update_window(h, |_, window, _| window.remove_window());
    }
    close(cx, t);
}

/// #397 review N6 (#388, #383): a Reading plans field typed in the main window keeps what was
/// typed when the Tab floats; typed into again in the floating window, Start plan takes all
/// of it.
#[gpui_kit::test]
fn a_reading_plans_field_typed_in_then_floated_keeps_its_text(cx: &mut TestAppContext) {
    let root = scratch("float-397-field");
    write_library(
        &root.join("library"),
        &[bible(
            "bsb",
            "BSB",
            &[(v(Book::Genesis, 1, 1), "In the beginning.")],
            None,
            &[],
        )],
    );
    let t = launch(cx, &root, &["bsb"]);
    cx.update(|cx| {
        t.shell.update(cx, |s, _| {
            s.set_desktop_units(DesktopUnits::Points);
            s.set_window_origins(WindowOrigins::Global);
        })
    });
    run_ok(cx, &t, "tool.reading_plans", json!({}));
    let plans = tab_of(cx, &t, &TabKind::Tool(Tool::ReadingPlans)).unwrap();
    frames(cx, &t, 2);
    let start = |w: &mut gpui_kit::Window| {
        (w.elements().into_iter())
            .find(|e| {
                e.label() == Some(obs_ui_gpui::reading_plans::START_LABEL)
                    && e.role() == Some(Role::TextInput)
                    && e.visible()
            })
            .map(|e| e.bounds().center())
    };
    // Typed in the main window.
    cx.update_window(t.handle, |_, w, cx| {
        let at = start(w).expect("the Start field, in the main window");
        w.pointer_move(at, cx);
        w.pointer_down(at, cx);
        w.pointer_up(at, cx);
        w.type_text("2026-12", cx);
    })
    .unwrap();
    frames(cx, &t, 2);

    run_ok(cx, &t, "tab.float", json!({ "tab": plans.0 }));
    for _ in 0..3 {
        all_frames(cx, &t);
    }
    let windows = floating_handles(cx, &t);
    assert_eq!(windows.len(), 1, "Reading plans floated");
    let fw = windows[0];
    in_floating(cx, &t, fw, |w, cx| {
        w.frame(cx);
        let at = start(w).expect("the Start field, in the floating window");
        w.pointer_move(at, cx);
        w.pointer_down(at, cx);
        w.pointer_up(at, cx);
        w.press("end", cx);
        w.type_text("-01", cx);
        w.click_label(obs_ui_gpui::reading_plans::START_PLAN, cx);
    });
    let starts: Vec<String> = cx.update(|cx| {
        (t.shell.read(cx).session().reading_plans().iter())
            .map(|p| p.start.to_string())
            .collect()
    });
    assert_eq!(starts, ["2026-12-01"]);
    for h in floating_handles(cx, &t) {
        let _ = cx.update_window(h, |_, window, _| window.remove_window());
    }
    close(cx, t);
}
