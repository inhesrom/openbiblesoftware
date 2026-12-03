//! Favorites and History on GPUI (#155, #397), driven headlessly. Each test ports the egui
//! test of the same name (`crates/ui-egui/src/favorites_tests.rs`): a real `.obr` BSB fixture
//! and a real User database in a scratch folder, the ☆ in a Tab header clicked, the
//! Favorites and History Tools opened from the Tools menu, their rows clicked, and the app
//! quit and launched again in between. Also: the right-click menu's Move to folder, the Tab
//! menu's Add to Favorites folder, the header filter and the keyboard alone.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::path::Path;

use gpui_kit::TestAppContext;
use obs_engine::testing::bibles::{bible, v, write_library};
use obs_engine::{TabId, TabKind, Tool};
use obs_scripture::{Book, Verse};
use obs_ui_gpui::favorites::{self, CLEAR_HISTORY, MOVE_TO_FOLDER, NEW_FOLDER};
use serde_json::json;
use support::tool_tabs::*;

/// A BSB fixture of Gen 1:1-31, Jn 3:1-36 and Rom 8:1-39, so each place is far from the others.
fn write_bsb(root: &Path) {
    let mut text: Vec<(Verse, String)> = Vec::new();
    for (book, chapter, count) in [
        (Book::Genesis, 1, 31),
        (Book::John, 3, 36),
        (Book::Romans, 8, 39),
    ] {
        for n in 1..=count {
            text.push((
                v(book, chapter, n),
                format!(
                    "{book:?} {chapter}:{n}. And we know that God works all things together for \
                     the good of those who love Him, who are called according to His purpose."
                ),
            ));
        }
    }
    let verses: Vec<(Verse, &str)> = text.iter().map(|(v, t)| (*v, t.as_str())).collect();
    write_library(
        &root.join("library"),
        &[bible("bsb", "BSB", &verses, None, &[])],
    );
}

fn open_bsb(cx: &mut TestAppContext, t: &T) -> TabId {
    let out = run_ok(
        cx,
        t,
        "resource.open",
        json!({ "id": "bsb", "split": true }),
    );
    TabId(out["tab"].as_u64().unwrap())
}

fn go(cx: &mut TestAppContext, t: &T, tab: TabId, text: &str) {
    run_ok(cx, t, "tab.go", json!({ "tab": tab.0, "text": text }));
}

fn location(cx: &mut TestAppContext, t: &T, tab: TabId) -> Option<Verse> {
    cx.update(|cx| {
        (t.shell.read(cx).session().workspace.tab(tab)).and_then(|t| t.history.current())
    })
}

fn location_text(cx: &mut TestAppContext, t: &T, tab: TabId) -> String {
    cx.update(|cx| obs_ui_gpui::workspace::location_text(t.shell.read(cx), tab))
}

fn tabs_of(cx: &mut TestAppContext, t: &T, id: &str) -> Vec<TabId> {
    cx.update(|cx| {
        (t.shell.read(cx).session().workspace.tabs())
            .filter(|tab| tab.kind == TabKind::Resource(id.into()))
            .map(|tab| tab.id)
            .collect()
    })
}

fn title(cx: &mut TestAppContext, t: &T, tab: TabId) -> String {
    cx.update(|cx| {
        t.shell
            .read(cx)
            .session()
            .workspace
            .tab(tab)
            .unwrap()
            .title
            .clone()
    })
}

fn favorites_list(cx: &mut TestAppContext, t: &T) -> Vec<String> {
    cx.update(|cx| {
        (t.shell.read(cx).session().favorites().iter())
            .map(|f| format!("{}/{}", f.folder, f.label))
            .collect()
    })
}

fn close_every_tab(cx: &mut TestAppContext, t: &T) {
    let open: Vec<TabId> = cx.update(|cx| {
        (t.shell.read(cx).session().workspace.tabs())
            .map(|t| t.id)
            .collect()
    });
    for tab in open {
        run(cx, t, "tab.close", json!({ "tab": tab.0 }));
    }
}

/// Ports `favorites_tests.rs::starring_rom_8_28_in_bsb_then_opening_it_from_favorites_after_a_restart_lands_there`.
#[gpui_kit::test]
fn starring_rom_8_28_in_bsb_then_opening_it_from_favorites_after_a_restart_lands_there(
    cx: &mut TestAppContext,
) {
    let root = scratch("favorites-restart");
    write_bsb(&root);
    let t = launch(cx, &root, &[]);
    // Only the BSB opened here (the first launch's default Workspace has its own).
    close_every_tab(cx, &t);
    let bsb = open_bsb(cx, &t);
    go(cx, &t, bsb, "Rom 8:28");
    assert_eq!(location(cx, &t, bsb), Some(v(Book::Romans, 8, 28)));
    // The ☆ in BSB's header stars it.
    let name = title(cx, &t, bsb);
    click(cx, &t, &favorites::star_label(None, &name));
    assert!(cx.update(|cx| t.shell.read(cx).session().favorite_of(bsb).is_some()));
    // Its ★ now says it removes it.
    assert!(!all(cx, &t, &favorites::star_label(Some(0), &name)).is_empty());
    // The ⋯ menu's "Add to Favorites folder" puts another into a new folder.
    go(cx, &t, bsb, "Jn 3:16");
    click(cx, &t, &format!("More for {name}"));
    click(cx, &t, favorites::ADD_TO_FOLDER);
    assert_eq!(
        focused(cx, &t).as_deref(),
        Some(NEW_FOLDER),
        "no folder yet: the field"
    );
    type_text(cx, &t, "Sermon");
    press(cx, &t, "enter");
    assert_eq!(
        favorites_list(cx, &t),
        ["/Romans 8:28 · BSB", "Sermon/John 3:16 · BSB"]
    );
    // Close BSB and quit.
    run_ok(cx, &t, "tab.close", json!({ "tab": bsb.0 }));
    let root = quit(cx, t);

    let t = launch(cx, &root, &[]);
    assert!(tabs_of(cx, &t, "bsb").is_empty());
    menu_command(cx, &t, "Tools", "Favorites");
    assert!(tab_of(cx, &t, &TabKind::Tool(Tool::Favorites)).is_some());
    click(cx, &t, "Romans 8:28 · BSB");
    let opened = tabs_of(cx, &t, "bsb");
    assert_eq!(opened.len(), 1);
    let bsb = opened[0];
    assert_eq!(
        cx.update(|cx| t.shell.read(cx).session().workspace.focused()),
        Some(bsb)
    );
    // The reading pane shows Rom 8:28, and its header box says so.
    assert_eq!(location(cx, &t, bsb), Some(v(Book::Romans, 8, 28)));
    assert_eq!(location_text(cx, &t, bsb), "Romans 8:28");
    assert_shows(cx, &t, "Sermon");
    // Its ☆ is now a ★: clicking it removes the Favorite.
    let name = title(cx, &t, bsb);
    click(cx, &t, &favorites::star_label(Some(0), &name));
    assert_eq!(favorites_list(cx, &t).len(), 1);
    assert!(!shows(cx, &t, "Romans 8:28 · BSB"));
    close(cx, t);
}

/// Ports `favorites_tests.rs::the_history_tool_shows_the_last_sessions_locations_in_order`.
#[gpui_kit::test]
fn the_history_tool_shows_the_last_sessions_locations_in_order(cx: &mut TestAppContext) {
    let root = scratch("favorites-history");
    write_bsb(&root);
    let t = launch(cx, &root, &[]);
    let bsb = open_bsb(cx, &t);
    for place in ["Gen 1:1", "Jn 3:16", "Rom 8:28"] {
        go(cx, &t, bsb, place);
    }
    let root = quit(cx, t);

    let t = launch(cx, &root, &[]);
    menu_command(cx, &t, "Tools", "History");
    assert_shows(cx, &t, "Today");
    let y = |cx: &mut TestAppContext, label: &str| f32::from(text_at(cx, &t, label).y);
    let (today, rom, john, gen1) = (
        y(cx, "Today"),
        y(cx, "Romans 8:28 · BSB"),
        y(cx, "John 3:16 · BSB"),
        y(cx, "Genesis 1:1 · BSB"),
    );
    assert!(today < rom, "the day heading comes first");
    assert!(
        rom < john && john < gen1,
        "newest first: {rom} {john} {gen1}"
    );
    // The header's filter searches History.
    let history = tab_of(cx, &t, &TabKind::Tool(Tool::History)).unwrap();
    click(cx, &t, "Filter History");
    type_text(cx, &t, "john");
    assert_eq!(
        cx.update(|cx| t.shell.read(cx).tab_filter(history).to_string()),
        "john"
    );
    assert!(shows(cx, &t, "John 3:16 · BSB"));
    assert!(!shows(cx, &t, "Romans 8:28 · BSB"));
    cx.update(|cx| t.shell.update(cx, |s, _| s.set_tab_filter(history, "")));
    frames(cx, &t, 2);

    // A row goes back there.
    click(cx, &t, "John 3:16 · BSB");
    let bsb = tabs_of(cx, &t, "bsb")[0];
    assert_eq!(location(cx, &t, bsb), Some(v(Book::John, 3, 16)));

    // Clear History… asks first; then History is empty, after a restart too.
    run_ok(cx, &t, "tool.history", json!({}));
    click(cx, &t, CLEAR_HISTORY);
    click(cx, &t, "Clear");
    assert!(cx.update(|cx| t.shell.read(cx).session().history().is_empty()));
    assert!(
        shown_texts(cx, &t)
            .iter()
            .any(|s| s.starts_with("History is empty"))
            || labels(cx, &t)
                .iter()
                .any(|s| s.starts_with("History is empty")),
        "{:?}",
        shown_texts(cx, &t)
    );
    let root = quit(cx, t);
    let t = launch(cx, &root, &[]);
    // The Last session's Tabs come back (BSB at John 3:16) without a Visit: restoring them
    // is not a jump, so History stays empty.
    let bsb = tabs_of(cx, &t, "bsb")[0];
    assert_eq!(location(cx, &t, bsb), Some(v(Book::John, 3, 16)));
    frames(cx, &t, 3);
    let labels: Vec<String> = cx.update(|cx| {
        (t.shell.read(cx).session().history().iter())
            .map(|v| v.label.clone())
            .collect()
    });
    assert_eq!(labels, Vec::<String>::new());
    assert!(!labels.iter().any(|l| l == "Genesis 1:1 · BSB"));
    close(cx, t);
}

/// Ports `favorites_tests.rs::opening_the_first_bible_is_in_history_after_a_restart_without_a_jump`.
#[gpui_kit::test]
fn opening_the_first_bible_is_in_history_after_a_restart_without_a_jump(cx: &mut TestAppContext) {
    let root = scratch("favorites-first-open");
    write_bsb(&root);
    let t = launch(cx, &root, &[]);
    // A Workspace with nothing open, so BSB has no Link set or other Bible to start beside.
    close_every_tab(cx, &t);
    run_ok(cx, &t, "history.clear", json!({}));
    // BSB gets its location only once its text is laid out, a frame after it opens.
    let bsb = open_bsb(cx, &t);
    assert_eq!(location(cx, &t, bsb), Some(v(Book::Genesis, 1, 1)));
    let root = quit(cx, t);

    let t = launch(cx, &root, &[]);
    let labels: Vec<String> = cx.update(|cx| {
        (t.shell.read(cx).session().history().iter())
            .map(|v| v.label.clone())
            .collect()
    });
    // The only Visit: the restored Tab adds none.
    assert_eq!(labels, ["Genesis 1:1 · BSB"]);
    close(cx, t);
}

/// Ports `favorites_tests.rs::opening_a_favorite_or_visit_in_a_new_tab_moves_its_link_set`: a
/// Favorite or History Visit opening a new Resource Tab is a jump: the Link set the Tab joins
/// follows it, translated into each member's numbering. HEB numbers Ps 51 the Hebrew way
/// (51:5 is Standard 51:3); BSB numbers it like the Standard.
#[gpui_kit::test]
fn opening_a_favorite_or_visit_in_a_new_tab_moves_its_link_set(cx: &mut TestAppContext) {
    let root = scratch("favorites-link-set");
    let long = "Have mercy upon me, O God, according to thy lovingkindness: according unto the \
                multitude of thy tender mercies blot out my transgressions.";
    let ps = |n| v(Book::Psalms, 51, n);
    let mut bsb_text: Vec<(Verse, String)> = (1..=31)
        .map(|n| (v(Book::Genesis, 1, n), format!("Genesis 1:{n}. {long}")))
        .collect();
    bsb_text.extend((1..=19).map(|n| (ps(n), format!("Psalm 51:{n}. {long}"))));
    let heb_text: Vec<(Verse, String)> = (1..=21)
        .map(|n| (ps(n), format!("Psalm 51:{n} (Hebrew). {long}")))
        .collect();
    let heb_standard: Vec<Option<Verse>> = (1..=21).map(|n| Some(ps(n.max(2) - 2))).collect();
    let bsb_verses: Vec<(Verse, &str)> = bsb_text.iter().map(|(v, t)| (*v, t.as_str())).collect();
    let heb_verses: Vec<(Verse, &str)> = heb_text.iter().map(|(v, t)| (*v, t.as_str())).collect();
    write_library(
        &root.join("library"),
        &[
            bible("bsb", "BSB", &bsb_verses, None, &[]),
            bible("heb", "HEB", &heb_verses, Some(&heb_standard), &[]),
        ],
    );
    let t = launch(cx, &root, &[]);
    close_every_tab(cx, &t);
    let open_resource = |cx: &mut TestAppContext, id: &str| {
        let out = run_ok(cx, &t, "resource.open", json!({ "id": id, "split": true }));
        TabId(out["tab"].as_u64().unwrap())
    };

    // Star HEB at its Ps 51:5, then close it.
    let heb = open_resource(cx, "heb");
    go(cx, &t, heb, "Ps 51:5");
    let favorite = run_ok(cx, &t, "favorite.add", json!({ "tab": heb.0 }))["id"].clone();
    run_ok(cx, &t, "tab.close", json!({ "tab": heb.0 }));

    // BSB at Gen 1:1, in Link set A; the Favorite opens HEB from it, so HEB joins A.
    let bsb = open_resource(cx, "bsb");
    run_ok(cx, &t, "tab.link", json!({ "tab": bsb.0, "set": "A" }));
    go(cx, &t, bsb, "Gen 1:1");
    assert_eq!(location(cx, &t, bsb), Some(v(Book::Genesis, 1, 1)));
    let out = run_ok(cx, &t, "favorite.open", json!({ "id": favorite }));
    let heb = TabId(out["tab"].as_u64().unwrap());
    let link = cx.update(|cx| t.shell.read(cx).session().workspace.tab(heb).unwrap().link);
    assert_eq!(link, Some('A'));
    assert_eq!(location(cx, &t, heb), Some(ps(5)));
    assert_eq!(
        location(cx, &t, bsb),
        Some(ps(3)),
        "BSB follows, in its numbering"
    );
    assert_eq!(location_text(cx, &t, bsb), "Psalms 51:3");

    // The same from History: BSB back at Gen 1:1, HEB closed, its Visit opened from BSB.
    go(cx, &t, bsb, "Gen 1:1");
    run_ok(cx, &t, "tab.close", json!({ "tab": heb.0 }));
    cx.update(|cx| {
        t.shell
            .update(cx, |s, _| s.session_mut().workspace.user_focused(bsb))
    });
    settle(cx, &t);
    assert_eq!(location(cx, &t, bsb), Some(v(Book::Genesis, 1, 1)));
    let visit = cx.update(|cx| {
        (t.shell.read(cx).session().history().iter())
            .find(|v| v.label.ends_with("· HEB"))
            .expect("HEB's Visit")
            .id
    });
    let out = run_ok(cx, &t, "history.open", json!({ "id": visit }));
    let heb = TabId(out["tab"].as_u64().unwrap());
    assert_eq!(location(cx, &t, heb), Some(ps(5)));
    assert_eq!(location(cx, &t, bsb), Some(ps(3)));
    close(cx, t);
}

/// A Favorite's right-click menu moves it into a new folder, then out of it; Shift+F10 opens
/// the menu from the keyboard and Esc gives the keyboard back to the row (egui:
/// `favorites_body`'s `context_menu`).
#[gpui_kit::test]
fn a_favorites_menu_moves_it_to_a_folder_and_the_keyboard_alone_reaches_it(
    cx: &mut TestAppContext,
) {
    let root = scratch("favorites-menu");
    write_bsb(&root);
    let t = launch(cx, &root, &[]);
    let bsb = open_bsb(cx, &t);
    go(cx, &t, bsb, "Rom 8:28");
    run_ok(cx, &t, "favorite.add", json!({ "tab": bsb.0 }));
    run_ok(cx, &t, "tool.favorites", json!({}));
    // Empty filter, one row.
    right_click(cx, &t, "Romans 8:28 · BSB");
    assert_shows(cx, &t, favorites::OPEN_IN_SPLIT);
    click(cx, &t, MOVE_TO_FOLDER);
    // The submenu: no other folder yet, so only the New folder field.
    click(cx, &t, NEW_FOLDER);
    type_text(cx, &t, "Romans");
    press(cx, &t, "enter");
    assert_eq!(favorites_list(cx, &t), ["Romans/Romans 8:28 · BSB"]);
    assert_shows(cx, &t, "Romans");
    // From the keyboard: the row has it, Shift+F10 opens the menu on its first item.
    let row = lowest(cx, &t, "Romans 8:28 · BSB");
    assert!(row.visible());
    click(cx, &t, "Romans 8:28 · BSB");
    run_ok(cx, &t, "tool.favorites", json!({}));
    let favorites_tab = tab_of(cx, &t, &TabKind::Tool(Tool::Favorites)).unwrap();
    assert_eq!(
        cx.update(|cx| t.shell.read(cx).session().workspace.focused()),
        Some(favorites_tab)
    );
    right_click(cx, &t, "Romans 8:28 · BSB");
    press(cx, &t, "escape");
    assert_eq!(focused(cx, &t).as_deref(), Some("Romans 8:28 · BSB"));
    press(cx, &t, "shift-f10");
    assert_eq!(focused(cx, &t).as_deref(), Some(favorites::OPEN_IN_SPLIT));
    press(cx, &t, "down");
    assert_eq!(focused(cx, &t).as_deref(), Some(MOVE_TO_FOLDER));
    press(cx, &t, "enter");
    // The submenu takes the keyboard: No folder moves it out.
    assert_eq!(focused(cx, &t).as_deref(), Some(favorites::NO_FOLDER));
    press(cx, &t, "enter");
    assert_eq!(favorites_list(cx, &t), ["/Romans 8:28 · BSB"]);
    assert_eq!(focused(cx, &t).as_deref(), Some("Romans 8:28 · BSB"));
    // A filter that matches nothing offers to clear it.
    let tab = tab_of(cx, &t, &TabKind::Tool(Tool::Favorites)).unwrap();
    cx.update(|cx| t.shell.update(cx, |s, _| s.set_tab_filter(tab, "zzz")));
    frames(cx, &t, 2);
    assert_shows(cx, &t, "No Favorites match the filter.");
    click(cx, &t, favorites::CLEAR_FILTER);
    assert_eq!(
        cx.update(|cx| t.shell.read(cx).tab_filter(tab).to_string()),
        ""
    );
    assert_shows(cx, &t, "Romans 8:28 · BSB");
    close(cx, t);
}

/// With nothing starred and nothing visited, each Tool says how to fill it, with Open the
/// Library (#223).
#[gpui_kit::test]
fn empty_favorites_and_history_offer_the_library(cx: &mut TestAppContext) {
    let root = scratch("favorites-empty");
    write_bsb(&root);
    let t = launch(cx, &root, &[]);
    close_every_tab(cx, &t);
    run_ok(cx, &t, "history.clear", json!({}));
    run_ok(cx, &t, "tool.favorites", json!({}));
    assert!(
        labels(cx, &t)
            .iter()
            .any(|l| l.starts_with("No Favorites yet. Click the star in a Tab's header")),
        "{:?}",
        labels(cx, &t)
    );
    assert_shows(cx, &t, favorites::OPEN_LIBRARY);
    let favorites_tab = tab_of(cx, &t, &TabKind::Tool(Tool::Favorites)).unwrap();
    run_ok(cx, &t, "tab.close", json!({ "tab": favorites_tab.0 }));
    run_ok(cx, &t, "history.clear", json!({}));
    run_ok(cx, &t, "tool.history", json!({}));
    assert_shows(
        cx,
        &t,
        "History is empty. The places you go in any Tab are listed here, newest first.",
    );
    click(cx, &t, favorites::OPEN_LIBRARY);
    assert!(tab_of(cx, &t, &TabKind::Library).is_some());
    close(cx, t);
}

/// #397 review N4: Esc from a New folder field, or from its Add button, closes the menu and
/// gives the keyboard back to what opened it: the ⋯ button for the Tab menu's Add to
/// Favorites folder, the Favorite's row for its Move to folder.
#[gpui_kit::test]
fn esc_from_a_new_folder_field_or_its_add_button_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let root = scratch("favorites-new-folder-esc");
    write_bsb(&root);
    let t = launch(cx, &root, &[]);
    close_every_tab(cx, &t);
    let bsb = open_bsb(cx, &t);
    go(cx, &t, bsb, "Rom 8:28");
    let more = format!("More for {}", title(cx, &t, bsb));
    // No folder yet: the menu opens with the keyboard in the field.
    for add in [false, true] {
        click(cx, &t, &more);
        click(cx, &t, favorites::ADD_TO_FOLDER);
        assert_eq!(focused(cx, &t).as_deref(), Some(NEW_FOLDER));
        if add {
            type_text(cx, &t, "Sermon");
            press(cx, &t, "tab");
            assert_eq!(focused(cx, &t).as_deref(), Some("Add"));
        }
        press(cx, &t, "escape");
        assert!(!shows(cx, &t, NEW_FOLDER), "the menu closed");
        assert_eq!(
            focused(cx, &t).as_deref(),
            Some(more.as_str()),
            "add: {add}"
        );
    }

    run_ok(cx, &t, "favorite.add", json!({ "tab": bsb.0 }));
    run_ok(cx, &t, "tool.favorites", json!({}));
    for add in [false, true] {
        right_click(cx, &t, "Romans 8:28 · BSB");
        click(cx, &t, MOVE_TO_FOLDER);
        assert_eq!(focused(cx, &t).as_deref(), Some(NEW_FOLDER));
        if add {
            type_text(cx, &t, "Sermon");
            press(cx, &t, "tab");
            assert_eq!(focused(cx, &t).as_deref(), Some("Add"));
        }
        press(cx, &t, "escape");
        assert!(!shows(cx, &t, NEW_FOLDER), "the menu closed");
        assert_eq!(
            focused(cx, &t).as_deref(),
            Some("Romans 8:28 · BSB"),
            "add: {add}"
        );
    }
    assert_eq!(favorites_list(cx, &t), ["/Romans 8:28 · BSB"]);
    close(cx, t);
}

/// Port of a11y_audit_tests `keyboard_only_favorites`: Ctrl+D (Cmd+D) adds the focused Bible's
/// place; the Command box opens Favorites; Tab reaches its row and Enter opens it; the
/// Command box goes back to Favorites and Ctrl+W (Cmd+W) closes it.
#[gpui_kit::test]
fn keyboard_only_favorites(cx: &mut TestAppContext) {
    let root = scratch("kb-favorites");
    write_bsb(&root);
    let t = launch(cx, &root, &["bsb"]);
    let bsb = open_bsb(cx, &t);
    go(cx, &t, bsb, "Gen 1:1");
    press(cx, &t, "secondary-d");
    assert_eq!(favorites_list(cx, &t), ["/Genesis 1:1 · BSB"]);
    go(cx, &t, bsb, "Jn 3:16");
    command(cx, &t, "favorites");
    assert_eq!(focused_kind(cx, &t), Some(TabKind::Tool(Tool::Favorites)));
    tab_to(cx, &t, "Genesis 1:1 · BSB");
    press(cx, &t, "enter");
    settle(cx, &t);
    assert_eq!(focused_kind(cx, &t), Some(TabKind::Resource("bsb".into())));
    assert_eq!(location(cx, &t, bsb), Some(v(Book::Genesis, 1, 1)));
    command(cx, &t, "favorites");
    assert_eq!(focused_kind(cx, &t), Some(TabKind::Tool(Tool::Favorites)));
    press(cx, &t, "secondary-w");
    assert!(tab_of(cx, &t, &TabKind::Tool(Tool::Favorites)).is_none());
    close(cx, t);
}

/// Port of a11y_audit_tests `keyboard_only_toolbar_pane_and_history`: the Command box moves
/// the Bible twice; Alt+T opens the Tools pane, Down to History and Enter open it; Tab reaches
/// the earlier Visit and Enter goes back there; Ctrl+W (Cmd+W) closes History.
#[gpui_kit::test]
fn keyboard_only_toolbar_pane_and_history(cx: &mut TestAppContext) {
    let root = scratch("kb-toolbar-history");
    write_bsb(&root);
    let t = launch(cx, &root, &["bsb"]);
    let bsb = open_bsb(cx, &t);
    command(cx, &t, "gen 1:2");
    command(cx, &t, "gen 1:3");
    assert_eq!(location(cx, &t, bsb), Some(v(Book::Genesis, 1, 3)));
    press(cx, &t, "alt-t");
    assert_eq!(
        cx.update(|cx| t.shell.read(cx).toolbar().open),
        Some(obs_engine::Launcher::Tools)
    );
    // The GPUI Tools pane is a menu of its items (no filter field, docs "The chrome" Not
    // yet): Down to History, where egui types `history` into the pane's filter.
    for _ in 0..30 {
        if focused(cx, &t).as_deref() == Some("History") {
            break;
        }
        press(cx, &t, "down");
    }
    assert_eq!(focused(cx, &t).as_deref(), Some("History"));
    press(cx, &t, "enter");
    settle(cx, &t);
    assert_eq!(cx.update(|cx| t.shell.read(cx).toolbar().open), None);
    assert_eq!(focused_kind(cx, &t), Some(TabKind::Tool(Tool::History)));
    tab_to(cx, &t, "Genesis 1:2 · BSB");
    press(cx, &t, "enter");
    settle(cx, &t);
    assert_eq!(
        location(cx, &t, bsb),
        Some(v(Book::Genesis, 1, 2)),
        "the Visit went nowhere"
    );
    command(cx, &t, "history");
    assert_eq!(focused_kind(cx, &t), Some(TabKind::Tool(Tool::History)));
    press(cx, &t, "secondary-w");
    assert!(tab_of(cx, &t, &TabKind::Tool(Tool::History)).is_none());
    close(cx, t);
}

/// A Bible Tab's ⋯ menu in egui's `tab_menu` order (#397 on #381, #388, #396): Find…, Add to
/// Favorites folder, Float in new window, Close Tab, Reopen closed Tab, then the Text size
/// row's controls; Down from the first item reaches the commands in that order.
#[gpui_kit::test]
fn the_tab_menu_has_add_to_favorites_folder_in_egui_order(cx: &mut TestAppContext) {
    let root = scratch("favorites-tab-menu-order");
    write_bsb(&root);
    let t = launch(cx, &root, &["bsb"]);
    let bsb = open_bsb(cx, &t);
    go(cx, &t, bsb, "Gen 1:1");
    let title = title(cx, &t, bsb);
    click(cx, &t, &format!("More for {title}"));
    let order = [
        "Find…",
        favorites::ADD_TO_FOLDER,
        obs_ui_gpui::workspace::FLOAT_IN_NEW_WINDOW,
        "Close Tab",
        "Reopen closed Tab",
    ];
    let tops: Vec<f32> = order
        .iter()
        .map(|l| f32::from(lowest(cx, &t, l).bounds().top()))
        .collect();
    assert!(
        tops.windows(2).all(|w| w[0] < w[1]),
        "top to bottom {order:?}: {tops:?}"
    );
    assert_eq!(focused(cx, &t).as_deref(), Some(order[0]));
    for label in &order[1..] {
        press(cx, &t, "down");
        assert_eq!(focused(cx, &t).as_deref(), Some(*label));
    }
    press(cx, &t, "escape");
    close(cx, t);
}

/// A Passage Guide's ⋯ menu (#391 on #390, #397) in egui's `tab_menu` order: the Guide's
/// section items and Reset arrangement (`guide_menu`), Add to Favorites folder (its Passage
/// is a Current location, so the header has its ☆ too, as egui's), Float in new window, Close
/// Tab, Reopen closed Tab; Down from the first item reaches them in that order.
#[gpui_kit::test]
fn a_passage_guides_tab_menu_has_its_sections_then_add_to_favorites_folder(
    cx: &mut TestAppContext,
) {
    let root = scratch("favorites-guide-tab-menu-order");
    write_bsb(&root);
    let t = launch(cx, &root, &["bsb"]);
    let bsb = open_bsb(cx, &t);
    go(cx, &t, bsb, "Jn 3:16");
    let out = run_ok(cx, &t, "guide.passage_guide", json!({ "split": true }));
    let guide = TabId(out["tab"].as_u64().unwrap());
    settle(cx, &t);
    let title = title(cx, &t, guide);
    let sections: Vec<String> = cx.update(|cx| {
        obs_ui_gpui::guide::guide_menu_items(
            t.shell.read(cx).session(),
            obs_engine::Guide::PassageGuide,
        )
        .into_iter()
        .map(|(label, ..)| label)
        .collect()
    });
    assert!(sections.len() > 1, "the Guide's items: {sections:?}");
    assert_eq!(
        sections.last().map(String::as_str),
        Some(obs_ui_gpui::guide::RESET_ARRANGEMENT)
    );
    assert!(
        !all(cx, &t, &favorites::star_label(None, &title)).is_empty(),
        "the Guide's header has its ☆: {:?}",
        labels(cx, &t)
    );
    click(cx, &t, &format!("More for {title}"));
    let order: Vec<&str> = sections
        .iter()
        .map(String::as_str)
        .chain([
            favorites::ADD_TO_FOLDER,
            obs_ui_gpui::workspace::FLOAT_IN_NEW_WINDOW,
            "Close Tab",
            "Reopen closed Tab",
        ])
        .collect();
    let tops: Vec<f32> = [
        obs_ui_gpui::guide::RESET_ARRANGEMENT,
        favorites::ADD_TO_FOLDER,
        obs_ui_gpui::workspace::FLOAT_IN_NEW_WINDOW,
        "Close Tab",
        "Reopen closed Tab",
    ]
    .iter()
    .map(|l| f32::from(lowest(cx, &t, l).bounds().top()))
    .collect();
    assert!(
        tops.windows(2).all(|w| w[0] < w[1]),
        "top to bottom from Reset arrangement: {tops:?}"
    );
    assert_eq!(focused(cx, &t).as_deref(), Some(order[0]));
    for label in &order[1..] {
        press(cx, &t, "down");
        assert_eq!(focused(cx, &t).as_deref(), Some(*label));
    }
    press(cx, &t, "escape");
    close(cx, t);
}
