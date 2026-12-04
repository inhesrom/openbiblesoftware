//! The First-run tour's Coach marks on GPUI (#218), driven headlessly (#379): at the first
//! launch over Home and never again, each Coach mark ringing what it explains, Next, Back,
//! Done, Skip tour and Esc, and a target that is not on screen. Each test ports the egui
//! `tour_tests.rs` test of the same name.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_base::test_support::{ElementSnapshot, texts};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Pixels, Role, TestAppContext, Window, point,
    px, size,
};
use obs_engine::{Launcher, TOUR_STEPS, TabKind, TourTarget};
use obs_ui_gpui::Shell;
use obs_ui_gpui::command_box::BOX_LABEL;
use obs_ui_gpui::tokens::WINDOW_HEIGHT;

/// The tour's window: wide enough for the Library and Guides Launchers beside egui's menu bar
/// (#480): 1280 points with the bundled fonts (as Linux's test platform lays text out);
/// macOS's test platform lays text out wider, so there it is the egui gallery's 1400.
#[cfg(target_os = "macos")]
const WINDOW_WIDTH: f32 = 1400.0;
#[cfg(not(target_os = "macos"))]
const WINDOW_WIDTH: f32 = obs_ui_gpui::tokens::WINDOW_WIDTH;
use serde_json::json;
use support::Driver;

/// Open the main window over `session` and launch as the app does
/// (`Shell::restore_at_launch`): the Last session (or the default layout), Home on the first
/// run, and the tour.
fn launch(
    cx: &mut TestAppContext,
    session: obs_engine::Session,
) -> (AnyWindowHandle, Entity<Shell>) {
    launch_sized(cx, session, WINDOW_WIDTH, WINDOW_HEIGHT)
}

/// [`launch`] in a window `width` by `height` points.
fn launch_sized(
    cx: &mut TestAppContext,
    session: obs_engine::Session,
    width: f32,
    height: f32,
) -> (AnyWindowHandle, Entity<Shell>) {
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(height)),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    cx.update(|cx| shell.update(cx, |s, _| s.restore_at_launch()));
    settle(cx, handle);
    (handle, shell)
}

/// The window over the fixtures' Session, launched (the egui tests' `Harness::new`).
fn open(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (session, lab) = support::session(name);
    let (handle, shell) = launch(cx, session);
    (handle, shell, lab)
}

/// Close the window, so the Session closes its User database (the app quitting).
fn close_window(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: Entity<Shell>) {
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

fn close(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
) {
    close_window(cx, handle, shell);
    drop(lab);
}

fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    for _ in 0..3 {
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

fn run(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str, params: serde_json::Value) {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.run(id, &params).unwrap_or_else(|| panic!("{id} failed"));
            cx.notify();
        })
    });
}

fn with_window<R>(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    f: impl FnOnce(&mut Window, &mut gpui_kit::App) -> R,
) -> R {
    let out = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            f(window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    out
}

fn click_at(cx: &mut TestAppContext, handle: AnyWindowHandle, at: gpui_kit::Point<Pixels>) {
    with_window(cx, handle, |window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    });
    settle(cx, handle);
}

fn press(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &str) {
    with_window(cx, handle, |w, cx| w.press(key, cx));
    settle(cx, handle);
}

fn labelled(window: &Window, label: &str) -> Vec<ElementSnapshot> {
    window
        .elements()
        .into_iter()
        .filter(|e| e.label() == Some(label))
        .collect()
}

fn shown_texts(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<String> {
    with_window(cx, handle, |w, _| {
        texts(w)
            .into_iter()
            .filter(|t| t.visible())
            .map(|t| t.text().to_string())
            .collect()
    })
}

fn step(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Option<usize> {
    cx.update(|cx| shell.read(cx).session().tour().step().map(|(i, _)| i))
}

fn target_now(cx: &mut TestAppContext, shell: &Entity<Shell>) -> TourTarget {
    cx.update(|cx| shell.read(cx).session().tour().step().unwrap().1.target)
}

/// The Coach mark's card drawn last frame, and what it pointed at.
fn card(cx: &mut TestAppContext, shell: &Entity<Shell>) -> (Option<TourTarget>, Bounds<Pixels>) {
    cx.update(|cx| shell.read(cx).coach_mark_drawn())
        .expect("a Coach mark is drawn")
}

fn tour_target(cx: &mut TestAppContext, shell: &Entity<Shell>, t: TourTarget) -> Bounds<Pixels> {
    cx.update(|cx| shell.read(cx).tour_target(t))
        .unwrap_or_else(|| panic!("{t:?} is not laid out"))
}

fn contains(outer: Bounds<Pixels>, at: gpui_kit::Point<Pixels>) -> bool {
    outer.contains(&at)
}

/// `b` made smaller by `by` on every side.
fn shrink(b: Bounds<Pixels>, by: f32) -> Bounds<Pixels> {
    Bounds {
        origin: point(b.origin.x + px(by), b.origin.y + px(by)),
        size: size(b.size.width - px(2.0 * by), b.size.height - px(2.0 * by)),
    }
}

/// Click the Coach mark's button `label`.
fn press_on_card(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    label: &str,
) {
    let (_, rect) = card(cx, shell);
    let at = with_window(cx, handle, |w, _| {
        labelled(w, label)
            .into_iter()
            .map(|e| e.bounds().center())
            .find(|c| contains(rect, *c))
            .unwrap_or_else(|| panic!("no {label:?} on the Coach mark {rect:?}"))
    });
    click_at(cx, handle, at);
}

/// Acceptance (#218): the tour runs on first launch and never again unless replayed.
#[gpui_kit::test]
fn the_tour_runs_over_home_at_the_first_launch_and_never_again_unless_replayed(
    cx: &mut TestAppContext,
) {
    let (session, lab) = support::session("tour-first");
    let (handle, shell) = launch(cx, session);
    assert!(
        cx.update(|cx| (shell.read(cx).session().workspace.tabs()).any(|t| t.kind == TabKind::Home)),
        "the first launch opens Home"
    );
    assert_eq!(step(cx, &shell), Some(0));
    let (target, _) = card(cx, &shell);
    assert_eq!(target, Some(TourTarget::Toolbar));
    let shown = shown_texts(cx, handle);
    assert!(
        shown.contains(&format!("Tour · 1 of {}", TOUR_STEPS.len())),
        "{shown:?}"
    );
    assert!(shown.iter().any(|t| t == TOUR_STEPS[0].title));
    // Quit in the middle of it.
    press_on_card(cx, handle, &shell, "Next");
    assert_eq!(step(cx, &shell), Some(1));
    close_window(cx, handle, shell);

    for _ in 0..2 {
        let (handle, shell) = launch(cx, support::reopen(&lab));
        assert_eq!(step(cx, &shell), None, "the tour came back");
        assert!(cx.update(|cx| shell.read(cx).coach_mark_drawn()).is_none());
        close_window(cx, handle, shell);
    }

    // Help → Take the tour replays it.
    let (handle, shell) = launch(cx, support::reopen(&lab));
    let help = with_window(cx, handle, |w, _| {
        labelled(w, "Help")
            .into_iter()
            .find(|e| format!("{:?}", e.path()).contains("menu-Help"))
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, handle, help);
    let take = with_window(cx, handle, |w, _| {
        labelled(w, "Take the tour")
            .into_iter()
            .find(|e| e.role() == Some(Role::MenuItem))
            .expect("Help → Take the tour")
            .bounds()
            .center()
    });
    click_at(cx, handle, take);
    assert_eq!(step(cx, &shell), Some(0));
    close(cx, handle, shell, lab);
}

/// Each Coach mark rings what it explains and sits beside it, not over it; Next steps on, Back
/// steps back, and Done on the last ends the tour.
#[gpui_kit::test]
fn each_coach_mark_points_at_what_it_explains(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "tour-each");
    run(cx, &shell, "help.tour", json!({}));
    settle(cx, handle);
    for (i, s) in TOUR_STEPS.iter().enumerate() {
        assert_eq!(step(cx, &shell), Some(i));
        let (target, rect) = card(cx, &shell);
        assert_eq!(target, Some(s.target), "{} is not on screen", s.title);
        let at = tour_target(cx, &shell, s.target);
        assert!(
            !rect.intersects(&shrink(at, 2.0)) || s.target == TourTarget::WordStudy,
            "{}: the card {rect:?} covers {at:?}",
            s.title
        );
        // Inside the window, as egui's constrained Area keeps it.
        let window = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)),
        };
        assert!(
            window.contains(&rect.origin) && window.contains(&rect.bottom_right()),
            "{}: the card {rect:?} leaves the window",
            s.title
        );
        let shown = shown_texts(cx, handle);
        assert!(shown.iter().any(|t| t == s.title), "{shown:?}");
        if i == 1 {
            press_on_card(cx, handle, &shell, "Back");
            assert_eq!(step(cx, &shell), Some(0));
            press_on_card(cx, handle, &shell, "Next");
        }
        let last = i + 1 == TOUR_STEPS.len();
        press_on_card(cx, handle, &shell, if last { "Done" } else { "Next" });
    }
    assert_eq!(step(cx, &shell), None);
    assert!(cx.update(|cx| shell.read(cx).coach_mark_drawn()).is_none());
    close(cx, handle, shell, lab);
}

/// The Library Coach mark points at the Library Launcher; Word Study at the Bible's text.
#[gpui_kit::test]
fn the_launcher_coach_marks_ring_their_launchers(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "tour-launchers");
    run(cx, &shell, "help.tour", json!({}));
    run(cx, &shell, "tour.next", json!({}));
    settle(cx, handle);
    let library = tour_target(cx, &shell, TourTarget::Library);
    let launcher = |w: &Window, which: Launcher| -> Vec<ElementSnapshot> {
        labelled(w, which.title())
            .into_iter()
            .filter(|e| format!("{:?}", e.path()).contains(&format!("launcher-{}", which.id())))
            .collect()
    };
    assert!(
        with_window(cx, handle, |w, _| launcher(w, Launcher::Library)
            .iter()
            .any(|e| contains(library, e.bounds().center()))),
        "{library:?}"
    );
    let (_, rect) = card(cx, &shell);
    assert!(
        rect.top() > library.bottom(),
        "the card is under the Launcher"
    );
    run(cx, &shell, "tour.next", json!({}));
    settle(cx, handle);
    // The Link set chip of the Bible the tour shows, for the Word Study step below.
    let chip = tour_target(cx, &shell, TourTarget::LinkSets);
    run(cx, &shell, "tour.next", json!({}));
    settle(cx, handle);
    let guides = tour_target(cx, &shell, TourTarget::PassageGuide);
    assert!(with_window(cx, handle, |w, _| launcher(
        w,
        Launcher::Guides
    )
    .iter()
    .any(|e| contains(guides, e.bounds().center()))));
    run(cx, &shell, "tour.next", json!({}));
    settle(cx, handle);
    // The Bible's text: under its Tab's header (the chip), across its Panel, where its reading
    // pane is.
    let text = tour_target(cx, &shell, TourTarget::WordStudy);
    assert!(text.top() >= chip.bottom(), "{text:?} under {chip:?}");
    assert!(
        text.left() <= chip.left() && chip.right() <= text.right(),
        "{text:?} across {chip:?}"
    );
    let pane = cx.update(|cx| {
        let s = shell.read(cx);
        let bible = s.session().workspace.focused().unwrap();
        s.pane(bible)
            .expect("the Bible's reading pane")
            .read(cx)
            .bounds()
    });
    assert!(
        shrink(text, -1.0).contains(&pane.origin)
            && shrink(text, -1.0).contains(&pane.bottom_right()),
        "the Bible's text {pane:?} is not in {text:?}"
    );
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn skip_tour_and_esc_end_the_tour(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "tour-skip");
    run(cx, &shell, "help.tour", json!({}));
    settle(cx, handle);
    press_on_card(cx, handle, &shell, "Skip tour");
    assert_eq!(step(cx, &shell), None);
    run(cx, &shell, "help.tour", json!({}));
    run(cx, &shell, "tour.next", json!({}));
    settle(cx, handle);
    press(cx, handle, "escape");
    assert_eq!(step(cx, &shell), None);
    close(cx, handle, shell, lab);
}

fn box_focused(window: &Window) -> bool {
    labelled(window, BOX_LABEL)
        .iter()
        .any(|e| e.focused() == Some(true))
}

/// Esc closes what is open over the window first (a Launcher's pane the Library Coach mark
/// invites a click on, a window, the Command box with the keyboard), and the tour stays at
/// its Coach mark; with nothing open, the next Esc skips the tour. The window is Customize
/// toolbar…: the GPUI app has no Fonts window yet (the egui test's).
#[gpui_kit::test]
fn esc_closes_a_pane_window_or_field_before_it_skips_the_tour(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "tour-esc");
    run(cx, &shell, "help.tour", json!({}));
    run(cx, &shell, "tour.next", json!({}));
    settle(cx, handle);
    assert_eq!(target_now(cx, &shell), TourTarget::Library);
    let library = tour_target(cx, &shell, TourTarget::Library);
    click_at(cx, handle, library.center());
    assert_eq!(
        cx.update(|cx| shell.read(cx).toolbar().open),
        Some(Launcher::Library)
    );
    press(cx, handle, "escape");
    assert_eq!(
        cx.update(|cx| shell.read(cx).toolbar().open),
        None,
        "Esc closes the Library pane"
    );
    assert_eq!(
        step(cx, &shell),
        Some(1),
        "and the tour stays at its Coach mark"
    );

    run(cx, &shell, "view.toolbar_customize", json!({}));
    settle(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).toolbar().customizing.is_some()));
    press(cx, handle, "escape");
    assert!(
        cx.update(|cx| shell.read(cx).toolbar().customizing.is_none()),
        "Esc closes the Customize toolbar window"
    );
    assert_eq!(step(cx, &shell), Some(1));

    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    assert!(
        with_window(cx, handle, |w, _| box_focused(w)),
        "the Command box has the keyboard"
    );
    press(cx, handle, "escape");
    assert!(
        !with_window(cx, handle, |w, _| box_focused(w)),
        "Esc leaves the Command box"
    );
    assert_eq!(step(cx, &shell), Some(1));

    press(cx, handle, "escape");
    assert_eq!(
        step(cx, &shell),
        None,
        "with nothing open, Esc skips the tour"
    );
    close(cx, handle, shell, lab);
}

/// The Notes surfaces' part of the egui tour's Esc order (#395, the egui `tour_keys`): Esc in a
/// Note being edited in its card, or in the Copy verses window, leaves that first; the tour
/// stays at its Coach mark.
#[gpui_kit::test]
fn esc_leaves_a_note_being_edited_or_copy_verses_before_it_skips_the_tour(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "tour-esc-notes");
    run(
        cx,
        &shell,
        "annotation.note",
        json!({ "passage": "Gen 1:1", "body": "Beginnings" }),
    );
    // The first launch's tour and Home put away, so the card is in view to be clicked.
    if cx.update(|cx| shell.read(cx).session().tour().is_running()) {
        run(cx, &shell, "tour.skip", json!({}));
    }
    let home = cx.update(|cx| {
        (shell.read(cx).session().workspace.tabs())
            .find(|t| t.kind == TabKind::Home)
            .map(|t| t.id)
    });
    if let Some(home) = home {
        run(cx, &shell, "tab.close", json!({ "tab": home.0 }));
    }
    run(cx, &shell, "tool.notes", json!({ "split": true }));
    let _ = cx.update_window(handle, |_, window, _| window.activate_window());
    // The card's text laid out off the UI thread.
    for _ in 0..400 {
        settle(cx, handle);
        let busy =
            cx.update(|cx| (shell.read(cx).notes_view()).is_some_and(|v| v.read(cx).has_pending()));
        if !busy {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    cx.update_window(handle, |_, window, cx| {
        window.click_label("Edit the Note on Genesis 1:1", cx);
    })
    .unwrap();
    settle(cx, handle);
    run(cx, &shell, "help.tour", json!({}));
    run(cx, &shell, "tour.next", json!({}));
    settle(cx, handle);
    assert!(
        cx.update(|cx| shell.read(cx).card_edit().is_some()),
        "the Note is being edited"
    );
    press(cx, handle, "escape");
    assert!(
        cx.update(|cx| shell.read(cx).card_edit().is_none()),
        "Esc leaves the Note"
    );
    assert_eq!(step(cx, &shell), Some(1), "and the tour stays");

    run(cx, &shell, "tool.copy_verses", json!({}));
    settle(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).copy_window().is_some()));
    press(cx, handle, "escape");
    assert!(
        cx.update(|cx| shell.read(cx).copy_window().is_none()),
        "Esc closes Copy verses"
    );
    assert_eq!(step(cx, &shell), Some(1));
    close(cx, handle, shell, lab);
}

/// A target not on screen (the toolbar Auto-hidden, so no Launchers drawn) puts its Coach mark
/// in the middle of the window.
#[gpui_kit::test]
fn a_coach_mark_whose_target_is_hidden_shows_in_the_middle_of_the_window(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "tour-hidden");
    run(cx, &shell, "view.toolbar_auto_hide", json!({}));
    let middle = point(px(WINDOW_WIDTH / 2.0), px(WINDOW_HEIGHT / 2.0));
    with_window(cx, handle, |w, cx| w.pointer_move(middle, cx));
    settle(cx, handle);
    run(cx, &shell, "help.tour", json!({}));
    run(cx, &shell, "tour.next", json!({}));
    settle(cx, handle);
    assert_eq!(target_now(cx, &shell), TourTarget::Library);
    let (target, rect) = card(cx, &shell);
    assert_eq!(target, None);
    let c = rect.center();
    let off = ((c.x - middle.x).as_f32().powi(2) + (c.y - middle.y).as_f32().powi(2)).sqrt();
    assert!(off < 2.0, "{rect:?} is not in the middle");
    close(cx, handle, shell, lab);
}

/// egui keeps the card inside the window wherever it goes (its constrained Area): in a window
/// narrower or shorter than the usual one too, beside its target as well as under or over it.
#[gpui_kit::test]
fn every_coach_mark_stays_inside_a_small_window(cx: &mut TestAppContext) {
    for (width, height) in [(640.0, 560.0), (900.0, 420.0), (520.0, 720.0)] {
        let (session, lab) = support::session(&format!("tour-small-{width}x{height}"));
        let (handle, shell) = launch_sized(cx, session, width, height);
        let window = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(height)),
        };
        for s in TOUR_STEPS.iter() {
            settle(cx, handle);
            let (_, rect) = card(cx, &shell);
            assert!(
                rect.left() >= window.left() - px(0.5)
                    && rect.top() >= window.top() - px(0.5)
                    && rect.right() <= window.right() + px(0.5)
                    && rect.bottom() <= window.bottom() + px(0.5),
                "{width}x{height}, {}: the card {rect:?} leaves the window",
                s.title
            );
            run(cx, &shell, "tour.next", json!({}));
        }
        close(cx, handle, shell, lab);
    }
}

/// The card never shows in the middle of the window for a frame when the tour starts: the
/// frame before drew no targets, so its first frame draws no card and asks for the next, which
/// draws it at its target.
#[gpui_kit::test]
fn the_card_shows_at_its_target_from_its_first_frame(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "tour-first-frame");
    run(cx, &shell, "tour.skip", json!({}));
    settle(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).coach_mark_drawn()).is_none());
    run(cx, &shell, "help.tour", json!({}));
    // Each frame from the tour's start (one may already have been drawn for the command).
    for frame in 0..3 {
        let drawn = cx.update(|cx| shell.read(cx).coach_mark_drawn());
        assert!(
            !matches!(drawn, Some((None, _))),
            "frame {frame} drew the card in the middle: {drawn:?}"
        );
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
    }
    settle(cx, handle);
    let (target, _) = card(cx, &shell);
    assert_eq!(target, Some(target_now(cx, &shell)));
    close(cx, handle, shell, lab);
}
