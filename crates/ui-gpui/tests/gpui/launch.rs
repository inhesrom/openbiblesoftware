//! What the launch shows over the restored Workspace (`Shell::show_launch`), as the egui
//! `App::with_file` and its first frame show it: the Resource of a file given on the command
//! line on top, the first problem the launch met as a message, and the Starter library offered
//! when there is no bundle. Each test names the egui test it ports, or says it is new.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support::{self, Driver};

use gpui_kit::{AnyWindowHandle, AppContext as _, Bounds, Entity, TestAppContext, point, px, size};
use obs_engine::testing::bibles::{bible, v, write_library};
use obs_engine::{JobMode, Session, TabId, TabKind};
use obs_scripture::{Book, Verse};
use obs_ui_gpui::Shell;
use serde_json::json;

/// A scratch folder for one test's Library and User database, removed when dropped.
fn lab(name: &str) -> support::Lab {
    let root = std::env::temp_dir().join(format!(
        "obs-ui-gpui-launch-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    support::Lab { root }
}

/// Open the main window over `session` and show the launch over it with `problems`,
/// `offer_starter` and `startup_resource`, as the app does (`run_with`).
fn launch(
    cx: &mut TestAppContext,
    session: Session,
    problems: &[String],
    offer_starter: bool,
    startup_resource: Option<&str>,
) -> (AnyWindowHandle, Entity<Shell>) {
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
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.show_launch(problems, offer_starter, startup_resource);
            cx.notify();
        })
    });
    settle(cx, handle);
    (handle, shell)
}

fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    for _ in 0..4 {
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

fn close(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: Entity<Shell>) {
    cx.update(|cx| shell.update(cx, |s, _| s.set_save_session(false)));
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

/// Quit as the app does: the Last session written, the window closed.
fn quit(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: Entity<Shell>) {
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

fn focused_kind(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Option<TabKind> {
    shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        ws.focused().and_then(|t| ws.tab(t)).map(|t| t.kind.clone())
    })
}

fn tab_of(cx: &mut TestAppContext, shell: &Entity<Shell>, kind: &TabKind) -> Option<TabId> {
    shell.read_with(cx, |s, _| {
        (s.session().workspace.tabs())
            .find(|t| t.kind == *kind)
            .map(|t| t.id)
    })
}

/// Each Panel's shown Tab in the dock is the engine's active one (the dock follows the focus).
fn active_in_its_panel(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> bool {
    shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        ws.active_in(ws.panel_of(tab).unwrap()) == Some(tab)
    })
}

/// BSB with Genesis 1:1 and John 3:16, and the WEB with Genesis 1:1, the BSB first in the
/// Preferred order: the ★ Bible.
fn write_bibles(lab: &support::Lab) {
    let bsb: [(Verse, &str); 2] = [
        (
            v(Book::Genesis, 1, 1),
            "In the beginning God created the heavens.",
        ),
        (
            v(Book::John, 3, 16),
            "For God so loved the world that He gave His one and only Son.",
        ),
    ];
    let web = [(
        v(Book::Genesis, 1, 1),
        "In the beginning God created the heavens.",
    )];
    write_library(
        &lab.root,
        &[
            bible("bsb", "BSB", &bsb, None, &[]),
            bible("web", "WEB", &web, None, &[]),
        ],
    );
}

/// As `obs_engine::launch::open_session` opens it: the file joins the library, then the User
/// database.
fn session_over(lab: &support::Lab) -> Session {
    obs_store::clock::fix(Some(support::NOW_MS));
    let mut session = Session::new(JobMode::Inline);
    session.library.add_file(&lab.root.join("bsb.obr")).unwrap();
    session.library.add_file(&lab.root.join("web.obr")).unwrap();
    session
        .library
        .set_preferred_order(vec!["bsb".into(), "web".into()]);
    let (store, _) = obs_store::UserStore::open(&lab.root.join("user.db")).unwrap();
    session.attach_user(Box::new(store));
    session
}

/// Port of home_tests `a_file_given_at_startup_shows_over_home_even_when_it_is_the_star_bible`:
/// the Resource of a file given on the command line shows on top of the restored Workspace and
/// Home: its Tab focused when it is open (the ★ Bible of the first run's default layout), else
/// opened.
#[gpui_kit::test]
fn a_file_given_at_startup_shows_over_home_even_when_it_is_the_star_bible(cx: &mut TestAppContext) {
    let lab = lab("startup-file");
    write_bibles(&lab);
    // First run: the default layout already shows the ★ Bible (BSB), under Home.
    let (handle, shell) = launch(cx, session_over(&lab), &[], false, Some("bsb"));
    let bsb = tab_of(cx, &shell, &TabKind::Resource("bsb".into())).expect("the BSB's Tab");
    assert_eq!(
        focused_kind(cx, &shell),
        Some(TabKind::Resource("bsb".into()))
    );
    assert!(active_in_its_panel(cx, &shell, bsb));
    assert!(
        tab_of(cx, &shell, &TabKind::Home).is_some(),
        "Home stays open behind it"
    );
    let bsb_tabs = shell.read_with(cx, |s, _| {
        (s.session().workspace.tabs())
            .filter(|t| t.kind == TabKind::Resource("bsb".into()))
            .count()
    });
    assert_eq!(bsb_tabs, 1, "the open Tab is shown, not a second one");
    // With Open Home at launch on, a file not open yet opens over Home.
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.run("home.open_at_launch", &json!({ "on": true }))
                .unwrap();
        })
    });
    quit(cx, handle, shell);
    let (handle, shell) = launch(cx, session_over(&lab), &[], false, Some("web"));
    assert_eq!(
        focused_kind(cx, &shell),
        Some(TabKind::Resource("web".into()))
    );
    let web = tab_of(cx, &shell, &TabKind::Resource("web".into())).unwrap();
    assert!(active_in_its_panel(cx, &shell, web));
    assert!(tab_of(cx, &shell, &TabKind::Home).is_some());
    close(cx, handle, shell);
}

/// Port of home_tests `without_a_bundle_the_starter_library_offer_opens_beside_home_not_over_it`:
/// with no Starter library bundle here, the launch offers its download: Library → Starter
/// library opens in a Panel of its own, beside Home, not over it.
#[gpui_kit::test]
fn without_a_bundle_the_starter_library_offer_opens_beside_home_not_over_it(
    cx: &mut TestAppContext,
) {
    let lab = lab("no-bundle");
    obs_store::clock::fix(Some(support::NOW_MS));
    let mut session = Session::new(JobMode::Inline);
    session.library.set_directory(lab.root.join("library"));
    session.set_search_cache_dir(lab.root.join("cache"));
    let (store, _) = obs_store::UserStore::open(&lab.root.join("user.db")).unwrap();
    session.attach_user(Box::new(store));
    let sync = session.sync_starter_library(None);
    assert!(sync.offer_download);
    let (handle, shell) = launch(cx, session, &[], sync.offer_download, None);
    let home = tab_of(cx, &shell, &TabKind::Home).expect("Home is open");
    let starter =
        tab_of(cx, &shell, &TabKind::StarterLibrary).expect("the Starter library is offered");
    let panels = shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        (ws.panel_of(home), ws.panel_of(starter))
    });
    assert_ne!(panels.0, panels.1, "beside Home, not over it");
    assert!(active_in_its_panel(cx, &shell, home));
    assert!(active_in_its_panel(cx, &shell, starter));
    let shown: Vec<String> = cx
        .update_window(handle, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            gpui_base::test_support::texts(window)
                .iter()
                .filter(|t| t.visible())
                .map(|t| t.text().to_string())
                .collect()
        })
        .unwrap();
    // Home beside the offer is a narrow Panel: one column, as egui's (#528), so later cards
    // such as Quick start are below the fold.
    for t in ["Today's reading", "Starter library"] {
        assert!(
            shown.iter().any(|s| s.contains(t)),
            "{t:?} missing: {shown:?}"
        );
    }
    close(cx, handle, shell);
}

/// New (egui shows `problems.first()` at launch with no test of it): the first of the files
/// and databases the launch could not read is shown as a message over the Workspace; the rest
/// are not.
#[gpui_kit::test]
fn the_first_problem_the_launch_met_is_shown_as_a_message(cx: &mut TestAppContext) {
    let lab = lab("problems");
    write_bibles(&lab);
    let problems = [
        "User database /nowhere/user.db: unable to open database file".to_string(),
        "/nowhere/other.obr: not a Resource file".to_string(),
    ];
    let (handle, shell) = launch(cx, session_over(&lab), &problems, false, None);
    let toast = shell.read_with(cx, |s, _| s.toast().map(str::to_string));
    assert_eq!(toast.as_deref(), Some(problems[0].as_str()));
    close(cx, handle, shell);
}

/// New (`OBS_GPUI_READ`, a developer's hook egui has not; #527 review): a Resource the hook
/// opens at launch (`Shell::read_at_launch`) is not saved over the user's Last session, as the
/// Workspace changes or at quit.
#[gpui_kit::test]
fn a_resource_read_at_launch_is_not_saved_over_the_last_session(cx: &mut TestAppContext) {
    let lab = lab("read-hook");
    write_bibles(&lab);
    let last_session = || {
        let (store, _) = obs_store::UserStore::open(&lab.root.join("user.db")).unwrap();
        store.last_session().unwrap()
    };
    let (handle, shell) = launch(cx, session_over(&lab), &[], false, None);
    quit(cx, handle, shell);
    let before = last_session().expect("the first run's Last session");
    let (handle, shell) = launch(cx, session_over(&lab), &[], false, None);
    cx.update_window(handle, |_, window, cx| {
        shell.update(cx, |s, cx| {
            s.read_at_launch("bsb", Some("John 3:16"), window, cx)
        })
    })
    .unwrap()
    .unwrap();
    settle(cx, handle);
    let read = shell.read_with(cx, |s, _| {
        let ws = &s.session().workspace;
        (ws.focused().and_then(|t| ws.tab(t))).and_then(|t| t.history.current())
    });
    assert_eq!(
        read,
        Some(v(Book::John, 3, 16)),
        "the hook's Tab reads there"
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    settle(cx, handle);
    quit(cx, handle, shell);
    // (The Panels' shares may be written again as the second launch lays them out, before
    // the hook's Resource opens.)
    let at_john = "\"chapter\":3,\"verse\":16";
    assert!(!before.contains(at_john), "{before}");
    let after = last_session().expect("the Last session");
    assert!(
        !after.contains(at_john),
        "the hook's Tab is not saved: {after}"
    );
    drop(lab);
}
