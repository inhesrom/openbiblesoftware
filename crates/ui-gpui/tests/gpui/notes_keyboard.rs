//! The Notes surfaces from the keyboard alone, and their accessible names (#182, #395): the
//! egui `a11y_audit_tests` parts for Copy verses and the Note editor
//! (`keyboard_only_copy_verses`, `escape_closes_the_window_with_the_keyboard_not_the_one_behind`,
//! `escape_in_the_note_editor_leaves_the_window_behind_open`), by the same names; the Notes
//! Tool used from the keyboard alone; and the unnamed-control audit over the Notes Tool, its
//! menus and dialogs, the popup Note editor, the Move Note box and Copy verses (the Notes and
//! Copy verses parts of `every_tab_kind_names_its_interactive_nodes` and
//! `every_pane_menu_and_window_names_its_interactive_nodes`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::path::Path;

use gpui_kit::{AppContext as _, Role, TestAppContext};
use obs_engine::testing::bibles::{bible, v};
use obs_engine::{TabId, TabKind, Tool};
use obs_scripture::{Book, Verse};
use serde_json::json;
use support::tool_tabs::*;

/// The KJV's Genesis 1:1-3 in `root`'s library.
fn write_kjv(root: &Path) {
    let text = [
        "In the beginning God created the heaven and the earth.",
        "And the earth was without form, and void; and darkness was upon the face of the deep.",
        "And God said, Let there be light: and there was light.",
    ];
    let verses: Vec<(Verse, &str)> = (1..=3)
        .zip(text)
        .map(|(n, t)| (v(Book::Genesis, 1, n), t))
        .collect();
    obs_engine::testing::bibles::write_library(
        &root.join("library"),
        &[bible("kjv-strongs", "KJV", &verses, None, &[])],
    );
}

/// The keyboard harness: the KJV open at Genesis 1:1 with the keyboard in its text, the
/// window active (the egui `keyboard_harness`).
fn keyboard_harness(cx: &mut TestAppContext, name: &str) -> T {
    let root = scratch(name);
    write_kjv(&root);
    let t = launch(cx, &root, &["kjv-strongs"]);
    let kjv = TabId(
        run_ok(
            cx,
            &t,
            "resource.open",
            json!({ "id": "kjv-strongs", "split": true }),
        )["tab"]
            .as_u64()
            .unwrap(),
    );
    run_ok(cx, &t, "tab.go", json!({ "tab": kjv.0, "text": "Gen 1:1" }));
    cx.update_window(t.handle, |_, window, _| window.activate_window())
        .unwrap();
    settle(cx, &t);
    // The keyboard in the Bible's text, as egui's harness has it.
    let pane = cx.update(|cx| {
        t.shell
            .read(cx)
            .pane(kjv)
            .unwrap()
            .read(cx)
            .bounds()
            .center()
    });
    click_at(cx, &t, pane);
    t
}

fn copy_open(cx: &mut TestAppContext, t: &T) -> bool {
    cx.update(|cx| t.shell.read(cx).copy_window().is_some())
}

fn fonts_open(cx: &mut TestAppContext, t: &T) -> bool {
    cx.update(|cx| t.shell.read(cx).fonts_window().is_some())
}

/// Copy verses (#154): open the window, copy plain text, close it with Esc.
#[gpui_kit::test]
fn keyboard_only_copy_verses(cx: &mut TestAppContext) {
    let t = keyboard_harness(cx, "kb-copy");
    command(cx, &t, "copy verses");
    assert!(copy_open(cx, &t));
    settle(cx, &t);
    tab_to(cx, &t, "Copy plain text");
    press(cx, &t, "enter");
    let copied = cx.read_from_clipboard().and_then(|c| c.text());
    assert!(
        copied
            .as_deref()
            .is_some_and(|c| c.contains("In the beginning")),
        "{copied:?}"
    );
    press(cx, &t, "escape");
    assert!(!copy_open(cx, &t));
    close(cx, t);
}

/// Esc closes one window (#182): with Fonts open behind Copy verses, the one with the
/// keyboard; with the keyboard in neither, the front one (GPUI draws the appearance windows
/// over Copy verses, so Fonts opened again is in front, as egui puts it).
#[gpui_kit::test]
fn escape_closes_the_window_with_the_keyboard_not_the_one_behind(cx: &mut TestAppContext) {
    let t = keyboard_harness(cx, "kb-two-windows");
    command(cx, &t, "fonts");
    command(cx, &t, "copy verses");
    assert!(fonts_open(cx, &t) && copy_open(cx, &t));
    tab_to(cx, &t, "Copy plain text");
    press(cx, &t, "escape");
    assert!(!copy_open(cx, &t), "Esc left Copy verses open");
    assert!(fonts_open(cx, &t), "Esc closed Fonts, behind Copy verses");

    // The keyboard in Fonts, Copy verses open too: Esc closes Fonts.
    command(cx, &t, "copy verses");
    tab_to(cx, &t, "Filter installed fonts");
    press(cx, &t, "escape");
    assert!(!fonts_open(cx, &t), "Esc left Fonts open");
    assert!(copy_open(cx, &t), "Esc closed Copy verses");

    // The keyboard in neither: the front window, then the one behind.
    command(cx, &t, "fonts");
    cx.update_window(t.handle, |_, window, cx| window.blur(cx))
        .unwrap();
    frames(cx, &t, 2);
    press(cx, &t, "escape");
    assert!(!fonts_open(cx, &t), "Esc left the front window open");
    assert!(copy_open(cx, &t), "Esc closed the window behind");
    press(cx, &t, "escape");
    assert!(!copy_open(cx, &t));
    close(cx, t);
}

/// Esc in the Note editor (#182) saves and closes it, and nothing else: Fonts, open behind it,
/// stays open for the next Esc.
#[gpui_kit::test]
fn escape_in_the_note_editor_leaves_the_window_behind_open(cx: &mut TestAppContext) {
    let t = keyboard_harness(cx, "kb-note-over-fonts");
    command(cx, &t, "fonts");
    assert!(fonts_open(cx, &t));
    // Back in the Bible's text (the Command box gave the keyboard back there).
    assert_eq!(
        focused_kind(cx, &t),
        Some(TabKind::Resource("kjv-strongs".into()))
    );
    press(cx, &t, "shift-f10");
    assert!(
        cx.update(|cx| t.shell.read(cx).context_menu().is_some()),
        "Shift+F10 opened no menu"
    );
    tab_to(cx, &t, "Verse: Gen 1:1");
    tab_to(cx, &t, "Add Note on verse");
    press(cx, &t, "enter");
    assert!(
        cx.update(|cx| t.shell.read(cx).popup_note().is_some()),
        "no Note editor"
    );
    type_text(cx, &t, "Light first");
    press(cx, &t, "escape");
    assert!(
        cx.update(|cx| t.shell.read(cx).popup_note().is_none()),
        "Esc left the Note editor open"
    );
    assert!(
        fonts_open(cx, &t),
        "Esc closed Fonts, behind the Note editor"
    );
    let notes = cx.update(|cx| t.shell.read(cx).session().annotations(None).unwrap());
    assert!(
        notes.iter().any(|n| n.body() == "Light first"),
        "Esc did not save the Note: {:?}",
        notes.iter().map(|n| n.body()).collect::<Vec<_>>()
    );
    press(cx, &t, "escape");
    assert!(!fonts_open(cx, &t), "the next Esc left Fonts open");
    close(cx, t);
}

/// The Notes Tool from the keyboard alone (#395 acceptance): the Command box opens it; Tab
/// reaches a card's text and Enter edits it; Shift+Tab reaches the toolbar and Enter formats;
/// Esc ends the pass, saved; the card's menu (… or Shift+F10) moves it to another Notebook;
/// a Notebook is renamed from its menu (Shift+F10), one made with + New notebook, Export…
/// opens and Esc closes it; Ctrl+W (Cmd+W) closes the Tool.
#[gpui_kit::test]
fn keyboard_only_notes(cx: &mut TestAppContext) {
    let t = keyboard_harness(cx, "kb-notes");
    let id = run_ok(
        cx,
        &t,
        "annotation.note",
        json!({ "passage": "Gen 1:1", "body": "light" }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    command(cx, &t, "notes");
    assert_eq!(focused_kind(cx, &t), Some(TabKind::Tool(Tool::Notes)));
    settle(cx, &t);
    tab_to(cx, &t, "Edit the Note on Genesis 1:1");
    press(cx, &t, "enter");
    assert_eq!(focused(cx, &t).as_deref(), Some("Note"));
    press(cx, &t, "secondary-a");
    press(cx, &t, "shift-tab");
    assert_eq!(focused(cx, &t).as_deref(), Some("Link"));
    for _ in 0..6 {
        if focused(cx, &t).as_deref() == Some("B") {
            break;
        }
        press(cx, &t, "shift-tab");
    }
    assert_eq!(focused(cx, &t).as_deref(), Some("B"));
    press(cx, &t, "enter");
    assert_eq!(
        focused(cx, &t).as_deref(),
        Some("Note"),
        "back in the field"
    );
    press(cx, &t, "escape");
    let saved = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let s = t.shell.read(cx);
            let a = s.session().annotation(&id).unwrap();
            (a.body().to_string(), a.notebook_id.clone())
        })
    };
    assert_eq!(saved(cx).0, "**light**");
    assert!(cx.update(|cx| t.shell.read(cx).card_edit().is_none()));

    // A Notebook made with + New notebook, from the keyboard.
    tab_to(cx, &t, obs_ui_gpui::notes::NEW_NOTEBOOK);
    press(cx, &t, "enter");
    type_text(cx, &t, "Study");
    press(cx, &t, "enter");
    settle(cx, &t);
    let study = cx.update(|cx| {
        let s = t.shell.read(cx).session();
        s.notebooks()
            .unwrap()
            .into_iter()
            .find(|n| n.name == "Study")
            .unwrap()
            .id
    });
    // The card's menu: Move to Notebook → Study.
    tab_to(cx, &t, obs_ui_gpui::notes::NOTE_MENU);
    press(cx, &t, "enter");
    tab_to(cx, &t, obs_ui_gpui::notes::MOVE_TO_NOTEBOOK);
    press(cx, &t, "enter");
    assert_eq!(focused(cx, &t).as_deref(), Some("Study"));
    press(cx, &t, "enter");
    settle(cx, &t);
    assert_eq!(saved(cx).1, study);
    // The Notebook's menu with Shift+F10: Rename…, typed, Enter.
    tab_to(cx, &t, "Study");
    press(cx, &t, "shift-f10");
    assert_eq!(focused(cx, &t).as_deref(), Some(obs_ui_gpui::notes::RENAME));
    press(cx, &t, "enter");
    assert_eq!(
        focused(cx, &t).as_deref(),
        Some(obs_ui_gpui::notes::NOTEBOOK_NAME)
    );
    press(cx, &t, "secondary-a");
    type_text(cx, &t, "Genesis");
    press(cx, &t, "enter");
    settle(cx, &t);
    let names: Vec<String> = cx.update(|cx| {
        let s = t.shell.read(cx).session();
        s.notebooks().unwrap().into_iter().map(|n| n.name).collect()
    });
    assert_eq!(names, ["My Notebook", "Genesis"]);
    assert_eq!(
        focused(cx, &t).as_deref(),
        Some("Genesis"),
        "back on its row"
    );
    // Export… opens its menu with the keyboard on its first item; Esc closes it.
    tab_to(cx, &t, obs_ui_gpui::notes::EXPORT);
    press(cx, &t, "enter");
    assert_eq!(focused(cx, &t).as_deref(), Some("Export as Markdown…"));
    press(cx, &t, "escape");
    assert_eq!(focused(cx, &t).as_deref(), Some(obs_ui_gpui::notes::EXPORT));
    press(cx, &t, "secondary-w");
    assert!(tab_of(cx, &t, &TabKind::Tool(Tool::Notes)).is_none());
    close(cx, t);
}

/// The controls no name was given (the egui a11y audit's `unnamed`).
fn unnamed(cx: &mut TestAppContext, t: &T, state: &str) -> Vec<String> {
    frames(cx, t, 2);
    elements(cx, t)
        .into_iter()
        .filter(|e| e.visible())
        .filter(|e| {
            matches!(
                e.role(),
                Some(
                    Role::Button
                        | Role::ListItem
                        | Role::CheckBox
                        | Role::Switch
                        | Role::RadioButton
                        | Role::TextInput
                        | Role::MultilineTextInput
                        | Role::MenuItem
                        | Role::Link
                )
            )
        })
        .filter(|e| e.label().is_none_or(|l| l.trim().is_empty()))
        .map(|e| format!("{state}: {:?} at {:?}", e.role(), e.path().last()))
        .collect()
}

/// Every control of the Notes Tool (its column and menus, a Note card and a Highlight card,
/// a card being edited, the Delete Notebook dialog), the popup Note editor with its Notebook
/// list, the Move Note box and Copy verses with its preset list has a name.
#[gpui_kit::test]
fn every_notes_surface_names_its_controls(cx: &mut TestAppContext) {
    let t = keyboard_harness(cx, "a11y-notes");
    run_ok(cx, &t, "notebook.create", json!({ "name": "Study" }));
    run_ok(
        cx,
        &t,
        "annotation.note",
        json!({ "passage": "Gen 1:1", "body": "## Light\n- see Gen 1:3\n- [a link](<https://example.org>)" }),
    );
    let mut found = Vec::new();
    command(cx, &t, "notes");
    settle(cx, &t);
    found.extend(unnamed(cx, &t, "Notes"));
    click(cx, &t, obs_ui_gpui::notes::NOTE_MENU);
    found.extend(unnamed(cx, &t, "card menu"));
    press(cx, &t, "escape");
    right_click(cx, &t, "Study");
    found.extend(unnamed(cx, &t, "Notebook menu"));
    click(cx, &t, obs_ui_gpui::notes::DELETE);
    found.extend(unnamed(cx, &t, "Delete Notebook"));
    click(cx, &t, "Cancel");
    click(cx, &t, obs_ui_gpui::notes::EXPORT);
    found.extend(unnamed(cx, &t, "Export menu"));
    press(cx, &t, "escape");
    click(cx, &t, "Edit the Note on Genesis 1:1");
    found.extend(unnamed(cx, &t, "editing"));
    press(cx, &t, "escape");
    // The popup Note editor and its Notebook list.
    // The click on the card above can land on its "Gen 1:3" link in the narrower Notes Panel
    // (#455), which takes Link set A there: so back to Genesis 1:1, and a click in its text
    // wherever the Panel's width wraps it.
    let kjv = tab_of(cx, &t, &TabKind::Resource("kjv-strongs".into())).unwrap();
    run_ok(cx, &t, "tab.go", json!({ "tab": kjv.0, "text": "Gen 1:1" }));
    settle(cx, &t);
    let pane = cx.update(|cx| t.shell.read(cx).pane(kjv).unwrap().clone());
    let beginning = support::pane::word_spot_in(cx, &pane, "beginning", 0);
    click_at(cx, &t, beginning);
    press(cx, &t, "shift-f10");
    tab_to(cx, &t, "Verse: Gen 1:1");
    tab_to(cx, &t, "Add Note on verse");
    press(cx, &t, "enter");
    assert!(cx.update(|cx| t.shell.read(cx).popup_note().is_some()));
    found.extend(unnamed(cx, &t, "popup Note editor"));
    click(cx, &t, "Notebook: My Notebook");
    found.extend(unnamed(cx, &t, "popup Notebook list"));
    press(cx, &t, "escape");
    click(cx, &t, obs_ui_gpui::note_popup::DISCARD);
    // The Move Note box.
    cx.update(|cx| {
        t.shell.update(cx, |s, cx| {
            s.confirm_reanchor(
                "n".into(),
                "Genesis 1:1".into(),
                kjv,
                json!({}),
                "Genesis 1:3 (KJV)".into(),
            );
            cx.notify();
        })
    });
    found.extend(unnamed(cx, &t, "Move Note"));
    press(cx, &t, "escape");
    // Copy verses and its preset list.
    assert!(
        cx.update(|cx| t.shell.read(cx).reanchor().is_none()),
        "Esc closed Move Note"
    );
    command(cx, &t, "copy verses");
    settle(cx, &t);
    assert!(copy_open(cx, &t));
    found.extend(unnamed(cx, &t, "Copy verses"));
    let preset = lowest(cx, &t, "Preset: Custom").bounds().center();
    click_at(cx, &t, preset);
    found.extend(unnamed(cx, &t, "preset list"));
    assert!(found.is_empty(), "unnamed:\n{}", found.join("\n"));
    close(cx, t);
}
