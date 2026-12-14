//! Editing a Note in place in its Note margin card on GPUI (#513), as the egui margin does
//! (`crates/ui-egui/src/shell/note_margin.rs`, "Editing in place"): a click on an expanded
//! card's text edits it with the Note editor, which saves as you type, when it loses the keys
//! and on Ctrl+Enter or Esc; one Note is edited at a time, in a margin or in the Notes Tool,
//! and its text typed so far moves with it. The tests named as egui's port
//! `crates/ui-egui/src/note_margin_tests.rs`, on the egui tests' TB (Genesis 30–33).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use crate::support::{self, Driver as _};

use gpui_kit::{
    AppContext as _, Bounds, Entity, InputEvent as _, Pixels, Point, Role, TestAppContext,
    VisualTestContext, point, px, size,
};
use obs_engine::TabId;
use obs_reading::DocPos;
use obs_scripture::{Book, Verse};
use obs_ui_gpui::note_editor::FIELD_NAME;
use obs_ui_gpui::notes::{AUTOSAVE_SECS, EditPlace};
use obs_ui_gpui::reading::ReadingPane;
use serde_json::json;
use support::pane::{self, Open};

/// TB at Genesis 30:1 in a wide window, its window active (GPUI tells focus changes only in the
/// active window).
fn open_tb(cx: &mut TestAppContext, name: &str) -> Open {
    let o = pane::open(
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
    );
    VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(1400.0), px(900.0)));
    activate(cx, &o);
    pane::settle(cx, &o);
    o
}

fn activate(cx: &mut TestAppContext, o: &Open) {
    cx.update_window(o.handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
}

/// A Note on the whole of Genesis 30:`verse` of TB, made from its selection (so TB draws its
/// marker in the text, and another Bible beside its verse number).
fn note_at(cx: &mut TestAppContext, o: &Open, verse: u16, body: &str) -> String {
    let mut note = o.pane.read_with(cx, |p, _| {
        let doc = &p.view().doc;
        let (unit, byte) = doc
            .verse_position(Verse::new(Book::Genesis, 30, verse))
            .unwrap();
        let range = doc.verse_range_at(unit, byte).unwrap();
        let selection = obs_reading::Selection {
            anchor: DocPos {
                unit,
                byte: range.start,
            },
            head: DocPos {
                unit,
                byte: range.end,
            },
            granularity: Default::default(),
        };
        obs_ui_gpui::annotate::selection_params(doc, &selection).unwrap()
    });
    note["body"] = json!(body);
    let id = o.shell.update(cx, |s, cx| {
        let out = s.run("annotation.note", &note).expect("a Note");
        cx.notify();
        out["id"].as_str().unwrap().to_string()
    });
    cx.run_until_parked();
    pane::frames(cx, o.handle, 2);
    id
}

fn margin(cx: &mut TestAppContext, o: &Open, tab: TabId) {
    pane::run(
        cx,
        o,
        "view.note_display",
        json!({ "tab": tab.0, "value": "margin" }),
    );
}

/// Frames until `pane` (not only the Open's) has settled.
fn settle_pane(cx: &mut TestAppContext, o: &Open, pane: &Entity<ReadingPane>) {
    pane::settle(cx, o);
    for _ in 0..400 {
        if pane.read_with(cx, |p, _| {
            !p.view().has_pending()
                && !p.view().is_gliding()
                && !(p.note_margin_bounds().is_some() && p.margin_layout_pending())
        }) {
            pane::frames(cx, o.handle, 1);
            return;
        }
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the pane never settled");
}

/// The control named `label` drawn in `pane`'s Note margin.
fn in_margin(
    cx: &mut TestAppContext,
    o: &Open,
    pane: &Entity<ReadingPane>,
    label: &str,
) -> Option<Bounds<Pixels>> {
    let column = pane.read_with(cx, |p, _| p.note_margin_bounds())?;
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .iter()
            .find(|e| {
                e.visible() && e.label() == Some(label) && column.contains(&e.bounds().center())
            })
            .map(|e| e.bounds())
    })
    .unwrap()
}

/// A click on the control named `label` in `pane`'s Note margin.
fn click_in_margin(cx: &mut TestAppContext, o: &Open, pane: &Entity<ReadingPane>, label: &str) {
    let at = in_margin(cx, o, pane, label)
        .unwrap_or_else(|| panic!("no {label:?} in the margin: {:?}", pane::labels(cx, o)))
        .center();
    pane::click(cx, o, at);
    settle_pane(cx, o, pane);
}

/// The card being edited: its Note, where, and its text.
fn edit(cx: &mut TestAppContext, o: &Open) -> Option<(String, EditPlace, String)> {
    o.shell.read_with(cx, |s, _| {
        s.card_edit()
            .map(|e| (e.id.clone(), e.place, e.text.clone()))
    })
}

fn saved(cx: &mut TestAppContext, o: &Open, id: &str) -> String {
    o.shell.read_with(cx, |s, _| {
        s.session().annotation(id).unwrap().body().to_string()
    })
}

fn field_has_keyboard(cx: &mut TestAppContext, o: &Open) -> bool {
    pane::focused_label(cx, o).as_deref() == Some(FIELD_NAME)
}

/// The time an autosave waits, passed on the executor's clock.
fn autosave_passes(cx: &mut TestAppContext, o: &Open) {
    cx.executor()
        .advance_clock(Duration::from_secs_f64(AUTOSAVE_SECS + 0.2));
    cx.run_until_parked();
    pane::frames(cx, o.handle, 3);
}

/// One Note in TB's margin, its card expanded and then its text clicked: its editor has the
/// keys.
fn edit_in_margin(cx: &mut TestAppContext, name: &str, body: &str) -> (Open, String) {
    let o = open_tb(cx, name);
    let id = note_at(cx, &o, 2, body);
    margin(cx, &o, o.tab);
    let label = format!("Note: {}", body.lines().next().unwrap());
    let tb = o.pane.clone();
    click_in_margin(cx, &o, &tb, &label);
    assert!(pane::shows(cx, &o, "Collapse Note"), "the card expanded");
    click_in_margin(cx, &o, &tb, &label);
    assert_eq!(
        edit(cx, &o).map(|(id, place, _)| (id, place)),
        Some((id.clone(), EditPlace::Margin(o.tab))),
        "a click on the expanded card's text edits it in place"
    );
    assert!(
        field_has_keyboard(cx, &o),
        "the editor has the keys: {:?}",
        pane::focused_label(cx, &o)
    );
    (o, id)
}

/// TB and PB side by side at Genesis 30:1, both in Margin mode, with one Note on Genesis 30:2:
/// the Open, the Note, PB's Tab and pane.
fn two_margins(cx: &mut TestAppContext, name: &str) -> (Open, String, TabId, Entity<ReadingPane>) {
    let o = pane::open(
        cx,
        name,
        &[
            support::numbered_bible("test-bible", "Test Bible", "TB", false),
            support::numbered_bible("parallel", "Parallel Bible", "PB", false),
        ],
        "test-bible",
        "Gen 30:1",
    );
    VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(1800.0), px(1000.0)));
    activate(cx, &o);
    let id = note_at(cx, &o, 2, "No condemnation.");
    pane::run(
        cx,
        &o,
        "resource.open",
        json!({ "id": "parallel", "split": true }),
    );
    let (pb, parallel) = o.shell.read_with(cx, |s, _| {
        let tab = s
            .session()
            .workspace
            .tabs()
            .find(|t| t.kind.resource_id() == Some("parallel"))
            .unwrap()
            .id;
        (tab, s.pane(tab).unwrap().clone())
    });
    pane::run(cx, &o, "tab.go", json!({ "tab": pb.0, "text": "Gen 30:1" }));
    margin(cx, &o, o.tab);
    margin(cx, &o, pb);
    settle_pane(cx, &o, &parallel);
    (o, id, pb, parallel)
}

/// Editing a Note in one margin and then in another (or in the same one again) never puts
/// back text from before the last keystrokes, saved or not.
#[gpui_kit::test]
fn editing_a_note_in_another_margin_keeps_its_unsaved_text(cx: &mut TestAppContext) {
    let (o, id, pb, parallel) = two_margins(cx, "margin-edit-transfer");
    let tb = o.tab;
    let tb_pane = o.pane.clone();
    let body = "Note: No condemnation.";
    // Both cards expanded; edit TB's and type, before the autosave.
    click_in_margin(cx, &o, &parallel, body);
    click_in_margin(cx, &o, &tb_pane, body);
    click_in_margin(cx, &o, &tb_pane, body);
    assert!(field_has_keyboard(cx, &o));
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, " Draft.");
    let (_, place, text) = edit(cx, &o).unwrap();
    assert_eq!(place, EditPlace::Margin(tb));
    assert_eq!(text, "No condemnation. Draft.");
    // PB's card: the editor there has the text typed in TB, not yet saved.
    click_in_margin(cx, &o, &parallel, body);
    let (_, place, text) = edit(cx, &o).expect("editing");
    assert_eq!(place, EditPlace::Margin(pb));
    assert_eq!(text, "No condemnation. Draft.");
    assert_eq!(
        saved(cx, &o, &id),
        "No condemnation.",
        "the draft moved, unsaved"
    );
    assert!(
        parallel.read_with(cx, |p, _| p.margin_editor().is_some()),
        "PB's margin has the editor"
    );
    assert!(
        tb_pane.read_with(cx, |p, _| p.margin_editor().is_none()),
        "TB's editor went"
    );
    assert!(field_has_keyboard(cx, &o), "PB's editor has the keys");
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, " More.");
    // Moved back with a stale copy of its text (the margin's, from before the edit): the
    // editor keeps what was typed.
    o.shell.update(cx, |s, cx| {
        s.start_card_edit(&id, "No condemnation.", EditPlace::Margin(tb), cx);
    });
    let (_, place, text) = edit(cx, &o).unwrap();
    assert_eq!(place, EditPlace::Margin(tb));
    assert_eq!(text, "No condemnation. Draft. More.");
    cx.run_until_parked();
    pane::frames(cx, o.handle, 2);
    assert!(field_has_keyboard(cx, &o), "TB's editor has the keys again");
    pane::press(cx, &o, "escape");
    pane::frames(cx, o.handle, 3);
    assert!(edit(cx, &o).is_none());
    assert_eq!(saved(cx, &o, &id), "No condemnation. Draft. More.");
    pane::close(cx, o);
}

/// A margin at its narrowest (`CARD_MIN`) still has room for the whole Note editor: every
/// toolbar button is inside the card, and the last (Link) works. Its Notebook has the longest
/// name allowed: the name is cut short, so the card stays the margin's width and its collapse
/// chevron stays inside it and works.
#[gpui_kit::test]
fn a_note_edited_in_the_narrowest_margin_keeps_every_toolbar_button_in_its_card(
    cx: &mut TestAppContext,
) {
    use obs_reading::note_margin::CARD_MIN;

    let o = open_tb(cx, "margin-edit-narrowest");
    let id = note_at(cx, &o, 2, "No condemnation.");
    o.shell.update(cx, |s, cx| {
        let notebook = s.session().default_notebook().unwrap();
        let longest = "W".repeat(obs_engine::annotations::MAX_NOTEBOOK_NAME);
        s.run(
            "notebook.rename",
            &json!({ "id": notebook.id, "name": longest }),
        )
        .unwrap();
        cx.notify();
    });
    margin(cx, &o, o.tab);
    // Narrow the window until the margin is at its narrowest: past the widest margin, it
    // narrows point for point with the window.
    let mut width = 900.0;
    for _ in 0..6 {
        VisualTestContext::from_window(o.handle, cx).simulate_resize(size(px(width), px(900.0)));
        pane::settle(cx, &o);
        let column = o
            .pane
            .read_with(cx, |p, _| p.note_margin_bounds())
            .expect("a Note margin");
        let w = f32::from(column.size.width);
        if (w - CARD_MIN).abs() < 0.5 {
            break;
        }
        width -= w - CARD_MIN;
    }
    let card = |cx: &mut TestAppContext| {
        o.pane
            .read_with(cx, |p, _| p.margin_cards().first().map(|(_, b)| *b))
            .expect("a margin card")
    };
    assert!((f32::from(card(cx).size.width) - CARD_MIN).abs() < 0.5);
    // Expand it, then edit it.
    let tb = o.pane.clone();
    click_in_margin(cx, &o, &tb, "Note: No condemnation.");
    // The long Notebook name does not widen the open card past the margin, and its collapse
    // chevron is inside it and collapses it.
    let open = card(cx);
    assert!(
        (f32::from(open.size.width) - CARD_MIN).abs() < 0.5,
        "{open:?}"
    );
    let collapse = in_margin(cx, &o, &tb, "Collapse Note").expect("a collapse chevron");
    assert!(contains(open, collapse), "{collapse:?} in {open:?}");
    click_in_margin(cx, &o, &tb, "Collapse Note");
    let closed = card(cx);
    assert!((f32::from(closed.size.width) - CARD_MIN).abs() < 0.5);
    let expand = in_margin(cx, &o, &tb, "Expand Note").expect("an expand chevron");
    assert!(contains(closed, expand), "{expand:?} in {closed:?}");
    click_in_margin(cx, &o, &tb, "Expand Note");
    assert!(pane::shows(cx, &o, "Collapse Note"));
    click_in_margin(cx, &o, &tb, "Note: No condemnation.");
    assert_eq!(edit(cx, &o).map(|(e, _, _)| e), Some(id.clone()));
    let editing = card(cx);
    assert!((f32::from(editing.size.width) - CARD_MIN).abs() < 0.5);
    // The chevron goes while the card is edited, as egui's.
    assert!(in_margin(cx, &o, &tb, "Collapse Note").is_none());
    let every = ["B", "I", "H", "Bulleted list", "1.", "“”", "Link"];
    let room = Bounds::new(editing.origin, size(px(CARD_MIN), editing.size.height));
    for label in every {
        let b = in_margin(cx, &o, &tb, label)
            .unwrap_or_else(|| panic!("no {label} button: {:?}", pane::labels(cx, &o)));
        assert!(
            contains(room, b),
            "{label} at {b:?} is not inside the margin {room:?}"
        );
    }
    click_in_margin(cx, &o, &tb, "Link");
    let (still, _, text) = edit(cx, &o).expect("still editing");
    assert_eq!(still, id);
    assert!(text.contains("[](<>)"), "{text:?}");
    pane::close(cx, o);
}

fn contains(outer: Bounds<Pixels>, inner: Bounds<Pixels>) -> bool {
    let slack = px(0.5);
    inner.left() >= outer.left() - slack
        && inner.right() <= outer.right() + slack
        && inner.top() >= outer.top() - slack
        && inner.bottom() <= outer.bottom() + slack
}

/// A margin card being edited saves a moment after the last keystroke, keeping its editor and
/// the keys.
#[gpui_kit::test]
fn a_note_edited_in_its_margin_card_saves_as_you_type(cx: &mut TestAppContext) {
    let (o, id) = edit_in_margin(cx, "margin-edit-autosave", "First line");
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, ", typed");
    assert_eq!(saved(cx, &o, &id), "First line", "not before the autosave");
    autosave_passes(cx, &o);
    assert_eq!(saved(cx, &o, &id), "First line, typed");
    assert!(edit(cx, &o).is_some(), "the editing pass goes on");
    assert!(field_has_keyboard(cx, &o), "the editor kept the keys");
    pane::close(cx, o);
}

/// A press elsewhere takes the keys from a margin card's editor: it saves and the edit ends.
#[gpui_kit::test]
fn a_note_edited_in_its_margin_card_saves_when_its_editor_loses_the_keys(cx: &mut TestAppContext) {
    let (o, id) = edit_in_margin(cx, "margin-edit-blur", "First line");
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, ", typed");
    let b = o.pane.read_with(cx, |p, _| p.bounds());
    pane::click(
        cx,
        &o,
        point(b.origin.x + px(40.0), b.origin.y + b.size.height - px(40.0)),
    );
    pane::frames(cx, o.handle, 2);
    assert!(edit(cx, &o).is_none(), "the editing pass ended");
    assert_eq!(saved(cx, &o, &id), "First line, typed");
    assert!(o.pane.read_with(cx, |p, _| p.margin_editor().is_none()));
    pane::close(cx, o);
}

/// Ctrl+Enter and Esc each end the edit, saving it, and leave the keys on the card's text
/// (as the Notes Tool's cards do), where Enter edits it again.
#[gpui_kit::test]
fn ctrl_enter_and_esc_in_a_margin_card_s_editor_save_and_end_the_edit(cx: &mut TestAppContext) {
    let (o, id) = edit_in_margin(cx, "margin-edit-keys", "First line");
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, ", once");
    pane::press(cx, &o, "secondary-enter");
    pane::frames(cx, o.handle, 2);
    assert!(edit(cx, &o).is_none(), "Ctrl+Enter ended the edit");
    assert_eq!(saved(cx, &o, &id), "First line, once");
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some("Note: First line, once")
    );
    // Enter on the card's text edits it again; Esc saves it.
    pane::press(cx, &o, "enter");
    pane::frames(cx, o.handle, 2);
    assert_eq!(
        edit(cx, &o).map(|(e, place, _)| (e, place)),
        Some((id.clone(), EditPlace::Margin(o.tab)))
    );
    assert!(field_has_keyboard(cx, &o));
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, ", twice");
    pane::press(cx, &o, "escape");
    pane::frames(cx, o.handle, 2);
    assert!(edit(cx, &o).is_none(), "Esc ended the edit");
    assert_eq!(saved(cx, &o, &id), "First line, once, twice");
    assert_eq!(
        pane::focused_label(cx, &o).as_deref(),
        Some("Note: First line, once, twice")
    );
    pane::close(cx, o);
}

/// One Note is edited at a time, in the margin or in the Notes Tool: the same Note's card in
/// the Notes Tool takes the edit over with its unsaved text, and another Note's card in the
/// margin saves and ends it.
#[gpui_kit::test]
fn one_note_is_edited_at_a_time_between_the_margin_and_the_notes_tool(cx: &mut TestAppContext) {
    let o = open_tb(cx, "margin-edit-one-at-a-time");
    let first = note_at(cx, &o, 2, "First Note");
    let second = note_at(cx, &o, 4, "Second Note");
    margin(cx, &o, o.tab);
    pane::run(cx, &o, "tool.notes", json!({}));
    settle_notes(cx, &o);
    let tb = o.pane.clone();
    click_in_margin(cx, &o, &tb, "Note: First Note");
    click_in_margin(cx, &o, &tb, "Note: First Note");
    assert!(field_has_keyboard(cx, &o));
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, ", drafted");
    // Its card in the Notes Tool takes the edit, with the text typed so far, unsaved.
    let reference = o.shell.read_with(cx, |s, cx| {
        let view = s.notes_view().unwrap();
        let v = view.read(cx);
        v.cards()
            .iter()
            .find(|c| c.annotation.id == first)
            .unwrap()
            .reference
            .clone()
    });
    pane::click_label(cx, &o, &format!("Edit the Note on {reference}"));
    settle_notes(cx, &o);
    let (id, place, text) = edit(cx, &o).expect("editing");
    assert_eq!(
        (id.as_str(), place, text.as_str()),
        (first.as_str(), EditPlace::NotesTool, "First Note, drafted")
    );
    assert_eq!(
        saved(cx, &o, &first),
        "First Note",
        "the draft moved, unsaved"
    );
    assert!(tb.read_with(cx, |p, _| p.margin_editor().is_none()));
    assert!(
        field_has_keyboard(cx, &o),
        "the Notes Tool's editor has the keys"
    );
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, " twice");
    // And back to its margin card, still unsaved.
    click_in_margin(cx, &o, &tb, "Note: First Note");
    let (id, place, text) = edit(cx, &o).expect("editing");
    assert_eq!(
        (id.as_str(), place, text.as_str()),
        (
            first.as_str(),
            EditPlace::Margin(o.tab),
            "First Note, drafted twice"
        )
    );
    assert_eq!(
        saved(cx, &o, &first),
        "First Note",
        "the draft moved, unsaved"
    );
    assert!(
        field_has_keyboard(cx, &o),
        "the margin's editor has the keys"
    );
    // The other Note's card in the margin: the first saves, and the second is edited there.
    click_in_margin(cx, &o, &tb, "Note: Second Note");
    assert!(edit(cx, &o).is_none(), "the first Note's edit ended");
    assert_eq!(saved(cx, &o, &first), "First Note, drafted twice");
    click_in_margin(cx, &o, &tb, "Note: Second Note");
    assert_eq!(
        edit(cx, &o).map(|(id, place, _)| (id, place)),
        Some((second, EditPlace::Margin(o.tab)))
    );
    assert!(field_has_keyboard(cx, &o));
    pane::close(cx, o);
}

/// Frames until the Notes Tool's text is laid out.
fn settle_notes(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..400 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        let busy = o.shell.read_with(cx, |s, cx| {
            s.notes_view().is_some_and(|v| v.read(cx).has_pending())
        });
        if !busy {
            pane::frames(cx, o.handle, 2);
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the Notes Tool never settled");
}

/// The tooltips shown where the pointer rests at `at`.
fn tooltips_at(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>) -> Vec<String> {
    pane::pointer_move(cx, o, at);
    pane::frames(cx, o.handle, 1);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .find_all_by_role(Role::Tooltip)
            .into_iter()
            .filter_map(|e| e.label().map(str::to_string))
            .collect()
    })
    .unwrap()
}

/// A card's text is a button named "Note: …" (egui's), collapsed or expanded; resting the
/// pointer on it says what a click does ("Click to show the whole Note", "Click to edit this
/// Note"), except on a Bible reference in it, which previews its Passage instead.
#[gpui_kit::test]
fn a_margin_card_s_text_says_what_a_click_does(cx: &mut TestAppContext) {
    let o = open_tb(cx, "margin-edit-tips");
    note_at(cx, &o, 2, "See Gen 30:8.");
    margin(cx, &o, o.tab);
    let tb = o.pane.clone();
    let body = "Note: See Gen 30:8.";
    let role = |cx: &mut TestAppContext| {
        cx.update_window(o.handle, |_, window, _| window.find_by_label(body).role())
            .unwrap()
    };
    assert_eq!(role(cx), Some(Role::Button));
    let text = in_margin(cx, &o, &tb, body).unwrap();
    let away_from_link = point(text.right() - px(4.0), text.bottom() - px(4.0));
    assert!(
        tooltips_at(cx, &o, away_from_link)
            .iter()
            .any(|t| t == "Click to show the whole Note"),
        "{:?}",
        pane::labels(cx, &o)
    );
    click_in_margin(cx, &o, &tb, body);
    assert!(pane::shows(cx, &o, "Collapse Note"));
    assert_eq!(role(cx), Some(Role::Button), "expanded, still a button");
    let text = in_margin(cx, &o, &tb, body).unwrap();
    let away_from_link = point(text.right() - px(4.0), text.bottom() - px(4.0));
    assert!(
        tooltips_at(cx, &o, away_from_link)
            .iter()
            .any(|t| t == "Click to edit this Note")
    );
    let link = in_margin(cx, &o, &tb, "Gen 30:8").expect("the reference");
    let tips = tooltips_at(cx, &o, link.center());
    assert!(
        !tips.iter().any(|t| t.starts_with("Click to")),
        "no card tooltip over a reference: {tips:?}"
    );
    pane::close(cx, o);
}

/// Text fields made with the window showing their Tab (#388): a margin card's editor, half
/// typed in the main window, is made again in the floating window its Bible moves to, with the
/// text kept and the edit going on there.
#[gpui_kit::test]
fn a_note_edited_in_its_margin_card_moves_with_its_tab_to_a_floating_window(
    cx: &mut TestAppContext,
) {
    let (o, id) = edit_in_margin(cx, "margin-edit-float", "First line");
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, ", typed");
    pane::run(cx, &o, "tab.float", json!({ "tab": o.tab.0 }));
    let fh = o.shell.read_with(cx, |s, _| {
        let w = s.floating_windows()[0];
        s.floating_window(w).expect("the floating window")
    });
    let field_in = |cx: &mut TestAppContext, handle| {
        cx.update_window(handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .iter()
                .find(|e| e.visible() && e.label() == Some(FIELD_NAME))
                .map(|e| e.bounds().center())
        })
        .unwrap()
    };
    let mut field = None;
    for _ in 0..100 {
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
        field = field_in(cx, fh);
        if field.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let field = field.expect("the editor in the floating window");
    assert_eq!(
        edit(cx, &o).map(|(_, place, text)| (place, text)),
        Some((EditPlace::Margin(o.tab), "First line, typed".to_string())),
        "the edit and its text are kept"
    );
    assert!(
        field_in(cx, o.handle).is_none(),
        "no editor left in the main window"
    );
    cx.update_window(fh, |_, window, cx| {
        window.activate_window();
        window.pointer_move(field, cx);
        window.pointer_down(field, cx);
        window.pointer_up(field, cx);
        window.press("secondary-end", cx);
        window.type_text(" there", cx);
    })
    .unwrap();
    cx.run_until_parked();
    pane::frames(cx, fh, 2);
    assert_eq!(
        edit(cx, &o).map(|(_, _, text)| text).as_deref(),
        Some("First line, typed there"),
        "typed in its window"
    );
    cx.update_window(fh, |_, window, cx| window.press("escape", cx))
        .unwrap();
    cx.run_until_parked();
    pane::frames(cx, o.handle, 2);
    assert!(edit(cx, &o).is_none());
    assert_eq!(saved(cx, &o, &id), "First line, typed there");
    pane::close(cx, o);
}

/// A Note longer than its card's room scrolls inside the card being edited, keeping the caret
/// in view as it moves and as the text grows (egui's text field scrolls its card to the caret).
#[gpui_kit::test]
fn a_long_note_edited_in_its_margin_card_keeps_the_caret_in_view(cx: &mut TestAppContext) {
    let body: Vec<String> = (1..=60).map(|n| format!("Line {n}")).collect();
    let (o, _) = edit_in_margin(cx, "margin-edit-caret", &body.join("\n"));
    let caret_in_card = |cx: &mut TestAppContext| {
        o.pane.read_with(cx, |p, cx| {
            let state = p.margin_editor().unwrap().read(cx).state().read(cx);
            let c = state.cursor();
            let at = state.range_to_bounds(&(c..c)).unwrap();
            let card = p.margin_cards()[0].1;
            assert!(
                card.size.height < px(60.0 * 14.0),
                "the card is shorter than its Note: {card:?}"
            );
            card.contains(&at.center())
        })
    };
    pane::frames(cx, o.handle, 2);
    assert!(caret_in_card(cx), "the caret at the end, in view");
    pane::press(cx, &o, "secondary-home");
    pane::frames(cx, o.handle, 2);
    assert!(caret_in_card(cx), "the caret at the start, in view");
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, "\nLine 61\nLine 62\nLine 63");
    pane::frames(cx, o.handle, 2);
    assert!(caret_in_card(cx), "the caret after the new lines, in view");
    pane::close(cx, o);
}

/// The press and the release of a click as a platform sends them, each followed by what it
/// set off and a frame (`pane::click` sends both in one go, before any of it runs).
fn press_then_release(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>) {
    press_then_release_at(cx, o, at, at);
}

/// A press at `at` and its release at `to`, the pointer moved there with the button down in
/// between, each followed by what it set off and a frame.
fn press_then_release_at(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>, to: Point<Pixels>) {
    use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};
    pane::pointer_move(cx, o, at);
    cx.run_until_parked();
    pane::frames(cx, o.handle, 1);
    let send = |cx: &mut TestAppContext, event: gpui_kit::PlatformInput| {
        cx.update_window(o.handle, |_, window, cx| {
            window.dispatch_event(event, cx);
        })
        .unwrap();
        cx.run_until_parked();
        pane::frames(cx, o.handle, 1);
    };
    send(
        cx,
        MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }
        .to_platform_input(),
    );
    if to != at {
        send(
            cx,
            MouseMoveEvent {
                position: to,
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            }
            .to_platform_input(),
        );
    }
    send(
        cx,
        MouseUpEvent {
            button: MouseButton::Left,
            position: to,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .to_platform_input(),
    );
}

/// The same Note's card in another margin takes the edit with its unsaved text when the press
/// and the release come in separate frames, as a person clicks: the editor it leaves hears the
/// press before the release reaches the card.
#[gpui_kit::test]
fn a_note_s_edit_moves_to_another_margin_with_the_press_and_release_apart(cx: &mut TestAppContext) {
    let (o, id, pb, parallel) = two_margins(cx, "margin-edit-press-release");
    let tb_pane = o.pane.clone();
    let body = "Note: No condemnation.";
    click_in_margin(cx, &o, &parallel, body);
    click_in_margin(cx, &o, &tb_pane, body);
    click_in_margin(cx, &o, &tb_pane, body);
    assert!(field_has_keyboard(cx, &o));
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, " Draft.");
    let at = in_margin(cx, &o, &parallel, body)
        .expect("PB's card, expanded")
        .center();
    press_then_release(cx, &o, at);
    settle_pane(cx, &o, &parallel);
    assert_eq!(
        edit(cx, &o).map(|(_, place, text)| (place, text)),
        Some((EditPlace::Margin(pb), "No condemnation. Draft.".to_string())),
        "the edit moved to PB with the draft"
    );
    assert_eq!(
        saved(cx, &o, &id),
        "No condemnation.",
        "the draft moved, unsaved"
    );
    assert!(parallel.read_with(cx, |p, _| p.margin_editor().is_some()));
    assert!(tb_pane.read_with(cx, |p, _| p.margin_editor().is_none()));
    assert!(field_has_keyboard(cx, &o), "PB's editor has the keys");
    pane::close(cx, o);
}

/// A click on a Bible reference in the Notes Tool's card of a Note being edited in its margin
/// card is the reference's (egui `notes_tab.rs`: `r.clicked() && !link_hit`): the margin's
/// edit ends, saved, without moving to the Notes Tool, and the Bible shows the Passage.
#[gpui_kit::test]
fn a_reference_in_the_notes_tool_card_of_a_note_edited_in_its_margin_is_followed(
    cx: &mut TestAppContext,
) {
    let o = open_tb(cx, "margin-edit-tool-link");
    let id = note_at(cx, &o, 2, "See Gen 30:8.");
    margin(cx, &o, o.tab);
    pane::run(cx, &o, "tool.notes", json!({}));
    settle_notes(cx, &o);
    let tb = o.pane.clone();
    let body = "Note: See Gen 30:8.";
    click_in_margin(cx, &o, &tb, body);
    let text = in_margin(cx, &o, &tb, body).unwrap();
    pane::click(
        cx,
        &o,
        point(text.right() - px(4.0), text.bottom() - px(4.0)),
    );
    settle_pane(cx, &o, &tb);
    assert_eq!(
        edit(cx, &o).map(|(_, place, _)| place),
        Some(EditPlace::Margin(o.tab))
    );
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, " Drafted.");
    settle_notes(cx, &o);
    let link = tool_link(cx, &o, "Gen 30:8");
    press_then_release(cx, &o, link);
    pane::settle(cx, &o);
    assert!(edit(cx, &o).is_none(), "the edit ended: {:?}", edit(cx, &o));
    assert_eq!(saved(cx, &o, &id), "See Gen 30:8. Drafted.");
    assert_eq!(
        shown(cx, &o),
        Some(Verse::new(Book::Genesis, 30, 8)),
        "the reference was followed"
    );
    pane::close(cx, o);
}

/// Where the link named `label` is drawn in the Notes Tool (outside TB's margin).
fn tool_link(cx: &mut TestAppContext, o: &Open, label: &str) -> Point<Pixels> {
    let column = o.pane.read_with(cx, |p, _| p.note_margin_bounds()).unwrap();
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window.elements().into_iter().find_map(|e| {
            (e.visible()
                && e.role() == Some(Role::Link)
                && e.label() == Some(label)
                && !column.contains(&e.bounds().center()))
            .then(|| e.bounds().center())
        })
    })
    .unwrap()
    .unwrap_or_else(|| panic!("{label:?} in the Notes Tool: {:?}", pane::labels(cx, o)))
}

/// Where TB's Tab is.
fn shown(cx: &mut TestAppContext, o: &Open) -> Option<Verse> {
    o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(o.tab).unwrap().history.current()
    })
}

/// The text of the Note `id`'s card in the Notes Tool.
fn tool_card_text(cx: &mut TestAppContext, o: &Open, id: &str) -> Bounds<Pixels> {
    let reference = o.shell.read_with(cx, |s, cx| {
        let view = s.notes_view().unwrap();
        let v = view.read(cx);
        v.cards()
            .iter()
            .find(|c| c.annotation.id == id)
            .unwrap()
            .reference
            .clone()
    });
    let label = format!("Edit the Note on {reference}");
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window.find_by_label(&label).bounds()
    })
    .unwrap()
}

/// The margin's mirror of the Notes Tool's: a click on a Bible reference in the margin card of
/// a Note being edited in the Notes Tool is the reference's (egui: `r.clicked() &&
/// !link_hit`), even though the press ends the Notes Tool's edit and lays the card's text out
/// again before the release: the edit ends, saved, without moving to the margin, and the Bible
/// shows the Passage.
#[gpui_kit::test]
fn a_reference_in_the_margin_card_of_a_note_edited_in_the_notes_tool_is_followed(
    cx: &mut TestAppContext,
) {
    let o = open_tb(cx, "margin-edit-margin-link");
    let id = note_at(cx, &o, 2, "See Gen 30:8.");
    margin(cx, &o, o.tab);
    pane::run(cx, &o, "tool.notes", json!({}));
    settle_notes(cx, &o);
    let tb = o.pane.clone();
    click_in_margin(cx, &o, &tb, "Note: See Gen 30:8.");
    assert!(pane::shows(cx, &o, "Collapse Note"), "the card expanded");
    let text = tool_card_text(cx, &o, &id);
    pane::click(
        cx,
        &o,
        point(text.right() - px(8.0), text.bottom() - px(8.0)),
    );
    settle_notes(cx, &o);
    assert_eq!(
        edit(cx, &o).map(|(_, place, _)| place),
        Some(EditPlace::NotesTool)
    );
    assert!(field_has_keyboard(cx, &o));
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, " Drafted.");
    settle_pane(cx, &o, &tb);
    let link = in_margin(cx, &o, &tb, "Gen 30:8")
        .expect("the reference in the margin card")
        .center();
    press_then_release(cx, &o, link);
    pane::settle(cx, &o);
    assert!(edit(cx, &o).is_none(), "the edit ended: {:?}", edit(cx, &o));
    assert_eq!(saved(cx, &o, &id), "See Gen 30:8. Drafted.");
    assert_eq!(
        shown(cx, &o),
        Some(Verse::new(Book::Genesis, 30, 8)),
        "the reference was followed"
    );
    pane::close(cx, o);
}

/// A press on a link in a Note's card that is dragged off the link past egui's
/// `max_click_dist` before the release is a drag, not a click: it follows no link and edits
/// nothing, in the Notes Tool and in a margin card; released on the link, it follows it.
#[gpui_kit::test]
fn a_press_on_a_link_dragged_off_it_follows_nothing_and_edits_nothing(cx: &mut TestAppContext) {
    let o = open_tb(cx, "margin-edit-link-drag");
    let id = note_at(cx, &o, 2, "See Gen 30:8.");
    margin(cx, &o, o.tab);
    pane::run(cx, &o, "tool.notes", json!({}));
    settle_notes(cx, &o);
    let tb = o.pane.clone();
    let body = "Note: See Gen 30:8.";
    click_in_margin(cx, &o, &tb, body);
    assert!(pane::shows(cx, &o, "Collapse Note"), "the card expanded");
    let before = shown(cx, &o);
    assert_ne!(before, Some(Verse::new(Book::Genesis, 30, 8)));
    // In the Notes Tool: off the link, along the card's text.
    let link = tool_link(cx, &o, "Gen 30:8");
    let text = tool_card_text(cx, &o, &id);
    press_then_release_at(cx, &o, link, point(text.right() - px(8.0), link.y));
    settle_notes(cx, &o);
    assert_eq!(edit(cx, &o), None, "no edit in the Notes Tool");
    assert_eq!(shown(cx, &o), before, "no link followed in the Notes Tool");
    // In the margin card.
    let link = in_margin(cx, &o, &tb, "Gen 30:8").unwrap().center();
    let text = in_margin(cx, &o, &tb, body).unwrap();
    press_then_release_at(cx, &o, link, point(text.right() - px(4.0), link.y));
    settle_pane(cx, &o, &tb);
    assert_eq!(edit(cx, &o), None, "no edit in the margin");
    assert_eq!(shown(cx, &o), before, "no link followed in the margin");
    // Released on the link, it is followed.
    let link = in_margin(cx, &o, &tb, "Gen 30:8").unwrap().center();
    press_then_release(cx, &o, link);
    pane::settle(cx, &o);
    assert_eq!(edit(cx, &o), None);
    assert_eq!(shown(cx, &o), Some(Verse::new(Book::Genesis, 30, 8)));
    pane::close(cx, o);
}

/// The User database's writes fail while the count returned is above 0 (a full disk).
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

/// The "Not saved: …" line in TB's margin.
fn margin_not_saved(cx: &mut TestAppContext, o: &Open) -> bool {
    let column = o.pane.read_with(cx, |p, _| p.note_margin_bounds()).unwrap();
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window.elements().iter().any(|e| {
            e.visible()
                && column.contains(&e.bounds().center())
                && e.label().is_some_and(|l| {
                    l.starts_with("Not saved:")
                        && l.contains("disk is full")
                        && l.ends_with("Trying again…")
                })
        })
    })
    .unwrap()
}

/// A save the database refuses keeps the margin card's editor open, with the text typed, and
/// says why under it (egui's `margin_editor`: "Not saved: … Trying again…"); a moment later it
/// is tried again and, once it saves, the line goes.
#[gpui_kit::test]
fn a_margin_card_whose_save_fails_keeps_its_text_and_says_why(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let o = open_tb(cx, "margin-edit-fails");
    let failures = failing_store(cx, &o);
    let id = note_at(cx, &o, 2, "First line");
    margin(cx, &o, o.tab);
    let tb = o.pane.clone();
    click_in_margin(cx, &o, &tb, "Note: First line");
    click_in_margin(cx, &o, &tb, "Note: First line");
    assert!(field_has_keyboard(cx, &o));
    failures.store(u32::MAX, Ordering::SeqCst);
    pane::press(cx, &o, "secondary-end");
    pane::type_text(cx, &o, ", typed");
    autosave_passes(cx, &o);
    settle_pane(cx, &o, &tb);
    assert_eq!(saved(cx, &o, &id), "First line");
    let (_, place, text) = edit(cx, &o).expect("the edit goes on");
    assert_eq!(
        (place, text.as_str()),
        (EditPlace::Margin(o.tab), "First line, typed")
    );
    assert!(
        margin_not_saved(cx, &o),
        "the card says why: {:?}",
        pane::labels(cx, &o)
    );
    assert!(field_has_keyboard(cx, &o), "the editor kept the keys");
    failures.store(0, Ordering::SeqCst);
    autosave_passes(cx, &o);
    settle_pane(cx, &o, &tb);
    assert_eq!(saved(cx, &o, &id), "First line, typed");
    assert!(!margin_not_saved(cx, &o), "{:?}", pane::labels(cx, &o));
    assert!(edit(cx, &o).is_some_and(|(_, place, _)| place == EditPlace::Margin(o.tab)));
    pane::close(cx, o);
}

/// Ctrl+C and Shift+F10 in a margin card's editor are the editor's, not the reading pane's:
/// Ctrl+C copies the text selected in the editor, and with nothing selected there copies
/// nothing (not the pane's selection with its reference), and Shift+F10 opens no menu on the
/// pane's text and leaves the editor the keys.
#[gpui_kit::test]
fn copy_and_shift_f10_in_a_margin_card_s_editor_are_the_editor_s(cx: &mut TestAppContext) {
    let (o, _) = edit_in_margin(cx, "margin-edit-keys-kept", "First line");
    // A selection in the Bible's text (Genesis 30:3), which the pane would copy.
    o.pane.update(cx, |p, cx| {
        let doc = &p.view().doc;
        let (unit, byte) = doc
            .verse_position(Verse::new(Book::Genesis, 30, 3))
            .unwrap();
        let range = doc.verse_range_at(unit, byte).unwrap();
        let selection = obs_reading::Selection {
            anchor: DocPos {
                unit,
                byte: range.start,
            },
            head: DocPos {
                unit,
                byte: range.end,
            },
            granularity: Default::default(),
        };
        p.view_mut().selection = Some(selection);
        cx.notify();
    });
    pane::frames(cx, o.handle, 1);
    assert!(o.pane.read_with(cx, |p, _| p.copy_text().is_some()));
    assert!(field_has_keyboard(cx, &o));
    pane::press(cx, &o, "secondary-a");
    pane::press(cx, &o, "secondary-c");
    assert_eq!(pane::clipboard(cx).as_deref(), Some("First line"));
    // Nothing selected in the editor: the field leaves Ctrl+C alone, and the pane must too.
    pane::press(cx, &o, "right");
    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("Kept".into()));
    pane::press(cx, &o, "secondary-c");
    assert_eq!(
        pane::clipboard(cx).as_deref(),
        Some("Kept"),
        "the pane's selection was not copied"
    );
    pane::press(cx, &o, "shift-f10");
    assert!(
        o.shell.read_with(cx, |s, _| s.context_menu().is_none()),
        "no menu on the pane's text"
    );
    assert!(field_has_keyboard(cx, &o), "the editor kept the keys");
    assert_eq!(
        edit(cx, &o).map(|(_, place, text)| (place, text)),
        Some((EditPlace::Margin(o.tab), "First line".to_string()))
    );
    pane::close(cx, o);
}

/// The wheel over a long Note's card being edited scrolls the editor inside the card while it
/// can, and leaves the Bible's text where it is.
#[gpui_kit::test]
fn the_wheel_inside_a_long_margin_card_being_edited_scrolls_the_editor(cx: &mut TestAppContext) {
    use gpui_kit::{ScrollDelta, ScrollEvent, TouchPhase};
    let body: Vec<String> = (1..=60).map(|n| format!("Line {n}")).collect();
    let (o, _) = edit_in_margin(cx, "margin-edit-wheel", &body.join("\n"));
    pane::frames(cx, o.handle, 2);
    // The caret is at the end, the card scrolled down to it.
    let caret_top = |cx: &mut TestAppContext| {
        o.pane.read_with(cx, |p, cx| {
            let state = p.margin_editor().unwrap().read(cx).state().read(cx);
            let c = state.cursor();
            state.range_to_bounds(&(c..c)).unwrap().top()
        })
    };
    let card = o.pane.read_with(cx, |p, _| p.margin_cards()[0].1);
    let top = caret_top(cx);
    assert!(
        card.contains(&point(card.center().x, top + px(1.0))),
        "the caret in view: {top:?} in {card:?}"
    );
    let text_at = o.pane.update(cx, |p, _| p.view_mut().position().0);
    pane::dispatch_move(cx, &o, card.center());
    pane::dispatch(
        cx,
        &o,
        ScrollEvent {
            position: card.center(),
            delta: ScrollDelta::Pixels(point(px(0.0), px(160.0))),
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        }
        .to_platform_input(),
    );
    settle_pane(cx, &o, &o.pane.clone());
    let scrolled = caret_top(cx);
    assert!(
        scrolled > top + px(100.0),
        "the editor scrolled up inside its card: {top:?} → {scrolled:?}"
    );
    assert_eq!(
        o.pane.update(cx, |p, _| p.view_mut().position().0),
        text_at,
        "the Bible's text stayed"
    );
    assert!(edit(cx, &o).is_some(), "the edit goes on");
    assert!(field_has_keyboard(cx, &o), "the editor kept the keys");
    pane::close(cx, o);
}
