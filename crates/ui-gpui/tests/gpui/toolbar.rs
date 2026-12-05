//! The toolbar Launchers' panes (#478) through the TestPlatform driver: the egui
//! `toolbar_tests.rs` pane tests under their names, each pane from the keyboard and the mouse,
//! opening a Resource in two interactions, docking one by dragging it, Layout cards with
//! thumbnails, and the Launchers' accessible names (the light and dark `previews` are the
//! rendering scenes `library-pane`, `library-pane-searching`, `guides-pane`, `tools-pane`,
//! `layouts-pane`).

use gpui_base::test_support::{ElementSnapshot, texts};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Keystroke, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, TestAppContext,
    Window, point, px,
};
use obs_engine::{Guide, Launcher, TabId, TabKind, Tool};
use obs_scripture::{Book, Verse};
use obs_ui_gpui::Shell;
use serde_json::{Value, json};

use crate::support::{self, Driver as _};

/// The main window over the fixtures' Session, launched as the app launches without the
/// First-run tour or Home over the Tabs (KJV, then the Library and Word Info); motion reduced.
struct O {
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
}

/// Wide enough for all four Launchers beside the menu bar's menus.
const WIDTH: f32 = 1600.0;

fn launch(cx: &mut TestAppContext, name: &str, height: f32) -> O {
    launch_without(cx, name, height, &[])
}

/// [`launch`], with the Resources `without` removed from the Library first.
fn launch_without(cx: &mut TestAppContext, name: &str, height: f32, without: &[&str]) -> O {
    launch_at(cx, name, WIDTH, height, without)
}

/// [`launch_without`], the window `width` wide.
fn launch_at(cx: &mut TestAppContext, name: &str, width: f32, height: f32, without: &[&str]) -> O {
    let (mut session, lab) = support::session(name);
    session.appearance.reduce_motion = true;
    for id in without {
        session
            .library
            .remove(id)
            .expect("in the fixtures' Library");
    }
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = gpui_kit::Bounds {
            origin: point(px(0.), px(0.)),
            size: gpui_kit::size(px(width), px(height)),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    let o = O { handle, shell, lab };
    cx.update(|cx| {
        o.shell.update(cx, |s, _| {
            s.restore_at_launch();
            if s.session().tour().is_running() {
                s.run("tour.skip", &json!({}));
            }
            let homes: Vec<TabId> = (s.session().workspace.tabs())
                .filter(|tab| tab.kind == TabKind::Home)
                .map(|tab| tab.id)
                .collect();
            for home in homes {
                s.run("tab.close", &json!({ "tab": home.0 }));
            }
        })
    });
    settle(cx, &o);
    o
}

fn close(cx: &mut TestAppContext, o: O) {
    let O { handle, shell, lab } = o;
    drop(shell);
    cx.update_window(handle, |_, w, _| w.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

/// Run queued jobs and draw until no shown pane has a layout pending.
fn settle(cx: &mut TestAppContext, o: &O) {
    for _ in 0..400 {
        cx.update(|cx| o.shell.update(cx, |s, _| s.session().jobs().pump(16)));
        frame(cx, o);
        let busy = cx.update(|cx| {
            let s = o.shell.read(cx);
            let ws = &s.session().workspace;
            ws.tabs().any(|tab| {
                let shown = ws.panel_of(tab.id).and_then(|p| ws.active_in(p)) == Some(tab.id);
                shown
                    && s.pane(tab.id).is_some_and(|p| {
                        p.read(cx).view().has_pending() || p.read(cx).view().is_following()
                    })
            })
        });
        if !busy {
            frame(cx, o);
            frame(cx, o);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("never settled");
}

fn frame(cx: &mut TestAppContext, o: &O) {
    cx.update_window(o.handle, |_, w, cx| w.frame(cx)).unwrap();
    cx.run_until_parked();
}

fn run(cx: &mut TestAppContext, o: &O, id: &str, params: Value) -> Option<Value> {
    let out = cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            cx.notify();
            s.run(id, &params)
        })
    });
    settle(cx, o);
    out
}

fn with_window<R>(
    cx: &mut TestAppContext,
    o: &O,
    f: impl FnOnce(&mut Window, &mut gpui_kit::App) -> R,
) -> R {
    let out = cx
        .update_window(o.handle, |_, w, cx| {
            w.frame(cx);
            f(w, cx)
        })
        .unwrap();
    cx.run_until_parked();
    out
}

fn elements(cx: &mut TestAppContext, o: &O) -> Vec<ElementSnapshot> {
    with_window(cx, o, |w, _| w.elements())
}

fn press(cx: &mut TestAppContext, o: &O, key: &str) {
    cx.update_window(o.handle, |_, w, cx| w.press(key, cx))
        .unwrap();
    settle(cx, o);
}

fn type_text(cx: &mut TestAppContext, o: &O, text: &str) {
    cx.update_window(o.handle, |_, w, cx| w.type_text(text, cx))
        .unwrap();
    settle(cx, o);
}

/// `text` typed, then `key` pressed, with no frame drawn between them: as a fast typist, or
/// a paste then Enter, delivers them (egui's `type_and_enter`, `event_then_delete`).
fn type_then_press(cx: &mut TestAppContext, o: &O, text: &str, key: &str) {
    cx.update_window(o.handle, |_, w, cx| {
        for c in text.chars() {
            let s = c.to_string();
            let mut keystroke = Keystroke::parse_with_os(&s, cx.platform_info().os).unwrap();
            keystroke.key_char = Some(s);
            w.dispatch_keystroke(keystroke, cx);
        }
        let keystroke = Keystroke::parse_with_os(key, cx.platform_info().os).unwrap();
        w.dispatch_event(
            gpui_kit::KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            }
            .to_platform_input(),
            cx,
        );
        w.dispatch_event(gpui_kit::KeyUpEvent { keystroke }.to_platform_input(), cx);
        w.frame(cx);
    })
    .unwrap();
    settle(cx, o);
}

/// A press and release of the left button at `at`, holding `modifiers`.
fn click_with(cx: &mut TestAppContext, o: &O, at: Point<Pixels>, modifiers: Modifiers) {
    cx.update_window(o.handle, |_, w, cx| {
        w.pointer_move(at, cx);
        w.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        w.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        w.frame(cx);
    })
    .unwrap();
    settle(cx, o);
}

fn click(cx: &mut TestAppContext, o: &O, at: Point<Pixels>) {
    click_with(cx, o, at, Modifiers::default());
}

/// Press at `from` and move in ten steps to `to` with the button held.
fn drag_over(cx: &mut TestAppContext, o: &O, from: Point<Pixels>, to: Point<Pixels>) {
    cx.update_window(o.handle, |_, w, cx| {
        w.pointer_move(from, cx);
        w.pointer_down(from, cx);
    })
    .unwrap();
    move_held(cx, o, from, to);
}

/// Move in ten steps from `from` to `to` with the button still held.
fn move_held(cx: &mut TestAppContext, o: &O, from: Point<Pixels>, to: Point<Pixels>) {
    cx.update_window(o.handle, |_, w, cx| {
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            let at = point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            w.dispatch_event(
                MouseMoveEvent {
                    position: at,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::default(),
                }
                .to_platform_input(),
                cx,
            );
            w.frame(cx);
        }
    })
    .unwrap();
    settle(cx, o);
}

/// Let the button go at `at`.
fn release(cx: &mut TestAppContext, o: &O, at: Point<Pixels>) {
    cx.update_window(o.handle, |_, w, cx| w.pointer_up(at, cx))
        .unwrap();
    settle(cx, o);
}

fn open(cx: &mut TestAppContext, o: &O) -> Option<Launcher> {
    cx.update(|cx| o.shell.read(cx).toolbar().open)
}

fn selected(cx: &mut TestAppContext, o: &O) -> usize {
    cx.update(|cx| o.shell.read(cx).toolbar().panes.selected)
}

fn query(cx: &mut TestAppContext, o: &O) -> String {
    cx.update(|cx| o.shell.read(cx).toolbar().panes.query(cx))
}

fn tabs_of(cx: &mut TestAppContext, o: &O, id: &str) -> Vec<TabId> {
    cx.update(|cx| {
        (o.shell.read(cx).session().workspace.tabs())
            .filter(|t| t.kind == TabKind::Resource(id.into()))
            .map(|t| t.id)
            .collect()
    })
}

fn focused_kind(cx: &mut TestAppContext, o: &O) -> Option<TabKind> {
    cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.focused().and_then(|t| ws.tab(t)).map(|t| t.kind.clone())
    })
}

/// Each Panel's Tabs' titles, left to right.
fn panels(cx: &mut TestAppContext, o: &O) -> Vec<Vec<String>> {
    cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.panels()
            .map(|(_, tabs)| {
                tabs.iter()
                    .filter_map(|t| ws.tab(*t).map(|t| t.title.clone()))
                    .collect()
            })
            .collect()
    })
}

/// The open pane's frame, as laid out.
fn pane(cx: &mut TestAppContext, o: &O) -> Bounds<Pixels> {
    (elements(cx, o).into_iter())
        .find(|e| in_frame(e.path()) && format!("{:?}", e.path().last()).contains("pane-frame"))
        .expect("a pane is open")
        .bounds()
}

/// The element whose path ends in `id`, as laid out.
fn laid_out(cx: &mut TestAppContext, o: &O, id: &str) -> Bounds<Pixels> {
    let last = format!("Some(Name({id:?}))");
    (elements(cx, o).into_iter())
        .find(|e| format!("{:?}", e.path().last()) == last)
        .unwrap_or_else(|| panic!("no {id}"))
        .bounds()
}

/// Each Panel's frame (its Tab strip and content), as laid out.
fn panel_frames(cx: &mut TestAppContext, o: &O) -> Vec<Bounds<Pixels>> {
    (elements(cx, o).into_iter())
        .filter(|e| format!("{:?}", e.path().last()).contains("NamedInteger(\"panel\""))
        .map(|e| e.bounds())
        .collect()
}

/// Whether a GPUI path is inside a Launcher's pane.
fn in_frame(path: &[gpui_kit::ElementId]) -> bool {
    format!("{path:?}").contains("launcher-pane-frame")
}

/// Texts shown in the open pane.
fn pane_texts(cx: &mut TestAppContext, o: &O) -> Vec<String> {
    with_window(cx, o, |w, _| {
        (texts(w).into_iter())
            .filter(|t| t.visible() && in_frame(t.path()))
            .map(|t| t.text().to_string())
            .collect()
    })
}

/// Where `text` is shown in the open pane (the last, top to bottom).
fn in_pane(cx: &mut TestAppContext, o: &O, text: &str) -> Point<Pixels> {
    let found = with_window(cx, o, |w, _| {
        (texts(w).into_iter())
            .filter(|t| t.visible() && t.text() == text && in_frame(t.path()))
            .map(|t| t.bounds().center())
            .next_back()
    });
    found.unwrap_or_else(|| panic!("{text:?} not in the pane: {:?}", pane_texts(cx, o)))
}

/// Where a Launcher's button is.
fn button(cx: &mut TestAppContext, o: &O, which: Launcher) -> Point<Pixels> {
    (elements(cx, o).into_iter())
        .find(|e| {
            e.label() == Some(which.title())
                && format!("{:?}", e.path()).contains(&format!("launcher-{}", which.id()))
        })
        .unwrap_or_else(|| panic!("no {} Launcher", which.title()))
        .bounds()
        .center()
}

fn ge(c: u16, v: u16) -> Verse {
    Verse::new(Book::Genesis, c, v)
}

/// The Passage Tab `tab` shows now.
fn location(cx: &mut TestAppContext, o: &O, tab: TabId) -> Option<Verse> {
    cx.update(|cx| {
        (o.shell.read(cx).session().workspace.tab(tab)).and_then(|t| t.history.current())
    })
}

fn guide_tab(cx: &mut TestAppContext, o: &O, guide: Guide) -> Option<TabId> {
    cx.update(|cx| {
        (o.shell.read(cx).session().workspace.tabs())
            .find(|t| t.kind == TabKind::Guide(guide))
            .map(|t| t.id)
    })
}

fn kjv(cx: &mut TestAppContext, o: &O) -> TabId {
    tabs_of(cx, o, "kjv-strongs")[0]
}

fn saved_layouts(cx: &mut TestAppContext, o: &O) -> Vec<String> {
    cx.update(|cx| {
        (o.shell.read(cx).session().user.as_ref())
            .unwrap()
            .layouts()
            .unwrap()
    })
}

/// The Workspace with a second Bible split off and saved as "Two Bibles" (egui's
/// `layouts_harness`).
fn layouts_window(cx: &mut TestAppContext, name: &str, height: f32) -> O {
    layouts_window_without(cx, name, height, &[])
}

/// [`layouts_window`] over a Library without the Resources `without`.
fn layouts_window_without(cx: &mut TestAppContext, name: &str, height: f32, without: &[&str]) -> O {
    let o = launch_without(cx, name, height, without);
    run(cx, &o, "layout.reset", json!({}));
    run(
        cx,
        &o,
        "resource.open",
        json!({ "id": "bsb", "split": true }),
    );
    run(cx, &o, "layout.save", json!({ "name": "Two Bibles" }));
    o
}

#[gpui_kit::test]
fn opening_any_resource_takes_two_interactions_library_then_type_and_enter(
    cx: &mut TestAppContext,
) {
    let o = launch(cx, "toolbar-two-interactions", 800.0);
    let k = kjv(cx, &o);
    let kjv_panel = cx.update(|cx| o.shell.read(cx).session().workspace.panel_of(k));
    run(cx, &o, "tab.focus", json!({ "tab": k.0 }));
    assert!(tabs_of(cx, &o, "bsb").is_empty());
    // 1: the Library Launcher.
    let at = button(cx, &o, Launcher::Library);
    click(cx, &o, at);
    assert_eq!(open(cx, &o), Some(Launcher::Library));
    // 2: type, then Enter. The keyboard is already in the search field.
    type_text(cx, &o, "bsb");
    press(cx, &o, "enter");
    let bsb = tabs_of(cx, &o, "bsb");
    assert_eq!(bsb.len(), 1);
    let (focused, panel) = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        (ws.focused(), ws.panel_of(bsb[0]))
    });
    assert_eq!(focused, Some(bsb[0]));
    assert_eq!(panel, kjv_panel, "in the focused Panel");
    assert_eq!(open(cx, &o), None, "the pane closed");

    // The same from the keyboard alone: Alt+L, then type and Enter. A title, a type or a
    // language finds it too.
    press(cx, &o, "alt-l");
    assert_eq!(open(cx, &o), Some(Launcher::Library));
    type_text(cx, &o, "greek");
    let texts = pane_texts(cx, &o);
    assert!(
        texts.iter().any(|t| t == "BEST MATCHES") && texts.iter().any(|t| t == "Bible · Greek"),
        "{texts:?}"
    );
    press(cx, &o, "enter");
    assert!(
        matches!(focused_kind(cx, &o), Some(TabKind::Resource(id)) if id.starts_with("tagnt")),
        "{:?}",
        focused_kind(cx, &o)
    );
    close(cx, o);
}

#[gpui_kit::test]
fn the_library_pane_lists_recent_and_preferred_rows_and_its_links_work_from_the_keyboard(
    cx: &mut TestAppContext,
) {
    let o = launch(cx, "toolbar-library-rows", 800.0);
    press(cx, &o, "alt-l");
    let texts = pane_texts(cx, &o);
    for t in [
        "RECENT",
        "BIBLES",
        "KJV (test)",
        "Matthew Henry (test)",
        "Open full Library",
        "Import…",
        "Get Resources…",
        "Get Bibles…",
        "Starter library",
    ] {
        assert!(texts.iter().any(|x| x == t), "{t} missing: {texts:?}");
    }
    // Recent comes first.
    assert!(in_pane(cx, &o, "RECENT").y < in_pane(cx, &o, "BIBLES").y);
    // Esc closes it.
    press(cx, &o, "escape");
    assert_eq!(open(cx, &o), None);

    // ↓ walks the rows (Recent's, then each type's Preferred rows) into the footer links;
    // Enter on Open full Library opens the Library Tab.
    let library = cx.update(|cx| {
        (o.shell.read(cx).session().workspace.tabs())
            .find(|t| t.kind == TabKind::Library)
            .map(|t| t.id)
            .unwrap()
    });
    run(cx, &o, "tab.close", json!({ "tab": library.0 }));
    press(cx, &o, "alt-l");
    let rows = cx.update(|cx| {
        let s = o.shell.read(cx).session();
        s.library_launcher("")
            .iter()
            .map(|(_, r)| r.len())
            .sum::<usize>()
            + s.favorites().len().min(4)
    });
    for _ in 0..rows {
        press(cx, &o, "down");
    }
    assert_eq!(selected(cx, &o), rows);
    press(cx, &o, "enter");
    assert_eq!(focused_kind(cx, &o), Some(TabKind::Library));

    // Ctrl/Cmd-click: always a new Tab, even with the KJV open already, split off as a new
    // Panel (the KJV is in Recent and under Bibles: the second row of it is clicked).
    assert_eq!(tabs_of(cx, &o, "kjv-strongs").len(), 1);
    let before = panels(cx, &o).len();
    let at = button(cx, &o, Launcher::Library);
    click(cx, &o, at);
    let row = in_pane(cx, &o, "KJV (test)");
    let secondary = cx.update(|cx| Modifiers::secondary_key(cx));
    click_with(cx, &o, row, secondary);
    assert_eq!(tabs_of(cx, &o, "kjv-strongs").len(), 2);
    assert_eq!(panels(cx, &o).len(), before + 1);

    // A click outside closes the pane without running anything.
    let log = cx.update(|cx| o.shell.read(cx).session().command_log().len());
    let at = button(cx, &o, Launcher::Library);
    click(cx, &o, at);
    assert_eq!(open(cx, &o), Some(Launcher::Library));
    click(cx, &o, point(px(700.0), px(760.0)));
    assert_eq!(open(cx, &o), None);
    let ran = cx.update(|cx| o.shell.read(cx).session().command_log()[log..].to_vec());
    assert!(!ran.contains(&"toolbar.open_resource"), "{ran:?}");
    close(cx, o);
}

#[gpui_kit::test]
fn a_resource_dragged_out_of_the_library_pane_docks_where_it_is_dropped(cx: &mut TestAppContext) {
    let o = launch(cx, "toolbar-library-drag", 800.0);
    run(cx, &o, "layout.reset", json!({}));
    assert_eq!(panels(cx, &o).len(), 2, "{:?}", panels(cx, &o));
    // The left Panel is the KJV's; the right one fills the rest of the window.
    let k = kjv(cx, &o);
    let kjv_pane = cx.update(|cx| o.shell.read(cx).pane(k).unwrap().read(cx).bounds());
    let frames = panel_frames(cx, &o);
    let left = *(frames.iter())
        .find(|f| f.contains(&kjv_pane.center()))
        .expect("the KJV's Panel");
    let right = *(frames.iter())
        .find(|f| f.left() >= left.right())
        .expect("a Panel right of the KJV's");
    // Low in the right-hand Panel (where the dock's own drag would split it): the whole
    // Panel is marked, as egui's `drop_target`, with no split preview; let go, a Tab there.
    press(cx, &o, "alt-l");
    let from = in_pane(cx, &o, "Matthew Henry (test)");
    // Over the pane, where it hangs over a Panel: nothing is marked (egui's `library_drag`).
    let over = pane(cx, &o);
    let inside = point(over.center().x, over.bottom() - px(8.0));
    assert!(
        panel_frames(cx, &o).iter().any(|f| f.contains(&inside)),
        "{inside:?} is over a Panel"
    );
    drag_over(cx, &o, from, inside);
    assert_eq!(
        obs_ui_gpui::workspace::observed::library_drop_target(),
        None,
        "a Panel is marked under the pane"
    );
    let to = point(right.center().x - px(40.0), right.bottom() - px(30.0));
    move_held(cx, &o, inside, to);
    let marked = obs_ui_gpui::workspace::observed::library_drop_target()
        .expect("the Panel under the pointer is marked");
    assert_eq!(marked, right, "the whole Panel");
    assert_eq!(
        obs_ui_gpui::workspace::observed::drop_preview(),
        None,
        "no split preview"
    );
    release(cx, &o, to);
    assert_eq!(tabs_of(cx, &o, "mhc").len(), 1);
    let now = panels(cx, &o);
    assert_eq!(now.len(), 2, "{now:?}");
    assert!(now[1].iter().any(|t| t == "MHC"), "{now:?}");
    assert_eq!(open(cx, &o), None);
    assert_eq!(
        obs_ui_gpui::workspace::observed::library_drop_target(),
        None,
        "the mark goes with the drop"
    );

    // Onto the left Panel's right quarter: that quarter is marked, and a new Panel beside it.
    press(cx, &o, "alt-l");
    let from = in_pane(cx, &o, "Brown-Driver-Briggs");
    let to = point(left.right() - px(12.0), left.bottom() - px(60.0));
    drag_over(cx, &o, from, to);
    let marked = obs_ui_gpui::workspace::observed::library_drop_target()
        .expect("the Panel's right edge is marked");
    let quarter = left.right() - left.size.width * 0.25;
    assert!(
        (marked.left() - quarter).abs() < px(1.0)
            && marked.right() == left.right()
            && marked.top() == left.top()
            && marked.bottom() == left.bottom(),
        "the right quarter: {marked:?} of {left:?}"
    );
    assert_eq!(obs_ui_gpui::workspace::observed::drop_preview(), None);
    release(cx, &o, to);
    let now = panels(cx, &o);
    assert_eq!(now.len(), 3, "{now:?}");
    assert!(now.iter().any(|p| p == &["BDB"]), "{now:?}");
    // Between the two on screen.
    let bounds = |cx: &mut TestAppContext, id: &str| {
        let tab = tabs_of(cx, &o, id)[0];
        cx.update(|cx| o.shell.read(cx).pane(tab).unwrap().read(cx).bounds())
    };
    let (kjv, bdb, mhc) = (
        bounds(cx, "kjv-strongs"),
        bounds(cx, "bdb"),
        bounds(cx, "mhc"),
    );
    assert!(
        kjv.right() <= bdb.left() && bdb.right() <= mhc.left(),
        "{kjv:?} {bdb:?} {mhc:?}"
    );
    // In the row as egui_tiles shares it (#455): the new Panel a third of the row, the other
    // two each two thirds of what they had, rather than half of the KJV's Panel.
    let mut frames = panel_frames(cx, &o);
    frames.sort_by(|a, b| a.left().partial_cmp(&b.left()).unwrap());
    let widths: Vec<f32> = frames.iter().map(|f| f32::from(f.size.width)).collect();
    let (l, r) = (f32::from(left.size.width), f32::from(right.size.width));
    let want = [l * 2.0 / 3.0, (l + r) / 3.0, r * 2.0 / 3.0];
    assert!(
        widths.len() == 3
            && widths
                .iter()
                .zip(want)
                .all(|(w, want)| (w - want).abs() < 3.0),
        "{widths:?}, not {want:?}"
    );
    close(cx, o);
}

/// The Guides' rows are egui's pitch apart: a row `size::LAUNCHER` + `space::M` tall, then
/// `space::XXS` (egui's `put` of each box leaves 2 points under its row).
#[gpui_kit::test]
fn the_guides_pane_rows_are_forty_points_apart(cx: &mut TestAppContext) {
    let o = launch(cx, "toolbar-guides-pitch", 800.0);
    press(cx, &o, "alt-g");
    let tops: Vec<f32> = (elements(cx, &o).into_iter())
        .filter(|e| {
            in_frame(e.path()) && format!("{:?}", e.path().last()).contains("\"guide-guide.")
        })
        .map(|e| e.bounds().top().as_f32())
        .collect();
    assert!(tops.len() >= 4, "{tops:?}");
    for pair in tops.windows(2) {
        assert!((pair[1] - pair[0] - 40.0).abs() < 0.5, "{tops:?}");
    }
    close(cx, o);
}

/// An overflowed Launcher's pane drops from the » button, under the toolbar (egui's
/// `toolbar_bar` keeps »'s rect for each overflowed Launcher); one hidden in Customize
/// toolbar from the toolbar's start (egui's `pane_anchor`).
#[gpui_kit::test]
fn an_overflowed_or_hidden_launcher_s_pane_drops_under_the_toolbar(cx: &mut TestAppContext) {
    let o = launch_at(cx, "toolbar-overflow-anchor", 1050.0, 800.0, &[]);
    let more = laid_out(cx, &o, "toolbar-more");
    let bar = laid_out(cx, &o, "toolbar");
    let gap = px(obs_ui_gpui::tokens::space::S);
    let shown: Vec<String> = (elements(cx, &o).into_iter())
        .map(|e| format!("{:?}", e.path()))
        .filter(|p| p.contains("launcher-tools") || p.contains("launcher-layouts"))
        .collect();
    assert!(shown.is_empty(), "Tools and Layouts are in »: {shown:?}");
    // The Tools pane under », from its left; the wider Layouts pane under it too (kept in the
    // window, so not from »'s left).
    for (key, which) in [("alt-t", Launcher::Tools), ("alt-y", Launcher::Layouts)] {
        press(cx, &o, key);
        assert_eq!(open(cx, &o), Some(which));
        let p = pane(cx, &o);
        assert!(p.top() >= bar.bottom(), "{p:?} under {bar:?}");
        assert!(
            (p.top() - more.bottom() - gap).abs() < px(0.5),
            "{p:?} from » {more:?}"
        );
        if which == Launcher::Tools {
            assert!(
                (p.left() - more.left()).abs() < px(0.5),
                "{p:?} from » {more:?}"
            );
        }
        press(cx, &o, "escape");
        assert_eq!(open(cx, &o), None);
    }

    // Hidden in Customize toolbar: from the toolbar's start.
    run(
        cx,
        &o,
        "toolbar.show_launcher",
        json!({ "launcher": Launcher::Tools.id(), "shown": false }),
    );
    let bar = laid_out(cx, &o, "toolbar");
    press(cx, &o, "alt-t");
    assert_eq!(open(cx, &o), Some(Launcher::Tools));
    let p = pane(cx, &o);
    assert!(
        (p.top() - bar.bottom() - gap).abs() < px(0.5) && (p.left() - bar.left()).abs() < px(0.5),
        "{p:?} from the toolbar's start {bar:?}"
    );
    close(cx, o);
}

/// A closed pane makes nothing: the Guides' boxes are made when the Guides pane opens, by
/// its key or its button, and its first box has the keyboard either way.
#[gpui_kit::test]
fn a_closed_pane_makes_no_guide_box(cx: &mut TestAppContext) {
    let o = launch(cx, "toolbar-closed-panes", 800.0);
    let boxes =
        |cx: &mut TestAppContext| cx.update(|cx| o.shell.read(cx).toolbar().panes.guide_boxes());
    assert_eq!(boxes(cx), 0);
    let at = button(cx, &o, Launcher::Guides);
    click(cx, &o, at);
    assert_eq!(open(cx, &o), Some(Launcher::Guides));
    assert!(boxes(cx) > 0);
    type_text(cx, &o, "Gen 1:3");
    press(cx, &o, "enter");
    let guide = guide_tab(cx, &o, Guide::PassageGuide).expect("a Passage Guide");
    assert_eq!(location(cx, &o, guide), Some(ge(1, 3)));
    close(cx, o);
}

#[gpui_kit::test]
fn the_guides_pane_opens_each_guide_at_what_is_typed(cx: &mut TestAppContext) {
    let o = launch(cx, "toolbar-guides", 800.0);
    press(cx, &o, "alt-g");
    assert_eq!(open(cx, &o), Some(Launcher::Guides));
    for t in [
        "Passage Guide",
        "Exegetical Guide",
        "Word Study",
        "Factbook",
    ] {
        let texts = pane_texts(cx, &o);
        assert!(texts.iter().any(|x| x == t), "{t}: {texts:?}");
    }
    // The keyboard starts in the Passage Guide's box.
    type_text(cx, &o, "Gen 1:3");
    press(cx, &o, "enter");
    let guide = guide_tab(cx, &o, Guide::PassageGuide).expect("a Passage Guide");
    assert_eq!(location(cx, &o, guide), Some(ge(1, 3)));
    assert_eq!(open(cx, &o), None);

    // ↓ to the Exegetical Guide's box (#144): a chapter stays whole.
    press(cx, &o, "alt-g");
    press(cx, &o, "down");
    type_text(cx, &o, "Gen 1");
    press(cx, &o, "enter");
    let exegetical = guide_tab(cx, &o, Guide::ExegeticalGuide).expect("an Exegetical Guide");
    assert_eq!(location(cx, &o, exegetical), Some(ge(1, 1)));
    let end = cx.update(|cx| {
        (o.shell.read(cx).session().workspace.tab(exegetical))
            .and_then(|t| t.shown_passage())
            .map(|p| p.end())
    });
    assert_eq!(end, Some(ge(1, 31)));

    // ↓↓ to Word Study's box: a Strong's number.
    press(cx, &o, "alt-g");
    press(cx, &o, "down");
    press(cx, &o, "down");
    type_text(cx, &o, "G26");
    press(cx, &o, "enter");
    let study = guide_tab(cx, &o, Guide::WordStudy).expect("a Word Study");
    let entry = cx.update(|cx| {
        (o.shell.read(cx).session().workspace.tab(study)).and_then(|t| t.entry_history.current())
    });
    assert_eq!(
        entry,
        Some(obs_model::Key::StrongsNumber("G26".parse().unwrap()))
    );

    // A click on a Guide's name opens it as its menu item did.
    let at = button(cx, &o, Launcher::Guides);
    click(cx, &o, at);
    let at = in_pane(cx, &o, "Factbook");
    click(cx, &o, at);
    assert_eq!(focused_kind(cx, &o), Some(TabKind::Guide(Guide::Factbook)));
    close(cx, o);
}

#[gpui_kit::test]
fn the_tools_pane_filters_as_you_type_and_runs_from_the_keyboard(cx: &mut TestAppContext) {
    let o = launch(cx, "toolbar-tools", 800.0);
    press(cx, &o, "alt-t");
    assert_eq!(open(cx, &o), Some(Launcher::Tools));
    let search_key = cx.update(|cx| {
        obs_ui_gpui::menus::shortcut_label(o.shell.read(cx).session(), "tool.search").unwrap()
    });
    for t in [
        "Search",
        "Text Comparison",
        "Notes",
        "Word Info",
        "Cross-references",
        search_key.as_str(),
    ] {
        let texts = pane_texts(cx, &o);
        assert!(texts.iter().any(|x| x == t), "{t}: {texts:?}");
    }
    type_text(cx, &o, "no");
    let texts = pane_texts(cx, &o);
    assert!(
        texts.iter().any(|t| t == "Notes") && !texts.iter().any(|t| t == "Search"),
        "{texts:?}"
    );
    press(cx, &o, "enter");
    assert_eq!(focused_kind(cx, &o), Some(TabKind::Tool(Tool::Notes)));

    // ↓ Enter: the second tool in menu order.
    press(cx, &o, "alt-t");
    press(cx, &o, "down");
    press(cx, &o, "enter");
    assert_eq!(
        focused_kind(cx, &o),
        Some(TabKind::Tool(Tool::TextComparison))
    );
    // Alt+T twice: open, then closed.
    press(cx, &o, "alt-t");
    press(cx, &o, "alt-t");
    assert_eq!(open(cx, &o), None);
    close(cx, o);
}

/// The Tools pane shows the key the user has for each tool (#177), not its default.
#[gpui_kit::test]
fn the_tools_pane_shows_a_rebound_or_cleared_key(cx: &mut TestAppContext) {
    let o = launch(cx, "toolbar-tools-keys", 800.0);
    let default = cx.update(|cx| {
        obs_ui_gpui::menus::shortcut_label(o.shell.read(cx).session(), "tool.search").unwrap()
    });
    let search_row = |cx: &mut TestAppContext| {
        let row = in_pane(cx, &o, "Search");
        with_window(cx, &o, |w, _| {
            (texts(w).into_iter())
                .filter(|t| {
                    t.visible()
                        && in_frame(t.path())
                        && (t.bounds().center().y - row.y).abs() < px(4.0)
                        && t.text() != "Search"
                })
                .map(|t| t.text().to_string())
                .collect::<Vec<_>>()
        })
    };
    run(
        cx,
        &o,
        "keys.set",
        json!({ "command": "tool.search", "key": "Ctrl+Up" }),
    );
    let rebound = cx.update(|cx| {
        obs_ui_gpui::menus::shortcut_label(o.shell.read(cx).session(), "tool.search").unwrap()
    });
    press(cx, &o, "alt-t");
    assert_eq!(search_row(cx), [rebound], "{:?}", pane_texts(cx, &o));
    assert!(!pane_texts(cx, &o).contains(&default));
    press(cx, &o, "alt-t");
    run(cx, &o, "keys.clear", json!({ "command": "tool.search" }));
    press(cx, &o, "alt-t");
    assert!(search_row(cx).is_empty(), "{:?}", pane_texts(cx, &o));
    assert!(!pane_texts(cx, &o).contains(&default));
    close(cx, o);
}

#[gpui_kit::test]
fn the_layouts_pane_shows_thumbnails_and_loads_a_layout_in_one_click(cx: &mut TestAppContext) {
    // No Commentary in the Library (egui's fixtures have none), so Bible + Commentary cannot
    // be made.
    let o = layouts_window_without(cx, "toolbar-layouts", 800.0, &["mhc"]);
    let k = kjv(cx, &o);
    run(cx, &o, "tab.go", json!({ "tab": k.0, "text": "Gen 1:3" }));
    press(cx, &o, "alt-y");
    assert_eq!(open(cx, &o), Some(Launcher::Layouts));
    let shown = pane_texts(cx, &o);
    for t in [
        "SAVED LAYOUTS",
        "BUILT-IN",
        "Two Bibles",
        "Bible + Commentary",
        "Word study desk",
        "Parallel Bibles",
        "Reading only",
        "Needs a Commentary in the library",
        "Save Layout as…",
        "Reset Layout",
    ] {
        assert!(shown.iter().any(|x| x == t), "{t}: {shown:?}");
    }
    // Thumbnails: each Panel of the tiling, titled with its Tab, drawn above the card name.
    let name = in_pane(cx, &o, "Two Bibles");
    let titled = |cx: &mut TestAppContext, t: &str| {
        with_window(cx, &o, |w, _| {
            texts(w).into_iter().any(|s| {
                s.visible()
                    && in_frame(s.path())
                    && s.text().starts_with(t)
                    && (s.bounds().center().x - name.x).abs() < px(80.0)
                    && s.bounds().center().y < name.y
            })
        })
    };
    assert!(titled(cx, "KJV") && titled(cx, "BSB"), "{shown:?}");
    // The Word study desk's thumbnail titles its Panels.
    assert!(
        shown.iter().any(|t| t == "Word Study") && shown.iter().any(|t| t == "Word Info"),
        "{shown:?}"
    );

    // One click on a Built-in Layout loads it, at the Passage shown now.
    let at = in_pane(cx, &o, "Parallel Bibles");
    click(cx, &o, at);
    let now = panels(cx, &o);
    assert_eq!(now.len(), 2, "{now:?}");
    assert_eq!(now[0], ["KJV"], "{now:?}");
    let k = kjv(cx, &o);
    assert_eq!(location(cx, &o, k), Some(ge(1, 3)));
    assert_eq!(open(cx, &o), None);

    // A click on a Built-in Layout this library cannot make says why and changes nothing.
    let at = button(cx, &o, Launcher::Layouts);
    click(cx, &o, at);
    let before = panels(cx, &o);
    let at = in_pane(cx, &o, "Bible + Commentary");
    click(cx, &o, at);
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).toast().map(str::to_string))
            .as_deref(),
        Some("Bible + Commentary: Needs a Commentary in the library")
    );
    assert_eq!(panels(cx, &o), before);
    assert_eq!(panels(cx, &o).len(), 2);
    close(cx, o);
}

/// A Built-in Layout this library cannot make is still a card as egui's (`Sense::click`,
/// `toolbar_look::layout_card`): hovered it is filled, Tab reaches it, and Enter on it says
/// why; a screen reader hears why as its description.
#[gpui_kit::test]
fn an_unavailable_built_in_card_is_hovered_and_tabbed_to_and_enter_says_why(
    cx: &mut TestAppContext,
) {
    let o = layouts_window_without(cx, "toolbar-layouts-dim", 800.0, &["mhc"]);
    press(cx, &o, "alt-y");
    let label = "Layout Bible + Commentary";
    let card = |cx: &mut TestAppContext| {
        (elements(cx, &o).into_iter())
            .find(|e| in_frame(e.path()) && e.label() == Some(label))
            .unwrap_or_else(|| panic!("no {label}"))
    };
    // Hovered: the card is filled with the hover colour, as any card not picked.
    let at = card(cx).bounds();
    let hover =
        cx.update(|cx| obs_ui_gpui::tokens::rgba(obs_ui_gpui::theme::look(cx).chrome.hover));
    let filled = |cx: &mut TestAppContext| {
        with_window(cx, &o, |w, _| {
            let scale = w.scale_factor();
            (w.painted_quads().into_iter()).any(|q| {
                let solid = q.background.as_solid().is_some_and(|b| {
                    let b = gpui_kit::Rgba::from(b);
                    (b.r - hover.r).abs() < 0.01
                        && (b.g - hover.g).abs() < 0.01
                        && (b.b - hover.b).abs() < 0.01
                        && (b.a - hover.a).abs() < 0.01
                });
                let (x, y) = (q.bounds.origin.x.0 / scale, q.bounds.origin.y.0 / scale);
                let (w, h) = (
                    q.bounds.size.width.0 / scale,
                    q.bounds.size.height.0 / scale,
                );
                solid
                    && (x - f32::from(at.left())).abs() < 1.0
                    && (y - f32::from(at.top())).abs() < 1.0
                    && (w - f32::from(at.size.width)).abs() < 1.0
                    && (h - f32::from(at.size.height)).abs() < 1.0
            })
        })
    };
    assert!(!filled(cx), "filled before it is hovered");
    cx.update_window(o.handle, |_, w, cx| w.pointer_move(at.center(), cx))
        .unwrap();
    settle(cx, &o);
    assert!(filled(cx), "no hover fill on the unavailable card");

    // Tab reaches it; Enter on it says why and changes nothing.
    let before = panels(cx, &o);
    let mut reached = false;
    for _ in 0..20 {
        press(cx, &o, "tab");
        if card(cx).focused() == Some(true) {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab never reached {label}");
    press(cx, &o, "enter");
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).toast().map(str::to_string))
            .as_deref(),
        Some("Bible + Commentary: Needs a Commentary in the library")
    );
    assert_eq!(panels(cx, &o), before);
    press(cx, &o, "alt-y");
    assert_eq!(
        card(cx).description(),
        Some("Needs a Commentary in the library")
    );
    close(cx, o);
}

/// Under the last row of cards, egui's `space::XS` and item spacing (`space::S`) before the
/// rule, as between rows.
#[gpui_kit::test]
fn the_layouts_pane_leaves_a_row_s_gap_under_its_last_cards(cx: &mut TestAppContext) {
    let o = launch(cx, "toolbar-layouts-gap", 800.0);
    press(cx, &o, "alt-y");
    let laid = |cx: &mut TestAppContext, label: &str| {
        (elements(cx, &o).into_iter())
            .find(|e| in_frame(e.path()) && e.label() == Some(label))
            .unwrap_or_else(|| panic!("no {label}"))
            .bounds()
    };
    let card = laid(cx, "Layout Reading only");
    let link = laid(cx, "Save Layout as…");
    // `space::XS` + `space::S` to the rule's `space::XS`, the rule, `space::S` to the link.
    let gap = (link.top() - card.bottom()).as_f32();
    assert!((gap - 32.0).abs() < 0.5, "{gap}");
    close(cx, o);
}

#[gpui_kit::test]
fn layout_cards_load_rename_and_delete_from_the_keyboard(cx: &mut TestAppContext) {
    let o = layouts_window(cx, "toolbar-layout-keys", 800.0);
    // → to Reading only (the saved one, then four Built-ins), Enter loads it.
    press(cx, &o, "alt-y");
    for _ in 0..4 {
        press(cx, &o, "right");
    }
    press(cx, &o, "enter");
    assert_eq!(panels(cx, &o), [vec!["KJV".to_string()]]);

    // F2 renames the picked saved Layout in place; Esc stops renaming, Enter keeps it.
    press(cx, &o, "alt-y");
    press(cx, &o, "f2");
    let renaming = |cx: &mut TestAppContext| {
        cx.update(|cx| (o.shell.read(cx).toolbar().panes.renaming()).map(str::to_string))
    };
    assert_eq!(renaming(cx).as_deref(), Some("Two Bibles"));
    press(cx, &o, "escape");
    assert_eq!(renaming(cx), None);
    assert_eq!(
        open(cx, &o),
        Some(Launcher::Layouts),
        "Esc only stopped renaming"
    );
    press(cx, &o, "f2");
    for _ in 0.."Two Bibles".len() {
        press(cx, &o, "backspace");
    }
    // F2 while renaming is ignored: the box keeps what was typed.
    press(cx, &o, "f2");
    // The new name and Enter in one frame: the name as typed.
    type_then_press(cx, &o, "Desk", "enter");
    assert_eq!(saved_layouts(cx, &o), ["Desk"]);
    assert!(pane_texts(cx, &o).iter().any(|t| t == "Desk"));
    // Delete deletes it, with only spaces in the filter too (egui's trimmed needle); the card
    // is gone, the pane stays.
    type_text(cx, &o, " ");
    assert_eq!(query(cx, &o), " ");
    press(cx, &o, "delete");
    assert!(saved_layouts(cx, &o).is_empty());
    assert!(!pane_texts(cx, &o).iter().any(|t| t == "Desk"));
    press(cx, &o, "escape");
    assert_eq!(open(cx, &o), None);
    close(cx, o);
}

#[gpui_kit::test]
fn typing_or_pasting_then_delete_in_one_frame_keeps_the_picked_saved_layout(
    cx: &mut TestAppContext,
) {
    let o = layouts_window(cx, "toolbar-paste-delete", 800.0);
    for paste in [true, false] {
        // The saved Layout is picked and the filter is empty.
        press(cx, &o, "alt-y");
        assert_eq!(open(cx, &o), Some(Launcher::Layouts));
        assert_eq!(selected(cx, &o), 0);
        assert!(query(cx, &o).is_empty());
        if paste {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("Two".into()));
            cx.update_window(o.handle, |_, w, cx| {
                let paste = Keystroke::parse_with_os("secondary-v", cx.platform_info().os).unwrap();
                for k in [paste, Keystroke::parse("delete").unwrap()] {
                    w.dispatch_event(
                        gpui_kit::KeyDownEvent {
                            keystroke: k.clone(),
                            is_held: false,
                            prefer_character_input: false,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    w.dispatch_event(
                        gpui_kit::KeyUpEvent { keystroke: k }.to_platform_input(),
                        cx,
                    );
                }
                w.frame(cx);
            })
            .unwrap();
            settle(cx, &o);
        } else {
            type_then_press(cx, &o, "Two", "delete");
        }
        assert_eq!(
            saved_layouts(cx, &o),
            ["Two Bibles"],
            "paste {paste} then Delete"
        );
        assert_eq!(query(cx, &o), "Two", "paste {paste} went to the filter");
        press(cx, &o, "escape");
        assert_eq!(open(cx, &o), None);
    }
    close(cx, o);
}

#[gpui_kit::test]
fn typing_and_enter_in_one_frame_run_the_row_for_what_was_typed(cx: &mut TestAppContext) {
    let o = layouts_window(cx, "toolbar-one-frame", 800.0);
    // Library: the first match for "greek", not the first row before it was typed.
    press(cx, &o, "alt-l");
    type_then_press(cx, &o, "greek", "enter");
    assert!(
        matches!(focused_kind(cx, &o), Some(TabKind::Resource(id)) if id.starts_with("tagnt")),
        "{:?}",
        focused_kind(cx, &o)
    );
    assert_eq!(open(cx, &o), None);
    // Tools: the only tool matching "no".
    press(cx, &o, "alt-t");
    type_then_press(cx, &o, "no", "enter");
    assert_eq!(focused_kind(cx, &o), Some(TabKind::Tool(Tool::Notes)));
    // Guides: the Passage Guide at the passage typed.
    press(cx, &o, "alt-g");
    type_then_press(cx, &o, "Gen 1:3", "enter");
    let guide = guide_tab(cx, &o, Guide::PassageGuide).expect("a Passage Guide");
    assert_eq!(location(cx, &o, guide), Some(ge(1, 3)));
    // Layouts: the only Layout matching "reading".
    press(cx, &o, "alt-y");
    type_then_press(cx, &o, "reading", "enter");
    assert_eq!(panels(cx, &o), [vec!["KJV".to_string()]], "Reading only");
    close(cx, o);
}

#[gpui_kit::test]
fn arrows_reach_every_layout_card_and_footer_link_filtered_or_not(cx: &mut TestAppContext) {
    let o = layouts_window(cx, "toolbar-layout-arrows", 800.0);
    // Filtered: Two Bibles, Parallel Bibles, Save Layout as…, Reset Layout; ↓/↑ one at a time.
    press(cx, &o, "alt-y");
    type_text(cx, &o, "bibles");
    let mut walked = vec![selected(cx, &o)];
    for _ in 0..3 {
        press(cx, &o, "down");
        walked.push(selected(cx, &o));
    }
    assert_eq!(walked, [0, 1, 2, 3]);
    press(cx, &o, "up");
    press(cx, &o, "up");
    assert_eq!(selected(cx, &o), 1);
    press(cx, &o, "enter");
    let now = panels(cx, &o);
    assert_eq!(now.len(), 2, "Parallel Bibles: {now:?}");
    assert_eq!(now[0], ["KJV"], "{now:?}");

    // Unfiltered, ↓/↑ keep the column across the rows as drawn: the saved card, the first
    // Built-in under it, Save Layout as… under that; → along a row.
    press(cx, &o, "alt-y");
    let mut walked = vec![selected(cx, &o)];
    for _ in 0..2 {
        press(cx, &o, "down");
        walked.push(selected(cx, &o));
    }
    press(cx, &o, "right");
    walked.push(selected(cx, &o));
    press(cx, &o, "up");
    walked.push(selected(cx, &o));
    press(cx, &o, "up");
    walked.push(selected(cx, &o));
    // 0 Two Bibles; 1..=4 the Built-ins; 5 Save Layout as…, 6 Reset Layout.
    assert_eq!(walked, [0, 1, 5, 6, 2, 0]);
    close(cx, o);
}

#[gpui_kit::test]
fn many_saved_layouts_scroll_and_the_footer_stays_in_the_window(cx: &mut TestAppContext) {
    let height = 900.0;
    let o = layouts_window(cx, "toolbar-many-layouts", height);
    for n in 1..=24 {
        run(
            cx,
            &o,
            "layout.save",
            json!({ "name": format!("Desk {n:02}") }),
        );
    }
    press(cx, &o, "alt-y");
    let p = pane(cx, &o);
    assert!(p.bottom() <= px(height), "{p:?}");
    let reset = in_pane(cx, &o, "Reset Layout");
    assert!(reset.y < px(height));
    // The Built-ins are below the fold, out of the pane.
    let visible = |cx: &mut TestAppContext, name: &str| {
        let p = pane(cx, &o);
        with_window(cx, &o, |w, _| {
            (texts(w).into_iter()).any(|t| {
                t.visible()
                    && t.text() == name
                    && in_frame(t.path())
                    && p.contains(&t.bounds().center())
            })
        })
    };
    assert!(!visible(cx, "Reading only"));
    // ↓ through the seven rows of saved cards to the Built-ins, → to Reading only: scrolled
    // into view, and Enter loads it.
    for _ in 0..7 {
        press(cx, &o, "down");
    }
    for _ in 0..3 {
        press(cx, &o, "right");
    }
    let p = pane(cx, &o);
    assert!(visible(cx, "Reading only"));
    assert!(p.bottom() <= px(height));
    press(cx, &o, "enter");
    assert_eq!(panels(cx, &o), [vec!["KJV".to_string()]]);
    close(cx, o);
}

/// An open pane draws, then the Shell is not drawn again while nothing happens ("frames
/// only while busy"): each pane by its key, the Library's while searching. (The field's caret
/// blinks in the field's own frames, as the Command box's does.)
#[gpui_kit::test]
fn an_open_pane_redraws_nothing_while_nothing_happens(cx: &mut TestAppContext) {
    let o = launch(cx, "toolbar-idle", 800.0);
    let notified = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = notified.clone();
    cx.update(|cx| {
        cx.observe(&o.shell, move |_, _| count.set(count.get() + 1))
            .detach()
    });
    for (key, typed) in [
        ("alt-l", ""),
        ("alt-l", "kjv"),
        ("alt-g", ""),
        ("alt-t", ""),
        ("alt-y", ""),
    ] {
        press(cx, &o, key);
        if !typed.is_empty() {
            type_text(cx, &o, typed);
        }
        assert!(open(cx, &o).is_some(), "{key} opened no pane");
        let idle = |cx: &mut TestAppContext| {
            for _ in 0..5 {
                cx.run_until_parked();
                cx.update_window(o.handle, |_, w, cx| w.simulate_next_frame(cx))
                    .unwrap();
            }
        };
        // What the launch or the opening left to do, then nothing.
        idle(cx);
        notified.set(0);
        idle(cx);
        assert_eq!(notified.get(), 0, "{key} {typed:?}: the Shell redrawn");
        press(cx, &o, "escape");
    }
    close(cx, o);
}
