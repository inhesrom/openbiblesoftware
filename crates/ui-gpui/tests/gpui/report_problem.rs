//! Report a problem on GPUI (#219, #249, #397), driven headlessly. Each test ports the egui
//! test of the same name (`crates/ui-egui/src/report_problem_tests.rs`): a Crash report left by
//! the last run is offered at launch; the user reads the whole report before anything leaves
//! the computer, and only Copy report or Open GitHub issue… (which sends it to GitHub in the
//! new-issue form's address, as the window says first) takes it anywhere. Not now is not
//! offered again; Help → Report a problem… shows the newest report (or a problem report made
//! now), Help → Open log folder shows the Log folder, and the Diagnostics zips list what they
//! save, then save exactly that. The file dialog and the file manager are answered in their
//! place (`Shell::set_zip_dialog`, `set_folder_opener`, `set_file_revealer`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_base::test_support::texts;
use gpui_kit::{AppContext as _, Role, TestAppContext};
use obs_engine::diagnostics::{self, NEW_ISSUE_URL, PanicFacts};
use obs_engine::testing::bibles::{bible, v, write_library};
use obs_scripture::Book;
use obs_ui_gpui::report_problem::{
    DIAGNOSTICS_TITLE, OFFER_TITLE, REVIEW_NOTE, REVIEW_TITLE, Shown, ZIP_NOTE, zip_line,
};
use serde_json::json;
use support::tool_tabs::*;

/// A Crash report as the panic hook writes it, left in `logs` by the last run.
fn crashed_last_time(logs: &Path) -> String {
    let facts = PanicFacts {
        message: diagnostics::panic_summary("index out of bounds: the len is 3 but the index is 7"),
        location: Some("crates/ui-gpui/src/workspace.rs:120:9".into()),
        thread: "main".into(),
        backtrace:
            "   0: obs_ui_gpui::Shell::render\n             at ./crates/ui-gpui/src/lib.rs:120:9"
                .into(),
        when: 1_790_000_000,
    };
    let lines = ["2026-09-21 14:13:20 UTC INFO  openbible: Open Bible Software started".into()];
    let text = diagnostics::crash_report_text(&facts, &lines, None);
    diagnostics::write_crash_report(logs, facts.when, &text).unwrap();
    text
}

/// Launch on `root` with `root/logs` as the Log folder, as the app does: the Last session
/// first, then the offer.
fn launch_logs(cx: &mut TestAppContext, root: &Path) -> T {
    let mut s = session_at(root, &[]);
    s.set_log_dir(root.join("logs"));
    let t = open(cx, s, root);
    cx.update(|cx| {
        t.shell.update(cx, |s, cx| {
            s.offer_crash_report();
            cx.notify();
        })
    });
    frames(cx, &t, 3);
    t
}

/// Every text the last frame drew, inside a scrolled box too.
fn all_texts(cx: &mut TestAppContext, t: &T) -> Vec<String> {
    cx.update_window(t.handle, |_, window, _| {
        texts(window)
            .into_iter()
            .map(|s| s.text().to_string())
            .collect()
    })
    .unwrap()
}

/// The report as screen readers read it: the read-only multi-line field named "Report".
fn report_field(
    cx: &mut TestAppContext,
    t: &T,
) -> Option<gpui_base::test_support::ElementSnapshot> {
    elements(cx, t).into_iter().find(|e| {
        e.visible() && e.role() == Some(Role::MultilineTextInput) && e.label() == Some("Report")
    })
}

fn shows_report(cx: &mut TestAppContext, t: &T, text: &str) -> bool {
    report_field(cx, t).is_some_and(|e| e.value() == Some(text))
}

fn window_title(cx: &mut TestAppContext, t: &T) -> Option<&'static str> {
    cx.update(|cx| t.shell.read(cx).report_window().map(Shown::title))
}

fn toast(cx: &mut TestAppContext, t: &T) -> String {
    cx.update(|cx| t.shell.read(cx).toast().unwrap_or_default().to_string())
}

fn copied(cx: &mut TestAppContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|c| c.text())
}

/// Ports `report_problem_tests.rs::a_crash_report_is_offered_at_launch_and_read_before_anything_leaves_the_computer`.
#[gpui_kit::test]
fn a_crash_report_is_offered_at_launch_and_read_before_anything_leaves_the_computer(
    cx: &mut TestAppContext,
) {
    let root = scratch("report-offer");
    let report = crashed_last_time(&root.join("logs"));
    let t = launch_logs(cx, &root);

    // The offer: nothing has been sent.
    assert_shows(cx, &t, OFFER_TITLE);
    assert_shows(
        cx,
        &t,
        "Nothing has been sent. You can read the report first.",
    );
    // Its first button has the keyboard.
    assert_eq!(focused(cx, &t).as_deref(), Some("Report a problem…"));

    // Report a problem… shows the whole report, and still nothing has left.
    click(cx, &t, "Report a problem…");
    assert_eq!(window_title(cx, &t), Some(REVIEW_TITLE));
    assert!(shows_report(cx, &t, &report), "{:?}", report_field(cx, &t));
    assert!(cx.opened_url().is_none() && copied(cx).is_none());
    // Before either button is clicked, the window says what each does with the report.
    assert_shows(cx, &t, REVIEW_NOTE);
    assert!(REVIEW_NOTE.contains("sends it to GitHub"));
    assert!(REVIEW_NOTE.contains("public issue only if you submit"));
    // Offered once: it is no longer new.
    let reports = cx.update(|cx| t.shell.read(cx).session().crash_reports());
    assert_eq!(reports.len(), 1);
    assert!(!reports[0].is_new);

    // Copy report copies exactly what was shown.
    click(cx, &t, "Copy report");
    assert_eq!(copied(cx).as_deref(), Some(report.as_str()));
    assert!(cx.opened_url().is_none());

    // Open GitHub issue… opens the issue form, prefilled; the user submits it there.
    click(cx, &t, "Open GitHub issue…");
    let url = cx.opened_url().expect("the issue form opened");
    assert!(url.starts_with(&format!(
        "{NEW_ISSUE_URL}?title=Crash%3A%20index%20out%20of%20bounds"
    )));
    assert!(
        url.contains("Panic%3A%20index%20out%20of%20bounds"),
        "{url}"
    );
    let said = toast(cx, &t);
    assert!(
        said.starts_with("Sent to GitHub's new-issue form") && said.contains("public"),
        "{said}"
    );

    click(cx, &t, "Close");
    assert!(window_title(cx, &t).is_none());
    let root = quit(cx, t);

    // The next launch does not offer it again.
    let t = launch_logs(cx, &root);
    assert!(!shows(cx, &t, OFFER_TITLE));
    assert!(window_title(cx, &t).is_none());
    close(cx, t);
}

/// Ports `report_problem_tests.rs::not_now_is_not_offered_again_and_help_report_a_problem_shows_it_to_delete`.
#[gpui_kit::test]
fn not_now_is_not_offered_again_and_help_report_a_problem_shows_it_to_delete(
    cx: &mut TestAppContext,
) {
    let root = scratch("report-not-now");
    let report = crashed_last_time(&root.join("logs"));
    let t = launch_logs(cx, &root);
    click(cx, &t, "Not now");
    assert!(!shows(cx, &t, OFFER_TITLE));
    assert!(cx.opened_url().is_none() && copied(cx).is_none());
    let root = quit(cx, t);

    let t = launch_logs(cx, &root);
    assert!(window_title(cx, &t).is_none(), "offered once only");
    menu_command(cx, &t, "Help", "Report a problem…");
    assert!(shows_report(cx, &t, &report), "{:?}", report_field(cx, &t));
    click(cx, &t, "Delete report");
    assert!(cx.update(|cx| t.shell.read(cx).session().crash_reports().is_empty()));
    assert!(window_title(cx, &t).is_none());
    assert!(cx.opened_url().is_none() && copied(cx).is_none());
    close(cx, t);
}

/// Ports `report_problem_tests.rs::without_a_crash_report_help_report_a_problem_shows_a_problem_report`.
#[gpui_kit::test]
fn without_a_crash_report_help_report_a_problem_shows_a_problem_report(cx: &mut TestAppContext) {
    let root = scratch("report-problem");
    let t = launch_logs(cx, &root);
    assert!(window_title(cx, &t).is_none(), "nothing to offer");
    menu_command(cx, &t, "Help", "Report a problem…");
    let text = (report_field(cx, &t).and_then(|e| e.value().map(str::to_string)))
        .filter(|s| s.starts_with("Open Bible Software problem report"))
        .unwrap_or_else(|| panic!("{:?}", report_field(cx, &t)));
    assert!(text.contains(&format!("Version: {}", env!("CARGO_PKG_VERSION"))));
    assert!(text.contains("Recent log lines:"));
    assert!(!shows(cx, &t, "Delete report"), "nothing to delete");
    click(cx, &t, "Open GitHub issue…");
    let url = cx.opened_url().unwrap();
    assert!(url.contains("title=Problem%20report"), "{url}");
    // Esc closes the window, and the keyboard goes back to the window.
    press(cx, &t, "escape");
    assert!(window_title(cx, &t).is_none());
    close(cx, t);
}

/// The window's × in its title band (egui's `Window::open`, #477) closes it, as Esc does.
#[gpui_kit::test]
fn the_report_windows_close_button_closes_it(cx: &mut TestAppContext) {
    let root = scratch("report-problem-close");
    let t = launch_logs(cx, &root);
    menu_command(cx, &t, "Help", "Report a problem…");
    let title = window_title(cx, &t).expect("the window");
    click(cx, &t, &format!("Close {title}"));
    assert!(window_title(cx, &t).is_none());
    assert!(cx.opened_url().is_none() && copied(cx).is_none());
    close(cx, t);
}

/// Ports `report_problem_tests.rs::help_open_log_folder_shows_the_log_folder`.
#[gpui_kit::test]
fn help_open_log_folder_shows_the_log_folder(cx: &mut TestAppContext) {
    let root = scratch("report-open-folder");
    let logs = root.join("logs");
    let t = launch_logs(cx, &root);
    let shown = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&shown);
    cx.update(|cx| {
        t.shell.update(cx, |s, _| {
            s.set_folder_opener(Arc::new(move |p: &Path| {
                log.lock().unwrap().push(p.to_path_buf());
                Ok(None)
            }))
        })
    });
    menu_command(cx, &t, "Help", "Open log folder");
    assert_eq!(*shown.lock().unwrap(), std::slice::from_ref(&logs));
    assert!(logs.is_dir());
    // A folder that cannot be shown says where it is.
    cx.update(|cx| {
        t.shell.update(cx, |s, _| {
            s.set_folder_opener(Arc::new(|_: &Path| Err("no file manager".into())))
        })
    });
    run_ok(cx, &t, "help.open_log_folder", json!({}));
    let said = toast(cx, &t);
    assert!(said.contains(&logs.display().to_string()), "{said}");

    // A file manager that starts but then fails says so too, without holding up the window.
    cx.update(|cx| {
        t.shell
            .update(cx, |s, cx| s.show_message(String::new(), cx))
    });
    let (tx, rx) = std::sync::mpsc::channel();
    let rx = Mutex::new(Some(rx));
    cx.update(|cx| {
        t.shell.update(cx, |s, _| {
            s.set_folder_opener(Arc::new(move |_: &Path| Ok(rx.lock().unwrap().take())))
        })
    });
    run_ok(cx, &t, "help.open_log_folder", json!({}));
    assert_eq!(toast(cx, &t), "", "still running");
    assert!(cx.update(|cx| t.shell.read(cx).folder_opening()));
    tx.send(Err("xdg-open failed: exit status: 4".into()))
        .unwrap();
    // It is looked at again a moment later, on the executor's clock.
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    let said = toast(cx, &t);
    assert!(
        said.contains("exit status: 4") && said.contains(&logs.display().to_string()),
        "{said}"
    );
    assert!(!cx.update(|cx| t.shell.read(cx).folder_opening()));
    close(cx, t);
}

/// Ports `report_problem_tests.rs::a_file_manager_that_exits_with_an_error_is_reported`.
#[cfg(unix)]
#[test]
fn a_file_manager_that_exits_with_an_error_is_reported() {
    use obs_ui_gpui::report_problem::open_folder_with;
    let dir = scratch("report-opener-exit");
    let rx = open_folder_with("false", &dir, true).unwrap().unwrap();
    let outcome = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(
        outcome
            .as_ref()
            .is_err_and(|e| e.starts_with("false failed: exit status: 1")),
        "{outcome:?}"
    );
    let rx = open_folder_with("true", &dir, true).unwrap().unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), Ok(()));
    assert!(open_folder_with("obs-no-such-file-manager", &dir, true).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Ports `report_problem_tests.rs::the_last_session_is_saved_within_a_second_of_a_change_so_a_crash_keeps_it`:
/// the GPUI Shell writes the Last session as the Workspace changes (from the launch's restore
/// on, `Shell::set_save_session`), so a run that stops without quitting (a crash) keeps it.
/// The Bible opened (TWO) is not in the default layout, which a launch with no Last session
/// shows (HEB, the ★ Bible, is), so only a save brings it back.
#[gpui_kit::test]
fn the_last_session_is_saved_within_a_second_of_a_change_so_a_crash_keeps_it(
    cx: &mut TestAppContext,
) {
    let root = scratch("report-session");
    let gen1 = [(v(Book::Genesis, 1, 1), "In the beginning.")];
    write_library(
        &root.join("library"),
        &[
            bible("heb-test", "HEB", &gen1, None, &[]),
            bible("two-test", "TWO", &gen1, None, &[]),
        ],
    );
    let titles = |cx: &mut TestAppContext, t: &T| -> Vec<String> {
        cx.update(|cx| {
            (t.shell.read(cx).session().workspace.tabs())
                .map(|t| t.title.clone())
                .collect()
        })
    };
    let t = launch_logs(cx, &root);
    let shown = titles(cx, &t);
    assert!(!shown.iter().any(|t| t == "TWO"), "{shown:?}");
    run_ok(cx, &t, "resource.open", json!({ "id": "two-test" }));
    frames(cx, &t, 2);
    // The app stops without quitting (a crash): no closing save.
    cx.update(|cx| t.shell.update(cx, |s, _| s.set_save_session(false)));
    cx.update_window(t.handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();

    let t = launch_logs(cx, &root);
    let shown = titles(cx, &t);
    assert!(shown.iter().any(|t| t == "TWO"), "{shown:?}");
    close(cx, t);
}

/// Frames until `done` holds (the save dialog answers on a thread of its own).
fn until(cx: &mut TestAppContext, t: &T, what: &str, done: impl Fn(&mut TestAppContext) -> bool) {
    for _ in 0..300 {
        if done(cx) {
            frames(cx, t, 2);
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
        frame(cx, t);
    }
    panic!("never: {what}; on screen: {:?}", shown_texts(cx, t));
}

fn saving(cx: &mut TestAppContext, t: &T) -> bool {
    cx.update(|cx| t.shell.read(cx).zip_dialog_waiting())
}

/// The files of the zip at `path`, `(name, text)` in order.
fn unzip(path: &Path) -> Vec<(String, String)> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let mut text = String::new();
            f.read_to_string(&mut text).unwrap();
            (f.name().to_string(), text)
        })
        .collect()
}

/// What the open window says its zip will hold, by name; each is on screen, with what it is.
fn listed(cx: &mut TestAppContext, t: &T) -> Vec<String> {
    let lines: Vec<(String, String)> = cx.update(|cx| {
        let zip = t
            .shell
            .read(cx)
            .report_window()
            .and_then(Shown::zip)
            .expect("no zip window");
        zip.iter().map(|f| (f.name.clone(), zip_line(f))).collect()
    });
    let shown = all_texts(cx, t);
    for (_, line) in &lines {
        assert!(shown.contains(line), "{line} not listed: {shown:?}");
    }
    assert!(shown.iter().any(|s| s == ZIP_NOTE), "{shown:?}");
    lines.into_iter().map(|(n, _)| n).collect()
}

type Calls = Arc<Mutex<Vec<PathBuf>>>;
/// What the save dialog was asked: the suggested file name and folder.
type Asked = Arc<Mutex<Vec<(String, Option<PathBuf>)>>>;

/// The save dialog answers `dest` and records what it was asked; the file manager records
/// what it was asked to show.
fn save_to(cx: &mut TestAppContext, t: &T, dest: &Path) -> (Asked, Calls) {
    let asked: Asked = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&asked);
    let dest = dest.to_path_buf();
    let shown: Calls = Arc::new(Mutex::new(Vec::new()));
    let reveal = Arc::clone(&shown);
    cx.update(|cx| {
        t.shell.update(cx, |s, _| {
            s.set_zip_dialog(Arc::new(move |name: &str, folder: Option<&Path>| {
                log.lock()
                    .unwrap()
                    .push((name.to_string(), folder.map(Path::to_path_buf)));
                Some(dest.clone())
            }));
            s.set_file_revealer(Arc::new(move |p: &Path| {
                reveal.lock().unwrap().push(p.to_path_buf());
                Ok(None)
            }));
        })
    });
    (asked, shown)
}

/// Ports `report_problem_tests.rs::save_report_as_zip_lists_what_it_saves_then_saves_it_and_shows_it`.
#[gpui_kit::test]
fn save_report_as_zip_lists_what_it_saves_then_saves_it_and_shows_it(cx: &mut TestAppContext) {
    let root = scratch("report-zip");
    let logs = root.join("logs");
    let report = crashed_last_time(&logs);
    std::fs::write(
        logs.join(diagnostics::LOG_FILE),
        "2026-09-21 14:13:20 UTC INFO  openbible: Open Bible Software started\n",
    )
    .unwrap();
    let t = launch_logs(cx, &root);
    click(cx, &t, "Report a problem…");

    // Before anything is saved, the window lists exactly what the zip will hold.
    assert!(
        REVIEW_NOTE.contains("Save report as zip…"),
        "the note says what it does before it is clicked"
    );
    let names = listed(cx, &t);
    let crash = cx.update(|cx| t.shell.read(cx).session().crash_reports()[0].path.clone());
    let crash_name = crash
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .replace(".seen", "");
    assert_eq!(
        names,
        [
            diagnostics::ZIP_README.to_string(),
            crash_name,
            diagnostics::LOG_FILE.to_string()
        ]
    );

    let dest = root.join("saved").join("openbible-report.zip");
    std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
    let (asked, shown) = save_to(cx, &t, &dest);
    click(cx, &t, "Save report as zip…");
    until(cx, &t, "zip saved", |cx| !saving(cx, &t));
    // The dialog suggested a dated name, in Downloads or Desktop where there is one.
    let (name, folder) = asked.lock().unwrap()[0].clone();
    assert!(
        name.starts_with("openbible-report-") && name.ends_with(".zip"),
        "{name}"
    );
    assert_eq!(folder, diagnostics::default_zip_folder());
    // The zip holds what was listed, the report as it was shown.
    let files = unzip(&dest);
    let in_zip: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(in_zip, names);
    assert_eq!(files[1].1, report);
    // It is shown in the file manager, and the toast says where it is.
    assert_eq!(*shown.lock().unwrap(), std::slice::from_ref(&dest));
    let said = toast(cx, &t);
    assert!(
        said.contains(&dest.display().to_string()) && said.contains("Nothing was sent"),
        "{said}"
    );
    // Nothing left the computer, and the review stays open.
    assert!(cx.opened_url().is_none() && copied(cx).is_none());
    assert_shows(cx, &t, "Save report as zip…");

    // Saving again to the same name keeps the first zip and saves beside it; a file manager
    // that cannot show it leaves the toast saying where it is.
    let first = std::fs::read(&dest).unwrap();
    cx.update(|cx| {
        t.shell.update(cx, |s, _| {
            s.set_file_revealer(Arc::new(|_: &Path| Err("no file manager".into())))
        })
    });
    click(cx, &t, "Save report as zip…");
    until(cx, &t, "zip saved again", |cx| !saving(cx, &t));
    assert_eq!(std::fs::read(&dest).unwrap(), first);
    let beside = root.join("saved").join("openbible-report (2).zip");
    assert_eq!(
        unzip(&beside).into_iter().map(|f| f.0).collect::<Vec<_>>(),
        names
    );
    let said = toast(cx, &t);
    assert!(
        said.contains("no file manager") && said.contains(&beside.display().to_string()),
        "{said}"
    );

    // A cancelled dialog saves nothing.
    cx.update(|cx| {
        t.shell.update(cx, |s, _| {
            s.set_zip_dialog(Arc::new(|_: &str, _: Option<&Path>| None))
        })
    });
    click(cx, &t, "Save report as zip…");
    until(cx, &t, "dialog cancelled", |cx| !saving(cx, &t));
    assert_eq!(std::fs::read_dir(root.join("saved")).unwrap().count(), 2);
    close(cx, t);
}

/// Ports `report_problem_tests.rs::help_save_diagnostics_as_zip_saves_the_log_files_without_a_crash_report`.
#[gpui_kit::test]
fn help_save_diagnostics_as_zip_saves_the_log_files_without_a_crash_report(
    cx: &mut TestAppContext,
) {
    let root = scratch("report-zip-logs");
    let logs = root.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(logs.join(diagnostics::LOG_FILE), "a log line\n").unwrap();
    std::fs::write(logs.join("openbible.1.log"), "an older line\n").unwrap();
    let t = launch_logs(cx, &root);
    assert!(cx.update(|cx| t.shell.read(cx).session().crash_reports().is_empty()));
    menu_command(cx, &t, "Help", "Save diagnostics as zip…");
    assert_eq!(window_title(cx, &t), Some(DIAGNOSTICS_TITLE));
    assert_shows(cx, &t, DIAGNOSTICS_TITLE);
    let names = listed(cx, &t);
    assert_eq!(
        names,
        [diagnostics::ZIP_README, "openbible.log", "openbible.1.log"]
    );

    let dest = root.join("logs.zip");
    let (_, shown) = save_to(cx, &t, &dest);
    click(cx, &t, "Save as zip…");
    until(cx, &t, "zip saved", |cx| !saving(cx, &t));
    let files = unzip(&dest);
    assert_eq!(
        files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(),
        names
    );
    assert_eq!(files[1].1, "a log line\n");
    assert!(files[0].1.contains("- openbible.1.log: an older log file"));
    assert_eq!(*shown.lock().unwrap(), std::slice::from_ref(&dest));
    assert!(
        window_title(cx, &t).is_none(),
        "the window closes once saved"
    );
    close(cx, t);
}

/// Ports `report_problem_tests.rs::a_zip_saves_the_files_as_listed_though_the_log_changes_while_the_dialog_is_open`.
#[gpui_kit::test]
fn a_zip_saves_the_files_as_listed_though_the_log_changes_while_the_dialog_is_open(
    cx: &mut TestAppContext,
) {
    let root = scratch("report-zip-listed");
    let logs = root.join("logs");
    let report = crashed_last_time(&logs);
    std::fs::write(logs.join(diagnostics::LOG_FILE), "listed line\n").unwrap();
    let t = launch_logs(cx, &root);
    click(cx, &t, "Report a problem…");
    let names = listed(cx, &t);
    let shown: Vec<(String, String)> = cx.update(|cx| {
        let zip = t
            .shell
            .read(cx)
            .report_window()
            .and_then(Shown::zip)
            .unwrap();
        zip.iter()
            .map(|f| (f.name.clone(), f.text.clone()))
            .collect()
    });

    // While the dialog is open the log grows and rotates.
    let dest = root.join("openbible-report.zip");
    let log_dir = logs.clone();
    let answer = dest.clone();
    cx.update(|cx| {
        t.shell.update(cx, |s, _| {
            s.set_zip_dialog(Arc::new(move |_: &str, _: Option<&Path>| {
                std::fs::write(
                    log_dir.join("openbible.1.log"),
                    "listed line\nwritten while the dialog was open\n",
                )
                .unwrap();
                std::fs::write(log_dir.join(diagnostics::LOG_FILE), "after rotating\n").unwrap();
                Some(answer.clone())
            }));
            s.set_file_revealer(Arc::new(|_: &Path| Ok(None)));
        })
    });
    click(cx, &t, "Save report as zip…");
    until(cx, &t, "zip saved", |cx| !saving(cx, &t));

    // The zip holds what was listed: the same files, the same text, the same sizes.
    let saved = unzip(&dest);
    assert_eq!(saved, shown);
    assert_eq!(saved.iter().map(|f| f.0.clone()).collect::<Vec<_>>(), names);
    assert_eq!(saved[1].1, report);
    assert_eq!(
        saved[2],
        (diagnostics::LOG_FILE.into(), "listed line\n".into())
    );
    close(cx, t);
}

/// Ports `report_problem_tests.rs::showing_a_file_tries_each_file_manager_in_turn`.
#[cfg(unix)]
#[test]
fn showing_a_file_tries_each_file_manager_in_turn() {
    use std::process::Command;

    use obs_ui_gpui::report_problem::{FolderShown, run_in_turn};
    let wait = |rx: FolderShown| rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(
        wait(
            run_in_turn(vec![Command::new("false"), Command::new("true")])
                .unwrap()
                .unwrap()
        ),
        Ok(())
    );
    let failed = wait(
        run_in_turn(vec![
            Command::new("obs-no-such-file-manager"),
            Command::new("false"),
        ])
        .unwrap()
        .unwrap(),
    );
    let failed = failed.unwrap_err();
    assert!(
        failed.starts_with("obs-no-such-file-manager: ")
            && failed.ends_with("; false failed: exit status: 1"),
        "{failed}"
    );
}

/// The window from the keyboard alone: Tab moves between its buttons, Enter runs one.
#[gpui_kit::test]
fn the_report_window_is_used_from_the_keyboard(cx: &mut TestAppContext) {
    let root = scratch("report-keys");
    let report = crashed_last_time(&root.join("logs"));
    let t = launch_logs(cx, &root);
    assert_eq!(focused(cx, &t).as_deref(), Some("Report a problem…"));
    press(cx, &t, "enter");
    assert_eq!(window_title(cx, &t), Some(REVIEW_TITLE));
    assert_eq!(focused(cx, &t).as_deref(), Some("Copy report"));
    press(cx, &t, "enter");
    assert_eq!(copied(cx).as_deref(), Some(report.as_str()));
    for _ in 0..12 {
        if focused(cx, &t).as_deref() == Some("Close") {
            break;
        }
        press(cx, &t, "tab");
    }
    assert_eq!(focused(cx, &t).as_deref(), Some("Close"));
    press(cx, &t, "enter");
    assert!(window_title(cx, &t).is_none());
    close(cx, t);
}

/// #397 review N2: the report is a read-only field, as egui's read-only `TextEdit` is: screen
/// readers read its text, and the user selects and copies it but cannot change it.
#[gpui_kit::test]
fn the_report_is_read_by_screen_readers_and_selected_but_not_changed(cx: &mut TestAppContext) {
    let root = scratch("report-read");
    let report = crashed_last_time(&root.join("logs"));
    let t = launch_logs(cx, &root);
    click(cx, &t, "Report a problem…");
    let field = report_field(cx, &t).expect("the report, for screen readers");
    assert_eq!(field.value(), Some(report.as_str()));
    click_at(cx, &t, field.bounds().center());
    type_text(cx, &t, "typed");
    press(cx, &t, "backspace");
    assert!(shows_report(cx, &t, &report), "{:?}", report_field(cx, &t));
    press(cx, &t, "secondary-a");
    press(cx, &t, "secondary-c");
    assert_eq!(copied(cx).as_deref(), Some(report.as_str()));
    // Part of it: the selection is the field's own.
    press(cx, &t, "right");
    for _ in 0..3 {
        press(cx, &t, "shift-left");
    }
    press(cx, &t, "secondary-c");
    let tail: String = {
        let chars: Vec<char> = report.chars().collect();
        chars[chars.len() - 3..].iter().collect()
    };
    assert_eq!(copied(cx), Some(tail));
    // Esc in it still closes the window.
    press(cx, &t, "escape");
    assert!(window_title(cx, &t).is_none());
    close(cx, t);
}
