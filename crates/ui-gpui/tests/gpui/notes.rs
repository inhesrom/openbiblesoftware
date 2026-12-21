//! The Notes Tool on GPUI (#64, #186, #395): its Notebook column, its cards, editing a card
//! in place with the Note editor, and its saving. Each test names the egui test it ports
//! (`crates/ui-egui/src/notes_tests.rs`), on the egui tests' TB (Genesis 30–33) in a real
//! `.obr` with a real User database.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::time::Duration;

use gpui_kit::{AppContext as _, Entity, Modifiers, MouseButton, TestAppContext, point, px};
use obs_engine::{Card, TabId, TabKind, Tool};
use obs_scripture::{Book, Verse};
use obs_ui_gpui::notes::{AUTOSAVE_SECS, NotesView};
use serde_json::json;
use support::Driver as _;
use support::marks as m;
use support::pane::{self, Open};

/// TB, the egui tests' numbered Bible, at Genesis 30:1 in its reading pane, the window active
/// (as the desktop's window with the keyboard: GPUI tells focus changes only in one).
fn open_tb(cx: &mut TestAppContext, name: &str) -> Open {
    let o = open_tb_inactive(cx, name);
    cx.update_window(o.handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    o
}

fn open_tb_inactive(cx: &mut TestAppContext, name: &str) -> Open {
    pane::open(
        cx,
        name,
        &[support::numbered_bible(
            "test-bible",
            "Test Bible",
            "TB",
            false,
        )],
        "test-bible",
        "Gen 30:1",
    )
}

fn run(
    cx: &mut TestAppContext,
    o: &Open,
    id: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    let out = o.shell.update(cx, |s, cx| {
        let out = s.run(id, &params);
        cx.notify();
        out
    });
    cx.run_until_parked();
    pane::frames(cx, o.handle, 2);
    out.unwrap_or_else(|| panic!("{id} {params}"))
}

fn view(cx: &mut TestAppContext, o: &Open) -> Entity<NotesView> {
    o.shell
        .read_with(cx, |s, _| s.notes_view())
        .expect("the Notes Tool is open")
}

/// Frames until the Notes Tool's text is laid out.
fn settle_notes(cx: &mut TestAppContext, o: &Open) {
    let mut idle = 0;
    for _ in 0..400 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        let busy = o.shell.read_with(cx, |s, cx| {
            s.notes_view().is_some_and(|v| v.read(cx).has_pending())
        });
        idle = if busy { 0 } else { idle + 1 };
        if idle >= 3 {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the Notes Tool never settled");
}

fn open_notes(cx: &mut TestAppContext, o: &Open) -> TabId {
    let out = run(cx, o, "tool.notes", json!({}));
    settle_notes(cx, o);
    TabId(out["tab"].as_u64().unwrap())
}

fn note(cx: &mut TestAppContext, o: &Open, passage: &str, body: &str) -> String {
    run(
        cx,
        o,
        "annotation.note",
        json!({ "passage": passage, "body": body }),
    )["id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn card(cx: &mut TestAppContext, o: &Open, id: &str) -> Card {
    let v = view(cx, o);
    v.read_with(cx, |v, _| {
        v.cards()
            .iter()
            .find(|c| c.annotation.id == id)
            .cloned()
            .unwrap_or_else(|| panic!("no card {id}"))
    })
}

/// The accessible name of a Note card's text (a click on it edits it).
fn body_label(cx: &mut TestAppContext, o: &Open, id: &str) -> String {
    format!("Edit the Note on {}", card(cx, o, id).reference)
}

/// The card being edited: its text and why it last failed to save.
fn card_editor(cx: &mut TestAppContext, o: &Open) -> Option<(String, Option<String>)> {
    o.shell.read_with(cx, |s, _| {
        s.card_edit().map(|e| (e.text.clone(), e.error.clone()))
    })
}

fn editing_id(cx: &mut TestAppContext, o: &Open) -> Option<String> {
    o.shell
        .read_with(cx, |s, _| s.card_edit().map(|e| e.id.clone()))
}

fn saved(cx: &mut TestAppContext, o: &Open, id: &str) -> String {
    o.shell.read_with(cx, |s, _| {
        s.session().annotation(id).unwrap().body().to_string()
    })
}

/// Whether the field of the card's editor has the keyboard.
fn field_has_keyboard(cx: &mut TestAppContext, o: &Open) -> bool {
    pane::focused_label(cx, o).as_deref() == Some(obs_ui_gpui::note_editor::FIELD_NAME)
}

/// Click a Note card's text and replace it by typing.
fn retype(cx: &mut TestAppContext, o: &Open, id: &str, text: &str) {
    // Its text, or its editor while it is edited (the egui test clicks the body either way).
    let label = if editing_id(cx, o).as_deref() == Some(id) {
        obs_ui_gpui::note_editor::FIELD_NAME.to_string()
    } else {
        body_label(cx, o, id)
    };
    pane::click_label(cx, o, &label);
    settle_notes(cx, o);
    assert_eq!(
        editing_id(cx, o).as_deref(),
        Some(id),
        "clicking the text edits the card in place"
    );
    assert!(field_has_keyboard(cx, o), "the card's editor has the keys");
    pane::press(cx, o, "secondary-a");
    pane::type_text(cx, o, text);
}

/// A click in TB's pane, away from the Notes Tool.
fn click_away(cx: &mut TestAppContext, o: &Open) {
    let b = o.pane.read_with(cx, |p, _| p.bounds());
    let at = point(b.origin.x + px(30.0), b.origin.y + b.size.height - px(30.0));
    pane::click(cx, o, at);
}

/// The time an autosave waits, passed on the executor's clock.
fn autosave_passes(cx: &mut TestAppContext, o: &Open) {
    cx.executor()
        .advance_clock(Duration::from_secs_f64(AUTOSAVE_SECS + 0.2));
    cx.run_until_parked();
    pane::frames(cx, o.handle, 3);
}

/// The Note markers painted in TB's pane.
fn markers() -> Vec<m::Rect> {
    m::layer(0)
        .notes
        .iter()
        .map(|n| m::rect(&n.bounds))
        .collect()
}

/// A Note on the second Verse in view, made by the command the Note editor runs.
fn note_in_view(cx: &mut TestAppContext, o: &Open, body: &str) -> String {
    let params = o.pane.read_with(cx, |p, _| {
        let doc = &p.view().doc;
        let (unit, byte) = doc
            .verse_position(Verse::new(Book::Genesis, 30, 2))
            .unwrap();
        let range = doc.verse_range_at(unit, byte).unwrap();
        let text = &doc.units[unit].text[range.clone()];
        let (i, w) = text
            .split(|c: char| !c.is_alphabetic())
            .scan(0, |at, w| {
                let start = *at;
                *at += w.len() + 1;
                Some((start, w))
            })
            .find(|(_, w)| w.len() >= 5)
            .unwrap();
        let start = range.start + i;
        json!({
            "resource": doc.manifest.resource_id,
            "start_unit": doc.units[unit].id.as_str(),
            "start": start,
            "end": start + w.len(),
            "revision": doc.manifest.content_hash,
        })
    });
    let mut params = params;
    params["body"] = json!(body);
    let id = run(cx, o, "annotation.note", params)["id"]
        .as_str()
        .unwrap()
        .to_string();
    pane::settle(cx, o);
    id
}

fn hover_marker(cx: &mut TestAppContext, o: &Open, marker: m::Rect, dx: f32) {
    let (x, y) = m::center(marker);
    pane::dispatch_move(cx, o, point(px(x + dx), px(y)));
}

#[gpui_kit::test]
fn editing_a_card_updates_the_in_text_marker_preview(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-edit");
    let id = note_in_view(cx, &o, "First thoughts on Laban");
    let mk = markers();
    assert_eq!(mk.len(), 1, "{mk:?}");
    hover_marker(cx, &o, mk[0], 0.0);
    assert!(
        pane::drawn_labels(cx, &o)
            .iter()
            .any(|l| l == "First thoughts on Laban"),
        "{:?}",
        pane::drawn_labels(cx, &o)
    );
    // The Notes Tool opens beside TB; the Note's card is there.
    open_notes(cx, &o);
    pane::settle(cx, &o);
    assert_eq!(markers().len(), 1, "TB stays in view");
    retype(cx, &o, &id, "Mizpah: the Lord watch between me and thee");
    // Click away: the card saves.
    click_away(cx, &o);
    assert!(card_editor(cx, &o).is_none());
    assert_eq!(
        saved(cx, &o, &id),
        "Mizpah: the Lord watch between me and thee"
    );
    // The marker's preview in the text shows the new words.
    pane::settle(cx, &o);
    let mk = markers();
    assert_eq!(mk.len(), 1);
    hover_marker(cx, &o, mk[0], 0.0);
    let labels = pane::drawn_labels(cx, &o);
    assert!(
        labels
            .iter()
            .any(|l| l == "Mizpah: the Lord watch between me and thee"),
        "{labels:?}"
    );
    assert!(!labels.iter().any(|l| l == "First thoughts on Laban"));
    // One undo step brings the old text back, in the preview too.
    pane::press(cx, &o, "secondary-z");
    pane::settle(cx, &o);
    hover_marker(cx, &o, markers()[0], 0.5);
    assert!(
        pane::drawn_labels(cx, &o)
            .iter()
            .any(|l| l == "First thoughts on Laban"),
        "{:?}",
        pane::drawn_labels(cx, &o)
    );
    pane::close(cx, o);
}

#[gpui_kit::test]
fn a_marker_click_opens_the_note_in_notes_and_show_in_text_hides_markers(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-marker");
    let id = note_in_view(cx, &o, "Opened from the text");
    let (x, y) = m::center(markers()[0]);
    pane::dispatch_click(cx, &o, point(px(x), px(y)));
    settle_notes(cx, &o);
    let notes = o.shell.read_with(cx, |s, _| {
        s.session()
            .workspace
            .tabs()
            .find(|t| t.kind == TabKind::Tool(Tool::Notes))
            .map(|t| t.id)
    });
    assert_eq!(
        o.shell
            .read_with(cx, |s, _| s.session().workspace.focused()),
        notes
    );
    assert_eq!(
        editing_id(cx, &o).as_deref(),
        Some(id.as_str()),
        "the clicked Note is ready to edit"
    );
    assert!(field_has_keyboard(cx, &o), "its editor has the keyboard");
    // Esc ends editing (and saves nothing: nothing changed).
    pane::press(cx, &o, "escape");
    assert!(card_editor(cx, &o).is_none());
    // The eye hides the Notebook's Annotations in the text (it shows crossed out), and shows
    // them again.
    pane::click_label(cx, &o, obs_ui_gpui::notes::eye_label(true));
    pane::settle(cx, &o);
    assert!(markers().is_empty(), "hidden");
    let default = o
        .shell
        .read_with(cx, |s, _| s.session().default_notebook().unwrap().id);
    assert!(
        o.shell
            .read_with(cx, |s, _| s.session().hidden_in_text().contains(&default))
    );
    pane::click_label(cx, &o, obs_ui_gpui::notes::eye_label(false));
    pane::settle(cx, &o);
    assert_eq!(markers().len(), 1);
    pane::close(cx, o);
}

/// Every visible text and accessible name of the last frame.
fn texts(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    pane::frames(cx, o.handle, 1);
    support::windows::all_shown(cx, o.handle)
}

fn shows(cx: &mut TestAppContext, o: &Open, text: &str) -> bool {
    texts(cx, o).iter().any(|t| t == text)
}

/// The centre of the element labelled `label`; the one furthest left when there are several
/// (the Notebook column, rather than a card).
fn leftmost(cx: &mut TestAppContext, o: &Open, label: &str) -> gpui_kit::Point<gpui_kit::Pixels> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .filter(|e| e.label() == Some(label) && e.visible())
            .min_by(|a, b| {
                f32::from(a.bounds().origin.x).total_cmp(&f32::from(b.bounds().origin.x))
            })
            .map(|e| e.bounds().center())
            .unwrap_or_else(|| panic!("{label:?} not on screen"))
    })
    .unwrap()
}

/// The centre of the lowest visible element labelled `label`.
fn lowest(cx: &mut TestAppContext, o: &Open, label: &str) -> gpui_kit::Point<gpui_kit::Pixels> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .filter(|e| e.label() == Some(label) && e.visible())
            .max_by(|a, b| {
                f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y))
            })
            .map(|e| e.bounds().center())
            .unwrap_or_else(|| panic!("{label:?} not on screen"))
    })
    .unwrap()
}

fn right_click_label(cx: &mut TestAppContext, o: &Open, label: &str) {
    let at = leftmost(cx, o, label);
    pane::click_with(cx, o, at, MouseButton::Right, 1, Modifiers::default());
}

fn notebooks(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    o.shell.read_with(cx, |s, _| {
        (s.session().notebooks().unwrap().into_iter())
            .map(|n| n.name)
            .collect()
    })
}

#[gpui_kit::test]
fn deleting_a_notebook_offers_move_to_default_preselected_or_delete_and_is_undoable(
    cx: &mut TestAppContext,
) {
    let o = open_tb(cx, "notes-delete");
    let study = run(cx, &o, "notebook.create", json!({ "name": "Study" }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut notes = Vec::new();
    for (passage, body) in [("Gen 31:3", "Return"), ("Gen 32:1", "Mahanaim")] {
        let out = run(
            cx,
            &o,
            "annotation.note",
            json!({ "passage": passage, "body": body, "notebook": study }),
        );
        notes.push(out["id"].as_str().unwrap().to_string());
    }
    open_notes(cx, &o);
    let default = o
        .shell
        .read_with(cx, |s, _| s.session().default_notebook().unwrap());
    let in_notebook = |cx: &mut TestAppContext, nb: &str| {
        o.shell.read_with(cx, |s, _| {
            notes
                .iter()
                .all(|id| s.session().annotation(id).unwrap().notebook_id == nb)
        })
    };
    let deleting =
        |cx: &mut TestAppContext| view(cx, &o).read_with(cx, |v, _| v.deleting().cloned());

    // Right-click the Notebook: Delete… asks what happens to its 2 Annotations.
    right_click_label(cx, &o, "Study");
    pane::click_label(cx, &o, "Delete…");
    let dialog = deleting(cx).expect("a choice");
    assert!(!dialog.delete, "moving them is pre-selected");
    assert!(
        shows(
            cx,
            &o,
            "Delete the Notebook “Study”? It holds 2 Annotations."
        ),
        "{:?}",
        texts(cx, &o)
    );
    assert!(shows(cx, &o, "Move them to “My Notebook”"));
    assert!(shows(cx, &o, "Delete them"));
    pane::click_label(cx, &o, "Delete");
    assert!(deleting(cx).is_none());
    assert_eq!(notebooks(cx, &o).len(), 1);
    assert!(in_notebook(cx, &default.id), "moved to the default");
    settle_notes(cx, &o);
    assert!(!shows(cx, &o, "Study"), "{:?}", texts(cx, &o));

    // Ctrl+Z: the Notebook and its Annotations are back.
    assert!(!field_has_keyboard(cx, &o));
    pane::press(cx, &o, "secondary-z");
    settle_notes(cx, &o);
    assert_eq!(notebooks(cx, &o).len(), 2);
    assert!(in_notebook(cx, &study));
    assert!(shows(cx, &o, "Study"));

    // Choosing Delete them deletes the Annotations; undo brings them back too.
    right_click_label(cx, &o, "Study");
    pane::click_label(cx, &o, "Delete…");
    pane::click_label(cx, &o, "Delete them");
    assert!(deleting(cx).unwrap().delete);
    pane::click_label(cx, &o, "Delete");
    assert!(
        o.shell
            .read_with(cx, |s, _| s.session().annotations(None).unwrap().is_empty())
    );
    pane::press(cx, &o, "secondary-z");
    assert!(in_notebook(cx, &study));
    // Cancel leaves everything alone; the default Notebook cannot be deleted at all.
    settle_notes(cx, &o);
    right_click_label(cx, &o, "Study");
    pane::click_label(cx, &o, "Delete…");
    pane::click_label(cx, &o, "Cancel");
    assert_eq!(notebooks(cx, &o).len(), 2);
    right_click_label(cx, &o, "My Notebook");
    pane::click_label(cx, &o, "Delete…");
    assert!(deleting(cx).is_none());
    pane::close(cx, o);
}

/// #262 (PERSONAL-2): the Delete Notebook dialog and its toast name Undo where the menu bar
/// has it (never an Edit menu that is not there), with its key as this computer writes it
/// (egui's test sets macOS and checks ⌘Z; GPUI writes keys for the computer it runs on, so the
/// ⌘Z is checked when the test runs on macOS).
#[gpui_kit::test]
fn the_delete_notebook_undo_hint_names_a_real_menu_path_and_the_macos_key(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-undo-hint");
    run(cx, &o, "notebook.create", json!({ "name": "Study" }));
    open_notes(cx, &o);
    right_click_label(cx, &o, "Study");
    pane::click_label(cx, &o, "Delete…");
    let key = obs_ui_gpui::workspace::key_label("Ctrl+Z");
    if cfg!(target_os = "macos") {
        assert_eq!(key, "⌘Z");
    }
    let path = o
        .shell
        .read_with(cx, |s, _| s.session().menu_path("edit.undo"));
    let want = match &path {
        Some(path) => format!("{path} brings it all back ({key})."),
        None => format!("Undo ({key}) brings it all back."),
    };
    assert!(shows(cx, &o, &want), "{want:?} not in {:?}", texts(cx, &o));
    for t in texts(cx, &o) {
        if cfg!(target_os = "macos") {
            assert!(!t.contains("Ctrl+Z"), "{t:?}");
        }
        if let Some((menu, _)) = t.split_once(" → Undo") {
            assert!(
                obs_engine::MENUS.iter().any(|m| m.title == menu),
                "{t:?} names no menu"
            );
        }
    }
    pane::click_label(cx, &o, "Delete");
    let toast = o.shell.read_with(cx, |s, _| s.toast().map(str::to_string));
    let want = match &path {
        Some(path) => format!("Deleted the Notebook “Study”. {path} brings it back ({key})."),
        None => format!("Deleted the Notebook “Study”. Undo ({key}) brings it back."),
    };
    assert_eq!(toast.as_deref(), Some(want.as_str()));
    pane::close(cx, o);
}

/// Make `n` Notes on Passages in Genesis (six a chapter), oldest first. Returns their ids.
fn many_notes(cx: &mut TestAppContext, o: &Open, n: usize) -> Vec<String> {
    o.shell.update(cx, |s, _| {
        (0..n)
            .map(|i| {
                let passage = format!("Gen {}:{}", i / 6 + 1, i % 6 + 1);
                let body = format!("Note number {i}");
                let out = s.run(
                    "annotation.note",
                    &json!({ "passage": passage, "body": body }),
                );
                out.unwrap()["id"].as_str().unwrap().to_string()
            })
            .collect()
    })
}

#[gpui_kit::test]
fn the_card_list_lays_out_only_the_cards_in_view(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-virtual");
    many_notes(cx, &o, 300);
    open_notes(cx, &o);
    let (cards, drawn) = view(cx, &o).read_with(cx, |v, _| (v.cards().len(), v.drawn().len()));
    assert_eq!(cards, 300);
    assert!(
        (1..20).contains(&drawn),
        "{drawn} of 300 cards were laid out"
    );
    assert!(shows(cx, &o, "300 Annotations"), "{:?}", texts(cx, &o));
    pane::close(cx, o);
}

/// In Last modified order the card being edited would jump to the top on each save; it stays
/// where it is, drawn and with the keys, until editing ends.
#[gpui_kit::test]
fn a_card_being_edited_keeps_its_place_and_the_keys_when_it_saves(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-pinned");
    let ids = many_notes(cx, &o, 40);
    run(cx, &o, "notes.order", json!({ "value": "modified" }));
    open_notes(cx, &o);
    // The oldest Note is the last card; opening it scrolls down to it and edits it.
    let oldest = ids[0].clone();
    run(cx, &o, "notes.open", json!({ "id": oldest }));
    settle_notes(cx, &o);
    let index = |cx: &mut TestAppContext| {
        view(cx, &o).read_with(cx, |v, _| {
            v.cards().iter().position(|c| c.annotation.id == oldest)
        })
    };
    assert_eq!(index(cx), Some(39));
    assert_eq!(editing_id(cx, &o).as_deref(), Some(oldest.as_str()));
    assert!(
        field_has_keyboard(cx, &o),
        "the editor has the keys: {:?}",
        pane::focused_label(cx, &o)
    );
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, ", revised");
    // The clock the User database dates changes by (fixed for the tests) moves on a minute.
    obs_store::clock::fix(Some(support::NOW_MS + 60_000));
    // A moment later it saves itself, which makes it the most recently changed Note.
    autosave_passes(cx, &o);
    assert_eq!(saved(cx, &o, &oldest), "Note number 0, revised");
    assert_eq!(
        index(cx),
        Some(39),
        "the list did not re-sort under the editor"
    );
    assert!(field_has_keyboard(cx, &o), "the editor kept the keys");
    // Typing goes on into the same Note.
    pane::type_text(cx, &o, " again");
    assert_eq!(
        card_editor(cx, &o).map(|(t, _)| t).as_deref(),
        Some("Note number 0, revised again")
    );
    // Editing ends: it saves and the list re-sorts, newest first.
    pane::press(cx, &o, "escape");
    settle_notes(cx, &o);
    assert!(card_editor(cx, &o).is_none());
    assert_eq!(index(cx), Some(0));
    assert_eq!(saved(cx, &o, &oldest), "Note number 0, revised again");
    pane::close(cx, o);
}

/// Words typed a moment before another Tab covers the Notes Tab are saved at once, so Notes
/// search finds them.
#[gpui_kit::test]
fn a_card_saves_as_soon_as_another_tab_covers_the_notes_tab(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-covered");
    let id = note(cx, &o, "Gen 31:49", "The heap");
    let notes = open_notes(cx, &o);
    retype(cx, &o, &id, "Galeed, the heap of witness");
    assert!(field_has_keyboard(cx, &o));
    // No time passes: Search opens over the Notes Tab, in the same Panel.
    let search = TabId(
        run(cx, &o, "tool.search", json!({}))["tab"]
            .as_u64()
            .unwrap(),
    );
    let panel = |cx: &mut TestAppContext, t: TabId| {
        o.shell
            .read_with(cx, |s, _| s.session().workspace.panel_of(t))
    };
    assert_eq!(
        panel(cx, search),
        panel(cx, notes),
        "Search covers the Notes Tab"
    );
    assert!(
        !shows(cx, &o, "Last modified"),
        "the Notes Tab is not drawn"
    );
    assert!(card_editor(cx, &o).is_none(), "the editing pass ended");
    assert_eq!(saved(cx, &o, &id), "Galeed, the heap of witness");
    run(
        cx,
        &o,
        "search.mode",
        json!({ "tab": search.0, "value": "notes" }),
    );
    run(
        cx,
        &o,
        "search.run",
        json!({ "tab": search.0, "text": "galeed" }),
    );
    let hits = o.shell.read_with(cx, |s, _| {
        s.session()
            .search_tab(search)
            .unwrap()
            .notes
            .as_ref()
            .unwrap()
            .hits
            .len()
    });
    assert_eq!(hits, 1);
    pane::close(cx, o);
}

/// With no Bible open, following a Passage card opens the ★ Bible in a new Tab at the Verse.
#[gpui_kit::test]
fn following_a_card_with_no_bible_open_opens_one_at_the_verse(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-follow-new");
    // TB is the ★ Bible, as in the egui tests' library.
    run(
        cx,
        &o,
        "library.move",
        json!({ "id": "test-bible", "to": 0 }),
    );
    note(cx, &o, "Gen 32:24", "Jacob wrestles");
    open_notes(cx, &o);
    run(cx, &o, "tab.close", json!({ "tab": o.tab.0 }));
    let bibles = |cx: &mut TestAppContext| -> Vec<TabId> {
        o.shell.read_with(cx, |s, _| {
            s.session()
                .workspace
                .tabs()
                .filter(|t| matches!(&t.kind, TabKind::Resource(_)))
                .map(|t| t.id)
                .collect()
        })
    };
    assert!(bibles(cx).is_empty());
    pane::click_label(cx, &o, "Genesis 32:24");
    settle_notes(cx, &o);
    let opened = bibles(cx);
    assert_eq!(opened.len(), 1, "a Bible Tab opened");
    let tab = opened[0];
    let (focused, title, at) = o.shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        let t = ws.tab(tab).unwrap();
        (ws.focused(), t.title.clone(), t.history.current())
    });
    assert_eq!(focused, Some(tab));
    assert_eq!(title, "TB", "the ★ Bible");
    assert_eq!(at, Some(Verse::new(Book::Genesis, 32, 24)));
    let pane = o.shell.read_with(cx, |s, _| s.pane(tab).cloned()).unwrap();
    for _ in 0..100 {
        pane::frames(cx, o.handle, 1);
        cx.run_until_parked();
        if !pane.read_with(cx, |p, _| p.view().has_pending()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let shown = pane.update(cx, |p, _| p.view_mut().current_location());
    assert_eq!(
        shown,
        Some(Verse::new(Book::Genesis, 32, 24)),
        "the new Tab shows the Verse"
    );
    pane::close(cx, o);
}

/// A Note deleted while its card is edited (an undo removed it) is let go: there is nothing
/// left to save into.
#[gpui_kit::test]
fn a_card_whose_note_is_gone_stops_editing(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-gone");
    let id = note(cx, &o, "Gen 31:49", "The heap");
    open_notes(cx, &o);
    retype(cx, &o, &id, "Galeed");
    o.shell.update(cx, |s, _| {
        s.run("edit.undo", &json!({}));
    });
    assert!(
        o.shell
            .read_with(cx, |s, _| s.session().annotation(&id).is_err())
    );
    autosave_passes(cx, &o);
    assert!(card_editor(cx, &o).is_none());
    pane::close(cx, o);
}

/// A Notebook is renamed in its row: double-click (or Rename… on right-click), type, Enter.
/// Esc leaves the name alone; undo puts the old name back.
#[gpui_kit::test]
fn a_notebook_is_renamed_in_place(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-rename");
    run(cx, &o, "notebook.create", json!({ "name": "Study" }));
    open_notes(cx, &o);
    let at = leftmost(cx, &o, "Study");
    pane::multi_click(cx, &o, at, 2);
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some(obs_ui_gpui::notes::NOTEBOOK_NAME),
        "the name is a field with the keys"
    );
    pane::press(cx, &o, "secondary-a");
    pane::type_text(cx, &o, "Genesis study");
    pane::press(cx, &o, "enter");
    settle_notes(cx, &o);
    assert_ne!(
        pane::focused_label(cx, &o).as_deref(),
        Some(obs_ui_gpui::notes::NOTEBOOK_NAME)
    );
    assert_eq!(notebooks(cx, &o), ["My Notebook", "Genesis study"]);
    assert!(shows(cx, &o, "Genesis study"), "{:?}", texts(cx, &o));
    assert!(!shows(cx, &o, "Study"));

    // Rename… from the row's menu; Esc cancels.
    right_click_label(cx, &o, "Genesis study");
    pane::click_label(cx, &o, "Rename…");
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some(obs_ui_gpui::notes::NOTEBOOK_NAME)
    );
    pane::press(cx, &o, "secondary-a");
    pane::type_text(cx, &o, "Ignored");
    pane::press(cx, &o, "escape");
    settle_notes(cx, &o);
    assert_eq!(notebooks(cx, &o), ["My Notebook", "Genesis study"]);
    assert!(!shows(cx, &o, "Ignored"), "{:?}", texts(cx, &o));
    assert!(shows(cx, &o, "Genesis study"));

    // One undo step brings the old name back.
    pane::press(cx, &o, "secondary-z");
    settle_notes(cx, &o);
    assert_eq!(notebooks(cx, &o), ["My Notebook", "Study"]);
    assert!(shows(cx, &o, "Study"), "{:?}", texts(cx, &o));
    pane::close(cx, o);
}

/// The “+ New notebook” button turns into a name field; Enter creates the Notebook. An empty
/// name, or clicking away, creates nothing.
#[gpui_kit::test]
fn new_notebook_creates_one_from_the_name_typed(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-new-notebook");
    open_notes(cx, &o);
    assert_eq!(notebooks(cx, &o), ["My Notebook"]);
    let new = obs_ui_gpui::notes::NEW_NOTEBOOK;
    pane::click_label(cx, &o, new);
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some(obs_ui_gpui::notes::NOTEBOOK_NAME),
        "a name field with the keys"
    );
    assert!(!shows(cx, &o, new));
    pane::type_text(cx, &o, "Prophets");
    pane::press(cx, &o, "enter");
    settle_notes(cx, &o);
    assert_eq!(notebooks(cx, &o), ["My Notebook", "Prophets"]);
    assert!(shows(cx, &o, "Prophets"), "{:?}", texts(cx, &o));
    assert!(shows(cx, &o, new), "the button is back");

    // Enter on an empty name creates nothing.
    pane::click_label(cx, &o, new);
    pane::press(cx, &o, "enter");
    settle_notes(cx, &o);
    assert_eq!(notebooks(cx, &o), ["My Notebook", "Prophets"]);
    assert!(shows(cx, &o, new));

    // Clicking away leaves the name unused.
    pane::click_label(cx, &o, new);
    pane::type_text(cx, &o, "Stray");
    click_away(cx, &o);
    settle_notes(cx, &o);
    assert_eq!(notebooks(cx, &o), ["My Notebook", "Prophets"]);
    assert!(!shows(cx, &o, "Stray"));
    pane::close(cx, o);
}

/// The User database's writes fail while `failures` is above 0 (a full disk).
fn failing_store(
    cx: &mut TestAppContext,
    o: &Open,
) -> std::sync::Arc<std::sync::atomic::AtomicU32> {
    let (store, _) = obs_store::UserStore::open(&o.lab.root.join("failing.db")).unwrap();
    let (store, failures) = obs_engine::testing::WritesFail::changes(store);
    o.shell
        .update(cx, |s, _| s.session_mut().attach_user(Box::new(store)));
    failures
}

/// The OS asks the main window to close: whether it may.
fn close_window(cx: &mut TestAppContext, o: &Open) -> bool {
    let mut v = gpui_kit::VisualTestContext::from_window(o.handle, cx);
    let closed = v.simulate_close();
    cx.run_until_parked();
    pane::frames(cx, o.handle, 2);
    closed
}

fn not_saved(cx: &mut TestAppContext, o: &Open) -> bool {
    texts(cx, o)
        .iter()
        .any(|t| t.starts_with("Not saved:") && t.contains("disk is full"))
}

/// When the database refuses a card's save (#129), the editor stays open with the typed text
/// and the error, the save is tried again a moment later, and Discard changes puts back the
/// text last saved. Closing the window then keeps it open, showing the card.
#[gpui_kit::test]
fn a_card_whose_save_fails_keeps_its_text_and_shows_the_error(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let o = open_tb(cx, "notes-write-fails");
    let failures = failing_store(cx, &o);
    let id = note(cx, &o, "Gen 31:49", "The heap");
    let notes = open_notes(cx, &o);

    // The disk fills while the user types: clicking away cannot save.
    failures.store(u32::MAX, Ordering::SeqCst);
    retype(cx, &o, &id, "Galeed, the heap of witness");
    click_away(cx, &o);
    let (text, error) = card_editor(cx, &o).expect("the editor stays open");
    assert_eq!(text, "Galeed, the heap of witness", "with the typed text");
    let error = error.expect("and the error");
    assert!(error.contains("disk is full"), "{error}");
    assert!(not_saved(cx, &o), "the card shows why: {:?}", texts(cx, &o));
    assert!(shows(cx, &o, obs_ui_gpui::notes::DISCARD_CHANGES));
    assert_eq!(saved(cx, &o, &id), "The heap");
    // Not retried every frame.
    let left = failures.load(Ordering::SeqCst);
    pane::frames(cx, o.handle, 5);
    assert_eq!(failures.load(Ordering::SeqCst), left);

    // A moment later it is tried again; the disk has room now, so it saves.
    failures.store(0, Ordering::SeqCst);
    autosave_passes(cx, &o);
    assert_eq!(saved(cx, &o, &id), "Galeed, the heap of witness");
    assert_eq!(card_editor(cx, &o).and_then(|(_, e)| e), None);
    assert!(!not_saved(cx, &o), "{:?}", texts(cx, &o));

    // Refused again: Discard changes puts back the text last saved.
    failures.store(u32::MAX, Ordering::SeqCst);
    retype(cx, &o, &id, "Words to drop");
    click_away(cx, &o);
    assert!(not_saved(cx, &o), "{:?}", texts(cx, &o));
    pane::click_label(cx, &o, obs_ui_gpui::notes::DISCARD_CHANGES);
    assert!(card_editor(cx, &o).is_none());
    assert_eq!(saved(cx, &o, &id), "Galeed, the heap of witness");
    settle_notes(cx, &o);
    assert!(!not_saved(cx, &o), "{:?}", texts(cx, &o));

    // Another Tab covers the Notes Tab before the words can be saved: they are kept.
    retype(cx, &o, &id, "Unsaved at closing");
    let search = TabId(
        run(cx, &o, "tool.search", json!({}))["tab"]
            .as_u64()
            .unwrap(),
    );
    assert_eq!(
        o.shell
            .read_with(cx, |s, _| s.session().workspace.focused()),
        Some(search)
    );
    assert_eq!(
        card_editor(cx, &o).map(|(t, _)| t).as_deref(),
        Some("Unsaved at closing")
    );
    // Closing the window keeps it open and shows the card that did not save.
    assert!(!close_window(cx, &o), "the close is cancelled");
    settle_notes(cx, &o);
    assert_eq!(
        o.shell
            .read_with(cx, |s, _| s.session().workspace.focused()),
        Some(notes)
    );
    assert!(not_saved(cx, &o), "{:?}", texts(cx, &o));
    // Once the disk has room, closing saves it and the window closes.
    failures.store(0, Ordering::SeqCst);
    assert!(close_window(cx, &o));
    assert_eq!(saved(cx, &o, &id), "Unsaved at closing");
    pane::close(cx, o);
}

/// Back up & restore's Restore from backup… answered with `backup`, its preview shown, and
/// its Restore pressed (the egui test's `preview_restore` and Restore).
fn restore_from(cx: &mut TestAppContext, o: &Open, backup: &std::path::Path) {
    let to = backup.to_path_buf();
    o.shell.update(cx, |s, _| {
        s.set_data_dialog(std::sync::Arc::new(move |_, _| Some(to.clone())));
    });
    run(cx, o, "data.backups", json!({}));
    pane::click_label(cx, o, obs_ui_gpui::backups::RESTORE_FROM);
    let preview = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, _| {
            window
                .elements()
                .into_iter()
                .any(|e| e.label() == Some("Restore") && e.role() == Some(gpui_kit::Role::Button))
        })
        .unwrap()
    };
    for _ in 0..200 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        if preview(cx) {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    // The preview's Restore, under the page's fold: reached with the keyboard.
    pane::tab_to(cx, o, "Restore");
    pane::press(cx, o, "enter");
    settle_notes(cx, o);
}

/// Back up & restore's Undo restore pressed.
fn undo_restore(cx: &mut TestAppContext, o: &Open) {
    run(cx, o, "data.backups", json!({}));
    pane::tab_to(cx, o, obs_ui_gpui::backups::UNDO_RESTORE);
    pane::press(cx, o, "enter");
    settle_notes(cx, o);
}

/// A restore (#217) replaces the Note under a card being edited, so the card's words are saved
/// first, as closing the window saves them. Words the database refuses hold the restore back,
/// their card shown; once they save, the restore goes ahead and no retry of the card's save
/// later writes them over the restored Note. Undo restore does the same.
#[gpui_kit::test]
fn a_card_being_edited_is_saved_before_a_restore_and_never_written_over_it(
    cx: &mut TestAppContext,
) {
    use std::sync::atomic::Ordering;
    let o = open_tb(cx, "notes-restore-draft");
    let failures = failing_store(cx, &o);
    let id = note(cx, &o, "Gen 31:49", "The heap");
    let backup = o.lab.root.join("before.obsbackup");
    run(
        cx,
        &o,
        "data.back_up",
        json!({ "path": backup.to_string_lossy() }),
    );
    run(
        cx,
        &o,
        "annotation.edit",
        json!({ "id": id, "body": "Galeed" }),
    );
    let notes = open_notes(cx, &o);
    let last_restore = |cx: &mut TestAppContext| {
        o.shell
            .read_with(cx, |s, _| s.session().last_restore().is_some())
    };

    // Words typed that the database refuses: the card keeps them, retrying.
    failures.store(u32::MAX, Ordering::SeqCst);
    retype(cx, &o, &id, "Typed before the restore");
    click_away(cx, &o);
    assert!(card_editor(cx, &o).is_some_and(|(_, e)| e.is_some()));

    // Restore is held back: nothing restored, the card shown with its words.
    restore_from(cx, &o, &backup);
    assert_eq!(saved(cx, &o, &id), "Galeed", "nothing was restored");
    assert!(!last_restore(cx));
    assert_eq!(
        o.shell
            .read_with(cx, |s, _| s.session().workspace.focused()),
        Some(notes)
    );
    assert_eq!(
        card_editor(cx, &o).map(|(t, _)| t).as_deref(),
        Some("Typed before the restore")
    );

    // The disk has room again: Restore saves the words first, then restores.
    failures.store(0, Ordering::SeqCst);
    restore_from(cx, &o, &backup);
    assert_eq!(saved(cx, &o, &id), "The heap", "the Backup's Note");
    assert!(card_editor(cx, &o).is_none(), "the editing pass ended");
    assert!(last_restore(cx));
    // No retry later writes the old words over the restored Note.
    autosave_passes(cx, &o);
    run(cx, &o, "tool.notes", json!({}));
    settle_notes(cx, &o);
    autosave_passes(cx, &o);
    assert_eq!(saved(cx, &o, &id), "The heap");

    // Undo restore is held back the same way, then brings back the saved words.
    failures.store(u32::MAX, Ordering::SeqCst);
    retype(cx, &o, &id, "Typed after the restore");
    click_away(cx, &o);
    undo_restore(cx, &o);
    assert_eq!(saved(cx, &o, &id), "The heap");
    assert!(last_restore(cx));
    failures.store(0, Ordering::SeqCst);
    undo_restore(cx, &o);
    assert_eq!(saved(cx, &o, &id), "Typed before the restore");
    assert!(card_editor(cx, &o).is_none());
    assert!(!last_restore(cx));
    autosave_passes(cx, &o);
    assert_eq!(saved(cx, &o, &id), "Typed before the restore");
    pane::close(cx, o);
}

/// Undo restore run from a key (#217) guards the card being edited as its button does: the
/// words still waiting for their autosave are saved first and the editor ends, so no later
/// save writes them over the data the undo brought back; words the database refuses hold the
/// undo back, their card kept open.
#[gpui_kit::test]
fn undo_restore_from_a_key_saves_the_card_being_edited_first(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let o = open_tb(cx, "notes-undo-restore-key");
    let failures = failing_store(cx, &o);
    let id = note(cx, &o, "Gen 31:49", "The heap");
    let backup = o.lab.root.join("before.obsbackup");
    let backup_path = json!({ "path": backup.to_string_lossy() });
    run(cx, &o, "data.back_up", backup_path.clone());
    run(
        cx,
        &o,
        "annotation.edit",
        json!({ "id": id, "body": "Galeed" }),
    );
    let last_restore = |cx: &mut TestAppContext| {
        o.shell
            .read_with(cx, |s, _| s.session().last_restore().is_some())
    };
    let restore = |cx: &mut TestAppContext| {
        run(cx, &o, "data.restore", backup_path.clone());
        assert_eq!(saved(cx, &o, &id), "The heap", "the Backup's Note");
        // Key bindings are User data the restore replaced: bind Undo restore after it.
        run(
            cx,
            &o,
            "keys.set",
            json!({ "command": "data.undo_restore", "key": "F8" }),
        );
        open_notes(cx, &o);
    };

    // Words typed and not yet autosaved: F8 saves them, then undoes the restore.
    restore(cx);
    retype(cx, &o, &id, "Typed after the restore");
    assert!(card_editor(cx, &o).is_some_and(|(_, e)| e.is_none()));
    pane::press(cx, &o, "f8");
    assert_eq!(
        saved(cx, &o, &id),
        "Galeed",
        "the data from before the restore"
    );
    assert!(!last_restore(cx));
    assert!(card_editor(cx, &o).is_none(), "the editing pass ended");
    autosave_passes(cx, &o);
    assert_eq!(
        saved(cx, &o, &id),
        "Galeed",
        "no later save writes the old words over it"
    );

    // Words the database refuses: F8 undoes nothing and the card keeps them.
    restore(cx);
    failures.store(u32::MAX, Ordering::SeqCst);
    retype(cx, &o, &id, "Refused words");
    pane::press(cx, &o, "f8");
    settle_notes(cx, &o);
    assert_eq!(saved(cx, &o, &id), "The heap", "nothing was undone");
    assert!(last_restore(cx));
    assert_eq!(
        card_editor(cx, &o).map(|(t, _)| t).as_deref(),
        Some("Refused words")
    );

    // The disk has room again: F8 saves the words first, then undoes the restore.
    failures.store(0, Ordering::SeqCst);
    pane::press(cx, &o, "f8");
    assert_eq!(saved(cx, &o, &id), "Galeed");
    assert!(!last_restore(cx));
    assert!(card_editor(cx, &o).is_none());
    autosave_passes(cx, &o);
    assert_eq!(saved(cx, &o, &id), "Galeed");
    pane::close(cx, o);
}

/// A restore (#217) run from the Command box, a key or another window replaces the Notebooks
/// under a rename, a new Notebook's name or the Delete Notebook dialog left open in the Notes
/// Tab: all three are forgotten, as egui's `forget_notes_drafts` forgets them, so none of them
/// acts on the restored data (a rename commits when its field loses the keyboard).
#[gpui_kit::test]
fn a_restore_forgets_the_notebook_rename_new_name_and_delete_left_open(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-restore-notebook-drafts");
    run(cx, &o, "notebook.create", json!({ "name": "Study" }));
    let notes = open_notes(cx, &o);
    let backup = o.lab.root.join("before.obsbackup");
    let backup_path = json!({ "path": backup.to_string_lossy() });
    run(cx, &o, "data.back_up", backup_path.clone());
    let notes_view = view(cx, &o);
    let restore = |cx: &mut TestAppContext| {
        run(cx, &o, "data.restore", backup_path.clone());
        settle_notes(cx, &o);
        assert_eq!(
            o.shell
                .read_with(cx, |s, _| s.session().workspace.focused()),
            Some(notes),
            "the Notes Tab is still shown"
        );
        assert_eq!(view(cx, &o), notes_view, "the same Notes view");
    };
    let name_field = obs_ui_gpui::notes::NOTEBOOK_NAME;

    // The Delete Notebook dialog: gone after the restore.
    right_click_label(cx, &o, "Study");
    pane::click_label(cx, &o, "Delete…");
    assert!(view(cx, &o).read_with(cx, |v, _| v.deleting().is_some()));
    restore(cx);
    assert!(
        view(cx, &o).read_with(cx, |v, _| v.deleting().is_none()),
        "the dialog about the Notebooks before is gone"
    );
    assert!(!shows(cx, &o, "Delete the Notebook “Study”? It is empty."));

    // A rename half typed: gone, and leaving it renames nothing.
    let study = leftmost(cx, &o, "Study");
    pane::multi_click(cx, &o, study, 2);
    assert_eq!(pane::focused_label(cx, &o).as_deref(), Some(name_field));
    pane::press(cx, &o, "secondary-a");
    pane::type_text(cx, &o, "Renamed");
    restore(cx);
    assert_ne!(pane::focused_label(cx, &o).as_deref(), Some(name_field));
    click_away(cx, &o);
    settle_notes(cx, &o);
    assert_eq!(notebooks(cx, &o), ["My Notebook", "Study"]);
    assert!(!shows(cx, &o, "Renamed"));

    // A new Notebook's name half typed: gone, the button back.
    let new = obs_ui_gpui::notes::NEW_NOTEBOOK;
    pane::click_label(cx, &o, new);
    pane::type_text(cx, &o, "Stray");
    restore(cx);
    assert!(shows(cx, &o, new), "the button is back");
    assert_ne!(pane::focused_label(cx, &o).as_deref(), Some(name_field));
    pane::press(cx, &o, "enter");
    settle_notes(cx, &o);
    assert_eq!(notebooks(cx, &o), ["My Notebook", "Study"]);
    pane::close(cx, o);
}

/// A card that asks for the keyboard while the Delete Notebook dialog holds it (a card shown
/// from a key or the Command box, or by a save failing as the window closes) waits for the
/// dialog to be answered: the two never hand the keyboard back and forth, asking for frames.
#[gpui_kit::test]
fn a_card_asking_for_the_keys_waits_for_the_delete_notebook_dialog(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-delete-and-edit");
    run(cx, &o, "notebook.create", json!({ "name": "Study" }));
    let id = note(cx, &o, "Gen 31:49", "Mizpah");
    open_notes(cx, &o);
    right_click_label(cx, &o, "Study");
    pane::click_label(cx, &o, "Delete…");
    assert!(view(cx, &o).read_with(cx, |v, _| v.deleting().is_some()));
    run(cx, &o, "notes.open", json!({ "id": id }));
    pane::scheduled_frames(cx, &o);
    assert_eq!(editing_id(cx, &o).as_deref(), Some(id.as_str()));
    assert!(!field_has_keyboard(cx, &o), "the dialog keeps the keys");
    // Answered: the card's editor has them.
    pane::press(cx, &o, "escape");
    settle_notes(cx, &o);
    assert!(view(cx, &o).read_with(cx, |v, _| v.deleting().is_none()));
    assert!(
        field_has_keyboard(cx, &o),
        "{:?}",
        pane::focused_label(cx, &o)
    );
    pane::close(cx, o);
}

/// A refused save is retried on its own clock (#129): with the Notes Tab covered, its toast
/// gone and nothing else moving, each failed try still asks for its next one (a timer), so the
/// words save once the disk has room without the user touching the window; then nothing is
/// left to wake for.
#[gpui_kit::test]
fn a_covered_card_whose_save_fails_keeps_retrying_while_the_window_is_idle(
    cx: &mut TestAppContext,
) {
    use std::sync::atomic::Ordering;
    let o = open_tb(cx, "notes-idle-retry");
    let failures = failing_store(cx, &o);
    let id = note(cx, &o, "Gen 31:49", "The heap");
    open_notes(cx, &o);
    failures.store(u32::MAX, Ordering::SeqCst);
    retype(cx, &o, &id, "Mizpah, the watchpost");
    run(cx, &o, "tool.search", json!({}));
    assert!(
        card_editor(cx, &o).and_then(|(_, e)| e).is_some(),
        "the first save, as the Tab was covered, failed"
    );
    // No frames are drawn: only the timers the failed tries set run, five seconds apart.
    for _ in 0..3 {
        let left = failures.load(Ordering::SeqCst);
        cx.executor().advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        assert!(failures.load(Ordering::SeqCst) < left, "tried again");
        assert!(o.shell.read_with(cx, |s, _| s.toast().is_none()));
    }
    failures.store(0, Ordering::SeqCst);
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert_eq!(saved(cx, &o, &id), "Mizpah, the watchpost");
    assert!(card_editor(cx, &o).is_none(), "saved, and let go");
    // Nothing left to wake for: the frames GPUI schedules stop.
    pane::scheduled_frames(cx, &o);
    pane::close(cx, o);
}

/// Undo restore run from the Command box (`>Undo restore`, #226) is guarded as from its button
/// or a key: words waiting for their autosave are saved first and the editing pass ends; words
/// the database refuses hold the undo back, their card and the box's text kept.
#[gpui_kit::test]
fn undo_restore_from_the_command_box_saves_the_card_being_edited_first(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let o = open_tb(cx, "notes-undo-restore-command-box");
    let failures = failing_store(cx, &o);
    let id = note(cx, &o, "Gen 31:49", "The heap");
    let backup = o.lab.root.join("before.obsbackup");
    let backup_path = json!({ "path": backup.to_string_lossy() });
    run(cx, &o, "data.back_up", backup_path.clone());
    run(
        cx,
        &o,
        "annotation.edit",
        json!({ "id": id, "body": "Galeed" }),
    );
    let last_restore = |cx: &mut TestAppContext| {
        o.shell
            .read_with(cx, |s, _| s.session().last_restore().is_some())
    };
    let restore = |cx: &mut TestAppContext| {
        run(cx, &o, "data.restore", backup_path.clone());
        assert_eq!(saved(cx, &o, &id), "The heap", "the Backup's Note");
        open_notes(cx, &o);
    };
    let command_box_run = |cx: &mut TestAppContext, text: &str| {
        o.shell.update(cx, |s, _| {
            s.run("command_box.run", &json!({ "text": text })).is_some()
        })
    };

    // Words typed and not yet autosaved, the card keeping the keyboard: the box's command
    // saves them, then undoes the restore.
    restore(cx);
    retype(cx, &o, &id, "Typed after the restore");
    assert!(card_editor(cx, &o).is_some_and(|(_, e)| e.is_none()));
    assert!(command_box_run(cx, ">undo restore"));
    assert_eq!(
        saved(cx, &o, &id),
        "Galeed",
        "the data from before the restore"
    );
    assert!(!last_restore(cx));
    assert!(card_editor(cx, &o).is_none(), "the editing pass ended");
    autosave_passes(cx, &o);
    assert_eq!(
        saved(cx, &o, &id),
        "Galeed",
        "no later save writes the old words over it"
    );

    // `>undo` names Undo restore first while nothing else can be undone. Saving the words
    // makes an Undo of them, which `>undo` names first after; the restore is still what the
    // box undoes, as it was found once before the words were saved.
    restore(cx);
    retype(cx, &o, &id, "Typed again");
    let first = o.shell.update(cx, |s, _| {
        s.session_mut()
            .command_box_choice(">undo", 0)
            .map(|(_, a)| a)
    });
    assert_eq!(
        first,
        Some(obs_engine::CommandBoxAction::Command("data.undo_restore"))
    );
    assert!(command_box_run(cx, ">undo"));
    assert_eq!(
        saved(cx, &o, &id),
        "Galeed",
        "the data from before the restore"
    );
    assert!(!last_restore(cx));
    assert!(card_editor(cx, &o).is_none(), "the editing pass ended");
    autosave_passes(cx, &o);
    assert_eq!(saved(cx, &o, &id), "Galeed");

    // Words the database refuses, typed into the box and Enter: nothing is undone, the card
    // keeps its words and the box its text.
    restore(cx);
    failures.store(u32::MAX, Ordering::SeqCst);
    retype(cx, &o, &id, "Refused words");
    run(cx, &o, "command_box.focus", json!({}));
    pane::type_text(cx, &o, ">undo restore");
    let shown = o.shell.read_with(cx, |s, _| {
        s.command_box()
            .suggestions
            .first()
            .map(|s| s.action.clone())
    });
    assert_eq!(
        shown,
        Some(obs_engine::CommandBoxAction::Command("data.undo_restore"))
    );
    pane::press(cx, &o, "enter");
    settle_notes(cx, &o);
    assert_eq!(saved(cx, &o, &id), "The heap", "nothing was undone");
    assert!(last_restore(cx));
    assert_eq!(
        card_editor(cx, &o).map(|(t, _)| t).as_deref(),
        Some("Refused words")
    );
    let typed = o.shell.read_with(cx, |s, cx| s.command_box().text(cx));
    assert_eq!(typed, ">undo restore");

    // The disk has room again: Enter saves the words first, then undoes the restore.
    failures.store(0, Ordering::SeqCst);
    run(cx, &o, "command_box.focus", json!({}));
    pane::press(cx, &o, "enter");
    settle_notes(cx, &o);
    assert_eq!(saved(cx, &o, &id), "Galeed");
    assert!(!last_restore(cx));
    assert!(card_editor(cx, &o).is_none());
    autosave_passes(cx, &o);
    assert_eq!(saved(cx, &o, &id), "Galeed");
    pane::close(cx, o);
}

/// The Command box runs the command its dropdown shows (#226). `>undo` lists Undo restore
/// first while nothing else can be undone; a Note saved while the dropdown is open makes an
/// Undo, which the suggestions found again would put first. Enter still undoes the restore.
#[gpui_kit::test]
fn the_command_box_runs_the_command_shown_when_an_undo_appears_under_it(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-command-box-shown");
    let id = note(cx, &o, "Gen 31:49", "The heap");
    let backup = o.lab.root.join("before.obsbackup");
    let backup_path = json!({ "path": backup.to_string_lossy() });
    run(cx, &o, "data.back_up", backup_path.clone());
    run(
        cx,
        &o,
        "annotation.edit",
        json!({ "id": id, "body": "Galeed" }),
    );
    run(cx, &o, "data.restore", backup_path);
    assert_eq!(saved(cx, &o, &id), "The heap", "the Backup's Note");

    run(cx, &o, "command_box.focus", json!({}));
    pane::type_text(cx, &o, ">undo");
    let restore = obs_engine::CommandBoxAction::Command("data.undo_restore");
    let first = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.command_box()
                .suggestions
                .first()
                .map(|s| s.action.clone())
        })
    };
    assert_eq!(first(cx), Some(restore.clone()));

    // A Note saved while the dropdown is open (an autosave, a retried save) can be undone.
    o.shell.update(cx, |s, _| {
        s.run("annotation.edit", &json!({ "id": id, "body": "Mizpah" }));
    });
    pane::frames(cx, o.handle, 1);
    let found_again = o.shell.update(cx, |s, _| {
        s.session_mut()
            .command_box_choice(">undo", 0)
            .map(|(_, a)| a)
    });
    assert_ne!(
        found_again,
        Some(restore.clone()),
        "found again, `>undo` names another Undo first"
    );
    assert_eq!(
        first(cx),
        Some(restore),
        "the dropdown still shows Undo restore highlighted"
    );
    pane::press(cx, &o, "enter");
    assert!(
        o.shell
            .read_with(cx, |s, _| s.session().last_restore().is_none()),
        "the restore was undone"
    );
    assert_eq!(
        saved(cx, &o, &id),
        "Galeed",
        "the data from before the restore"
    );
    let typed = o.shell.read_with(cx, |s, cx| s.command_box().text(cx));
    assert!(typed.is_empty());
    pane::close(cx, o);
}

#[gpui_kit::test]
fn notes_search_finds_a_word_typed_in_a_note_seconds_earlier(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-search");
    let id = note(cx, &o, "Gen 31:49", "The heap");
    open_notes(cx, &o);
    retype(cx, &o, &id, "The heap of witness, Zerubbabel");
    // Still typing (the editor keeps focus): a moment later the card has saved itself.
    autosave_passes(cx, &o);
    assert!(field_has_keyboard(cx, &o));
    assert_eq!(saved(cx, &o, &id), "The heap of witness, Zerubbabel");

    // Search, Notes mode: found, with its reference and Notebook.
    let search = TabId(
        run(cx, &o, "tool.search", json!({}))["tab"]
            .as_u64()
            .unwrap(),
    );
    // The mode switch's "Notes" is the lowest one (below the tab bars).
    let at = lowest(cx, &o, "Notes");
    pane::click(cx, &o, at);
    let mode = o
        .shell
        .read_with(cx, |s, _| s.session().search_tab(search).unwrap().mode);
    assert_eq!(mode, obs_engine::SearchMode::Notes);
    pane::click_label(cx, &o, "Search for");
    pane::type_text(cx, &o, "zerubbabel");
    pane::press(cx, &o, "enter");
    settle_notes(cx, &o);
    let hits: Vec<String> = o.shell.read_with(cx, |s, _| {
        let st = s.session().search_tab(search).unwrap();
        st.notes
            .as_ref()
            .unwrap()
            .hits
            .iter()
            .map(|h| h.id.clone())
            .collect()
    });
    assert_eq!(hits, std::slice::from_ref(&id));
    assert!(shows(cx, &o, "1 note"), "{:?}", texts(cx, &o));
    // The hit is marked under its glyphs.
    assert!(
        !obs_ui_gpui::reading::observed::tints().is_empty(),
        "no search-hit band"
    );
    let row = texts(cx, &o)
        .into_iter()
        .find(|t| t.contains("Genesis 31:49") && t.contains("My Notebook"))
        .unwrap_or_else(|| panic!("no row: {:?}", texts(cx, &o)));
    // Opening it shows the Note in the Notes Tool, ready to edit.
    pane::click_label(cx, &o, &row);
    settle_notes(cx, &o);
    assert_eq!(editing_id(cx, &o).as_deref(), Some(id.as_str()));
    pane::close(cx, o);
}

fn tb_at(cx: &mut TestAppContext, o: &Open) -> Option<Verse> {
    o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(o.tab).unwrap().history.current()
    })
}

#[gpui_kit::test]
fn references_in_a_note_body_are_links_with_popups_and_cards_follow_their_anchor(
    cx: &mut TestAppContext,
) {
    let o = open_tb(cx, "notes-links");
    // TB is the ★ Bible, which previews references, as in the egui tests' library.
    run(
        cx,
        &o,
        "library.move",
        json!({ "id": "test-bible", "to": 0 }),
    );
    note(
        cx,
        &o,
        "Gen 33:4",
        "Esau ran to meet him; compare Gen 32:24 here.",
    );
    open_notes(cx, &o);
    // The body's references were found once, not every frame.
    let parses = |cx: &mut TestAppContext| view(cx, &o).read_with(cx, |v, _| v.ref_parses());
    let first = parses(cx);
    assert!(first >= 1);
    pane::frames(cx, o.handle, 5);
    assert_eq!(parses(cx), first);
    // The reference is a link; the pointer on it shows its preview.
    let link = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .find(|e| e.label() == Some("Gen 32:24") && e.role() == Some(gpui_kit::Role::Link))
                .map(|e| e.bounds().center())
        })
        .unwrap()
        .expect("the reference is a link");
    pane::dispatch_move(cx, &o, link);
    pane::frames(cx, o.handle, 2);
    let previewed = o.shell.read_with(cx, |s, _| {
        s.reference_preview()
            .map(|p| p.parts.iter().map(|p| p.label.clone()).collect::<Vec<_>>())
    });
    assert_eq!(previewed, Some(vec!["Gen 32:24".to_string()]));
    // Clicking it shows the Passage in the most recent Bible: TB.
    pane::click(cx, &o, link);
    pane::settle(cx, &o);
    assert_eq!(tb_at(cx, &o), Some(Verse::new(Book::Genesis, 32, 24)));
    assert!(card_editor(cx, &o).is_none(), "a link is not an edit");
    assert_eq!(
        parses(cx),
        first,
        "hovering and clicking reuse the references"
    );

    // Following the card's reference goes to its anchor.
    pane::click_label(cx, &o, "Genesis 33:4");
    pane::settle(cx, &o);
    assert_eq!(tb_at(cx, &o), Some(Verse::new(Book::Genesis, 33, 4)));
    pane::close(cx, o);
}

/// A Note card's Bible reference goes there on a click, so its shortened preview says egui's
/// whole line, "Preview shortened — click the reference to read", as a Guide's and a Footnote
/// popover's link do (#485 review N1).
#[gpui_kit::test]
fn a_note_card_reference_s_shortened_preview_says_to_click_it(cx: &mut TestAppContext) {
    use obs_ui_gpui::references::PREVIEW_SHORTENED;
    let o = open_tb(cx, "notes-link-shortened");
    run(
        cx,
        &o,
        "library.move",
        json!({ "id": "test-bible", "to": 0 }),
    );
    // More Verses than a preview shows.
    note(cx, &o, "Gen 33:4", "Compare Gen 31:1-40 here.");
    open_notes(cx, &o);
    let link = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .find(|e| {
                    e.label() == Some("Gen 31:1-40") && e.role() == Some(gpui_kit::Role::Link)
                })
                .map(|e| e.bounds().center())
        })
        .unwrap()
        .expect("the reference is a link");
    pane::dispatch_move(cx, &o, link);
    pane::frames(cx, o.handle, 2);
    let shortened = o
        .shell
        .read_with(cx, |s, _| s.reference_preview().map(|p| p.shortened));
    assert_eq!(shortened, Some(true));
    let labels = pane::labels(cx, &o);
    assert!(labels.iter().any(|l| l == PREVIEW_SHORTENED), "{labels:?}");
    assert!(
        !labels.iter().any(|l| l == "Preview shortened"),
        "{labels:?}"
    );
    pane::close(cx, o);
}

/// A Note card's Bible reference previews as a reference in the text does (the #494 review's
/// P2 1): its Passage read on a worker (`PassagePreviews`, egui's `preview_body`), never on the
/// UI thread, and drawn as egui's, the ★ Bible on a row of its own above the text rather than
/// "text (TB)".
#[gpui_kit::test]
fn a_note_card_reference_s_preview_is_read_on_a_worker_under_its_star_bible_row(
    cx: &mut TestAppContext,
) {
    let o = open_tb(cx, "notes-link-worker");
    run(
        cx,
        &o,
        "library.move",
        json!({ "id": "test-bible", "to": 0 }),
    );
    note(cx, &o, "Gen 33:4", "Compare Gen 32:24 here.");
    open_notes(cx, &o);
    let reads =
        |cx: &mut TestAppContext| o.shell.read_with(cx, |s, _| s.passage_previews().reads());
    let before = reads(cx);
    let link = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .find(|e| e.label() == Some("Gen 32:24") && e.role() == Some(gpui_kit::Role::Link))
                .map(|e| e.bounds().center())
        })
        .unwrap()
        .expect("the reference is a link");
    pane::dispatch_move(cx, &o, link);
    let text = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.reference_preview()
                .and_then(|p| p.parts.first())
                .and_then(|p| p.preview.as_ref().ok())
                .map(|p| p.text.clone())
        })
    };
    for _ in 0..300 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        if let Some(t) = text(cx)
            && obs_ui_gpui::reading::observed::snippets().contains(&t)
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(reads(cx), before + 1, "the reference is read on a worker");
    let read = text(cx).expect("the preview is read");
    let drawn = obs_ui_gpui::reading::observed::snippets();
    assert!(drawn.contains(&read), "{read:?} in {drawn:?}");
    assert!(!drawn.iter().any(|t| t.ends_with("(TB)")), "{drawn:?}");
    assert_eq!(
        pane::preview_star_rows(cx, o.handle),
        ["[star-filled]", "TB"]
    );
    pane::close(cx, o);
}

/// A Note card's Bible reference wrapped over two lines keeps its preview when the pointer
/// moves straight from its first line's piece onto its second's (the #506 review's P2 1): GPUI
/// tells the second piece it is entered before it tells the first it is left, and that leave
/// must not hide the preview the second piece just showed.
#[gpui_kit::test]
fn a_wrapped_note_reference_keeps_its_preview_moving_between_its_lines(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-link-wrapped");
    // References after fillers of every length: at least one of them wraps over two lines.
    let body = (1..40)
        .map(|n| format!("{} Gen 32:24", "x".repeat(n)))
        .collect::<Vec<_>>()
        .join(" ");
    let id = note(cx, &o, "Gen 33:4", &body);
    open_notes(cx, &o);
    // Each link's pieces by the link's place (`note-link-{id}-{line}-{k}-{piece}`).
    let pieces = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            let prefix = format!("note-link-{id}-");
            let mut by_link = std::collections::BTreeMap::<String, Vec<_>>::new();
            for e in window.elements() {
                let Some(name) = e.path().iter().rev().find_map(|p| match p {
                    gpui_kit::ElementId::Name(n) if n.starts_with(&prefix) => Some(n.to_string()),
                    _ => None,
                }) else {
                    continue;
                };
                if !e.visible() {
                    continue;
                }
                let (link, piece) = name.rsplit_once('-').unwrap();
                by_link
                    .entry(link.to_string())
                    .or_default()
                    .push((piece.parse::<usize>().unwrap(), e.bounds()));
            }
            by_link
        })
        .unwrap();
    let mut wrapped = pieces
        .into_values()
        .find(|p| p.iter().any(|(j, _)| *j == 1))
        .expect("a reference wrapped over two lines");
    wrapped.sort_by_key(|(j, _)| *j);
    let (first, second) = (wrapped[0].1, wrapped[1].1);
    assert!(second.top() >= first.bottom(), "{first:?} then {second:?}");
    let shown = |cx: &mut TestAppContext| {
        o.shell
            .read_with(cx, |s, _| s.reference_preview().is_some())
    };
    pane::dispatch_move(cx, &o, first.center());
    pane::frames(cx, o.handle, 2);
    assert!(shown(cx), "the first line's piece previews the reference");
    // One move, straight onto the second line's piece.
    pane::dispatch_move(cx, &o, second.center());
    pane::frames(cx, o.handle, 2);
    assert!(shown(cx), "the preview hid on the reference's second line");
    // Off the reference, it hides.
    pane::dispatch_move(cx, &o, point(px(2.0), second.center().y));
    pane::frames(cx, o.handle, 2);
    assert!(!shown(cx), "the preview stays off the reference");
    pane::close(cx, o);
}

/// A Highlight card shows its style's swatch: as the style looks, named by it. (egui reads
/// the swatch's painted colour; GPUI's chrome is not read back, so the swatch's name says which
/// style it draws.)
#[gpui_kit::test]
fn a_highlight_card_shows_its_style_swatch(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-swatch");
    let mut ids = Vec::new();
    for (verse, style) in [(2, "green"), (3, "red_underline")] {
        let params = o.pane.read_with(cx, |p, _| {
            let doc = &p.view().doc;
            let (unit, byte) = doc
                .verse_position(Verse::new(Book::Genesis, 30, verse))
                .unwrap();
            let range = doc.verse_range_at(unit, byte).unwrap();
            json!({
                "resource": doc.manifest.resource_id,
                "start_unit": doc.units[unit].id.as_str(),
                "start": range.start,
                "end": range.end,
                "revision": doc.manifest.content_hash,
                "style": style,
            })
        });
        let out = run(cx, &o, "annotation.highlight", params);
        ids.push(out["ids"][0].as_str().unwrap().to_string());
    }
    open_notes(cx, &o);
    let label = |cx: &mut TestAppContext, style: &str| {
        o.shell.update(cx, |s, _| s.highlight_styles().label(style))
    };
    let swatches = |cx: &mut TestAppContext| -> Vec<(String, String)> {
        cx.update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .filter(|e| e.role() == Some(gpui_kit::Role::Image))
                .filter_map(|e| {
                    let id = format!("{:?}", e.path().last()?);
                    Some((id, e.label()?.to_string()))
                })
                .filter(|(id, _)| id.contains("card-swatch-"))
                .collect()
        })
        .unwrap()
    };
    let of = |list: &[(String, String)], id: &str| {
        list.iter()
            .find(|(k, _)| k.contains(id))
            .map(|(_, l)| l.clone())
    };
    let (green, red) = (label(cx, "green"), label(cx, "red_underline"));
    let shown = swatches(cx);
    assert_eq!(of(&shown, &ids[0]), Some(green.clone()), "{shown:?}");
    assert_eq!(of(&shown, &ids[1]), Some(red), "{shown:?}");
    // Changing the style draws the new one.
    run(
        cx,
        &o,
        "annotation.style",
        json!({ "id": ids[0], "style": "pink" }),
    );
    settle_notes(cx, &o);
    let shown = swatches(cx);
    assert_eq!(of(&shown, &ids[0]), Some(label(cx, "pink")), "{shown:?}");
    pane::close(cx, o);
}

/// A Note with Note formatting (#186): a heading, a nested list, bold and italic text and a
/// Bible reference.
const STUDY: &str = "## Justified by faith\n- peace with God\n- access by **grace**\n  - *rejoice* in hope\nGod commendeth his love: Rom 5:8.";

/// A KJV with Romans 5:8, the ★ Bible (which previews references), opened in a Tab of its
/// own; TB's Tab closed, for room beside the Notes Tool.
fn open_romans(cx: &mut TestAppContext, o: &Open) -> TabId {
    use obs_engine::testing::bibles::{bible, v};
    let r = bible(
        "kjv-rom",
        "KJV",
        &[
            (
                v(Book::Romans, 5, 1),
                "Therefore being justified by faith, we have peace with God through our Lord Jesus Christ:",
            ),
            (
                v(Book::Romans, 5, 8),
                "But God commendeth his love toward us, in that, while we were yet sinners, Christ died for us.",
            ),
        ],
        None,
        &[],
    );
    let path = o.lab.root.join("library").join("kjv-rom.obr");
    obs_store::write_obr(&r, &path).unwrap();
    o.shell.update(cx, |s, _| {
        s.session_mut().library.add_file(&path).unwrap();
    });
    run(cx, o, "library.move", json!({ "id": "kjv-rom", "to": 0 }));
    let tab = TabId(
        run(
            cx,
            o,
            "resource.open",
            json!({ "id": "kjv-rom", "split": true }),
        )["tab"]
            .as_u64()
            .unwrap(),
    );
    run(cx, o, "tab.close", json!({ "tab": o.tab.0 }));
    tab
}

/// The line of a Note laid out with this text.
fn drawn_line(cx: &mut TestAppContext, o: &Open, text: &str) -> obs_ui_gpui::notes::DrawnLine {
    view(cx, o).read_with(cx, |v, _| {
        v.drawn_lines()
            .iter()
            .find(|l| l.laid.text == text)
            .cloned()
            .unwrap_or_else(|| {
                let drawn: Vec<&str> = v
                    .drawn_lines()
                    .iter()
                    .map(|l| l.laid.text.as_str())
                    .collect();
                panic!("{text:?} not drawn: {drawn:?}")
            })
    })
}

/// Where a line's text was drawn (window points): left, top, right, bottom.
fn text_rect(line: &obs_ui_gpui::notes::DrawnLine) -> m::Rect {
    m::rect(&line.text_rect.borrow().expect("laid out in the last frame"))
}

/// The faces, sizes and colour roles a drawn line's `part` was laid out in.
fn styles_of(line: &obs_ui_gpui::notes::DrawnLine, part: &str) -> Vec<obs_layout::RunStyle> {
    let at = line.laid.text.find(part).unwrap();
    let range = at..at + part.len();
    line.laid
        .lines
        .iter()
        .flat_map(|l| &l.items)
        .filter(|i| i.bytes.start < range.end && range.start < i.bytes.end)
        .map(|i| i.style)
        .collect()
}

/// A Hebrew line of a Note reads right to left from the card's right edge, its "!" at its
/// left end, beside an English line that starts at the left (#260, AUD-LAYOUT-TEXT-4).
#[gpui_kit::test]
fn a_hebrew_note_line_starts_at_the_cards_right(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-hebrew-line");
    open_romans(cx, &o);
    note(cx, &o, "Rom 5:8", "שָׁלוֹם עֲלֵיכֶם!\nPeace be with you!");
    open_notes(cx, &o);
    let edges = |cx: &mut TestAppContext, text: &str| {
        let line = drawn_line(cx, &o, text);
        let items = line.laid.lines.iter().flat_map(|l| &l.items);
        let left = items.clone().map(|i| i.x).fold(f32::MAX, f32::min);
        let right = items.map(|i| i.x + i.width).fold(f32::MIN, f32::max);
        let [x0, _, x1, _] = text_rect(&line);
        (line.laid.rtl, left, right, x1 - x0)
    };
    let (rtl, left, right, width) = edges(cx, "שָׁלוֹם עֲלֵיכֶם!");
    assert!(rtl);
    assert!((right - width).abs() < 0.5, "{left}..{right} of {width}");
    assert!(left > 10.0, "{left}..{right} of {width}");
    let hebrew = drawn_line(cx, &o, "שָׁלוֹם עֲלֵיכֶם!");
    let leftmost = hebrew.laid.lines[0].items[0].clusters().next().unwrap();
    assert_eq!(&hebrew.laid.text[leftmost.0], "!");
    let (rtl, left, ..) = edges(cx, "Peace be with you!");
    assert!(!rtl);
    assert!(left.abs() < 0.5, "{left}");
    pane::close(cx, o);
}

/// A word wider than a Note card wraps inside it, and a line broken at a soft hyphen ends in a
/// hyphen (#260, AUD-LAYOUT-TEXT-7 and -8).
#[gpui_kit::test]
fn an_overlong_word_in_a_note_wraps_inside_the_card(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-overlong-word");
    open_romans(cx, &o);
    let long = "Mahershalalhashbaz".repeat(3);
    let soft = "Mahershalal\u{00AD}hashbaz".repeat(3);
    note(cx, &o, "Rom 5:8", &format!("{long}\n{soft}"));
    open_notes(cx, &o);
    for text in [&long, &soft] {
        let line = drawn_line(cx, &o, text);
        assert!(line.laid.lines.len() > 1, "{text} wraps");
        let [x0, _, x1, _] = text_rect(&line);
        for l in &line.laid.lines {
            let right = l.items.iter().map(|i| i.x + i.width).fold(0.0, f32::max);
            assert!(right <= x1 - x0 + 0.5, "{right}");
        }
    }
    let soft_line = drawn_line(cx, &o, &soft);
    let first = &soft_line.laid.lines[0];
    assert!(soft_line.laid.text[first.bytes.clone()].ends_with('\u{00AD}'));
    let hyphen = first.items.last().unwrap();
    assert!(hyphen.width > 0.0, "the soft hyphen shows");
    pane::close(cx, o);
}

/// Acceptance (#186): a Note with a heading, a list and "Rom 5:8" is drawn formatted; the
/// pointer on the reference previews the verse and a click goes there.
#[gpui_kit::test]
fn a_formatted_note_renders_its_heading_list_and_a_live_reference(cx: &mut TestAppContext) {
    use obs_fonts::FaceId;
    use obs_model::NoteLineKind;
    let o = open_tb(cx, "notes-formatted");
    let kjv = open_romans(cx, &o);
    let id = note(cx, &o, "Rom 5:8", STUDY);
    open_notes(cx, &o);
    let size = o.shell.read_with(cx, |s, _| s.session().text.size);
    let body = m::rect(
        &cx.update_window(o.handle, |_, window, _| {
            window
                .find_by_label(&format!("Edit the Note on {}", "Romans 5:8"))
                .bounds()
        })
        .unwrap(),
    );
    let _ = id;
    // The heading: no markup shown, bold, larger, in the heading colour.
    let heading = drawn_line(cx, &o, "Justified by faith");
    assert_eq!(heading.kind, NoteLineKind::Heading(2));
    for s in styles_of(&heading, "Justified by faith") {
        assert_eq!(s.face, FaceId::Bold);
        assert_eq!(s.role, obs_layout::ColorRole::Accent);
        assert!(s.size > size * 1.1, "{s:?}");
    }
    // The list: each item after its bullet, the nested one further in.
    let first = drawn_line(cx, &o, "peace with God");
    let second = drawn_line(cx, &o, "access by grace");
    let nested = drawn_line(cx, &o, "rejoice in hope");
    assert_eq!(first.marker.as_deref(), Some("•"));
    assert_eq!(nested.marker.as_deref(), Some("○"));
    let (f, s2, n, h) = (
        text_rect(&first),
        text_rect(&second),
        text_rect(&nested),
        text_rect(&heading),
    );
    assert!(f[0] > body[0] + 10.0);
    assert_eq!(f[0], s2[0]);
    assert!(n[0] > f[0] + 10.0);
    assert!(f[1] > h[3] - 1.0);
    // Bold and italic text.
    for s in styles_of(&second, "grace") {
        assert_eq!(s.face, FaceId::Bold);
    }
    for s in styles_of(&second, "access by") {
        assert_eq!(s.face, FaceId::Regular);
    }
    for s in styles_of(&nested, "rejoice") {
        assert_eq!(s.face, FaceId::Italic);
    }
    // The reference, as a link.
    let text = drawn_line(cx, &o, "God commendeth his love: Rom 5:8.");
    // The body's left edge is inside its focus ring's border.
    assert!((text_rect(&text)[0] - body[0]).abs() < 3.0);
    for s in styles_of(&text, "Rom 5:8") {
        assert_eq!(s.role, obs_layout::ColorRole::Link);
    }
    // The pointer on it previews the verse from the KJV, the ★ Bible.
    let link = cx
        .update_window(o.handle, |_, window, _| {
            window
                .elements()
                .into_iter()
                .find(|e| e.label() == Some("Rom 5:8") && e.role() == Some(gpui_kit::Role::Link))
                .map(|e| e.bounds().center())
        })
        .unwrap()
        .expect("the reference is a link");
    pane::dispatch_move(cx, &o, link);
    pane::frames(cx, o.handle, 2);
    let previewed = o.shell.read_with(cx, |s, _| {
        s.reference_preview().map(|p| {
            p.parts
                .iter()
                .map(|p| {
                    (
                        p.label.clone(),
                        p.preview.as_ref().map(|b| b.abbreviation.clone()).ok(),
                    )
                })
                .collect::<Vec<_>>()
        })
    });
    assert_eq!(
        previewed,
        Some(vec![("Rom 5:8".to_string(), Some("KJV".to_string()))])
    );
    // The preview names its Bible after a filled star: the first in Preferred order.
    assert_eq!(
        pane::preview_star_rows(cx, o.handle),
        ["[star-filled]", "KJV"]
    );
    // Clicking it goes there in the most recent Bible Tab, and is not an edit.
    let at = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.session().workspace.tab(kjv).unwrap().history.current()
        })
    };
    assert_eq!(at(cx), Some(Verse::new(Book::Romans, 5, 1)));
    pane::click(cx, &o, link);
    pane::frames(cx, o.handle, 2);
    assert_eq!(at(cx), Some(Verse::new(Book::Romans, 5, 8)));
    assert!(card_editor(cx, &o).is_none());
    pane::close(cx, o);
}

/// Acceptance (#186): a Note written as plain text before Note formatting looks the same after
/// the v10 migration: every line is drawn as plain text at the left, in the body face, with the
/// markup characters it holds shown as typed, and blank lines as gaps.
#[gpui_kit::test]
fn an_old_plain_text_note_looks_the_same_after_the_migration(cx: &mut TestAppContext) {
    use obs_fonts::FaceId;
    let o = open_tb(cx, "notes-plain");
    let plain = "# not a heading\n- nor a list\n\n1. nor this, see Gen 32:24\n*stars* and a_b > c";
    note(cx, &o, "Gen 32:24", &obs_model::escape_note_text(plain));
    open_notes(cx, &o);
    let body = m::rect(
        &cx.update_window(o.handle, |_, window, _| {
            window
                .find_by_label("Edit the Note on Genesis 32:24")
                .bounds()
        })
        .unwrap(),
    );
    let lines = view(cx, &o).read_with(cx, |v, _| v.drawn_lines().to_vec());
    let drawn: Vec<&str> = lines.iter().map(|l| l.laid.text.as_str()).collect();
    assert_eq!(
        drawn,
        plain
            .split('\n')
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
    );
    let size = o.shell.read_with(cx, |s, _| s.session().text.size);
    for l in &lines {
        assert_eq!(l.kind, obs_model::NoteLineKind::Text);
        assert!(l.marker.is_none());
        assert!((text_rect(l)[0] - body[0]).abs() < 3.0);
        for item in l.laid.lines.iter().flat_map(|x| &x.items) {
            assert_eq!(item.style.face, FaceId::Regular, "{:?}", l.laid.text);
            assert_eq!(item.style.size, size);
        }
    }
    // The blank line is the same gap as before: 0.8 of the text size between two lines (egui
    // adds its item spacing between every two; GPUI's lines abut, so only the gap is between).
    let gap = text_rect(&lines[2])[1] - text_rect(&lines[1])[3];
    assert!((gap - size * 0.8).abs() < 0.5, "{gap}");
    // And lines next to each other touch.
    let next = text_rect(&lines[1])[1] - text_rect(&lines[0])[3];
    assert!(next.abs() < 0.5, "{next}");
    // Each line is laid out exactly as plain Note text always was: references as links.
    let reference = drawn_line(cx, &o, "1. nor this, see Gen 32:24");
    for s in styles_of(&reference, "Gen 32:24") {
        assert_eq!(s.role, obs_layout::ColorRole::Link);
    }
    pane::close(cx, o);
}

/// The text of the card being edited.
fn edited(cx: &mut TestAppContext, o: &Open) -> String {
    card_editor(cx, o).map(|(t, _)| t).unwrap_or_default()
}

/// Paste `text` into whatever has the keyboard (the egui tests push it as one Text event).
fn paste(cx: &mut TestAppContext, o: &Open, text: &str) {
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.to_string()));
    pane::press(cx, o, "secondary-v");
}

/// A Note on `passage` with `body`, TB's Tab closed (room for the Notes Tool), its card's text
/// clicked: the editor has the keyboard.
fn edit_note(cx: &mut TestAppContext, o: &Open, passage: &str, body: &str) -> String {
    let id = note(cx, o, passage, body);
    run(cx, o, "tab.close", json!({ "tab": o.tab.0 }));
    open_notes(cx, o);
    let label = body_label(cx, o, &id);
    pane::click_label(cx, o, &label);
    settle_notes(cx, o);
    assert!(field_has_keyboard(cx, o));
    id
}

/// The Note editor (#186): Ctrl+B and the toolbar format the text, Enter continues a list,
/// the field's own undo takes each change back, the keys stay in the field, and the saves of
/// the editing pass are one Annotation edit that Edit → Undo takes back.
#[gpui_kit::test]
fn the_note_editor_formats_with_shortcuts_and_its_toolbar_and_undoes(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-editor");
    let id = edit_note(cx, &o, "Gen 32:24", "wrestled until dawn");
    // Ctrl+B on the whole text.
    pane::press(cx, &o, "secondary-a");
    pane::press(cx, &o, "secondary-b");
    assert_eq!(edited(cx, &o), "**wrestled until dawn**");
    // The field's undo takes it back, and redo puts it again.
    pane::press(cx, &o, "secondary-z");
    assert_eq!(edited(cx, &o), "wrestled until dawn");
    pane::press(cx, &o, "secondary-shift-z");
    assert_eq!(edited(cx, &o), "**wrestled until dawn**");
    // The toolbar's bulleted list: the editor keeps the keys and stays open.
    pane::click_label(cx, &o, "Bulleted list");
    assert_eq!(edited(cx, &o), "- **wrestled until dawn**");
    assert!(card_editor(cx, &o).is_some(), "still editing");
    assert!(field_has_keyboard(cx, &o), "the field kept the keys");
    // Enter at the end continues the list.
    let end = if cfg!(target_os = "macos") {
        "secondary-down"
    } else {
        "secondary-end"
    };
    pane::press(cx, &o, end);
    pane::press(cx, &o, "enter");
    pane::type_text(cx, &o, "blessed at Peniel");
    assert_eq!(
        edited(cx, &o),
        "- **wrestled until dawn**\n- blessed at Peniel"
    );
    pane::type_text(cx, &o, ", cf. Gen 32:30");
    assert_eq!(
        edited(cx, &o),
        "- **wrestled until dawn**\n- blessed at Peniel, cf. Gen 32:30"
    );
    // Ctrl+Enter ends editing: saved.
    pane::press(cx, &o, "secondary-enter");
    settle_notes(cx, &o);
    assert!(card_editor(cx, &o).is_none());
    assert_eq!(
        saved(cx, &o, &id),
        "- **wrestled until dawn**\n- blessed at Peniel, cf. Gen 32:30"
    );
    // Edit → Undo takes the whole pass back as one Annotation edit; Redo puts it again.
    run(cx, &o, "edit.undo", json!({}));
    assert_eq!(saved(cx, &o, &id), "wrestled until dawn");
    run(cx, &o, "edit.redo", json!({}));
    assert_eq!(
        saved(cx, &o, &id),
        "- **wrestled until dawn**\n- blessed at Peniel, cf. Gen 32:30"
    );
    pane::close(cx, o);
}

/// A card's Note is saved as typed (#186 review): white space is CommonMark, so none of it is
/// trimmed or normalized, and undo and redo give the same bytes back.
#[gpui_kit::test]
fn a_card_edit_saves_its_text_byte_for_byte(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-editor-verbatim");
    let id = edit_note(cx, &o, "Gen 32:24", "wrestled");
    pane::press(cx, &o, "secondary-a");
    let typed = "\n    **code, not bold**  \n\n\t``faith\n hope``  \n";
    paste(cx, &o, typed);
    pane::press(cx, &o, "secondary-enter");
    settle_notes(cx, &o);
    assert!(card_editor(cx, &o).is_none());
    assert_eq!(saved(cx, &o, &id), typed);
    run(cx, &o, "edit.undo", json!({}));
    assert_eq!(saved(cx, &o, &id), "wrestled");
    run(cx, &o, "edit.redo", json!({}));
    assert_eq!(saved(cx, &o, &id), typed);
    pane::close(cx, o);
}

/// The Note editor's link button (#186) makes no link across lines: `[faith\nhope](…)` would
/// show as typed, since a Note's link ends with its line. On one line it links.
#[gpui_kit::test]
fn the_note_editor_link_button_does_not_link_across_lines(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-editor-link");
    edit_note(cx, &o, "Rom 5:8", "faith\nhope");
    // Both lines selected: the link button does nothing, and the editor stays open.
    pane::press(cx, &o, "secondary-a");
    pane::click_label(cx, &o, "Link");
    assert_eq!(edited(cx, &o), "faith\nhope");
    assert!(card_editor(cx, &o).is_some(), "still editing");
    // The cursor on one line: it links there.
    let end = if cfg!(target_os = "macos") {
        "secondary-down"
    } else {
        "secondary-end"
    };
    pane::press(cx, &o, end);
    pane::click_label(cx, &o, "Link");
    assert_eq!(edited(cx, &o), "faith\nhope[](<>)");
    pane::close(cx, o);
}

/// The Note editor's toolbar works from the keyboard (#186 review): Shift+Tab from the field
/// reaches its buttons without ending the card's editing pass, Enter presses one and gives the
/// keys back to the field, and moving the keys past the toolbar ends the pass, saved.
#[gpui_kit::test]
fn the_note_editor_toolbar_is_reached_with_the_keyboard_and_keeps_the_card_editing(
    cx: &mut TestAppContext,
) {
    let o = open_tb(cx, "notes-editor-keyboard");
    let id = edit_note(cx, &o, "Rom 5:8", "faith");
    pane::press(cx, &o, "secondary-a");
    // Back past the link button to the quote button: still editing, the keys on the toolbar.
    for want in ["Link", "“”"] {
        pane::press(cx, &o, "shift-tab");
        assert!(card_editor(cx, &o).is_some(), "still editing");
        assert_eq!(
            pane::focused_label(cx, &o).as_deref(),
            Some(want),
            "the keys are on the toolbar"
        );
    }
    // Enter presses it: the quote is made and the field has the keys again.
    pane::press(cx, &o, "enter");
    assert_eq!(edited(cx, &o), "> faith");
    assert!(card_editor(cx, &o).is_some(), "still editing");
    assert!(field_has_keyboard(cx, &o), "the field has the keys back");
    // Past the whole toolbar (seven buttons) and out: the pass ends, saved.
    for _ in 0..8 {
        pane::press(cx, &o, "shift-tab");
    }
    settle_notes(cx, &o);
    assert!(card_editor(cx, &o).is_none(), "editing ended");
    assert_eq!(saved(cx, &o, &id), "> faith");
    pane::close(cx, o);
}

/// (label, disabled, description) of the editor's toolbar buttons named `named`.
fn toolbar_buttons(
    cx: &mut TestAppContext,
    o: &Open,
    named: &[&str],
) -> Vec<(String, bool, Option<String>)> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .filter(|e| e.role() == Some(gpui_kit::Role::Button))
            .filter(|e| {
                e.path()
                    .iter()
                    .any(|p| format!("{p:?}").contains("note-editor"))
            })
            .filter_map(|e| {
                let label = e.label()?.to_string();
                named.contains(&label.as_str()).then(|| {
                    (
                        label,
                        e.disabled() == Some(true),
                        e.description().map(str::to_string),
                    )
                })
            })
            .collect()
    })
    .unwrap()
}

/// The Note editor's list, quote and heading buttons (#186 review) are off while they would
/// put a block boundary inside a code span or link over lines, saying why to the pointer and
/// to a screen reader, and the Note keeps its bytes; bold over lines is cut so each line keeps
/// it.
#[gpui_kit::test]
fn the_note_editor_buttons_are_off_over_a_code_span_or_link_across_lines_or_partly_selected(
    cx: &mut TestAppContext,
) {
    let o = open_tb(cx, "notes-editor-span-lines");
    let body = "` a\nb ` and [x\ny](<https://example.org/?q=\\&amp;>)";
    edit_note(cx, &o, "Rom 5:8", body);
    pane::press(cx, &o, "secondary-a");
    // The whole Note: a mark on each line, or a block of its own, would cut the code span and
    // the link at their line breaks.
    let cutting = ["B", "I", "H", "Bulleted list", "1.", "“”"];
    let off = toolbar_buttons(cx, &o, &cutting);
    assert_eq!(off.len(), 6, "{off:?}");
    const SPAN_ACROSS_LINES: &str = "Selection has a code span or link that crosses lines";
    for (label, disabled, description) in &off {
        assert!(disabled, "{label}");
        assert_eq!(description.as_deref(), Some(SPAN_ACROSS_LINES), "{label}");
    }
    for b in ["Bulleted list", "1.", "“”", "H", "B", "I"] {
        pane::press(cx, &o, "secondary-a");
        pane::click_label(cx, &o, b);
        assert_eq!(edited(cx, &o), body, "{b}");
    }
    for key in ["secondary-b", "secondary-i"] {
        pane::press(cx, &o, "secondary-a");
        pane::press(cx, &o, key);
        assert_eq!(edited(cx, &o), body, "{key}");
    }
    // The selection ending inside the link (before its `)`): every button is off.
    pane::press(cx, &o, "secondary-a");
    pane::press(cx, &o, "shift-left");
    let every = ["B", "I", "H", "Bulleted list", "1.", "“”", "Link"];
    let off = toolbar_buttons(cx, &o, &every);
    assert_eq!(off.len(), 7, "{off:?}");
    const PARTLY_COVERS_SPAN: &str = "Selection partly covers a code span or link";
    for (label, disabled, description) in &off {
        assert!(disabled, "{label}");
        assert_eq!(description.as_deref(), Some(PARTLY_COVERS_SPAN), "{label}");
    }
    for key in ["secondary-b", "secondary-i"] {
        pane::press(cx, &o, "secondary-a");
        pane::press(cx, &o, "shift-left");
        pane::press(cx, &o, key);
        assert_eq!(edited(cx, &o), body, "{key}");
    }
    assert!(card_editor(cx, &o).is_some(), "still editing");
    // Bold over lines: the buttons are on, and each line keeps it.
    pane::press(cx, &o, "secondary-a");
    paste(cx, &o, "**faith\nhope**");
    pane::press(cx, &o, "secondary-a");
    let on = toolbar_buttons(cx, &o, &cutting);
    assert_eq!(on.len(), 6, "{on:?}");
    for (label, disabled, description) in on {
        assert!(!disabled, "{label}");
        assert!(
            ![SPAN_ACROSS_LINES, PARTLY_COVERS_SPAN]
                .contains(&description.as_deref().unwrap_or_default()),
            "{label}"
        );
    }
    pane::click_label(cx, &o, "Bulleted list");
    assert_eq!(edited(cx, &o), "- **faith**\n- **hope**");
    pane::close(cx, o);
}

#[gpui_kit::test]
fn the_note_editor_buttons_are_off_in_a_block_that_is_not_simple(cx: &mut TestAppContext) {
    // Review repro (#186): the item's text is indented code showing `**faith**` as typed; a
    // `1. ` marker in its place would make it bold `faith`.
    let o = open_tb(cx, "notes-editor-code-block");
    let body = "-     **faith**";
    edit_note(cx, &o, "Rom 5:8", body);
    pane::press(cx, &o, "secondary-a");
    const FORMAT_NOT_HERE: &str = "This formatting can't be applied here";
    let every = ["B", "I", "H", "Bulleted list", "1.", "“”", "Link"];
    let off = toolbar_buttons(cx, &o, &every);
    assert_eq!(off.len(), 7, "{off:?}");
    for (label, disabled, description) in &off {
        assert!(disabled, "{label}");
        assert_eq!(description.as_deref(), Some(FORMAT_NOT_HERE), "{label}");
    }
    for b in ["1.", "Bulleted list", "“”", "H"] {
        pane::press(cx, &o, "secondary-a");
        pane::click_label(cx, &o, b);
        assert_eq!(edited(cx, &o), body, "{b}");
    }
    for key in ["secondary-b", "secondary-i"] {
        pane::press(cx, &o, "secondary-a");
        pane::press(cx, &o, key);
        assert_eq!(edited(cx, &o), body, "{key}");
    }
    // What the card shows is still the code, as typed.
    let line = obs_model::parse_note_text(&edited(cx, &o)).remove(0);
    assert_eq!((line.text.as_str(), line.marks.len()), ("**faith**", 0));
    pane::close(cx, o);
}

/// The bundled Interface font (egui's Ubuntu Light, the chrome's face): the one before the
/// report's monospace face in [`obs_ui_gpui::bundled_fonts`].
fn interface_face() -> obs_fonts::FaceId {
    let fonts = obs_ui_gpui::bundled_fonts();
    let interface = fonts[fonts.len() - 2].to_vec();
    obs_fonts::load_user_face(std::sync::Arc::new(interface), 0).unwrap()
}

/// The Notes Tool's text symbols are in the chrome font; its eye, pencil and warning are icons
/// (#220).
#[test]
fn the_notes_symbols_are_in_the_chrome_fonts() {
    let id = interface_face();
    let face = obs_fonts::face(id).unwrap();
    let missing: Vec<char> = "…“”".chars().filter(|c| !face.covers(*c)).collect();
    obs_fonts::unload_user_face(id);
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn the_note_editor_symbols_are_in_the_chrome_fonts_and_bullets_in_the_reading_font() {
    let id = interface_face();
    let chrome = obs_fonts::face(id).unwrap();
    let missing: Vec<char> = "“”".chars().filter(|c| !chrome.covers(*c)).collect();
    obs_fonts::unload_user_face(id);
    assert!(missing.is_empty(), "{missing:?}");
    let face = obs_fonts::face(obs_fonts::FaceId::Regular).unwrap();
    for c in ['•', '○', '–'] {
        assert!(face.covers(c), "{c}");
    }
}

/// Where the visible element or text `label` is drawn (its bounds), inside `within`.
fn drawn_in(cx: &mut TestAppContext, o: &Open, label: &str, within: m::Rect) -> m::Rect {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        let texts = gpui_base::test_support::texts(window)
            .into_iter()
            .filter(|t| t.visible() && t.text() == label)
            .map(|t| m::rect(&t.bounds()));
        let labelled = window
            .elements()
            .into_iter()
            .filter(|e| e.visible() && e.label() == Some(label))
            .map(|e| m::rect(&e.bounds()));
        texts
            .chain(labelled)
            .find(|r| m::contains(within, m::center(*r)))
            .unwrap_or_else(|| panic!("{label:?} is not drawn in {within:?}"))
    })
    .unwrap()
}

/// `a` and `b` do not touch: a gap between them that reads as one (the egui `assert_apart`).
fn assert_apart(a: (m::Rect, &str), b: (m::Rect, &str), what: &str) {
    let gap = obs_ui_gpui::tokens::space::XS - 0.5;
    let apart =
        a.0[2] + gap <= b.0[0] || b.0[2] + gap <= a.0[0] || a.0[3] <= b.0[1] || b.0[3] <= a.0[1];
    assert!(apart, "{what}: {a:?} and {b:?} touch or overlap");
}

/// The Notes Tab's Panel, from its tab's left edge to the window's right edge (the Notes Tab
/// opens in a Panel on the right).
fn notes_page(cx: &mut TestAppContext, o: &Open, window_w: f32) -> m::Rect {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .find(|e| e.label() == Some("Notes") && e.role() == Some(gpui_kit::Role::Tab))
            .map(|e| {
                let b = m::rect(&e.bounds());
                [b[0], b[1], window_w, 800.0]
            })
    })
    .unwrap()
    .expect("the Notes Tab is drawn")
}

/// Ports `panel_fit_tests.rs::notes_header_and_cards_fit_a_side_panel` (SETUP-2): in a
/// narrow Panel the Notes Tab's order switch and count, and a card's reference, Notebook and
/// menu, are apart and within the Panel; its empty state wraps within it too. (The egui case
/// opens Notes in the default arrangement's side Panel; here the window is 690 points wide,
/// TB and Notes side by side, as `tests/gpui/library.rs` narrows its Panel.)
#[gpui_kit::test]
fn notes_header_and_cards_fit_a_side_panel(cx: &mut TestAppContext) {
    let (mut session, lab) = support::session("notes-side-panel");
    support::add_resource(
        &mut session,
        &lab,
        &support::numbered_bible("test-bible", "Test Bible", "TB", false),
    );
    session.appearance.reduce_motion = true;
    let window_w = 690.0;
    let o = pane::open_session_in(
        cx,
        session,
        lab,
        "test-bible",
        "Gen 30:1",
        (window_w, 800.0),
    );
    open_notes(cx, &o);
    // Empty: the message wraps within the Panel.
    let message = cx
        .update_window(o.handle, |_, window, _| {
            window
                .elements()
                .into_iter()
                .filter(|e| {
                    e.label()
                        .is_some_and(|l| l.starts_with("No Notes or Highlights yet"))
                })
                .map(|e| m::rect(&e.bounds()))
                .next()
        })
        .unwrap()
        .expect("the empty state's message");
    assert!(
        message[2] <= window_w + 0.5,
        "{message:?} spills out of the window"
    );
    // With a Note.
    note(cx, &o, "Gen 1:1", "Beginnings: before all things.");
    settle_notes(cx, &o);
    let page = notes_page(cx, &o, window_w);
    let modified = drawn_in(cx, &o, "Last modified", page);
    let count = drawn_in(cx, &o, "1 Annotation", page);
    assert_apart(
        (modified, "Last modified"),
        (count, "1 Annotation"),
        "header",
    );
    let reference = drawn_in(cx, &o, "Genesis 1:1", page);
    let notebook = drawn_in(
        cx,
        &o,
        "My Notebook",
        [page[0] + 100.0, page[1], page[2], page[3]],
    );
    assert_apart(
        (reference, "Genesis 1:1"),
        (notebook, "My Notebook"),
        "card",
    );
    let menu = drawn_in(cx, &o, obs_ui_gpui::notes::NOTE_MENU, page);
    assert_apart((reference, "Genesis 1:1"), (menu, "…"), "card");
    assert_apart((notebook, "My Notebook"), (menu, "…"), "card");
    for (r, what) in [
        (modified, "Last modified"),
        (count, "1 Annotation"),
        (reference, "Genesis 1:1"),
        (notebook, "My Notebook"),
        (menu, "…"),
    ] {
        assert!(
            r[2] <= page[2] + 0.5,
            "{what} {r:?} spills out of the Panel {page:?}"
        );
    }
    pane::close(cx, o);
}

/// The Notes parts of `pane_states_tests.rs` (#223): the empty Notes Tool says how to fill it
/// with one Button, Open the Library, which opens it (the gallery's "Notes: empty" state, and
/// `no_tab_is_blank_in_an_empty_library` for the Notes Tab); a Notebook with nothing in it
/// offers Show every Notebook, and a filter that hides every card offers Clear the filter.
#[gpui_kit::test]
fn the_empty_notes_tool_says_how_to_fill_it(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-empty-states");
    let notes = open_notes(cx, &o);
    assert!(shows(cx, &o, "Open the Library"), "{:?}", texts(cx, &o));
    assert!(
        texts(cx, &o)
            .iter()
            .any(|t| t.starts_with("No Notes or Highlights yet")),
        "never blank"
    );
    pane::click_label(cx, &o, "Open the Library");
    let library = o.shell.read_with(cx, |s, _| {
        s.session()
            .workspace
            .focused()
            .and_then(|t| s.session().workspace.tab(t))
            .map(|t| t.kind.clone())
    });
    assert_eq!(library, Some(TabKind::Library));
    // A Notebook of its own, empty.
    run(cx, &o, "notebook.create", json!({ "name": "Study" }));
    run(cx, &o, "tool.notes", json!({}));
    settle_notes(cx, &o);
    pane::click_label(cx, &o, "Study");
    settle_notes(cx, &o);
    assert!(
        shows(cx, &o, "This Notebook is empty."),
        "{:?}",
        texts(cx, &o)
    );
    pane::click_label(cx, &o, "Show every Notebook");
    let filter = o
        .shell
        .read_with(cx, |s, _| s.session().notes.filter.clone());
    assert_eq!(filter, obs_engine::NotesFilter::All);
    // A filter that hides every card.
    note(cx, &o, "Gen 31:49", "The heap");
    o.shell.update(cx, |s, cx| {
        s.set_tab_filter(notes, "zzyzx");
        cx.notify();
    });
    settle_notes(cx, &o);
    assert!(
        shows(cx, &o, "Nothing matches the filter."),
        "{:?}",
        texts(cx, &o)
    );
    pane::click_label(cx, &o, "Clear the filter");
    settle_notes(cx, &o);
    assert_eq!(
        o.shell
            .read_with(cx, |s, _| s.tab_filter(notes).to_string()),
        ""
    );
    assert!(shows(cx, &o, "Genesis 31:49"));
    pane::close(cx, o);
}

/// The Notes Tool asks for frames only while its text waits for a layout worker, or a card's
/// autosave or retry is due (a timer, not frames): once laid out and saved, the frames GPUI
/// schedules stop, editing or not.
#[gpui_kit::test]
fn the_notes_tool_asks_for_no_frames_once_its_text_is_laid_out(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-idle");
    let id = note(cx, &o, "Gen 31:49", "## The heap\n- of witness, Gen 31:48");
    open_notes(cx, &o);
    pane::scheduled_frames(cx, &o);
    // Editing, a change typed: the autosave's timer saves it, then nothing more is asked.
    retype(cx, &o, &id, "Galeed");
    pane::scheduled_frames(cx, &o);
    autosave_passes(cx, &o);
    assert_eq!(saved(cx, &o, &id), "Galeed");
    pane::scheduled_frames(cx, &o);
    pane::close(cx, o);
}

/// Cards scrolled into view are laid out by the list after the view's `render` (in its
/// layout): while their lines wait for a layout worker they ask for a frame, as egui asks for
/// a repaint wherever a line is missing, so they never stay faint bars in an idle window.
#[gpui_kit::test]
fn cards_scrolled_into_view_ask_for_a_frame_while_their_lines_wait(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-scrolled-in");
    many_notes(cx, &o, 40);
    open_notes(cx, &o);
    pane::scheduled_frames(cx, &o);
    let (first, at) = view(cx, &o).read_with(cx, |v, _| {
        let c = &v.drawn()[0];
        (c.id.clone(), c.bounds.borrow().expect("drawn").center())
    });
    // The wheel over the cards, and one frame drawn: the cards further down are laid out.
    cx.update_window(o.handle, |_, window, cx| {
        window.pointer_move(at, cx);
        window.dispatch_event(
            gpui_kit::InputEvent::to_platform_input(gpui_kit::ScrollEvent {
                position: at,
                delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(-1500.0))),
                modifiers: Modifiers::default(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: Default::default(),
            }),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    let (scrolled, pending) = view(cx, &o).read_with(cx, |v, _| {
        (v.drawn().iter().all(|c| c.id != first), v.has_pending())
    });
    assert!(scrolled, "the wheel scrolled the first card away");
    assert!(pending, "the new cards' lines wait for a layout worker");
    let asked = cx
        .update_window(o.handle, |_, window, cx| window.simulate_next_frame(cx))
        .unwrap();
    assert!(
        asked > 0,
        "no frame asked for while the new cards' lines wait"
    );
    // Laid out, it asks for nothing more.
    settle_notes(cx, &o);
    pane::scheduled_frames(cx, &o);
    pane::close(cx, o);
}

/// The Notes cards' part of `page_tone_tests.rs::every_reading_surface_follows_the_theme_with_page_tone_auto`
/// (#240): with Page tone Auto, the cards are on the Paper page in Light and on the Dark page
/// in Dark (their text is laid out in the same tone's colours, `palette_for`).
#[gpui_kit::test]
fn every_reading_surface_follows_the_theme_with_page_tone_auto(cx: &mut TestAppContext) {
    use obs_reading::TonePalette;
    let o = open_tb(cx, "notes-page-tone");
    note(cx, &o, "Gen 1:1", "In the beginning");
    open_notes(cx, &o);
    for (theme, palette) in [("light", TonePalette::PAPER), ("dark", TonePalette::DARK)] {
        run(cx, &o, "view.theme", json!({ "value": theme }));
        settle_notes(cx, &o);
        let pages: Vec<obs_engine::Rgb> =
            view(cx, &o).read_with(cx, |v, _| v.drawn().iter().map(|c| c.page).collect());
        assert!(!pages.is_empty(), "{theme}: no card drawn");
        assert!(
            pages.iter().all(|p| *p == palette.page),
            "notes-cards ({theme}): {pages:?} vs {:?}",
            palette.page
        );
    }
    pane::close(cx, o);
}

/// The card menu's Move to selected text… (the keyboard and click way of the drag of #216):
/// with text selected in a Bible, it asks with the Move Note box; Move re-anchors the Note
/// there (undo moves it back); with nothing selected it is off.
#[gpui_kit::test]
fn move_to_selected_text_asks_then_moves_the_note(cx: &mut TestAppContext) {
    let o = open_tb(cx, "notes-move-to-selected");
    let id = note(cx, &o, "Gen 31:49", "Mizpah");
    open_notes(cx, &o);
    // Nothing selected: off.
    pane::click_label(cx, &o, obs_ui_gpui::notes::NOTE_MENU);
    let off = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .find(|e| e.label() == Some(obs_ui_gpui::notes::MOVE_TO_SELECTED))
                .and_then(|e| e.disabled())
        })
        .unwrap();
    assert_eq!(off, Some(true));
    pane::press(cx, &o, "escape");
    // A Verse of TB selected.
    pane::settle(cx, &o);
    o.pane.update(cx, |p, cx| {
        let doc = std::sync::Arc::clone(&p.view().doc);
        let sel = obs_ui_gpui::reading::verse_selection(&doc, Verse::new(Book::Genesis, 30, 2));
        p.view_mut().selection = sel;
        cx.notify();
    });
    pane::frames(cx, o.handle, 2);
    pane::click_label(cx, &o, obs_ui_gpui::notes::NOTE_MENU);
    pane::click_label(cx, &o, obs_ui_gpui::notes::MOVE_TO_SELECTED);
    let asked = o.shell.read_with(cx, |s, _| {
        s.reanchor().map(|r| (r.from.clone(), r.to.clone()))
    });
    let (from, to) = asked.expect("the Move Note box asks");
    assert_eq!(from, "Genesis 31:49");
    assert!(to.starts_with("Genesis 30:2"), "{to}");
    let question = format!("Move this Note from {from} to {to}?");
    assert!(shows(cx, &o, &question), "{:?}", texts(cx, &o));
    pane::click_label(cx, &o, "Move");
    let anchor = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.session()
                .annotation(&id)
                .unwrap()
                .anchor
                .and_then(|a| a.passage())
        })
    };
    assert_eq!(
        anchor(cx).map(|p| p.start()),
        Some(Verse::new(Book::Genesis, 30, 2)),
        "moved there"
    );
    let toast = o.shell.read_with(cx, |s, _| s.toast().map(str::to_string));
    assert!(
        toast
            .as_deref()
            .is_some_and(|t| t.starts_with(&format!("Moved the Note to {to}."))),
        "{toast:?}"
    );
    pane::press(cx, &o, "secondary-z");
    assert_eq!(
        anchor(cx).map(|p| p.start()),
        Some(Verse::new(Book::Genesis, 31, 49)),
        "undo moves it back"
    );
    pane::close(cx, o);
}

/// New (#137: egui's `zoom_factor` draws the whole window's points larger, the Notes Tool's
/// cards and their text with them; `text_size_tests::interface_size_scales_the_chrome_survives_a_restart_and_text_keys_never_change_it`
/// checks the zoom): at Larger a card's Note text and quote are laid out at the Text size times
/// the zoom.
#[gpui_kit::test]
fn the_interface_size_scales_a_notes_card_text(cx: &mut TestAppContext) {
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    let o = open_tb(cx, "notes-interface-size");
    note(cx, &o, "Gen 30:1", "Rachel envied her sister");
    open_notes(cx, &o);
    let line = |cx: &mut TestAppContext| {
        settle_notes(cx, &o);
        support::shortest_snippet()
    };
    let before = line(cx);
    assert!(before < 100.0, "a line of a card's text: {before}");
    run(cx, &o, "view.interface_size", json!({ "value": "larger" }));
    support::near_scaled(line(cx), before * zoom, "a line of the card's text");
    pane::close(cx, o);
}
