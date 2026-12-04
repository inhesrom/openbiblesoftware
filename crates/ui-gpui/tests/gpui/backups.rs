//! Back up & restore on GPUI (#217, #397), driven headlessly. Each test ports the egui test of
//! the same name (`crates/ui-egui/src/backups_tests.rs`): the Tab opened from the File menu,
//! Back up now, a deleted Notebook brought back by Restore from backup… after its preview,
//! Undo restore, the Safety backup in the kept list, Export everything, and a Backup the app
//! could not read refused in the preview. The file dialogs are answered in their place
//! (`Shell::set_data_dialog`), on a background thread as a dialog answers.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::sync::{Arc, Mutex};

use gpui_kit::{AppContext as _, TestAppContext};
use obs_engine::{BACKUPS_TITLE, TabKind};
use obs_ui_gpui::backups::{
    BACK_UP_NOW, BackupsView, DataPick, EXPORT_EVERYTHING, RESTORE_FROM, RESTORE_KEPT, UNDO_RESTORE,
};
use serde_json::json;
use support::Driver as _;
use support::tool_tabs::*;

fn dump(cx: &mut TestAppContext, t: &T) -> String {
    cx.update(|cx| {
        (t.shell.read(cx).session().user.as_ref())
            .unwrap()
            .annotation_dump()
            .unwrap()
    })
}

/// Frames until `done` holds (the dialog answers on a thread of its own).
fn until(cx: &mut TestAppContext, t: &T, what: &str, done: impl Fn(&mut TestAppContext) -> bool) {
    for _ in 0..300 {
        if done(cx) {
            frames(cx, t, 2);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
        frame(cx, t);
    }
    panic!("never: {what}; on screen: {:?}", shown_texts(cx, t));
}

fn answer(
    cx: &mut TestAppContext,
    t: &T,
    f: impl Fn(DataPick, &str) -> Option<std::path::PathBuf> + Send + Sync + 'static,
) {
    cx.update(|cx| t.shell.update(cx, |s, _| s.set_data_dialog(Arc::new(f))));
}

fn waiting(cx: &mut TestAppContext, t: &T) -> bool {
    cx.update(|cx| {
        let s = t.shell.read(cx);
        let tab = (s.session().workspace.tabs())
            .find(|tab| tab.kind == TabKind::Backups)
            .map(|tab| tab.id);
        tab.and_then(|tab| s.tool_view(tab).cloned())
            .and_then(|v| v.downcast::<BackupsView>().ok())
            .is_some_and(|v| v.read(cx).dialog_waiting())
    })
}

/// A spot on the Tab's page, under its header (its ⋯: a Tab with no Key has no box, #489).
fn page_spot(cx: &mut TestAppContext, t: &T) -> gpui_kit::Point<gpui_kit::Pixels> {
    let header = lowest(cx, t, "More for Back up & restore").bounds();
    gpui_kit::point(header.center().x, header.origin.y + gpui_kit::px(200.0))
}

/// Wheel the Tab's page down until `text` shows (the page is taller than its Panel).
fn scroll_to(cx: &mut TestAppContext, t: &T, text: &str) {
    let at = page_spot(cx, t);
    for _ in 0..60 {
        if shows(cx, t, text) {
            return;
        }
        wheel(cx, t, at, -60.0);
    }
    panic!(
        "{text:?} never scrolled into view: {:?}",
        shown_texts(cx, t)
    );
}

/// Wheel the page down until a button named `label` shows, then click it.
fn click_button(cx: &mut TestAppContext, t: &T, label: &str) {
    let at = page_spot(cx, t);
    let button = |cx: &mut TestAppContext| {
        all(cx, t, label)
            .into_iter()
            .find(|e| e.role() == Some(gpui_kit::Role::Button))
    };
    for _ in 0..60 {
        if button(cx).is_some() {
            // A little further, so all of it is in the page.
            wheel(cx, t, at, -120.0);
            let b = button(cx).expect("still shown");
            click_at(cx, t, b.bounds().center());
            return;
        }
        wheel(cx, t, at, -60.0);
    }
    panic!("no {label:?} button: {:?}", labels(cx, t));
}

fn texts_starting(cx: &mut TestAppContext, t: &T, start: &str) -> bool {
    shown_texts(cx, t).iter().any(|s| s.starts_with(start))
}

/// Ports `backups_tests.rs::a_deleted_notebook_comes_back_from_a_backup_and_undo_restore_takes_it_back`.
#[gpui_kit::test]
fn a_deleted_notebook_comes_back_from_a_backup_and_undo_restore_takes_it_back(
    cx: &mut TestAppContext,
) {
    let root = scratch("backups-restore");
    let t = launch(cx, &root, &[]);
    let nb = run_ok(cx, &t, "notebook.create", json!({ "name": "Romans" }))["id"]
        .as_str()
        .unwrap()
        .to_string();
    for (passage, body) in [
        ("Rom 5:8", "while we were yet sinners"),
        ("Rom 8:28", "all things"),
    ] {
        run_ok(
            cx,
            &t,
            "annotation.note",
            json!({ "passage": passage, "body": body, "notebook": nb }),
        );
    }
    let backed_up = dump(cx, &t);

    // File → Back up & restore…
    menu_command(cx, &t, "File", "Back up & restore…");
    let tab = tab_of(cx, &t, &TabKind::Backups).expect("the Tab opened");
    let title = cx.update(|cx| {
        t.shell
            .read(cx)
            .session()
            .workspace
            .tab(tab)
            .unwrap()
            .title
            .clone()
    });
    assert_eq!(title, BACKUPS_TITLE);

    // Back up now… asks where, with a suggested name, and writes the file.
    let backup = root.join("mine.obsbackup");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (to, log) = (backup.clone(), Arc::clone(&asked));
    answer(cx, &t, move |pick, name| {
        log.lock().unwrap().push((pick, name.to_string()));
        Some(to.clone())
    });
    click(cx, &t, BACK_UP_NOW);
    until(cx, &t, "backup written", |_| backup.is_file());
    {
        let asked = asked.lock().unwrap();
        assert_eq!(asked[0].0, DataPick::BackUp);
        assert!(
            asked[0].1.starts_with("Open Bible backup ") && asked[0].1.ends_with(".obsbackup"),
            "{:?}",
            asked[0]
        );
    }

    // Delete the Notebook with its Notes.
    run_ok(
        cx,
        &t,
        "notebook.delete",
        json!({ "id": nb, "annotations": "delete" }),
    );
    let deleted = dump(cx, &t);
    assert_ne!(deleted, backed_up);

    // Restore from backup… shows what will change first; nothing changes yet.
    click(cx, &t, RESTORE_FROM);
    until(cx, &t, "preview", |cx| {
        shows(cx, &t, "Restore mine.obsbackup?")
    });
    assert_eq!(asked.lock().unwrap()[1].0, DataPick::Restore);
    scroll_to(cx, &t, "Notebooks: brings back “Romans”");
    assert_shows(cx, &t, "After restoring");
    assert_eq!(dump(cx, &t), deleted);

    click_button(cx, &t, "Restore");
    assert_eq!(dump(cx, &t), backed_up);
    let notes = cx.update(|cx| t.shell.read(cx).session().annotations(None).unwrap().len());
    assert_eq!(notes, 2);
    assert_shows(
        cx,
        &t,
        "Restored from mine.obsbackup. A safety backup was taken first.",
    );
    // The Safety backup is in the kept list.
    scroll_to(cx, &t, "Safety backup");

    // Undo restore brings back the data as it was just before.
    click_button(cx, &t, UNDO_RESTORE);
    assert_eq!(dump(cx, &t), deleted);
    assert!(!shows(cx, &t, UNDO_RESTORE));

    // A kept Backup restores the same way: its Restore… opens the preview.
    let safety_rows = cx.update(|cx| {
        (t.shell.read(cx).session().kept_backups().iter())
            .filter(|b| b.kind == obs_engine::backups::BackupKind::Safety)
            .count()
    });
    assert_eq!(safety_rows, 2);
    let first_restore = all(cx, &t, RESTORE_KEPT)
        .into_iter()
        .min_by(|a, b| f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y)))
        .unwrap()
        .bounds()
        .center();
    click_at(cx, &t, first_restore);
    assert!(
        texts_starting(cx, &t, "Restore user-"),
        "{:?}",
        shown_texts(cx, &t)
    );
    click_button(cx, &t, "Cancel");
    assert!(!texts_starting(cx, &t, "Restore user-"));
    close(cx, t);
}

/// Ports `backups_tests.rs::export_everything_writes_the_zip_where_the_dialog_says`.
#[gpui_kit::test]
fn export_everything_writes_the_zip_where_the_dialog_says(cx: &mut TestAppContext) {
    let root = scratch("backups-export");
    let t = launch(cx, &root, &[]);
    run_ok(
        cx,
        &t,
        "annotation.note",
        json!({ "passage": "Jn 3:16", "body": "love" }),
    );
    run_ok(cx, &t, "data.backups", json!({}));
    let zip = root.join("data.zip");
    let to = zip.clone();
    answer(cx, &t, move |pick, name| {
        assert_eq!(pick, DataPick::Export);
        assert!(name.ends_with(".zip"), "{name}");
        Some(to.clone())
    });
    click(cx, &t, EXPORT_EVERYTHING);
    until(cx, &t, "zip written", |_| zip.is_file());
    let bytes = std::fs::read(&zip).unwrap();
    assert!(bytes.starts_with(b"PK"));
    // A cancelled dialog does nothing.
    let files = || std::fs::read_dir(&root).unwrap().count();
    let before = files();
    answer(cx, &t, |_, _| None);
    click(cx, &t, BACK_UP_NOW);
    until(cx, &t, "dialog answered", |cx| !waiting(cx, &t));
    assert_eq!(files(), before);
    close(cx, t);
}

/// Ports `backups_tests.rs::a_backup_with_an_unreadable_layout_is_refused_in_the_preview` (#258):
/// a Backup holding a Layout and a setting the app could not read is refused in the preview,
/// naming them, with no Restore offered and nothing changed.
#[gpui_kit::test]
fn a_backup_with_an_unreadable_layout_is_refused_in_the_preview(cx: &mut TestAppContext) {
    let root = scratch("backups-refused");
    let t = launch(cx, &root, &[]);
    run_ok(
        cx,
        &t,
        "annotation.note",
        json!({ "passage": "Jn 3:16", "body": "kept" }),
    );
    let good = root.join("good.obsbackup");
    cx.update(|cx| t.shell.read(cx).session().back_up(&good).unwrap());
    // A copy damaged through the store, which keeps whatever text it is given.
    let copy = root.join("damaging").join("user.db");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::copy(&good, &copy).unwrap();
    let backup = root.join("damaged.obsbackup");
    {
        let (store, _) = obs_store::UserStore::open(&copy).unwrap();
        store.save_layout("Broken", "not JSON").unwrap();
        store.set_preference("search.saved", "not JSON").unwrap();
        store.back_up(&backup).unwrap();
    }
    let before = dump(cx, &t);
    run_ok(cx, &t, "data.backups", json!({}));
    let to = backup.clone();
    answer(cx, &t, move |_, _| Some(to.clone()));
    click(cx, &t, RESTORE_FROM);
    until(cx, &t, "the preview", |cx| {
        texts_starting(cx, &t, "damaged.obsbackup cannot be restored")
    });
    let shown = shown_texts(cx, &t).join("\n");
    for named in [
        "the Layout “Broken”",
        "the setting `search.saved` (Saved searches)",
        "Nothing was changed.",
    ] {
        assert!(shown.contains(named), "{named}: {shown}");
    }
    assert!(
        all(cx, &t, "Restore")
            .iter()
            .all(|e| e.role() != Some(gpui_kit::Role::Button)),
        "{shown}"
    );
    assert_eq!(dump(cx, &t), before);
    close(cx, t);
}

/// Every action of the Tab is reached from the keyboard alone: Tab to Back up now… and Enter
/// asks for the file.
#[gpui_kit::test]
fn back_up_now_runs_from_the_keyboard(cx: &mut TestAppContext) {
    let root = scratch("backups-keys");
    let t = launch(cx, &root, &[]);
    run_ok(cx, &t, "data.backups", json!({}));
    let backup = root.join("keys.obsbackup");
    let to = backup.clone();
    answer(cx, &t, move |_, _| Some(to.clone()));
    for _ in 0..80 {
        if focused(cx, &t).as_deref() == Some(BACK_UP_NOW) {
            break;
        }
        press(cx, &t, "tab");
    }
    assert_eq!(focused(cx, &t).as_deref(), Some(BACK_UP_NOW));
    press(cx, &t, "enter");
    until(cx, &t, "backup written", |_| backup.is_file());
    close(cx, t);
}

/// #397 review N5: a file dialog answered after its Tab closed still lands, as egui's answer
/// lands in its State: the Backup is written (and the toast says so), and a Backup chosen to
/// restore is previewed when Back up & restore opens again.
#[gpui_kit::test]
fn a_file_dialog_answered_after_its_tab_closed_still_lands(cx: &mut TestAppContext) {
    let root = scratch("backups-closed");
    let t = launch(cx, &root, &[]);
    run_ok(
        cx,
        &t,
        "annotation.note",
        json!({ "passage": "Jn 3:16", "body": "kept" }),
    );
    let backup = root.join("closed.obsbackup");
    let to = backup.clone();
    answer(cx, &t, move |_, _| Some(to.clone()));
    // Click `button`, then close the Tab and draw a frame (its view goes) before the dialog's
    // answer is run.
    let click_and_close = |cx: &mut TestAppContext, button: &str| {
        menu_command(cx, &t, "File", "Back up & restore…");
        let at = lowest(cx, &t, button).bounds().center();
        let tab = tab_of(cx, &t, &TabKind::Backups).unwrap();
        cx.update_window(t.handle, |_, w, cx| {
            w.pointer_move(at, cx);
            w.pointer_down(at, cx);
            w.pointer_up(at, cx);
        })
        .unwrap();
        cx.update(|cx| {
            t.shell.update(cx, |s, cx| {
                s.run_in(cx, "tab.close", &json!({ "tab": tab.0 }));
            })
        });
        cx.update_window(t.handle, |_, w, cx| w.frame(cx)).unwrap();
        assert!(tab_of(cx, &t, &TabKind::Backups).is_none());
        assert!(cx.update(|cx| t.shell.read(cx).tool_view(tab).is_none()));
    };

    click_and_close(cx, BACK_UP_NOW);
    until(cx, &t, "backup written", |_| backup.is_file());
    let said = cx.update(|cx| t.shell.read(cx).toast().unwrap_or_default().to_string());
    assert!(said.starts_with("Backed up everything to"), "{said}");

    click_and_close(cx, RESTORE_FROM);
    frames(cx, &t, 3);
    menu_command(cx, &t, "File", "Back up & restore…");
    frames(cx, &t, 2);
    assert_shows(cx, &t, "Restore closed.obsbackup?");
    close(cx, t);
}
