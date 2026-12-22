//! Floating windows on GPUI (#152, #388): a Tab floats into a GPUI window of its own and docks
//! back; its window is kept on a connected display and restored with Layouts and the Last
//! session. Driven headlessly on GPUI's TestPlatform, which opens a second window as it opens
//! the main one (a `TestWindow`); every test draws a frame of each window in turn, as the
//! platform does. Each test is named after the egui `floating_windows_tests` test it ports.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta,
    ScrollEvent, TestAppContext, TouchPhase, VisualTestContext, point, px, size,
};
use obs_engine::{ScreenRect, TabId, WindowId, WindowPlacement};
use obs_scripture::{Book, Verse};
use obs_ui_gpui::Shell;
use obs_ui_gpui::floating::{DesktopUnits, DisplayPlace, WindowOrigins, screens_of};
use obs_ui_gpui::workspace::{FLOAT_IN_NEW_WINDOW, MOVE_TO_MAIN_WINDOW};
use serde_json::json;
use support::Driver;

/// The main window's place on the desktop, in GPUI pixels.
fn main_bounds(origin: Point<Pixels>) -> Bounds<Pixels> {
    Bounds {
        origin,
        size: size(
            px(obs_ui_gpui::tokens::WINDOW_WIDTH),
            px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
        ),
    }
}

/// The app's main window over `session`, at `origin`, places measured in points (so the
/// numbers are the same on every platform; a test of another platform's units sets them),
/// from the desktop's corner as the TestPlatform measures them.
fn open_session(
    cx: &mut TestAppContext,
    session: obs_engine::Session,
    origin: Point<Pixels>,
    restore: bool,
) -> (AnyWindowHandle, Entity<Shell>) {
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let options = obs_ui_gpui::main_window_options(Some(main_bounds(origin)), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.set_desktop_units(DesktopUnits::Points);
            s.set_window_origins(WindowOrigins::Global);
            if restore {
                s.restore_at_launch();
            }
        })
    });
    (handle, shell)
}

/// The fixtures' Session with the egui tests' Bibles: TB (`test-bible`), HNUM (`heb-num`,
/// Hebrew-numbered), HEB (`heb-test`), motion reduced.
fn session(name: &str) -> (obs_engine::Session, support::Lab) {
    let (mut session, lab) = support::session(name);
    for r in [
        support::numbered_bible("test-bible", "Test Bible", "TB", false),
        support::numbered_bible("heb-num", "Hebrew-numbered Bible", "HNUM", true),
        support::numbered_bible("heb-test", "Hebrew test Bible", "HEB", false),
    ] {
        support::add_resource(&mut session, &lab, &r);
    }
    session.appearance.reduce_motion = true;
    (session, lab)
}

fn open(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (session, lab) = session(name);
    let (handle, shell) = open_session(cx, session, point(px(0.), px(0.)), false);
    (handle, shell, lab)
}

fn close(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
) {
    let floating = floating_handles(cx, &shell);
    drop(shell);
    for h in floating {
        let _ = cx.update_window(h, |_, window, _| window.remove_window());
    }
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

fn floating_handles(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Vec<AnyWindowHandle> {
    cx.update(|cx| {
        let s = shell.read(cx);
        s.floating_windows()
            .into_iter()
            .filter_map(|w| s.floating_window(w))
            .collect()
    })
}

/// One frame of every window: the main one, then each floating one (as each window draws its
/// own frames on the desktop).
fn frame(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    cx.update_window(handle, |_, window, cx| window.frame(cx))
        .unwrap();
    cx.run_until_parked();
    for h in floating_handles(cx, shell) {
        let _ = cx.update_window(h, |_, window, cx| window.frame(cx));
        cx.run_until_parked();
    }
}

fn frames(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>, n: usize) {
    for _ in 0..n {
        frame(cx, handle, shell);
    }
}

/// A frame a frame's time after the last (the egui harness's `paced_frame`).
fn paced_frame(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    std::thread::sleep(std::time::Duration::from_millis(8));
    frame(cx, handle, shell);
}

/// Frames until every shown pane's workers are done (the egui tests' `settle_all`). A pane
/// not shown (its Tab behind another in its Panel) is not waited for: it draws nothing, so its
/// layouts wait until it shows.
fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    for _ in 0..400 {
        frame(cx, handle, shell);
        let busy = cx.update(|cx| {
            let s = shell.read(cx);
            let ws = &s.session().workspace;
            ws.tabs().any(|t| {
                let shown = ws.panel_of(t.id).and_then(|p| ws.active_in(p)) == Some(t.id);
                shown
                    && s.pane(t.id).is_some_and(|p| {
                        let v = p.read(cx).view();
                        v.has_pending() || v.is_following() || v.is_gliding()
                    })
            })
        });
        if !busy {
            frame(cx, handle, shell);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("the panes never settled");
}

fn run(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str, params: serde_json::Value) {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.run(id, &params)
                .unwrap_or_else(|| panic!("{id} {params} failed"));
            cx.notify();
        })
    });
}

fn open_tab(cx: &mut TestAppContext, shell: &Entity<Shell>, params: serde_json::Value) -> TabId {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            cx.notify();
            s.run("resource.open", &params)
        })
    })
    .and_then(|v| v["tab"].as_u64())
    .map(TabId)
    .unwrap_or_else(|| panic!("{params} did not open"))
}

fn ge(c: u16, v: u16) -> Option<Verse> {
    Some(Verse::new(Book::Genesis, c, v))
}

fn location(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Option<Verse> {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).expect("the Tab's pane").clone();
        pane.update(cx, |p, _| p.view_mut().current_location())
    })
}

fn settled(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> bool {
    cx.update(|cx| {
        shell
            .read(cx)
            .pane(tab)
            .is_some_and(|p| !p.read(cx).view().is_following())
    })
}

fn title(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> String {
    cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(tab)
            .unwrap()
            .title
            .clone()
    })
}

/// The Tab titles in each floating window, oldest window first (the egui tests' `floating`).
fn floating(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Vec<Vec<String>> {
    cx.update(|cx| {
        let s = shell.read(cx);
        let ws = &s.session().workspace;
        s.floating_windows()
            .into_iter()
            .map(|w| {
                ws.window_tabs(w)
                    .into_iter()
                    .filter_map(|t| ws.tab(t).map(|t| t.title.clone()))
                    .collect()
            })
            .collect()
    })
}

/// Each Panel the main window's dock shows, as its Tabs' titles, in order.
fn main_panels(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Vec<Vec<String>> {
    use gpui_kit::base::dock::DockPlacement;
    cx.update(|cx| {
        let s = shell.read(cx);
        let ws = &s.session().workspace;
        let dock = s.dock().unwrap().read(cx);
        let tree = dock.layout(DockPlacement::Center).unwrap();
        obs_ui_gpui::workspace::groups_below(tree.root())
            .into_iter()
            .map(|(_, panels, _)| {
                panels
                    .iter()
                    .filter_map(|p| s.dock_map().tabs.get(p))
                    .filter_map(|t| ws.tab(*t).map(|t| t.title.clone()))
                    .collect::<Vec<_>>()
            })
            .filter(|g| !g.is_empty())
            .collect()
    })
}

/// Each tab group of every window's dock (the main one, then each floating one) as its Tabs,
/// sorted (the egui tests' dock/engine agreement, over every window).
fn dock_groups(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Vec<Vec<TabId>> {
    use gpui_kit::base::dock::{DockArea, DockPlacement};
    use obs_ui_gpui::workspace::DockMap;
    cx.update(|cx| {
        let s = shell.read(cx);
        let mut docks: Vec<(&Entity<DockArea>, &DockMap)> = vec![(s.dock().unwrap(), s.dock_map())];
        for w in s.floating_windows() {
            docks.push((s.floating_dock(w).unwrap(), s.floating_dock_map(w).unwrap()));
        }
        let mut groups: Vec<Vec<TabId>> = docks
            .into_iter()
            .flat_map(|(dock, map)| {
                let tree = dock.read(cx).layout(DockPlacement::Center).unwrap();
                obs_ui_gpui::workspace::groups_below(tree.root())
                    .into_iter()
                    .map(|(_, panels, _)| {
                        panels
                            .iter()
                            .filter_map(|p| map.tabs.get(p).copied())
                            .collect::<Vec<_>>()
                    })
                    .filter(|g| !g.is_empty())
                    .collect::<Vec<_>>()
            })
            .collect();
        groups.sort();
        groups
    })
}

/// The engine's Panels as their Tabs, sorted.
fn engine_groups(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Vec<Vec<TabId>> {
    let mut groups: Vec<Vec<TabId>> = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .panels()
            .map(|(_, t)| t.to_vec())
            .collect()
    });
    groups.sort();
    groups
}

fn main_titles(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Vec<String> {
    main_panels(cx, shell).into_iter().flatten().collect()
}

fn window_id(cx: &mut TestAppContext, shell: &Entity<Shell>, i: usize) -> WindowId {
    cx.update(|cx| shell.read(cx).floating_windows()[i])
}

fn window_handle(cx: &mut TestAppContext, shell: &Entity<Shell>, w: WindowId) -> AnyWindowHandle {
    cx.update(|cx| shell.read(cx).floating_window(w))
        .expect("the floating window is open")
}

/// The oldest floating window's GPUI window.
fn first_window(cx: &mut TestAppContext, shell: &Entity<Shell>) -> AnyWindowHandle {
    let w = window_id(cx, shell, 0);
    window_handle(cx, shell, w)
}

/// Right-click the tab titled `title` in window `handle`, then draw (its menu opens once the
/// press is over).
fn right_click_tab(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    title: &str,
) {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let tab = window
            .find_all_by_role(gpui_kit::Role::Tab)
            .into_iter()
            .find(|e| e.label() == Some(title))
            .unwrap_or_else(|| panic!("{title}'s tab"));
        let at = tab.bounds().center();
        window.pointer_move(at, cx);
        let modifiers = Modifiers::default();
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Right,
                position: at,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Right,
                position: at,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
    frame(cx, handle, shell);
    let _ = cx.update_window(handle, |_, window, cx| window.frame(cx));
}

fn click_label(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) {
    cx.update_window(handle, |_, window, cx| window.click_label(label, cx))
        .unwrap();
}

/// Where the tab titled `title` is drawn in window `handle`.
fn tab_at(cx: &mut TestAppContext, handle: AnyWindowHandle, title: &str) -> Point<Pixels> {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        window
            .find_all_by_role(gpui_kit::Role::Tab)
            .into_iter()
            .find(|e| e.label() == Some(title))
            .unwrap_or_else(|| panic!("{title}'s tab"))
            .bounds()
            .center()
    })
    .unwrap()
}

/// Press the primary button at `from` and move, held, to `to` in steps (a drag begins).
fn drag_to(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    from: Point<Pixels>,
    to: Point<Pixels>,
) {
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(from, cx);
        window.pointer_down(from, cx);
        for i in 1..=20 {
            let t = i as f32 / 20.0;
            let at = point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            window.dispatch_event(
                MouseMoveEvent {
                    position: at,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::default(),
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
}

fn release_at(cx: &mut TestAppContext, handle: AnyWindowHandle, at: Point<Pixels>) {
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn second_screen() -> ScreenRect {
    ScreenRect {
        x: 1920.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
        scale: 1.0,
    }
}

fn main_screen() -> ScreenRect {
    ScreenRect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
        scale: 1.0,
    }
}

/// Right of the main screen, a screen at twice its scale: 1440 × 900 points, 2880 × 1800
/// pixels, on a desktop measured in pixels.
fn retina_screen() -> ScreenRect {
    ScreenRect {
        x: 1920.0,
        y: 0.0,
        width: 2880.0,
        height: 1800.0,
        scale: 2.0,
    }
}

/// The egui `shell_tests::linked_harness`: TB in Link set A, and HNUM opened from it in a new
/// Panel, in the same Link set.
fn linked(
    cx: &mut TestAppContext,
    name: &str,
) -> (AnyWindowHandle, Entity<Shell>, support::Lab, TabId, TabId) {
    let (handle, shell, lab) = open(cx, name);
    frame(cx, handle, &shell);
    let tb = open_tab(cx, &shell, json!({ "id": "test-bible" }));
    run(cx, &shell, "tab.link", json!({ "tab": tb.0, "set": "A" }));
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tb)));
    let hn = open_tab(cx, &shell, json!({ "id": "heb-num", "split": true }));
    settle(cx, handle, &shell);
    (handle, shell, lab, tb, hn)
}

#[gpui_kit::test]
fn float_in_new_window_keeps_a_bible_following_its_link_set(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, hn) = linked(cx, "float-link");
    // Right-click the HNUM Tab: the menu floats it.
    right_click_tab(cx, handle, &shell, "HNUM");
    click_label(cx, handle, FLOAT_IN_NEW_WINDOW);
    frames(cx, handle, &shell, 3);
    assert_eq!(floating(cx, &shell), [vec!["HNUM".to_string()]]);
    assert!(!main_titles(cx, &shell).contains(&"HNUM".into()));
    assert!(cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .command_log()
            .contains(&"tab.float")
    }));
    // Its window is titled after it.
    let w = window_id(cx, &shell, 0);
    let fh = window_handle(cx, &shell, w);
    let mut vcx = VisualTestContext::from_window(fh, cx);
    assert_eq!(
        vcx.window_title().as_deref(),
        Some("HNUM — Open Bible Software")
    );
    // TB jumps in the main window; the floating HNUM follows in its own numbering.
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 31:55" }),
    );
    let mut n = 0;
    while !(location(cx, &shell, hn) == ge(32, 1) && settled(cx, &shell, hn)) {
        paced_frame(cx, handle, &shell);
        n += 1;
        assert!(n <= 3, "HNUM at {:?}", location(cx, &shell, hn));
    }
    // And the other way: HNUM jumps in its window, TB follows in the main one.
    run(cx, &shell, "tab.go", json!({ "tab": hn.0, "text": "33:3" }));
    frames(cx, handle, &shell, 3);
    assert_eq!(location(cx, &shell, tb), ge(33, 3));
    // Move to main window, from its tab's menu in its window, brings it back as a Panel of its
    // own, and its window closes.
    right_click_tab(cx, fh, &shell, "HNUM");
    click_label(cx, fh, MOVE_TO_MAIN_WINDOW);
    frames(cx, handle, &shell, 3);
    assert!(floating(cx, &shell).is_empty());
    assert!(main_titles(cx, &shell).contains(&"HNUM".into()));
    assert!(
        cx.update(|cx| !cx.windows().contains(&fh)),
        "its window closed"
    );
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn dragging_a_tab_out_of_the_main_window_floats_it(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "float-drag");
    frame(cx, handle, &shell);
    let tb = open_tab(cx, &shell, json!({ "id": "test-bible" }));
    let heb = open_tab(cx, &shell, json!({ "id": "heb-test" }));
    frames(cx, handle, &shell, 3);
    assert_eq!(main_panels(cx, &shell)[0], ["TB", "HEB"]);
    let from = tab_at(cx, handle, "HEB");
    // Past the window's right edge.
    let out = point(px(obs_ui_gpui::tokens::WINDOW_WIDTH + 100.0), px(300.0));
    drag_to(cx, handle, from, out);
    release_at(cx, handle, out);
    frames(cx, handle, &shell, 3);
    assert_eq!(floating(cx, &shell), [vec!["HEB".to_string()]]);
    assert_eq!(main_panels(cx, &shell)[0], ["TB"]);
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        assert!(ws.window_of(heb).is_some());
        assert_eq!(ws.focused(), Some(heb));
    });
    // A drag that ends inside the window still docks as before.
    let panel = cx.update(|cx| shell.read(cx).session().workspace.panel_of(tb).unwrap());
    open_tab(cx, &shell, json!({ "id": "heb-num", "panel": panel.0 }));
    frames(cx, handle, &shell, 3);
    let from = tab_at(cx, handle, "HNUM");
    let inside = point(px(300.0), px(obs_ui_gpui::tokens::WINDOW_HEIGHT - 60.0));
    drag_to(cx, handle, from, inside);
    release_at(cx, handle, inside);
    frames(cx, handle, &shell, 3);
    assert_eq!(floating(cx, &shell).len(), 1);
    assert!(main_titles(cx, &shell).contains(&"HNUM".into()));
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn closing_a_floating_window_docks_its_tabs_back_in_the_main_window(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "float-close");
    frame(cx, handle, &shell);
    open_tab(cx, &shell, json!({ "id": "test-bible" }));
    let heb = open_tab(cx, &shell, json!({ "id": "heb-test" }));
    run(cx, &shell, "tab.float", json!({ "tab": heb.0 }));
    frames(cx, handle, &shell, 2);
    // A second Tab opened from the floating one joins its Panel there.
    let panel = cx.update(|cx| shell.read(cx).session().workspace.panel_of(heb).unwrap());
    open_tab(cx, &shell, json!({ "id": "heb-num", "panel": panel.0 }));
    frames(cx, handle, &shell, 3);
    assert_eq!(
        floating(cx, &shell),
        [vec!["HEB".to_string(), "HNUM".to_string()]]
    );
    assert_eq!(dock_groups(cx, &shell), engine_groups(cx, &shell));
    // The user closes the window: its Panel comes back whole, at the right.
    let w = window_id(cx, &shell, 0);
    let fh = window_handle(cx, &shell, w);
    let mut vcx = VisualTestContext::from_window(fh, cx);
    if vcx.simulate_close() {
        cx.update_window(fh, |_, window, _| window.remove_window())
            .unwrap();
    }
    frames(cx, handle, &shell, 2);
    assert!(floating(cx, &shell).is_empty());
    assert!(cx.update(|cx| shell.read(cx).session().workspace.floating.is_empty()));
    let panels = main_panels(cx, &shell);
    assert_eq!(panels.last().unwrap(), &["HEB", "HNUM"], "{panels:?}");
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        assert_eq!(ws.panel_of(heb), Some(panel), "the same Panel");
        assert!(ws.tab(heb).is_some(), "nothing was closed");
    });
    close(cx, handle, shell, lab);
}

/// The header box of the Tab titled `title` in window `handle`: its value and whether it has
/// the keyboard.
fn header_box(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    title: &str,
) -> (Option<String>, Option<bool>) {
    let label = obs_ui_gpui::workspace::box_label(obs_engine::HeaderBox::Reference, title);
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let e = window
            .find_all_by_role(gpui_kit::Role::TextInput)
            .into_iter()
            .find(|e| e.label() == Some(label.as_str()))
            .unwrap_or_else(|| panic!("{label:?}"));
        (e.value().map(str::to_string), e.focused())
    })
    .unwrap()
}

/// #388 review N2: a floating window closing docks its Panels into the main window without
/// making the main window's Tabs again (egui inserts only the docked Panels): what is half
/// typed into a main window Tab's header box stays, with the keyboard.
#[gpui_kit::test]
fn closing_a_floating_window_keeps_what_is_half_typed_in_a_main_window_tab(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab, _tb, heb, fh) = native_heb(cx, "float-close-typing");
    let label = obs_ui_gpui::workspace::box_label(obs_engine::HeaderBox::Reference, "TB");
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    click_label(cx, handle, &label);
    cx.update_window(handle, |_, window, cx| window.type_text("Exo", cx))
        .unwrap();
    cx.run_until_parked();
    let typed = header_box(cx, handle, "TB");
    assert_eq!(typed.1, Some(true), "the box has the keyboard");
    assert!(
        typed.0.as_deref().is_some_and(|v| v.contains("Exo")),
        "{typed:?}"
    );
    let mut vcx = VisualTestContext::from_window(fh, cx);
    if vcx.simulate_close() {
        cx.update_window(fh, |_, window, _| window.remove_window())
            .unwrap();
    }
    frames(cx, handle, &shell, 2);
    assert!(floating(cx, &shell).is_empty());
    assert!(main_titles(cx, &shell).contains(&"HEB".to_string()));
    assert!(cx.update(|cx| shell.read(cx).session().workspace.tab(heb).is_some()));
    assert_eq!(header_box(cx, handle, "TB"), typed);
    close(cx, handle, shell, lab);
}

/// The Panels as titles, every Tab's title, location and Link set, and the focused Tab (the
/// egui tests' `workspace_state`).
type WorkspaceState = (
    Vec<Vec<String>>,
    Vec<(String, Option<Verse>, Option<char>)>,
    Option<String>,
);

fn workspace_state(cx: &mut TestAppContext, shell: &Entity<Shell>) -> WorkspaceState {
    let panels = main_panels(cx, shell);
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        let mut tabs: Vec<_> = ws
            .tabs()
            .map(|t| (t.title.clone(), t.history.current(), t.link))
            .collect();
        tabs.sort_by(|a, b| a.0.cmp(&b.0));
        let focused = ws
            .focused()
            .and_then(|f| ws.tab(f))
            .map(|t| t.title.clone());
        (panels, tabs, focused)
    })
}

fn loc_of(cx: &mut TestAppContext, shell: &Entity<Shell>, title: &str) -> Option<Verse> {
    let tab = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tabs().find(|t| t.title == title).map(|t| t.id).unwrap()
    });
    location(cx, shell, tab)
}

fn placement(cx: &mut TestAppContext, shell: &Entity<Shell>, i: usize) -> Option<WindowPlacement> {
    cx.update(|cx| {
        let s = shell.read(cx);
        s.floating_placement(s.floating_windows()[i])
    })
}

/// Relaunch over `lab`'s User database: the Last session restored, the displays told.
fn relaunch(
    cx: &mut TestAppContext,
    lab: &support::Lab,
    screens: Vec<ScreenRect>,
    units: DesktopUnits,
) -> (AnyWindowHandle, Entity<Shell>) {
    let mut session = support::reopen(lab);
    session.appearance.reduce_motion = true;
    let (handle, shell) = open_session(cx, session, point(px(0.), px(0.)), true);
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.set_desktop_units(units);
            s.set_screens(screens);
        })
    });
    (handle, shell)
}

/// The app's windows close, the Last session left as the app wrote it.
fn quit(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: Entity<Shell>) {
    let floating = floating_handles(cx, &shell);
    drop(shell);
    for h in floating {
        let _ = cx.update_window(h, |_, window, _| window.remove_window());
    }
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_layout_and_the_last_session_restore_the_floating_window(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, hn) = linked(cx, "float-layout");
    save_session(cx, &shell);
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.set_screens(vec![main_screen(), second_screen()])
        })
    });
    let at = WindowPlacement {
        x: 2000.0,
        y: 80.0,
        width: 700.0,
        height: 800.0,
        screen: Some(second_screen()),
    };
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.session_mut().workspace.float(hn, Some(at));
            cx.notify();
        })
    });
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 31:20" }),
    );
    settle(cx, handle, &shell);
    run(cx, &shell, "layout.save", json!({ "name": "Two screens" }));
    let saved = workspace_state(cx, &shell);
    let saved_windows = floating(cx, &shell);
    assert_eq!(saved_windows, [vec!["HNUM".to_string()]]);
    assert_eq!(placement(cx, &shell, 0), Some(at), "where it was put");
    // Change everything, then load the Layout.
    run(cx, &shell, "layout.reset", json!({}));
    settle(cx, handle, &shell);
    assert!(floating(cx, &shell).is_empty());
    run(
        cx,
        &shell,
        "layout.restore",
        json!({ "name": "Two screens" }),
    );
    settle(cx, handle, &shell);
    assert_eq!(floating(cx, &shell), saved_windows);
    assert_eq!(workspace_state(cx, &shell), saved);
    assert_eq!(placement(cx, &shell, 0), Some(at), "where it was");
    assert_eq!(loc_of(cx, &shell, "HNUM"), ge(31, 20));
    // Quit and relaunch: the Last session brings the window back too.
    quit(cx, handle, shell);
    let (handle, shell) = relaunch(
        cx,
        &lab,
        vec![main_screen(), second_screen()],
        DesktopUnits::Points,
    );
    settle(cx, handle, &shell);
    assert_eq!(floating(cx, &shell), saved_windows);
    assert_eq!(placement(cx, &shell, 0), Some(at));
    // Its Link set still works across the windows.
    let tb = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tabs().find(|t| t.title == "TB").map(|t| t.id).unwrap()
    });
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tb.0, "text": "Gen 33:2" }),
    );
    settle(cx, handle, &shell);
    assert_eq!(loc_of(cx, &shell, "HNUM"), ge(33, 2));
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn a_floating_window_whose_screen_is_gone_is_moved_on_screen_at_restore(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "float-screen");
    save_session(cx, &shell);
    frame(cx, handle, &shell);
    let heb = open_tab(cx, &shell, json!({ "id": "heb-test" }));
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.set_screens(vec![main_screen(), second_screen()])
        })
    });
    let at = WindowPlacement {
        x: 2000.0,
        y: 80.0,
        width: 700.0,
        height: 800.0,
        screen: Some(second_screen()),
    };
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.session_mut().workspace.float(heb, Some(at));
            cx.notify();
        })
    });
    frames(cx, handle, &shell, 2);
    quit(cx, handle, shell);
    // Relaunch with only the main screen connected.
    let (handle, shell) = relaunch(cx, &lab, vec![main_screen()], DesktopUnits::Points);
    frames(cx, handle, &shell, 2);
    let placed = placement(cx, &shell, 0).unwrap();
    assert_eq!((placed.x, placed.y), (80.0, 80.0), "{placed:?}");
    assert_eq!(placed.screen, Some(main_screen()));
    assert_eq!(floating(cx, &shell), [vec!["HEB".to_string()]]);
    // Its window opened there.
    let fh = first_window(cx, &shell);
    let origin = cx
        .update_window(fh, |_, window, _| window.bounds().origin)
        .unwrap();
    assert_eq!(origin, point(px(80.0), px(80.0)));
    close(cx, handle, shell, lab);
}

/// The app writes the Last session as the Workspace changes (from the launch's restore on;
/// these tests open no launch Workspace, so they ask for it).
fn save_session(cx: &mut TestAppContext, shell: &Entity<Shell>) {
    cx.update(|cx| shell.update(cx, |s, _| s.set_save_session(true)));
}

/// HEB floated into a window of its own, the Last session written as it changes.
fn floated_and_saving(
    cx: &mut TestAppContext,
    name: &str,
) -> (
    AnyWindowHandle,
    Entity<Shell>,
    support::Lab,
    AnyWindowHandle,
) {
    let (handle, shell, lab) = open(cx, name);
    save_session(cx, &shell);
    frame(cx, handle, &shell);
    open_tab(cx, &shell, json!({ "id": "test-bible" }));
    let heb = open_tab(cx, &shell, json!({ "id": "heb-test" }));
    run(cx, &shell, "tab.float", json!({ "tab": heb.0 }));
    settle(cx, handle, &shell);
    let fh = first_window(cx, &shell);
    (handle, shell, lab, fh)
}

fn resize(cx: &mut TestAppContext, fh: AnyWindowHandle, width: f32, height: f32) {
    VisualTestContext::from_window(fh, cx).simulate_resize(size(px(width), px(height)));
}

fn size_of(cx: &mut TestAppContext, shell: &Entity<Shell>) -> (f32, f32) {
    let p = placement(cx, shell, 0).expect("the floating window's place");
    (p.width, p.height)
}

/// #388 review B3: a floating window moved or resized is saved to the Last session with
/// nothing else done (as egui saves it, at most once a second): quit and relaunch, and it
/// comes back at its new size.
#[gpui_kit::test]
fn a_resized_floating_window_is_saved_with_nothing_else_done(cx: &mut TestAppContext) {
    let (handle, shell, lab, fh) = floated_and_saving(cx, "float-resized");
    assert_ne!(size_of(cx, &shell), (900.0, 600.0));
    resize(cx, fh, 900.0, 600.0);
    frames(cx, handle, &shell, 2);
    assert_eq!(size_of(cx, &shell), (900.0, 600.0));
    // Resized again within the second: saved when the second is up.
    resize(cx, fh, 1000.0, 700.0);
    frames(cx, handle, &shell, 2);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    // Saved before the app quits (closing the main window saves it too).
    let mut saved = support::reopen(&lab);
    assert!(saved.restore_last_session());
    let p = saved.workspace.floating[0].placement.unwrap();
    assert_eq!((p.width, p.height), (1000.0, 700.0));
    drop(saved);
    quit(cx, handle, shell);
    let (handle, shell) = relaunch(cx, &lab, vec![main_screen()], DesktopUnits::Points);
    frames(cx, handle, &shell, 2);
    assert_eq!(floating(cx, &shell), [vec!["HEB".to_string()]]);
    assert_eq!(size_of(cx, &shell), (1000.0, 700.0));
    let fh = first_window(cx, &shell);
    let opened = cx
        .update_window(fh, |_, window, _| window.viewport_size())
        .unwrap();
    assert_eq!(opened, size(px(1000.0), px(700.0)));
    close(cx, handle, shell, lab);
}

/// #388 review B3: the app quitting saves the Last session (as egui saves it on close), so a
/// floating window resized just before is saved where it is.
#[gpui_kit::test]
fn quitting_saves_a_floating_window_resized_just_before(cx: &mut TestAppContext) {
    let (handle, shell, lab, fh) = floated_and_saving(cx, "float-resized-quit");
    resize(cx, fh, 900.0, 600.0);
    frames(cx, handle, &shell, 2);
    // Within the second: not saved yet.
    resize(cx, fh, 1000.0, 700.0);
    frames(cx, handle, &shell, 2);
    cx.quit();
    let mut session = support::reopen(&lab);
    assert!(session.restore_last_session());
    let p = session.workspace.floating[0].placement.unwrap();
    assert_eq!((p.width, p.height), (1000.0, 700.0));
    drop(shell);
    drop(lab);
}

/// #388 review round 2 (P1): closing the main window (how the app quits on Windows and Linux,
/// and on macOS too) saves the Last session before the app quits, so a floating window
/// resized just before is saved where it is.
#[gpui_kit::test]
fn closing_the_main_window_saves_a_floating_window_resized_just_before(cx: &mut TestAppContext) {
    let (handle, shell, lab, fh) = floated_and_saving(cx, "float-resized-close");
    resize(cx, fh, 900.0, 600.0);
    frames(cx, handle, &shell, 2);
    // Within the second: not saved yet.
    resize(cx, fh, 1000.0, 700.0);
    frames(cx, handle, &shell, 2);
    // Only the main window holds the Shell, as in the app.
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let mut session = support::reopen(&lab);
    assert!(session.restore_last_session());
    let p = session.workspace.floating[0].placement.unwrap();
    assert_eq!((p.width, p.height), (1000.0, 700.0));
    let _ = cx.update_window(fh, |_, window, _| window.remove_window());
    cx.run_until_parked();
    drop(lab);
}

/// Layouts made by every Tab's reading view so far (the egui tests' `text_work`, without the
/// glyph atlas's rasters: GPUI's own).
fn text_work(cx: &mut TestAppContext, shell: &Entity<Shell>) -> u64 {
    cx.update(|cx| {
        let s = shell.read(cx);
        s.session()
            .workspace
            .tabs()
            .filter_map(|t| s.pane(t.id))
            .map(|p| p.read(cx).view().layouts)
            .sum()
    })
}

/// #388 review round 2 (P2): with no floating window open, the main window's frames do not
/// look up the display it is on (GPUI lists every display to find it).
#[gpui_kit::test]
fn the_main_window_looks_up_no_display_per_frame_with_no_floating_window(cx: &mut TestAppContext) {
    let (handle, shell, lab, _tb, hn) = linked(cx, "float-display-lookups");
    settle(cx, handle, &shell);
    let before = obs_ui_gpui::floating::display_lookups();
    frames(cx, handle, &shell, 30);
    assert_eq!(obs_ui_gpui::floating::display_lookups(), before);
    // Floated: the displays are looked up (for where the new window opens, and each frame
    // while a floating window is open).
    run(cx, &shell, "tab.float", json!({ "tab": hn.0 }));
    settle(cx, handle, &shell);
    let before = obs_ui_gpui::floating::display_lookups();
    frames(cx, handle, &shell, 3);
    assert!(obs_ui_gpui::floating::display_lookups() > before);
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn a_floating_window_adds_no_text_work_to_the_main_window(cx: &mut TestAppContext) {
    let (handle, shell, lab, _tb, hn) = linked(cx, "float-work");
    settle(cx, handle, &shell);
    // With no floating window, idle frames lay out nothing.
    let before = text_work(cx, &shell);
    frames(cx, handle, &shell, 30);
    assert_eq!(text_work(cx, &shell), before);
    run(cx, &shell, "tab.float", json!({ "tab": hn.0 }));
    settle(cx, handle, &shell);
    // Floated: still nothing per idle frame, in either window.
    let before = text_work(cx, &shell);
    frames(cx, handle, &shell, 30);
    assert_eq!(text_work(cx, &shell), before);
    assert_eq!(floating(cx, &shell).len(), 1);
    close(cx, handle, shell, lab);
}

/// HEB floated into a window of its own, TB in the main window (the egui tests' `native_heb`).
fn native_heb(
    cx: &mut TestAppContext,
    name: &str,
) -> (
    AnyWindowHandle,
    Entity<Shell>,
    support::Lab,
    TabId,
    TabId,
    AnyWindowHandle,
) {
    let (handle, shell, lab) = open(cx, name);
    frame(cx, handle, &shell);
    let tb = open_tab(cx, &shell, json!({ "id": "test-bible" }));
    let heb = open_tab(cx, &shell, json!({ "id": "heb-test" }));
    run(cx, &shell, "tab.float", json!({ "tab": heb.0 }));
    settle(cx, handle, &shell);
    let w = window_id(cx, &shell, 0);
    let fh = window_handle(cx, &shell, w);
    (handle, shell, lab, tb, heb, fh)
}

/// A click in the middle of Tab `tab`'s pane, in window `handle`, that window brought to the
/// front first.
fn click_pane(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>, tab: TabId) {
    let at = cx.update(|cx| shell.read(cx).pane(tab).unwrap().read(cx).bounds().center());
    cx.update_window(handle, |_, window, cx| {
        window.activate_window();
        window.frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    })
    .unwrap();
    frames(cx, handle, shell, 2);
}

/// A click on the tab titled `title` in window `handle`, that window brought to the front
/// first.
fn click_tab(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>, title: &str) {
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    let at = tab_at(cx, handle, title);
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    })
    .unwrap();
    frames(cx, handle, shell, 2);
}

/// The egui test clicks each Tab's pane; here each Tab's tab is clicked instead, because on
/// GPUI a click in a Tab's text does not yet focus the Tab (#385's gap: no pane `mouse_down`
/// calls `user_focused`). When that gap is closed, click the panes again (`click_pane`), as
/// egui does.
#[gpui_kit::test]
fn keys_typed_in_a_window_act_on_that_windows_tab(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, heb, fh) = native_heb(cx, "float-keys");
    // The main window keeps a Tab when TB closes (the egui harness's Library and Word Info),
    // opened beside TB.
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tb)));
    open_tab(cx, &shell, json!({ "id": "heb-num", "split": true }));
    settle(cx, handle, &shell);
    let focused =
        |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).session().workspace.focused());
    // The user clicks TB in the main window, then HEB in the floating one (on GPUI a click on
    // a Tab's tab focuses it; a click in its text gives it the keyboard).
    click_tab(cx, handle, &shell, "TB");
    assert_eq!(focused(cx), Some(tb));
    click_tab(cx, fh, &shell, "HEB");
    assert_eq!(focused(cx), Some(heb));
    // Alt-Tab back to the main window, no click: Ctrl+W there closes TB, not HEB.
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    frame(cx, handle, &shell);
    assert_eq!(
        focused(cx),
        Some(tb),
        "the main window's Tab is focused again"
    );
    cx.update_window(handle, |_, window, cx| window.press("secondary-w", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        assert!(ws.tab(tb).is_none(), "TB closed");
        assert!(ws.tab(heb).is_some(), "HEB stays");
    });
    assert_eq!(floating(cx, &shell), [vec!["HEB".to_string()]]);
    // Even with the focus left in the main window, Ctrl+W typed in the floating window
    // closes its HEB (and its window, left empty).
    assert_ne!(focused(cx), Some(heb));
    cx.update_window(fh, |_, window, cx| window.press("secondary-w", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    assert!(
        cx.update(|cx| shell.read(cx).session().workspace.tab(heb).is_none()),
        "HEB closed"
    );
    assert!(floating(cx, &shell).is_empty());
    close(cx, handle, shell, lab);
}

fn floating_pending(cx: &mut TestAppContext, shell: &Entity<Shell>) -> bool {
    cx.update(|cx| shell.read(cx).floating_pending())
}

/// #388 review B1: macOS draws no frames in a hidden window (covered, minimized, on another
/// Space). Ctrl/Cmd+W typed in a floating window while no window draws a frame (the test
/// platform draws every window that changed, so none draws here) still closes its Tab, and
/// its window, left empty, closes: the Shell's Effects are applied through the main window's
/// handle, and the floating window's changes through its own, not in their frames. (A key
/// reaches a window through its last frame's dispatch tree, which an undrawn frame empties:
/// the command Ctrl/Cmd+W runs there is run as the key runs it, `tab.close` on the window's
/// Tab and the Shell notified; `keys_typed_in_a_window_act_on_that_windows_tab` presses it.)
#[gpui_kit::test]
fn a_command_typed_in_a_floating_window_works_while_no_window_draws(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, heb, fh) = native_heb(cx, "float-no-frames");
    let w = window_id(cx, &shell, 0);
    assert_eq!(cx.update(|cx| shell.read(cx).focus_in(Some(w))), Some(heb));
    cx.skip_drawing();
    run(cx, &shell, "tab.close", json!({ "tab": heb.0 }));
    cx.run_until_parked();
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        assert!(ws.tab(heb).is_none(), "HEB closed");
        assert!(ws.tab(tb).is_some(), "TB stays");
        assert!(ws.floating.is_empty(), "{:?}", ws.floating);
    });
    assert!(cx.update(|cx| shell.read(cx).floating_windows().is_empty()));
    assert!(!floating_pending(cx, &shell));
    assert!(
        cx.update(|cx| !cx.windows().contains(&fh)),
        "its window closed"
    );
    close(cx, handle, shell, lab);
}

/// #388 review B1: a floating window that draws no frames (hidden) still makes the changes
/// queued for it, so the engine is told what every dock shows (and the Last session saved).
#[gpui_kit::test]
fn a_floating_windows_queued_changes_are_made_while_no_window_draws(cx: &mut TestAppContext) {
    let (handle, shell, lab, _tb, heb, _fh) = native_heb(cx, "float-no-frames-queued");
    let w = window_id(cx, &shell, 0);
    let panel = cx.update(|cx| shell.read(cx).session().workspace.panel_of(heb).unwrap());
    cx.skip_drawing();
    let hnum = open_tab(cx, &shell, json!({ "id": "heb-num", "panel": panel.0 }));
    cx.run_until_parked();
    assert!(!floating_pending(cx, &shell));
    cx.update(|cx| {
        let s = shell.read(cx);
        let ws = &s.session().workspace;
        assert_eq!(ws.window_tabs(w), [heb, hnum]);
        assert_eq!(ws.panel_of(hnum), Some(panel));
        assert!(s.floating_dock_map(w).unwrap().views.contains_key(&hnum));
    });
    assert_eq!(dock_groups(cx, &shell), engine_groups(cx, &shell));
    close(cx, handle, shell, lab);
}

/// #527 review P1: a Tab moved in a floating window while no window draws (the main window
/// hidden) is in the Last session within a second, so a crash keeps where it was: the main
/// window's turn outside its frames saves as its frames do, as eframe's root update, run
/// while its window is hidden, saves. New; the GPUI counterpart of `workspace.rs`'s
/// `a_tab_moved_with_nothing_else_done_is_saved_within_a_second`.
#[gpui_kit::test]
fn a_tab_moved_in_a_floating_window_is_saved_within_a_second_while_no_window_draws(
    cx: &mut TestAppContext,
) {
    let (session, lab) = session("float-no-frames-saved");
    let (handle, shell) = open_session(cx, session, point(px(0.), px(0.)), true);
    run(cx, &shell, "tour.skip", json!({}));
    frame(cx, handle, &shell);
    let heb = open_tab(cx, &shell, json!({ "id": "heb-test" }));
    run(cx, &shell, "tab.float", json!({ "tab": heb.0 }));
    settle(cx, handle, &shell);
    // A second on, so the floating and its moves are saved and nothing waits to be.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    let to = Verse::new(Book::Genesis, 31, 10);
    assert_ne!(location(cx, &shell, heb), Some(to));
    cx.skip_drawing();
    cx.update(|cx| {
        let pane = shell.read(cx).pane(heb).expect("HEB's pane").clone();
        pane.update(cx, |p, cx| {
            assert!(p.jump_to_now(to));
            cx.notify();
        });
    });
    cx.run_until_parked();
    let here = cx.update(|cx| {
        (shell.read(cx).session().workspace.tab(heb)).and_then(|t| t.history.current())
    });
    assert_eq!(here, Some(to), "the Tab is where its pane moved");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    // The app stops without quitting (a crash): what is saved is what was written as it ran.
    let mut saved = support::reopen(&lab);
    assert!(saved.restore_last_session());
    let at = (saved.workspace.tabs())
        .find(|t| t.title == "HEB")
        .and_then(|t| t.history.current());
    assert_eq!(at, Some(to));
    drop(saved);
    cx.update(|cx| shell.update(cx, |s, _| s.set_save_session(false)));
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn a_tab_dragged_out_as_the_pointer_leaves_the_window_floats_where_it_left(
    cx: &mut TestAppContext,
) {
    let (session, lab) = session("float-leave");
    // The main window's corner is 100 × 50 points into the desktop.
    let (handle, shell) = open_session(cx, session, point(px(100.), px(50.)), false);
    frame(cx, handle, &shell);
    open_tab(cx, &shell, json!({ "id": "test-bible" }));
    open_tab(cx, &shell, json!({ "id": "heb-test" }));
    frames(cx, handle, &shell, 3);
    let from = tab_at(cx, handle, "HEB");
    let edge = point(px(obs_ui_gpui::tokens::WINDOW_WIDTH - 10.0), px(300.0));
    drag_to(cx, handle, from, edge);
    // The pointer leaves the window still dragging: where it left goes with it.
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_event(
            MouseExitEvent {
                position: edge,
                pressed_button: Some(MouseButton::Left),
                modifiers: Modifiers::default(),
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
    frames(cx, handle, &shell, 3);
    assert_eq!(floating(cx, &shell), [vec!["HEB".to_string()]]);
    let p = placement(cx, &shell, 0).unwrap();
    // Where it left (1370 × 350 on the desktop), on the new window's title bar.
    assert_eq!(
        (p.x, p.y),
        (
            100.0 + f32::from(edge.x) - p.width.min(160.0) / 2.0,
            50.0 + 300.0 - 12.0
        )
    );
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn a_window_on_a_screen_of_another_scale_is_placed_and_restored_in_desktop_units(
    cx: &mut TestAppContext,
) {
    let (session, lab) = session("float-mixed-scale");
    let (handle, shell) = open_session(cx, session, point(px(0.), px(0.)), false);
    save_session(cx, &shell);
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.set_desktop_units(DesktopUnits::Pixels);
            s.set_screens(vec![main_screen(), retina_screen()]);
        })
    });
    frame(cx, handle, &shell);
    let heb = open_tab(cx, &shell, json!({ "id": "heb-test" }));
    // 240 × 50 points into the 2× screen: 2400 × 100 pixels.
    let at = WindowPlacement {
        x: 2400.0,
        y: 100.0,
        width: 700.0,
        height: 800.0,
        screen: Some(retina_screen()),
    };
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.session_mut().workspace.float(heb, Some(at));
            cx.notify();
        })
    });
    frames(cx, handle, &shell, 3);
    // The window is made in the 2× screen's points (GPUI's pixels there): 1200 × 50.
    let fh = first_window(cx, &shell);
    let bounds = cx
        .update_window(fh, |_, window, _| window.bounds())
        .unwrap();
    assert_eq!(bounds.origin, point(px(1200.0), px(50.0)));
    assert_eq!(bounds.size, size(px(700.0), px(800.0)));
    // Its place, read back from the window at its own scale (the TestPlatform's windows are
    // all 2×), is the same desktop place on the same screen.
    assert_eq!(placement(cx, &shell, 0), Some(at));
    // Saved, then restored with only the main screen: 240 × 50 points into it, its size kept.
    quit(cx, handle, shell);
    let (handle, shell) = relaunch(cx, &lab, vec![main_screen()], DesktopUnits::Pixels);
    frame(cx, handle, &shell);
    let fh = first_window(cx, &shell);
    let bounds = cx
        .update_window(fh, |_, window, _| window.bounds())
        .unwrap();
    assert_eq!(bounds.origin, point(px(240.0), px(50.0)));
    assert_eq!(bounds.size, size(px(700.0), px(800.0)));
    close(cx, handle, shell, lab);
}

#[test]
fn monitors_are_listed_in_the_desktops_own_units() {
    // A display as GPUI lists it, in its pixels (the system's points): 1440 × 900 at 1440 × 0.
    let display = Bounds {
        origin: point(px(1440.0), px(0.0)),
        size: size(px(1440.0), px(900.0)),
    };
    // Windows and Linux: pixels, the same on every monitor; a 2× monitor is 2 pixels a point.
    assert_eq!(
        DesktopUnits::Pixels.screen(display, 2.0, 1.0),
        ScreenRect {
            x: 2880.0,
            y: 0.0,
            width: 2880.0,
            height: 1800.0,
            scale: 2.0
        }
    );
    // macOS: points.
    assert_eq!(
        DesktopUnits::Points.screen(display, 2.0, 1.0),
        ScreenRect {
            x: 1440.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
            scale: 1.0
        }
    );
    // A window at 2 pixels a point and Interface size 1.5 (egui's 3 pixels a point).
    assert_eq!(DesktopUnits::Pixels.per_point(2.0, 1.5), 3.0);
    assert_eq!(DesktopUnits::Points.per_point(2.0, 1.5), 1.5);
    // A place goes to GPUI's pixels at its screen's scale and back unchanged.
    let at = WindowPlacement {
        x: 2400.0,
        y: 100.0,
        width: 700.0,
        height: 800.0,
        screen: Some(retina_screen()),
    };
    let bounds = obs_ui_gpui::floating::bounds_of(&at, 1.0, 1.0);
    assert_eq!(bounds.origin, point(px(1200.0), px(50.0)));
    let back = obs_ui_gpui::floating::placement_of(
        bounds.origin,
        bounds.size,
        2.0,
        1.0,
        DesktopUnits::Pixels,
        &[main_screen(), retina_screen()],
    );
    assert_eq!(back, at);
}

/// #388 review N1: the main window is not slowed to GPUI's rate for inactive windows (about
/// 30 a second) while a floating window has the keyboard, so what is done there (a Link set
/// it leads) shows in the main window at once.
#[gpui_kit::test]
fn the_main_window_is_not_slowed_while_a_floating_window_has_the_keyboard(cx: &mut TestAppContext) {
    let options =
        cx.update(|cx| obs_ui_gpui::main_window_options(Some(main_bounds(Point::default())), cx));
    assert_eq!(options.inactive_frame_interval, None);
}

/// #388 review B2: the main display and, right of it, a second display of the same size, as
/// macOS has them: GPUI lists both at 0,0 (a display's bounds are its own), and
/// `CGDisplayBounds` gives where each is on the desktop.
fn two_monitors() -> Vec<DisplayPlace> {
    let own = Bounds {
        origin: point(px(0.), px(0.)),
        size: size(px(1920.), px(1080.)),
    };
    vec![
        DisplayPlace::new(1, own, Some(point(px(0.), px(0.)))),
        DisplayPlace::new(2, own, Some(point(px(1920.), px(0.)))),
    ]
}

/// The second of [`two_monitors`], as a screen in desktop units (points).
fn second_monitor() -> ScreenRect {
    ScreenRect {
        x: 1920.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
        scale: 1.0,
    }
}

#[test]
fn per_monitor_window_places_are_turned_into_desktop_places_and_back() {
    let displays = two_monitors();
    let mac = WindowOrigins::PerDisplay;
    // macOS: a window 80 × 100 into monitor 2 reports 80 × 100; on the desktop it is at
    // 2000 × 100.
    let on_its_monitor = point(px(80.), px(100.));
    let on_the_desktop = point(px(2000.), px(100.));
    assert_eq!(
        mac.to_desktop(on_its_monitor, Some(2), &displays),
        on_the_desktop
    );
    assert_eq!(
        mac.to_desktop(on_its_monitor, Some(1), &displays),
        on_its_monitor
    );
    // It opens on monitor 2, at 80 × 100 into it.
    assert_eq!(
        mac.to_open(on_the_desktop, &displays),
        (Some(2), on_its_monitor)
    );
    // A place on no display: the system's choice of display (its primary one, at the
    // desktop's corner), the place as it is.
    let nowhere = point(px(-5000.), px(0.));
    assert_eq!(mac.to_open(nowhere, &displays), (None, nowhere));
    // Windows, X11 and the TestPlatform: GPUI's places are on the desktop already, and so are
    // its displays' bounds.
    let global = vec![
        DisplayPlace::new(1, main_bounds(point(px(0.), px(0.))), None),
        DisplayPlace::new(
            2,
            Bounds {
                origin: point(px(1920.), px(0.)),
                size: size(px(1920.), px(1080.)),
            },
            None,
        ),
    ];
    let others = WindowOrigins::Global;
    assert_eq!(
        others.to_desktop(on_the_desktop, Some(2), &global),
        on_the_desktop
    );
    assert_eq!(
        others.to_open(on_the_desktop, &global),
        (Some(2), on_the_desktop)
    );
}

#[test]
fn two_monitors_of_one_size_are_two_screens() {
    let screens = screens_of(&two_monitors(), DesktopUnits::Points, 2.0, 1.0);
    assert_eq!(screens, [main_screen(), second_monitor()]);
}

#[test]
fn an_egui_place_on_a_second_monitor_opens_there_and_reads_back_the_same() {
    let displays = two_monitors();
    let screens = screens_of(&displays, DesktopUnits::Points, 2.0, 1.0);
    // As the egui app saves it: desktop points, the screen it is on at 1920.
    let at = WindowPlacement {
        x: 2000.0,
        y: 80.0,
        width: 700.0,
        height: 800.0,
        screen: Some(second_monitor()),
    };
    // Monitor 2 is connected: it stays there.
    assert_eq!(at.on_screen(&screens), at);
    let bounds = obs_ui_gpui::floating::bounds_of(&at, 1.0, 1.0);
    let mac = WindowOrigins::PerDisplay;
    let (display, corner) = mac.to_open(bounds.origin, &displays);
    assert_eq!((display, corner), (Some(2), point(px(80.), px(80.))));
    // Opened there, the window reports its corner on its own monitor: the same place back.
    let back = obs_ui_gpui::floating::placement_of(
        mac.to_desktop(corner, display, &displays),
        bounds.size,
        2.0,
        1.0,
        DesktopUnits::Points,
        &screens,
    );
    assert_eq!(back, at);
}

/// #293 acceptance: a Floating window scrolls at the Scroll speed too: a mouse-wheel step
/// (lines) and a trackpad swipe (points) go half and twice as far at 0.5× and 2×, with Reduce
/// motion on and off.
#[gpui_kit::test]
fn scroll_speed_scales_wheel_and_trackpad_in_a_floating_window(cx: &mut TestAppContext) {
    for reduce in [true, false] {
        let (handle, shell, lab) = open(cx, &format!("float-wheel-{reduce}"));
        cx.update(|cx| {
            shell.update(cx, |s, _| s.session_mut().appearance.reduce_motion = reduce);
        });
        frame(cx, handle, &shell);
        let tb = open_tab(cx, &shell, json!({ "id": "test-bible" }));
        run(cx, &shell, "tab.float", json!({ "tab": tb.0 }));
        settle(cx, handle, &shell);
        let fh = first_window(cx, &shell);
        let position = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let pane = shell.read(cx).pane(tb).unwrap().clone();
                pane.update(cx, |p, _| p.view_mut().position().0)
            })
        };
        let wheeled = |cx: &mut TestAppContext, delta: ScrollDelta| {
            let before = position(cx);
            let at = cx.update(|cx| shell.read(cx).pane(tb).unwrap().read(cx).bounds().center());
            cx.update_window(fh, |_, window, cx| {
                window.pointer_move(at, cx);
                window.dispatch_event(
                    ScrollEvent {
                        position: at,
                        delta,
                        modifiers: Modifiers::default(),
                        touch_phase: TouchPhase::Moved,
                        source: Default::default(),
                    }
                    .to_platform_input(),
                    cx,
                );
            })
            .unwrap();
            settle(cx, handle, &shell);
            position(cx) - before
        };
        for delta in [
            ScrollDelta::Lines(point(0.0, -3.0)),
            ScrollDelta::Pixels(point(px(0.0), px(-90.0))),
        ] {
            run(cx, &shell, "view.scroll_speed", json!({ "value": 1.0 }));
            let one = wheeled(cx, delta);
            assert!(one > 50.0, "reduce {reduce}, {delta:?}: {one}");
            for speed in [0.5, 2.0] {
                run(cx, &shell, "view.scroll_speed", json!({ "value": speed }));
                let moved = wheeled(cx, delta);
                assert!(
                    (moved - one * speed).abs() < 0.5,
                    "reduce {reduce}, {delta:?} at {speed}×: {moved}, at 1×: {one}"
                );
            }
        }
        close(cx, handle, shell, lab);
    }
}

/// #455, as `workspace::closing_a_split_keeps_only_the_surviving_layout_weights` in a
/// floating window's own dock: closing its row down to one Panel leaves no weight behind
/// (egui collapses the row, so the next Panel beside it gets half), and a column closed
/// down to one Panel hands its slot's weight to it (egui_tiles' simplify).
#[gpui_kit::test]
fn closing_a_split_in_a_floating_window_keeps_only_the_surviving_layout_weights(
    cx: &mut TestAppContext,
) {
    use obs_engine::persist::LayoutNode;
    for nested in [false, true] {
        let name = if nested {
            "float-nested-close"
        } else {
            "float-root-close"
        };
        let (mut session, lab) = session(name);
        let mut open = |id: &str, split: bool| {
            TabId(
                session
                    .run("resource.open", &json!({ "id": id, "split": split }))
                    .unwrap()["tab"]
                    .as_u64()
                    .unwrap(),
            )
        };
        let main = open("kjv-strongs", false);
        let a = open("bsb", true);
        let b = open("tagnt-grace", true);
        let c = nested.then(|| open("tagnt-love", true));
        assert!(session.workspace.float(a, None).is_some());
        let panel = |tab: TabId| LayoutNode::Panel {
            panel: session.workspace.panel_of(tab).unwrap().0,
            tabs: vec![tab.0],
            active: Some(tab.0),
        };
        let row = if let Some(c) = c {
            vec![
                (
                    LayoutNode::Column {
                        children: vec![(panel(a), 1.0), (panel(b), 1.0)],
                    },
                    2.0,
                ),
                (panel(c), 1.0),
            ]
        } else {
            vec![(panel(a), 2.0), (panel(b), 1.0)]
        };
        let row = LayoutNode::Row { children: row };
        session.workspace.arrangement = Some(panel(main));
        session.workspace.floating[0].arrangement = Some(row);
        let _ = session.workspace.take_effects();
        let (handle, shell) = open_session(cx, session, point(px(0.), px(0.)), false);
        frames(cx, handle, &shell, 3);
        assert_eq!(dock_groups(cx, &shell), engine_groups(cx, &shell));
        run(cx, &shell, "tab.close", json!({ "tab": b.0 }));
        frames(cx, handle, &shell, 3);
        let weights = |cx: &mut TestAppContext| {
            cx.update(
                |cx| match &shell.read(cx).session().workspace.floating[0].arrangement {
                    Some(LayoutNode::Row { children }) => {
                        children.iter().map(|(_, share)| *share).collect::<Vec<_>>()
                    }
                    Some(LayoutNode::Panel { .. }) => Vec::new(),
                    other => panic!("{name}: unexpected arrangement: {other:?}"),
                },
            )
        };
        let check = |actual: Vec<f32>, want: &[f32]| {
            assert_eq!(actual.len(), want.len(), "{name}: {actual:?}");
            assert!(
                actual.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.02),
                "{name}: {actual:?}, expected {want:?}"
            );
        };
        check(weights(cx), if nested { &[2.0, 1.0] } else { &[] });
        cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(a)));
        let new = open_tab(cx, &shell, json!({ "id": "test-bible", "split": true }));
        frames(cx, handle, &shell, 3);
        let w = window_id(cx, &shell, 0);
        assert!(
            cx.update(|cx| shell
                .read(cx)
                .floating_dock_map(w)
                .unwrap()
                .views
                .contains_key(&new)),
            "{name}: opened in the floating window"
        );
        check(
            weights(cx),
            if nested {
                &[2.0, 1.0, 1.0]
            } else {
                &[1.0, 1.0]
            },
        );
        close(cx, handle, shell, lab);
    }
}

/// GPUI (#388, replacing #385's stop-gap): a floating window of a Last session or Layout opens
/// as a window of its own, each Tab shown once, in the window the engine has it in; a Tab
/// floated while running leaves the main window for its own.
#[gpui_kit::test]
fn a_restored_floating_window_shows_its_tabs_in_its_own_window(cx: &mut TestAppContext) {
    let (mut session, lab) = session("float-restored");
    let a = TabId(
        session
            .run("resource.open", &json!({ "id": "test-bible" }))
            .unwrap()["tab"]
            .as_u64()
            .unwrap(),
    );
    let b = TabId(
        session
            .run("resource.open", &json!({ "id": "heb-num", "split": true }))
            .unwrap()["tab"]
            .as_u64()
            .unwrap(),
    );
    assert!(session.workspace.float(b, None).is_some());
    let _ = session.workspace.take_effects();
    let (handle, shell) = open_session(cx, session, point(px(0.), px(0.)), false);
    frames(cx, handle, &shell, 3);
    assert_eq!(main_panels(cx, &shell), [vec!["TB".to_string()]]);
    assert_eq!(floating(cx, &shell), [vec!["HNUM".to_string()]]);
    let w = window_id(cx, &shell, 0);
    let shown = cx.update(|cx| {
        let map = shell.read(cx).floating_dock_map(w).unwrap();
        map.views.keys().copied().collect::<Vec<_>>()
    });
    assert_eq!(shown, [b]);
    // The docks, all windows together, show the engine's Panels (#388 review N3).
    assert_eq!(dock_groups(cx, &shell), engine_groups(cx, &shell));
    // Floated while running: it leaves the main window.
    run(cx, &shell, "tab.float", json!({ "tab": a.0 }));
    frames(cx, handle, &shell, 3);
    assert!(main_titles(cx, &shell).is_empty());
    assert_eq!(
        floating(cx, &shell),
        [vec!["HNUM".to_string()], vec!["TB".to_string()]]
    );
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        assert!(ws.tab(a).is_some() && ws.tab(b).is_some(), "nothing closed");
    });
    assert_eq!(title(cx, &shell, a), "TB");
    assert_eq!(dock_groups(cx, &shell), engine_groups(cx, &shell));
    close(cx, handle, shell, lab);
}

/// GPUI (#386's Not yet, #388): F6 goes round the Panels of every window, and the keyboard
/// lands on the floating window's Tab, in that window.
#[gpui_kit::test]
fn f6_reaches_a_panel_in_a_floating_window(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, heb, fh) = native_heb(cx, "float-f6");
    click_pane(cx, handle, &shell, tb);
    let mut at_heb = false;
    // Past the menu bar's and the Toolbar's stops too (#504).
    for _ in 0..6 {
        cx.update_window(handle, |_, window, cx| window.press("f6", cx))
            .unwrap();
        frames(cx, handle, &shell, 2);
        let on = cx
            .update_window(fh, |_, window, cx| {
                let s = shell.read(cx);
                let map = s.floating_dock_map(s.floating_windows()[0]).unwrap();
                map.views[&heb].read(cx).tab_button.is_focused(window)
            })
            .unwrap();
        if on {
            at_heb = true;
            break;
        }
    }
    assert!(at_heb, "F6 never reached the floating window's Tab");
    assert_eq!(
        cx.update(|cx| shell.read(cx).session().workspace.focused()),
        Some(heb)
    );
    close(cx, handle, shell, lab);
}

/// Ports egui's `area_stops(Some(window))` (the #506 review's P2 2): F6 and Shift+F6 typed in
/// a floating window go round that window's Panels only, never to the main window's menu bar,
/// Toolbar or Panels; here its one Panel, so the keyboard stays on its Tab.
#[gpui_kit::test]
fn f6_in_a_floating_window_goes_round_its_own_panels_only(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, heb, fh) = native_heb(cx, "float-f6-own");
    click_pane(cx, fh, &shell, heb);
    let on_heb = |cx: &mut TestAppContext| {
        cx.update_window(fh, |_, window, cx| {
            let s = shell.read(cx);
            let map = s.floating_dock_map(s.floating_windows()[0]).unwrap();
            map.views[&heb].read(cx).tab_button.is_focused(window)
        })
        .unwrap()
    };
    let on_main = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, _| {
            window
                .elements()
                .into_iter()
                .filter(|e| e.focused() == Some(true))
                .filter_map(|e| e.label().map(str::to_string))
                .collect::<Vec<_>>()
        })
        .unwrap()
    };
    for key in ["f6", "f6", "shift-f6", "shift-f6"] {
        press_in(cx, fh, &shell, key);
        assert!(on_heb(cx), "{key} left the floating window's Tab");
        assert_eq!(
            cx.update(|cx| shell.read(cx).session().workspace.focused()),
            Some(heb),
            "{key}"
        );
        let main = on_main(cx);
        assert!(
            !main.iter().any(|l| l == "File"),
            "{key} reached the menu bar: {main:?}"
        );
    }
    assert_ne!(
        cx.update(|cx| shell.read(cx).session().workspace.focused()),
        Some(tb)
    );
    close(cx, handle, shell, lab);
}

fn active_window(cx: &mut TestAppContext) -> Option<AnyWindowHandle> {
    cx.update(|cx| cx.active_window())
}

fn press_in(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>, key: &str) {
    cx.update_window(handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    cx.run_until_parked();
    frames(cx, handle, shell, 2);
}

/// TB and HNUM side by side in the main window, HEB floated into a window of its own.
fn three_panels(
    cx: &mut TestAppContext,
    name: &str,
) -> (
    AnyWindowHandle,
    Entity<Shell>,
    support::Lab,
    [TabId; 3],
    AnyWindowHandle,
) {
    let (handle, shell, lab) = open(cx, name);
    frame(cx, handle, &shell);
    let tb = open_tab(cx, &shell, json!({ "id": "test-bible" }));
    let hnum = open_tab(cx, &shell, json!({ "id": "heb-num", "split": true }));
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tb)));
    let heb = open_tab(cx, &shell, json!({ "id": "heb-test" }));
    run(cx, &shell, "tab.float", json!({ "tab": heb.0 }));
    settle(cx, handle, &shell);
    let fh = first_window(cx, &shell);
    (handle, shell, lab, [tb, hnum, heb], fh)
}

/// egui `keyboard_navigation_tests`: Ctrl+1…9 to a Panel in a floating window brings that
/// window to the front, so the keys typed next reach it, and back again to the main window.
#[gpui_kit::test]
fn ctrl_digit_to_a_panel_in_another_os_window_brings_that_window_to_the_front(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab, [tb, _, heb], fh) = three_panels(cx, "float-ctrl-digit");
    let w = window_id(cx, &shell, 0);
    let order = cx.update(|cx| shell.read(cx).session().workspace.panels_in_order());
    assert_eq!(order.len(), 3);
    let heb_panel = cx.update(|cx| shell.read(cx).session().workspace.panel_of(heb));
    assert_eq!(heb_panel, Some(order[2]));
    let focused =
        |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).session().workspace.focused());
    // In the main window, on TB.
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    press_in(cx, handle, &shell, "secondary-1");
    assert_eq!(focused(cx), Some(tb));
    assert_eq!(
        active_window(cx),
        Some(handle),
        "the floating window stays behind"
    );
    // Ctrl+3: HEB's Panel, in the floating window, which comes to the front.
    press_in(cx, handle, &shell, "secondary-3");
    assert_eq!(focused(cx), Some(heb));
    assert_eq!(
        active_window(cx),
        Some(fh),
        "HEB's window brought to the front"
    );
    // The keys typed next are typed there, on HEB.
    assert_eq!(cx.update(|cx| shell.read(cx).focus_in(Some(w))), Some(heb));
    // Ctrl+1 typed in the floating window: back to TB, and the main window to the front.
    press_in(cx, fh, &shell, "secondary-1");
    assert_eq!(focused(cx), Some(tb));
    assert_eq!(
        active_window(cx),
        Some(handle),
        "the main window brought to the front"
    );
    assert_eq!(cx.update(|cx| shell.read(cx).focus_in(None)), Some(tb));
    close(cx, handle, shell, lab);
}

/// egui `tab_focus_tests` (AUD-UI-SHELL-3): Ctrl+L typed in a floating window brings the main
/// window, where the Command box is, to the front; what is typed next goes into the Command
/// box, and the Passage entered goes to the Tab Ctrl+L was typed on, not to the main window's.
#[gpui_kit::test]
fn ctrl_l_in_a_floating_os_window_brings_the_main_window_to_the_front(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "float-ctrl-l");
    frame(cx, handle, &shell);
    let tb = open_tab(cx, &shell, json!({ "id": "test-bible" }));
    let tb_at = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab(tb)
            .unwrap()
            .history
            .current()
    });
    let hnum = open_tab(cx, &shell, json!({ "id": "heb-num", "split": true }));
    // Out of TB's Link set, so only the Tab the Passage goes to moves.
    run(cx, &shell, "tab.link", json!({ "tab": hnum.0, "set": "" }));
    run(cx, &shell, "tab.float", json!({ "tab": hnum.0 }));
    settle(cx, handle, &shell);
    let fh = first_window(cx, &shell);
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    // Ctrl+2: HNUM's Panel, in the floating window, which takes the keyboard.
    press_in(cx, handle, &shell, "secondary-2");
    let focused =
        |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).session().workspace.focused());
    assert_eq!(focused(cx), Some(hnum));
    assert_eq!(
        active_window(cx),
        Some(fh),
        "the floating window has the keyboard"
    );
    press_in(cx, fh, &shell, "secondary-l");
    assert_eq!(
        active_window(cx),
        Some(handle),
        "the main window came to the front"
    );
    assert_eq!(focused(cx), Some(hnum), "still the Tab Ctrl+L was typed on");
    cx.update_window(handle, |_, window, cx| window.type_text("Gen 33:4", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    press_in(cx, handle, &shell, "enter");
    settle(cx, handle, &shell);
    let at = |cx: &mut TestAppContext, t: TabId| {
        cx.update(|cx| {
            shell
                .read(cx)
                .session()
                .workspace
                .tab(t)
                .unwrap()
                .history
                .current()
        })
    };
    assert_eq!(at(cx, hnum), ge(33, 4), "HNUM went to the Passage");
    assert_eq!(at(cx, tb), tb_at, "TB, the main window's Tab, stayed");
    close(cx, handle, shell, lab);
}

/// #391 review: a Command box command that focuses another Tab in a floating window gives that
/// Tab's window the keyboard, and the main window's keyboard leaves the Command box (egui's
/// `left_the_box` drops the box's focus), so its dropdown closes and what is typed there next
/// does not go into the box.
#[gpui_kit::test]
fn a_command_box_command_that_focuses_a_floating_tab_leaves_the_command_box(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(cx, "float-command-box-leaves");
    frame(cx, handle, &shell);
    open_tab(cx, &shell, json!({ "id": "test-bible" }));
    let hnum = open_tab(cx, &shell, json!({ "id": "heb-num", "split": true }));
    let fh = float_tab(cx, handle, &shell, hnum);
    // HEB opened while HNUM is focused: into HNUM's Panel, in the floating window.
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(hnum)));
    let heb = open_tab(cx, &shell, json!({ "id": "heb-test" }));
    settle(cx, handle, &shell);
    assert_eq!(floating(cx, &shell).len(), 1);
    assert_eq!(
        floating(cx, &shell)[0].len(),
        2,
        "{:?}",
        floating(cx, &shell)
    );
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(hnum)));
    cx.update_window(fh, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    frames(cx, handle, &shell, 2);
    // Ctrl+L in the floating window: the main window, its Command box, has the keyboard.
    press_in(cx, fh, &shell, "secondary-l");
    assert_eq!(active_window(cx), Some(handle));
    let box_focused = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            shell.read(cx).command_box_focused(window, cx)
        })
        .unwrap()
    };
    assert!(
        box_focused(cx),
        "Ctrl+L put the keyboard in the Command box"
    );
    cx.update_window(handle, |_, window, cx| {
        window.type_text("> next tab in panel", cx)
    })
    .unwrap();
    frames(cx, handle, &shell, 2);
    press_in(cx, handle, &shell, "enter");
    frames(cx, handle, &shell, 2);
    let focused =
        |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).session().workspace.focused());
    assert_eq!(focused(cx), Some(heb), "the command showed HEB");
    assert_eq!(active_window(cx), Some(fh), "HEB's window has the keyboard");
    assert!(
        !box_focused(cx),
        "the main window's keyboard left the Command box"
    );
    let dropdown = cx
        .update_window(handle, |_, window, _| {
            window.find_all_by_role(gpui_kit::Role::ListBox).len()
        })
        .unwrap();
    assert_eq!(dropdown, 0, "the main window shows no dropdown");
    let keyboard_tab = cx
        .update_window(fh, |_, window, cx| shell.read(cx).keyboard_tab(window, cx))
        .unwrap();
    assert_eq!(keyboard_tab, Some(heb), "the keyboard is on HEB's tab");
    close(cx, handle, shell, lab);
}

/// A floating window with two Bibles in two Panels names every control it exposes, and Tab
/// reaches a Tab's header box there. The egui `a11y_audit_tests::keyboard_only_floating_window`
/// itself (a Search Tab's view buttons, the Panel separator) is in `a11y_audit.rs`.
#[gpui_kit::test]
fn a_floating_window_names_its_controls_and_tab_reaches_a_header_box(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "float-keyboard-only");
    frame(cx, handle, &shell);
    open_tab(cx, &shell, json!({ "id": "test-bible" }));
    let heb = open_tab(cx, &shell, json!({ "id": "heb-test" }));
    run(cx, &shell, "tab.float", json!({ "tab": heb.0 }));
    settle(cx, handle, &shell);
    // A Bible in a Panel beside it, in the same window.
    open_tab(cx, &shell, json!({ "id": "heb-num", "split": true }));
    settle(cx, handle, &shell);
    let w = window_id(cx, &shell, 0);
    assert_eq!(
        cx.update(|cx| shell.read(cx).session().workspace.window_tabs(w).len()),
        2
    );
    let fh = first_window(cx, &shell);
    let groups = cx.update(|cx| shell.read(cx).floating_dock_map(w).unwrap().groups.len());
    assert_eq!(groups, 2, "two Panels");
    let target = obs_ui_gpui::workspace::box_label(obs_engine::HeaderBox::Reference, "HNUM");
    cx.update_window(fh, |_, window, cx| {
        window.frame(cx);
        let interactive = [
            gpui_kit::Role::Button,
            gpui_kit::Role::Tab,
            gpui_kit::Role::MenuItem,
            gpui_kit::Role::TextInput,
        ];
        let unnamed: Vec<_> = window
            .elements()
            .into_iter()
            .filter(|e| e.role().is_some_and(|r| interactive.contains(&r)))
            .filter(|e| e.label().is_none_or(str::is_empty))
            .collect();
        assert!(
            unnamed.is_empty(),
            "unnamed in the floating window: {unnamed:#?}"
        );
        let mut seen = Vec::new();
        for _ in 0..60 {
            window.press("tab", cx);
            let focused: Vec<String> = window
                .elements()
                .into_iter()
                .filter(|e| e.focused() == Some(true))
                .filter_map(|e| e.label().map(str::to_string))
                .collect();
            if focused.contains(&target) {
                return;
            }
            seen.push(focused);
        }
        panic!("Tab never reached {target:?} in the floating window; it went through {seen:?}");
    })
    .unwrap();
    close(cx, handle, shell, lab);
}

/// #388 rebase review P2: a parallel Resource switched in (Ctrl+]) in a floating window's
/// Tab, its text having the keyboard there, keeps the keyboard in the Tab's new text, in that
/// window.
#[gpui_kit::test]
fn a_parallel_switch_in_a_floating_window_keeps_the_keyboard_in_the_tabs_text(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab, _tb, heb, fh) = native_heb(cx, "float-switch-keyboard");
    let old = cx.update(|cx| shell.read(cx).pane(heb).unwrap().clone());
    cx.update_window(fh, |_, window, cx| {
        let focus = old.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 2);
    let had = cx
        .update_window(fh, |_, window, cx| {
            old.read(cx).focus_handle().contains_focused(window, cx)
        })
        .unwrap();
    assert!(had, "the keyboard is in HEB's text");
    run(cx, &shell, "tab.parallel_next", json!({ "tab": heb.0 }));
    settle(cx, handle, &shell);
    let new = cx.update(|cx| shell.read(cx).pane(heb).unwrap().clone());
    assert_ne!(new, old, "the Tab reads its parallel Resource");
    let kept = cx
        .update_window(fh, |_, window, cx| {
            new.read(cx).focus_handle().contains_focused(window, cx)
        })
        .unwrap();
    assert!(kept, "the keyboard left the Tab's text");
    close(cx, handle, shell, lab);
}

/// Whether window `handle`'s last frame drew an element labelled `label`, inside the element
/// with id `inside` when one is given.
fn drew(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    label: &str,
    inside: Option<&str>,
) -> bool {
    cx.update_window(handle, |_, window, _| {
        window.elements().iter().any(|e| {
            e.label() == Some(label)
                && e.visible()
                && inside.is_none_or(|id| e.path().iter().any(|p| p.to_string() == id))
        })
    })
    .unwrap()
}

/// The Footnote popover (#208) and the Contents pane (#176) of a Tab in a floating window
/// work in that window (#383 rebased on #388): a click on a marker there, with that window's
/// pointer, pins its popover, drawn in the floating window and not the main one; Esc there
/// closes it; and the Tab's Contents pane shows beside its text there, its chapter
/// highlighted.
#[gpui_kit::test]
fn a_floating_tabs_footnotes_and_contents_work_in_its_window(cx: &mut TestAppContext) {
    let (mut session, lab) = support::session("float-footnotes");
    support::add_resource(
        &mut session,
        &lab,
        &obs_engine::testing::bibles::bsb_john_1(),
    );
    session.appearance.reduce_motion = true;
    let (handle, shell) = open_session(cx, session, point(px(0.), px(0.)), false);
    let tab = open_tab(cx, &shell, json!({ "id": "bsb" }));
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tab.0, "text": "Jn 1:1" }),
    );
    settle(cx, handle, &shell);
    run(cx, &shell, "tab.float", json!({ "tab": tab.0 }));
    frames(cx, handle, &shell, 3);
    settle(cx, handle, &shell);
    let fh = first_window(cx, &shell);
    let at = cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).unwrap().read(cx);
        let doc = &pane.view().doc;
        pane.footnote_markers()
            .iter()
            .find(|m| {
                doc.footnote(&m.note)
                    .is_some_and(|n| n.text.starts_with("Or comprehended"))
            })
            .map(|m| m.rect.center())
            .expect("the marker is drawn in the floating window")
    });
    cx.update_window(fh, |_, window, cx| {
        window.activate_window();
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 3);
    let shown = cx.update(|cx| {
        let s = shell.read(cx);
        s.footnotes()
            .shown()
            .map(|(t, f)| (t, f.state.phase.pinned(), f.bounds.is_some()))
    });
    assert_eq!(shown, Some((tab, true, true)), "pinned and drawn");
    let close_label = obs_ui_gpui::footnotes::CLOSE;
    assert!(drew(cx, fh, close_label, None), "in the floating window");
    assert!(!drew(cx, handle, close_label, None), "not in the main one");
    cx.update_window(fh, |_, window, cx| window.press("escape", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    assert!(
        cx.update(|cx| shell.read(cx).footnotes().shown().is_none()),
        "Esc in its window closes it"
    );

    run(
        cx,
        &shell,
        "tab.contents",
        json!({ "tab": tab.0, "on": true }),
    );
    let highlighted = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let s = shell.read(cx);
            let c = s.contents_panes().tabs.get(&tab)?;
            let line = c.current?;
            Some(c.contents.as_ref()?.node(line).label.clone())
        })
    };
    // Its Contents is built on a worker; the floating window draws until it shows.
    for _ in 0..200 {
        frame(cx, handle, &shell);
        if highlighted(cx).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    frames(cx, handle, &shell, 2);
    assert_eq!(highlighted(cx).as_deref(), Some("Chapter 1"));
    let pane = format!("contents-pane-{}", tab.0);
    assert!(drew(cx, fh, "Chapter 1", Some(&pane)));
    assert!(!drew(cx, handle, "Chapter 1", Some(&pane)));
    close(cx, handle, shell, lab);
}

/// The unit at the top of Tab `tab`'s pane.
fn shown_unit(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> String {
    cx.update(|cx| {
        let pane = shell.read(cx).pane(tab).expect("the Tab's pane").clone();
        pane.update(cx, |p, _| {
            let view = p.view_mut();
            let unit = view.top_unit().unwrap();
            view.doc.units[unit].id.to_string()
        })
    })
}

/// Tab `tab`'s Contents filter box as it stands, and a flag set when it next takes the
/// keyboard (its Focus event, which starts its caret).
fn contents_filter_watched(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    tab: TabId,
) -> (
    Entity<gpui_kit::base::input::InputState>,
    std::rc::Rc<std::cell::Cell<bool>>,
) {
    use gpui_kit::base::input::InputEvent;
    let filter = cx.update(|cx| {
        let s = shell.read(cx);
        s.contents_panes().tabs.get(&tab).unwrap().filter.clone()
    });
    let focused = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = focused.clone();
    cx.update(|cx| {
        cx.subscribe(&filter, move |_, ev: &InputEvent, _| {
            if matches!(ev, InputEvent::Focus) {
                seen.set(true);
            }
        })
        .detach();
    });
    (filter, focused)
}

/// #383 rebase review B1: a Dictionary's Contents opened in the main window, its Tab then
/// floated, has its filter box made again with the floating window, its text kept: a click
/// in it there gives it the keyboard (its Focus event) and Enter opens the first match. Its
/// window closed, the Tab docks back with a filter box of the main window's, whose Enter
/// still works.
#[gpui_kit::test]
fn a_floated_tabs_contents_filter_takes_the_keyboard_in_its_window(cx: &mut TestAppContext) {
    let (mut session, lab) = support::session("float-contents-filter");
    support::add_resource(&mut session, &lab, &support::headword_dictionary());
    session.appearance.reduce_motion = true;
    let (handle, shell) = open_session(cx, session, point(px(0.), px(0.)), false);
    let td = open_tab(cx, &shell, json!({ "id": "test-easton" }));
    settle(cx, handle, &shell);
    run(
        cx,
        &shell,
        "tab.contents",
        json!({ "tab": td.0, "on": true }),
    );
    for _ in 0..200 {
        frame(cx, handle, &shell);
        let built = cx.update(|cx| {
            let s = shell.read(cx);
            s.contents_panes()
                .tabs
                .get(&td)
                .is_some_and(|c| c.contents.is_some())
        });
        if built {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let filter_label = obs_ui_gpui::contents::FILTER;
    cx.update_window(handle, |_, window, cx| {
        window.activate_window();
        window.click_label(filter_label, cx);
        window.type_text("bet", cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 2);
    let (in_main, _) = contents_filter_watched(cx, &shell, td);

    run(cx, &shell, "tab.float", json!({ "tab": td.0 }));
    frames(cx, handle, &shell, 3);
    settle(cx, handle, &shell);
    let fh = first_window(cx, &shell);
    // A window's fields take focus events only while it is the active one.
    cx.update_window(fh, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    let (floated, focused) = contents_filter_watched(cx, &shell, td);
    assert_ne!(
        floated, in_main,
        "a filter box made with the floating window"
    );
    let kept = cx.update(|cx| floated.read(cx).value().to_string());
    assert_eq!(kept, "bet", "its text is kept");
    cx.update_window(fh, |_, window, cx| window.click_label(filter_label, cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    assert!(
        focused.get(),
        "the floating filter box's caret never started"
    );
    cx.update_window(fh, |_, window, cx| {
        window.press("secondary-a", cx);
        window.type_text("bethel", cx);
        window.press("enter", cx);
    })
    .unwrap();
    settle(cx, handle, &shell);
    assert_eq!(shown_unit(cx, &shell, td), "Bethel", "Enter in its window");

    // The user closes the floating window: the Tab docks back in the main window.
    let mut vcx = VisualTestContext::from_window(fh, cx);
    if vcx.simulate_close() {
        cx.update_window(fh, |_, window, _| window.remove_window())
            .unwrap();
    }
    frames(cx, handle, &shell, 3);
    settle(cx, handle, &shell);
    assert!(floating(cx, &shell).is_empty());
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    let (docked, focused) = contents_filter_watched(cx, &shell, td);
    assert_ne!(docked, floated, "a filter box made with the main window");
    cx.update_window(handle, |_, window, cx| window.click_label(filter_label, cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    assert!(focused.get(), "the docked filter box's caret never started");
    cx.update_window(handle, |_, window, cx| {
        window.press("secondary-a", cx);
        window.type_text("cain", cx);
        window.press("enter", cx);
    })
    .unwrap();
    settle(cx, handle, &shell);
    assert_eq!(
        shown_unit(cx, &shell, td),
        "Cain",
        "Enter once its window is gone"
    );
    close(cx, handle, shell, lab);
}

/// #383 rebase review N1: Esc is read per window, as egui reads it per viewport. A Footnote
/// popover pinned in a floating window stays open while Esc is pressed in the main window,
/// and the main window's own Esc goes on there: its Tab's Find bar closes. Esc in the
/// floating window then closes the popover.
#[gpui_kit::test]
fn esc_in_the_main_window_leaves_a_floating_windows_footnote_popover_open(cx: &mut TestAppContext) {
    let (mut session, lab) = support::session("float-footnote-esc");
    support::add_resource(
        &mut session,
        &lab,
        &obs_engine::testing::bibles::bsb_john_1(),
    );
    session.appearance.reduce_motion = true;
    let (handle, shell) = open_session(cx, session, point(px(0.), px(0.)), false);
    let main = open_tab(cx, &shell, json!({ "id": "bsb" }));
    let floated = open_tab(cx, &shell, json!({ "id": "bsb", "split": true }));
    for tab in [main, floated] {
        run(
            cx,
            &shell,
            "tab.go",
            json!({ "tab": tab.0, "text": "Jn 1:1" }),
        );
    }
    settle(cx, handle, &shell);
    run(cx, &shell, "tab.float", json!({ "tab": floated.0 }));
    frames(cx, handle, &shell, 3);
    settle(cx, handle, &shell);
    let fh = first_window(cx, &shell);
    let at = cx.update(|cx| {
        let pane = shell.read(cx).pane(floated).unwrap().read(cx);
        let doc = &pane.view().doc;
        pane.footnote_markers()
            .iter()
            .find(|m| {
                doc.footnote(&m.note)
                    .is_some_and(|n| n.text.starts_with("Or comprehended"))
            })
            .map(|m| m.rect.center())
            .expect("the marker is drawn in the floating window")
    });
    cx.update_window(fh, |_, window, cx| {
        window.activate_window();
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 3);
    let pinned = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            shell
                .read(cx)
                .footnotes()
                .shown()
                .map(|(t, f)| (t, f.state.phase.pinned()))
        })
    };
    assert_eq!(
        pinned(cx),
        Some((floated, true)),
        "pinned in the floating window"
    );

    // The main window's Tab: its Find bar open, its text with the keyboard.
    run(
        cx,
        &shell,
        "tab.find",
        json!({ "tab": main.0, "text": "Word" }),
    );
    settle(cx, handle, &shell);
    click_pane(cx, handle, &shell, main);
    let find_open = |cx: &mut TestAppContext| {
        cx.update(|cx| shell.read(cx).pane(main).unwrap().read(cx).find().is_some())
    };
    assert!(find_open(cx), "the main Tab's Find bar is open");
    assert_eq!(
        pinned(cx),
        Some((floated, true)),
        "a click in the main window"
    );
    press_in(cx, handle, &shell, "escape");
    assert_eq!(
        pinned(cx),
        Some((floated, true)),
        "Esc in the main window leaves the floating window's popover"
    );
    assert!(!find_open(cx), "Esc in the main window closes its Find bar");

    press_in(cx, fh, &shell, "escape");
    assert!(
        cx.update(|cx| shell.read(cx).footnotes().shown().is_none()),
        "Esc in its window closes it"
    );
    close(cx, handle, shell, lab);
}

/// A flag set when `field` next takes the keyboard (its Focus event, which starts its caret).
fn focus_watched(
    cx: &mut TestAppContext,
    field: &Entity<gpui_kit::base::input::InputState>,
) -> std::rc::Rc<std::cell::Cell<bool>> {
    use gpui_kit::base::input::InputEvent;
    let focused = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = focused.clone();
    cx.update(|cx| {
        cx.subscribe(field, move |_, ev: &InputEvent, _| {
            if matches!(ev, InputEvent::Focus) {
                seen.set(true);
            }
        })
        .detach();
    });
    focused
}

/// The open Tab of kind `kind`.
fn tab_of_kind(cx: &mut TestAppContext, shell: &Entity<Shell>, kind: obs_engine::TabKind) -> TabId {
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tabs().find(|t| t.kind == kind).map(|t| t.id)
    })
    .unwrap_or_else(|| panic!("{kind:?} is open"))
}

/// Float Tab `tab` and draw until its floating window shows it: that window.
fn float_tab(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
) -> AnyWindowHandle {
    run(cx, shell, "tab.float", json!({ "tab": tab.0 }));
    frames(cx, handle, shell, 3);
    settle(cx, handle, shell);
    let fh = first_window(cx, shell);
    // A window's fields take focus events only while it is the active one.
    cx.update_window(fh, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    frames(cx, handle, shell, 2);
    fh
}

/// #389 on #388: Get Resources' search, typed into in the main window, its Tab then floated,
/// is made again with the floating window, its text kept: a click in it there gives it the
/// keyboard and what is typed searches.
#[gpui_kit::test]
fn a_floated_get_resources_tabs_search_takes_the_keyboard_in_its_window(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "float-get-resources");
    run(cx, &shell, "library.get_resources", json!({}));
    settle(cx, handle, &shell);
    let label = obs_ui_gpui::resources::SEARCH_LABEL;
    cx.update_window(handle, |_, window, cx| {
        window.activate_window();
        window.click_label(label, cx);
        window.type_text("nas", cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 2);
    let field = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let view = shell
                .read(cx)
                .get_resources()
                .expect("Get Resources")
                .clone();
            view.read(cx).query_field().clone()
        })
    };
    let in_main = field(cx);
    let tab = tab_of_kind(cx, &shell, obs_engine::TabKind::GetBibles);
    let fh = float_tab(cx, handle, &shell, tab);
    let floated = field(cx);
    assert_ne!(
        floated, in_main,
        "a search field made with the floating window"
    );
    assert_eq!(
        cx.update(|cx| floated.read(cx).value().to_string()),
        "nas",
        "its text is kept"
    );
    let focused = focus_watched(cx, &floated);
    click_label(cx, fh, label);
    frames(cx, handle, &shell, 2);
    assert!(
        focused.get(),
        "the floating search field's caret never started"
    );
    cx.update_window(fh, |_, window, cx| window.type_text("b", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    let typed = cx.update(|cx| {
        let view = shell.read(cx).get_resources().unwrap().clone();
        view.read(cx).query_text(cx)
    });
    assert_eq!(typed, "nasb");
    close(cx, handle, shell, lab);
}

/// #389 on #388: an About Tab floated has its Tags field made again with the floating window,
/// what is typed kept, and it saves the Tags when it loses the keyboard there.
#[gpui_kit::test]
fn a_floated_about_tabs_tags_field_takes_the_keyboard_in_its_window(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "float-about-tags");
    run(cx, &shell, "resource.about", json!({ "id": "test-bible" }));
    settle(cx, handle, &shell);
    let tab = tab_of_kind(cx, &shell, obs_engine::TabKind::About("test-bible".into()));
    let field = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let s = shell.read(cx);
            let view = s.library_ui().about.get(&tab).expect("its About").clone();
            view.read(cx).tags.clone()
        })
    };
    let in_main = field(cx);
    let fh = float_tab(cx, handle, &shell, tab);
    let floated = field(cx);
    assert_ne!(
        floated, in_main,
        "a Tags field made with the floating window"
    );
    let focused = focus_watched(cx, &floated);
    click_label(cx, fh, "Tags");
    frames(cx, handle, &shell, 2);
    assert!(
        focused.get(),
        "the floating Tags field's caret never started"
    );
    cx.update_window(fh, |_, window, cx| {
        window.type_text("older", cx);
        window.press("tab", cx);
    })
    .unwrap();
    settle(cx, handle, &shell);
    let tags = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .library
            .tags_of("test-bible")
            .to_vec()
    });
    assert_eq!(
        tags,
        vec!["older".to_string()],
        "saved on leaving the field"
    );
    close(cx, handle, shell, lab);
}

/// #389 on #388: a Library Tab floated keeps its filter in the new window's Filter box, and
/// its New Collection… opens the Collection window in the main window, whose Name field,
/// made with the main window, takes the keyboard there and what is typed.
#[gpui_kit::test]
fn a_floated_library_keeps_its_filter_and_opens_its_collection_window_in_the_main_window(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(cx, "float-library");
    run(cx, &shell, "library.open", json!({}));
    settle(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        window.activate_window();
        window.click_label("Filter Library", cx);
        window.type_text("heb", cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 2);
    let tab = tab_of_kind(cx, &shell, obs_engine::TabKind::Library);
    let filter =
        |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).tab_filter(tab).to_string());
    assert_eq!(filter(cx), "heb");
    let fh = float_tab(cx, handle, &shell, tab);
    assert_eq!(filter(cx), "heb", "the floated Tab keeps its filter");
    click_label(cx, fh, obs_ui_gpui::library::NEW_COLLECTION);
    frames(cx, handle, &shell, 2);
    settle(cx, handle, &shell);
    let name = cx
        .update(|cx| (shell.read(cx).library_ui().editor.as_ref()).map(|e| e.name.clone()))
        .expect("the Collection window opened");
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    // Out of the Name field (it took the keyboard as the window opened) and back in.
    click_label(cx, handle, "Rules");
    frames(cx, handle, &shell, 2);
    let focused = focus_watched(cx, &name);
    click_label(cx, handle, "Name");
    frames(cx, handle, &shell, 2);
    assert!(
        focused.get(),
        "the Name field's caret never started in the main window"
    );
    cx.update_window(handle, |_, window, cx| window.type_text("Older", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    assert_eq!(cx.update(|cx| name.read(cx).value().to_string()), "Older");
    close(cx, handle, shell, lab);
}

/// The first word of five letters or more drawn in Tab `tab`'s text, in window points (left,
/// top, right, bottom).
fn a_word_in_view(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> [f32; 4] {
    cx.update(|cx| {
        let p = shell.read(cx).pane(tab).unwrap().read(cx);
        let v = p.view();
        let [ox, oy] = v.text_origin;
        let height = f32::from(p.bounds().size.height);
        for (index, _, _) in v.laid_in_view(height) {
            let block = &v.doc.blocks[index];
            let text = &v.doc.units[block.unit].text;
            let range = block.source.range.clone();
            let mut at = range.start;
            for w in text[range.clone()].split(|c: char| !c.is_alphabetic()) {
                let start = at;
                at += w.len() + 1;
                if w.chars().count() < 5 {
                    continue;
                }
                let a = obs_reading::DocPos {
                    unit: block.unit,
                    byte: start,
                };
                let b = obs_reading::DocPos {
                    byte: start + w.len(),
                    ..a
                };
                if let [[x0, y0, x1, y1]] = obs_reading::range_rects(v, &[(a, b)], height)[0][..] {
                    return [ox + x0, oy + y0, ox + x1, oy + y1];
                }
            }
        }
        panic!("no word in view")
    })
}

/// A double click at `at` in window `handle`.
fn double_click_in(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    at: Point<Pixels>,
) {
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(at, cx);
        for n in 1..=2 {
            let modifiers = Modifiers::default();
            window.dispatch_event(
                MouseDownEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers,
                    click_count: n,
                    first_mouse: false,
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
            window.dispatch_event(
                MouseUpEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers,
                    click_count: n,
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
        }
    })
    .unwrap();
    frames(cx, handle, shell, 2);
}

/// The selection toolbar, the Selection keys and a Note marker's preview of a Bible in a
/// floating window work in that window (#382 rebased on #388): a word double-clicked there
/// brings the toolbar up in the floating window, not the main one; Alt+1 typed there
/// highlights it; and the pointer on a Note marker there previews the Note in the floating
/// window.
#[gpui_kit::test]
fn a_floated_bibles_selection_toolbar_keys_and_note_preview_work_in_its_window(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab, _tb, heb, fh) = native_heb(cx, "float-annotate");
    click_tab(cx, fh, &shell, "HEB");
    assert_eq!(
        cx.update(|cx| shell.read(cx).session().workspace.focused()),
        Some(heb)
    );
    let [x0, y0, x1, y1] = a_word_in_view(cx, &shell, heb);
    let word = point(px((x0 + x1) / 2.0), px((y0 + y1) / 2.0));
    double_click_in(cx, fh, &shell, word);
    assert!(cx.update(|cx| shell.read(cx).has_selection(heb, cx)));
    let swatch = "Highlight: Yellow";
    assert!(
        drew(cx, fh, swatch, None),
        "the toolbar in the floating window"
    );
    assert!(!drew(cx, handle, swatch, None), "not in the main one");

    cx.update_window(fh, |_, window, cx| window.press("alt-1", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    let highlights = cx.update(|cx| {
        let s = shell.read(cx);
        s.session().annotations(None).unwrap().len()
    });
    assert_eq!(
        highlights, 1,
        "Alt+1 typed in the floating window highlights"
    );
    assert!(!drew(cx, fh, swatch, None), "the toolbar makes way for it");

    // A Note on the word: its marker's preview shows in the floating window.
    let params = cx.update(|cx| {
        let p = shell.read(cx).pane(heb).unwrap().read(cx);
        let doc = &p.view().doc;
        let (unit, byte) = doc
            .verse_position(Verse::new(Book::Genesis, 30, 2))
            .unwrap();
        let range = doc.verse_range_at(unit, byte).unwrap();
        let sel = obs_reading::Selection {
            anchor: obs_reading::DocPos {
                unit,
                byte: range.start,
            },
            head: obs_reading::DocPos {
                unit,
                byte: range.end,
            },
            granularity: Default::default(),
        };
        obs_ui_gpui::annotate::selection_params(doc, &sel).unwrap()
    });
    let mut params = params;
    params["body"] = json!("Seen in its window.");
    run(cx, &shell, "annotation.note", params);
    settle(cx, handle, &shell);
    frames(cx, fh, &shell, 2);
    let marker = cx.update(|cx| {
        let p = shell.read(cx).pane(heb).unwrap().read(cx);
        p.mark_layer().notes.first().map(|n| n.bounds.center())
    });
    let marker = marker.expect("the Note's marker is drawn in the floating window");
    cx.update_window(fh, |_, window, cx| {
        window.pointer_move(marker, cx);
        window.frame(cx);
    })
    .unwrap();
    frames(cx, fh, &shell, 2);
    let line = "Seen in its window.";
    assert!(
        drew(cx, fh, line, None),
        "the preview in the floating window"
    );
    assert!(!drew(cx, handle, line, None), "not in the main one");
    close(cx, handle, shell, lab);
}

/// Moving an active Bible back to the main window must not strand its expanding Note.
#[gpui_kit::test]
fn an_expanding_margin_note_resumes_after_docking_its_bible(cx: &mut TestAppContext) {
    let (handle, shell, lab, _tb, heb, fh) = native_heb(cx, "float-margin-measurement");
    resize(cx, handle, 1800.0, 1000.0);
    resize(cx, fh, 1200.0, 900.0);
    run(
        cx,
        &shell,
        "tab.go",
        json!({"tab": heb.0, "text": "Gen 30:1"}),
    );
    settle(cx, handle, &shell);
    let mut params = cx.update(|cx| {
        let doc = &shell.read(cx).pane(heb).unwrap().read(cx).view().doc;
        let (unit, byte) = doc
            .verse_position(Verse::new(Book::Genesis, 30, 2))
            .unwrap();
        let range = doc.verse_range_at(unit, byte).unwrap();
        json!({
            "resource": "heb-test",
            "start_unit": doc.units[unit].id.as_str(),
            "start": range.start,
            "end": range.end,
            "revision": doc.manifest.content_hash,
        })
    });
    let body: String = (1..=2150)
        .map(|row| format!("Docked row {row:04}\n"))
        .collect();
    params["body"] = json!(body);
    run(cx, &shell, "annotation.note", params);
    run(
        cx,
        &shell,
        "view.note_display",
        json!({"tab": heb.0, "value": "margin"}),
    );
    let note_pending = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            shell
                .read(cx)
                .pane(heb)
                .unwrap()
                .read(cx)
                .margin_layout_pending()
        })
    };
    let settle_note = |cx: &mut TestAppContext| {
        for _ in 0..400 {
            paced_frame(cx, handle, &shell);
            if !note_pending(cx) {
                frame(cx, handle, &shell);
                return;
            }
        }
        panic!("Note margin never settled");
    };
    settle_note(cx);
    assert!(drew(cx, fh, "Expand Note", None));
    assert!(!drew(cx, handle, "Expand Note", None));
    click_label(cx, fh, "Expand Note");
    frame(cx, handle, &shell);
    assert!(
        note_pending(cx),
        "dock the Bible while its Note is still expanding"
    );

    run(cx, &shell, "tab.dock", json!({"tab": heb.0}));
    settle(cx, handle, &shell);
    settle_note(cx);
    assert!(floating(cx, &shell).is_empty());
    assert!(main_titles(cx, &shell).contains(&"HEB".into()));
    assert!(
        drew(cx, handle, "Collapse Note", None),
        "Note stays expanded after docking"
    );
    close(cx, handle, shell, lab);
}

/// A right click at `at` in window `handle`.
fn right_click_in(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    at: Point<Pixels>,
) {
    cx.update_window(handle, |_, window, cx| {
        window.pointer_move(at, cx);
        let modifiers = Modifiers::default();
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Right,
                position: at,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Right,
                position: at,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    frames(cx, handle, shell, 2);
}

/// Whether Tab `tab`'s pane has the keyboard in window `handle`.
fn pane_focused(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
) -> bool {
    cx.update_window(handle, |_, window, cx| {
        let pane = shell.read(cx).pane(tab).unwrap().read(cx);
        pane.focus_handle().is_focused(window)
    })
    .unwrap()
}

/// #382 review N1: the keyboard goes back to the pane in the floating window its selection
/// toolbar or right-click menu acted in, not to the main window: a toolbar swatch clicked
/// there, then a right-click menu's Copy there, each leave that window's pane with the
/// keyboard. Then (review N2) with the focused Tab in the main window, Alt+1 typed in the
/// floating window acts on that window's Tab, the one last focused there.
#[gpui_kit::test]
fn a_floated_bibles_toolbar_and_menu_give_the_keyboard_back_to_its_pane_in_its_window(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab, tb, heb, fh) = native_heb(cx, "float-annotate-focus");
    click_tab(cx, fh, &shell, "HEB");
    let [x0, y0, x1, y1] = a_word_in_view(cx, &shell, heb);
    let word = point(px((x0 + x1) / 2.0), px((y0 + y1) / 2.0));
    double_click_in(cx, fh, &shell, word);
    assert!(drew(cx, fh, "Highlight: Yellow", None), "the toolbar");
    let swatch = cx
        .update_window(fh, |_, window, _| {
            window.find_by_label("Highlight: Yellow").bounds().center()
        })
        .unwrap();
    cx.update_window(fh, |_, window, cx| {
        window.pointer_move(swatch, cx);
        window.pointer_down(swatch, cx);
    })
    .unwrap();
    // Away from the pane: the swatch pressed has it.
    assert!(!pane_focused(cx, fh, &shell, heb));
    cx.update_window(fh, |_, window, cx| window.pointer_up(swatch, cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    frames(cx, fh, &shell, 2);
    let highlights = cx.update(|cx| (shell.read(cx).session().annotations(None).unwrap()).len());
    assert_eq!(highlights, 1, "the swatch highlights");
    assert!(
        pane_focused(cx, fh, &shell, heb),
        "the floating pane has the keyboard after the toolbar"
    );

    // The right-click menu's Copy, on a selection there.
    double_click_in(cx, fh, &shell, word);
    right_click_in(cx, fh, &shell, word);
    let selection = cx
        .update_window(fh, |_, window, _| {
            window
                .elements()
                .into_iter()
                .find(|e| e.label().is_some_and(|l| l.starts_with("Selection: ")))
                .map(|e| e.bounds().center())
        })
        .unwrap()
        .expect("the menu's Selection in the floating window");
    cx.update_window(fh, |_, window, cx| {
        window.pointer_move(selection, cx);
        window.frame(cx);
    })
    .unwrap();
    frames(cx, fh, &shell, 2);
    // Away from the pane: the menu's item has it.
    assert!(!pane_focused(cx, fh, &shell, heb));
    click_label(cx, fh, "Copy");
    frames(cx, handle, &shell, 2);
    frames(cx, fh, &shell, 2);
    assert!(
        cx.update(|cx| shell.read(cx).context_menu().is_none()),
        "the menu closed"
    );
    assert!(cx.read_from_clipboard().is_some(), "Copy copied");
    assert!(
        pane_focused(cx, fh, &shell, heb),
        "the floating pane has the keyboard after the menu"
    );

    // N2: the focused Tab is in the main window; the floating window's keyboard is in no
    // Tab. Alt+1 there acts on its own Tab's selection.
    double_click_in(cx, fh, &shell, word);
    assert!(cx.update(|cx| shell.read(cx).has_selection(heb, cx)));
    click_tab(cx, handle, &shell, "TB");
    assert_eq!(
        cx.update(|cx| shell.read(cx).session().workspace.focused()),
        Some(tb)
    );
    cx.update_window(fh, |_, window, cx| window.blur(cx))
        .unwrap();
    frames(cx, fh, &shell, 2);
    assert!(!pane_focused(cx, fh, &shell, heb));
    cx.update_window(fh, |_, window, cx| window.press("alt-1", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    let highlights = cx.update(|cx| (shell.read(cx).session().annotations(None).unwrap()).len());
    assert_eq!(
        highlights, 2,
        "Alt+1 in the floating window highlights its Tab"
    );
    close(cx, handle, shell, lab);
}

/// The value of the Settings Tab's Filter box in window `handle`.
fn settings_box(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Option<String> {
    let label = obs_ui_gpui::workspace::header_box_label(
        obs_engine::HeaderBox::Filter,
        &obs_engine::TabKind::Settings,
        "Settings",
    );
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let e = window
            .find_all_by_role(gpui_kit::Role::TextInput)
            .into_iter()
            .find(|e| e.label() == Some(label.as_str()))
            .unwrap_or_else(|| panic!("{label:?}"));
        e.value().map(str::to_string)
    })
    .unwrap()
}

/// Whether the Settings Tab's search box in window `handle` has the keyboard.
fn settings_box_focused(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Option<bool> {
    let label = obs_ui_gpui::workspace::header_box_label(
        obs_engine::HeaderBox::Filter,
        &obs_engine::TabKind::Settings,
        "Settings",
    );
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let e = window
            .find_all_by_role(gpui_kit::Role::TextInput)
            .into_iter()
            .find(|e| e.label() == Some(label.as_str()))
            .unwrap_or_else(|| panic!("{label:?}"));
        e.focused()
    })
    .unwrap()
}

/// #396 on #388 and #389: a Settings Tab floated has its page made again with the floating
/// window, and its search (the header's Filter box, the one mechanism the Library's uses)
/// keeps what was typed; what is typed there filters, and a search set from outside the box
/// (a Setting asking Clear or Cancel) goes into it.
#[gpui_kit::test]
fn a_floated_settings_tab_keeps_its_search_and_its_page_is_made_with_its_window(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(cx, "float-settings");
    run(cx, &shell, "app.settings", json!({}));
    settle(cx, handle, &shell);
    cx.update_window(handle, |_, window, cx| {
        window.activate_window();
        window.click_label("Search settings", cx);
        window.type_text("scroll", cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 2);
    let tab = tab_of_kind(cx, &shell, obs_engine::TabKind::Settings);
    let filter =
        |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).tab_filter(tab).to_string());
    let page = |cx: &mut TestAppContext| {
        cx.update(|cx| shell.read(cx).settings_page(tab).map(|p| p.entity_id()))
    };
    assert_eq!(filter(cx), "scroll");
    let in_main = page(cx).expect("its page in the main window");
    let fh = float_tab(cx, handle, &shell, tab);
    assert_eq!(filter(cx), "scroll", "the floated Tab keeps its search");
    assert_eq!(settings_box(cx, fh).as_deref(), Some("scroll"));
    let floated = page(cx).expect("its page in the floating window");
    assert_ne!(floated, in_main, "a page made with the floating window");
    // Ctrl+, from a main window Tab focuses the floated Settings Tab: its search box takes the
    // keyboard in its window, as egui's wherever it is drawn (#396 review B2).
    open_tab(cx, &shell, json!({ "id": "test-bible" }));
    settle(cx, handle, &shell);
    let focused =
        |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).session().workspace.focused());
    assert_ne!(focused(cx), Some(tab));
    cx.update_window(handle, |_, window, cx| window.press("secondary-,", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    assert_eq!(focused(cx), Some(tab));
    assert_eq!(
        settings_box_focused(cx, fh),
        Some(true),
        "the floated Settings Tab's search box has the keyboard"
    );
    cx.update_window(fh, |_, window, cx| {
        window.click_label("Search settings", cx);
        window.press("secondary-a", cx);
        window.type_text("font", cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 2);
    assert_eq!(filter(cx), "font", "typed in its window, it filters");
    // Clear History asks first: Settings shows only it, its label in the box.
    run(
        cx,
        &shell,
        "command_box.run",
        json!({ "text": "> clear history" }),
    );
    frames(cx, handle, &shell, 3);
    let asked = filter(cx);
    assert_ne!(asked, "font");
    assert_eq!(settings_box(cx, fh), Some(asked));
    close(cx, handle, shell, lab);
}

/// #396 review B1: a key recorded in a Keyboard shortcuts Tab floated in its own window goes
/// on while the main window draws frames without it (a caret blinking there redraws the main
/// window alone): the next key is recorded, not run as a shortcut.
#[gpui_kit::test]
fn recording_a_key_in_a_floated_keyboard_shortcuts_tab_outlasts_main_window_frames(
    cx: &mut TestAppContext,
) {
    use obs_ui_gpui::keys::shortcut_name;
    use obs_ui_gpui::workspace::key_label;
    let (handle, shell, lab) = open(cx, "float-keys-recording");
    run(cx, &shell, "help.keyboard_shortcuts", json!({}));
    settle(cx, handle, &shell);
    let tab = tab_of_kind(cx, &shell, obs_engine::TabKind::KeyboardShortcuts);
    let fh = float_tab(cx, handle, &shell, tab);
    cx.update_window(fh, |_, window, cx| {
        window.click_label("Filter Keyboard shortcuts", cx);
        window.type_text("larger", cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 2);
    let larger = shortcut_name("Larger text", &key_label("Ctrl+Plus"));
    cx.update_window(fh, |_, window, cx| window.click_label(&larger, cx))
        .unwrap();
    let recording = |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).keys_ui().recording());
    assert_eq!(recording(cx), Some("view.text_larger"));
    // Only the main window draws.
    for _ in 0..2 {
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
    }
    assert_eq!(
        recording(cx),
        Some("view.text_larger"),
        "main window frames do not stop recording in the floating window"
    );
    let size = cx.update(|cx| shell.read(cx).session().text.size);
    cx.update_window(fh, |_, window, cx| window.press("secondary-up", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    assert_eq!(
        cx.update(|cx| shell
            .read(cx)
            .session()
            .shortcut("view.text_larger")
            .map(str::to_string)),
        Some("Ctrl+Up".to_string())
    );
    assert_eq!(cx.update(|cx| shell.read(cx).session().text.size), size);
    close(cx, handle, shell, lab);
}

/// Ports `floating_windows_tests.rs::a_note_on_a_floating_bible_is_written_in_its_window`
/// (#395): Ctrl+Shift+N on a selection in a floating window opens the popup Note editor there,
/// not in the main window; typed there and saved with Ctrl+Enter there.
#[gpui_kit::test]
fn a_note_on_a_floating_bible_is_written_in_its_window(cx: &mut TestAppContext) {
    let (handle, shell, lab, _tb, heb, fh) = native_heb(cx, "float-note");
    click_tab(cx, fh, &shell, "HEB");
    let [x0, y0, x1, y1] = a_word_in_view(cx, &shell, heb);
    let word = point(px((x0 + x1) / 2.0), px((y0 + y1) / 2.0));
    double_click_in(cx, fh, &shell, word);
    assert!(cx.update(|cx| shell.read(cx).has_selection(heb, cx)));
    press_in(cx, fh, &shell, "secondary-shift-n");
    assert!(cx.update(|cx| shell.read(cx).popup_note().is_some()));
    // The editor is in the floating window, not the main one.
    frames(cx, fh, &shell, 2);
    assert!(drew(cx, fh, "Note editor", None), "in the floating window");
    assert!(
        !drew(cx, handle, "Note editor", None),
        "not in the main one"
    );
    // Typed there, and saved with Ctrl+Enter there.
    cx.update_window(fh, |_, window, cx| {
        window.type_text("Written in the floating window", cx)
    })
    .unwrap();
    frames(cx, fh, &shell, 2);
    press_in(cx, fh, &shell, "secondary-enter");
    assert!(cx.update(|cx| shell.read(cx).popup_note().is_none()));
    let notes = cx.update(|cx| shell.read(cx).session().annotations(None).unwrap());
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].body(), "Written in the floating window");
    close(cx, handle, shell, lab);
}

/// Ports `floating_windows_tests.rs::the_move_note_box_for_a_floating_bible_is_shown_in_its_window`
/// (#395): the Move Note box for a Note onto a floating Bible's text is drawn in that window,
/// and Esc there cancels it.
#[gpui_kit::test]
fn the_move_note_box_for_a_floating_bible_is_shown_in_its_window(cx: &mut TestAppContext) {
    let (handle, shell, lab, _tb, heb, fh) = native_heb(cx, "float-move-note");
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.confirm_reanchor(
                "n".into(),
                "Genesis 30:1 (TB)".into(),
                heb,
                json!({}),
                "Genesis 30:5 (HEB)".into(),
            );
            cx.notify();
        })
    });
    frames(cx, fh, &shell, 2);
    frames(cx, handle, &shell, 2);
    let ask = "Move Note";
    assert!(drew(cx, fh, ask, None), "in the floating window");
    assert!(!drew(cx, handle, ask, None), "not in the main window");
    // Esc there cancels it.
    press_in(cx, fh, &shell, "escape");
    assert!(cx.update(|cx| shell.read(cx).reanchor().is_none()));
    frames(cx, fh, &shell, 2);
    assert!(!drew(cx, fh, ask, None));
    close(cx, handle, shell, lab);
}

/// What has the keyboard in window `handle`: the innermost focused node's path and name.
fn focused_node(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Option<(String, String)> {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        (window.elements().into_iter())
            .filter(|e| e.focused() == Some(true))
            .max_by_key(|e| e.path().len())
            .map(|e| {
                (
                    format!("{:?}", e.path()),
                    e.label().unwrap_or_default().to_string(),
                )
            })
    })
    .unwrap()
}

/// Whether Tab `tab`'s pane has the keyboard in window `handle`.
fn pane_has_keyboard(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
) -> bool {
    let focus = cx.update(|cx| {
        shell
            .read(cx)
            .pane(tab)
            .unwrap()
            .read(cx)
            .focus_handle()
            .clone()
    });
    cx.update_window(handle, |_, window, cx| focus.contains_focused(window, cx))
        .unwrap()
}

/// #432: the Move Note box over a floating Bible gives the keyboard back to that Bible's text,
/// in its window, when Escape closes it there.
#[gpui_kit::test]
fn the_move_note_box_in_a_floating_window_gives_the_keyboard_back_to_its_bible(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab, _tb, heb, fh) = native_heb(cx, "float-move-note-keyboard");
    click_pane(cx, fh, &shell, heb);
    assert!(
        pane_has_keyboard(cx, fh, &shell, heb),
        "the click gave HEB's text the keyboard"
    );
    let before = focused_node(cx, fh);
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.confirm_reanchor(
                "n".into(),
                "Genesis 30:1 (TB)".into(),
                heb,
                json!({}),
                "Genesis 30:5 (HEB)".into(),
            );
            cx.notify();
        })
    });
    frames(cx, fh, &shell, 2);
    assert_eq!(
        focused_node(cx, fh).map(|(_, name)| name),
        Some("Move Note".to_string()),
        "the box takes the keyboard"
    );
    press_in(cx, fh, &shell, "escape");
    assert!(cx.update(|cx| shell.read(cx).reanchor().is_none()));
    frames(cx, fh, &shell, 2);
    assert!(pane_has_keyboard(cx, fh, &shell, heb), "back in HEB's pane");
    assert_eq!(focused_node(cx, fh), before, "where it was");
    close(cx, handle, shell, lab);
}

/// #432: a floating window that closes while its Move Note box is open forgets where that box
/// took the keyboard from: docked back, the box is drawn in the main window and settles there.
#[gpui_kit::test]
fn a_floating_window_closed_under_its_move_note_box_forgets_its_keyboard(cx: &mut TestAppContext) {
    let (handle, shell, lab, _tb, heb, fh) = native_heb(cx, "float-move-note-closed");
    let w = window_id(cx, &shell, 0);
    click_pane(cx, fh, &shell, heb);
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.confirm_reanchor(
                "n".into(),
                "Genesis 30:1 (TB)".into(),
                heb,
                json!({}),
                "Genesis 30:5 (HEB)".into(),
            );
            cx.notify();
        })
    });
    frames(cx, fh, &shell, 2);
    let held = |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).dialogs_holding_keyboard());
    assert_eq!(held(cx), [Some(w)], "the box took the keyboard there");
    run(cx, &shell, "tab.dock", json!({ "tab": heb.0 }));
    settle(cx, handle, &shell);
    assert!(floating(cx, &shell).is_empty());
    assert!(
        drew(cx, handle, "Move Note", None),
        "in the main window now"
    );
    assert_eq!(held(cx), [None], "it holds the keyboard in the main window");
    press_in(cx, handle, &shell, "escape");
    assert!(cx.update(|cx| shell.read(cx).reanchor().is_none()));
    frames(cx, handle, &shell, 2);
    assert!(held(cx).is_empty(), "settled");
    close(cx, handle, shell, lab);
}

/// #432: the + of a floating window's Panel opens its menu under that +, in that window and
/// kept inside it, and Cross-references from it opens in that Panel, in that window.
#[gpui_kit::test]
fn a_floating_panels_plus_menu_opens_under_its_plus_and_runs_in_its_panel(cx: &mut TestAppContext) {
    let (handle, shell, lab, tb, heb, fh) = native_heb(cx, "float-plus-menu");
    let w = window_id(cx, &shell, 0);
    let panel_of = |cx: &mut TestAppContext, tab| {
        cx.update(|cx| shell.read(cx).session().workspace.panel_of(tab))
    };
    let heb_panel = panel_of(cx, heb).unwrap();
    // The main window's TB is the focused Tab: the + runs in its own Panel, not the focused one.
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tb)));
    cx.update_window(fh, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    frames(cx, fh, &shell, 2);
    let plus_name = obs_ui_gpui::workspace::PLUS_NAME;
    let plus = cx
        .update_window(fh, |_, window, cx| {
            window.frame(cx);
            (window.elements().into_iter())
                .find(|e| e.visible() && e.label() == Some(plus_name))
                .expect("the floating Panel's +")
                .bounds()
        })
        .unwrap();
    cx.update_window(fh, |_, window, cx| {
        let at = plus.center();
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    })
    .unwrap();
    frames(cx, fh, &shell, 2);
    let item = |cx: &mut TestAppContext, h: AnyWindowHandle, label: &str| {
        cx.update_window(h, |_, window, cx| {
            window.frame(cx);
            (window.elements().into_iter())
                .find(|e| {
                    e.visible()
                        && e.role() == Some(gpui_kit::Role::MenuItem)
                        && e.label() == Some(label)
                })
                .map(|e| e.bounds())
        })
        .unwrap()
    };
    let first = item(cx, fh, "HEB — Hebrew (test)")
        .or_else(|| {
            cx.update_window(fh, |_, window, _| {
                (window.elements().into_iter())
                    .find(|e| e.visible() && e.role() == Some(gpui_kit::Role::MenuItem))
                    .map(|e| e.bounds())
            })
            .unwrap()
        })
        .expect("the menu is open in the floating window");
    assert!(
        first.origin.y >= plus.bottom() && first.origin.y < plus.bottom() + px(40.0),
        "the menu opens under its +: {first:?}, the + at {plus:?}"
    );
    // At the +, kept inside the window (a narrow floating window moves it left of the +).
    let width = cx
        .update_window(fh, |_, window, _| window.viewport_size().width)
        .unwrap();
    assert!(
        first.origin.x <= plus.center().x
            && first.right() >= plus.origin.x
            && first.right() <= width,
        "the menu opens at its +, inside the window ({width:?} wide): {first:?}, the + at \
         {plus:?}"
    );
    assert!(
        item(cx, handle, "Cross-references").is_none(),
        "not in the main window"
    );
    // The menu is taller than the window: its rows keep egui's height and it scrolls (#479).
    for _ in 0..20 {
        if item(cx, fh, "Cross-references").is_some() {
            break;
        }
        cx.update_window(fh, |_, window, cx| {
            let at = first.center();
            window.pointer_move(at, cx);
            window.dispatch_event(
                ScrollEvent {
                    position: at,
                    delta: ScrollDelta::Pixels(point(px(0.0), px(-120.0))),
                    modifiers: Modifiers::default(),
                    touch_phase: TouchPhase::Moved,
                    source: Default::default(),
                }
                .to_platform_input(),
                cx,
            );
        })
        .unwrap();
        frames(cx, fh, &shell, 2);
    }
    let xrefs = item(cx, fh, "Cross-references").expect("Cross-references in the menu");
    cx.update_window(fh, |_, window, cx| {
        let at = xrefs.center();
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    })
    .unwrap();
    settle(cx, handle, &shell);
    frames(cx, fh, &shell, 2);
    let opened = cx.update(|cx| shell.read(cx).session().workspace.focused().unwrap());
    assert_eq!(
        cx.update(|cx| (shell.read(cx).session().workspace.tab(opened)).map(|t| t.kind.clone())),
        Some(obs_engine::TabKind::Tool(obs_engine::Tool::CrossReferences))
    );
    assert_eq!(
        panel_of(cx, opened),
        Some(heb_panel),
        "in the + menu's Panel"
    );
    assert_eq!(
        cx.update(|cx| shell.read(cx).window_showing(opened)),
        Some(w),
        "in the floating window"
    );
    close(cx, handle, shell, lab);
}

/// Text fields made with the window showing their Tab (#388, #395): a Note card's editor, half
/// typed in the main window, is made again in the floating window its Tab moves to with the
/// text kept (still editing), typed into there, and made again in the main window when docked
/// back.
#[gpui_kit::test]
fn a_note_being_written_moves_with_its_tab_to_a_floating_window_and_back(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "float-note-editors");
    frame(cx, handle, &shell);
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    let id = cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.run(
                "annotation.note",
                &json!({ "passage": "Gen 1:1", "body": "In the beginning" }),
            )
            .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string()
        })
    });
    run(cx, &shell, "tool.notes", json!({}));
    frames(cx, handle, &shell, 3);
    let notes = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .find(|t| t.kind == obs_engine::TabKind::Tool(obs_engine::Tool::Notes))
            .map(|t| t.id)
            .unwrap()
    });
    run(cx, &shell, "notes.open", json!({ "id": id }));
    frames(cx, handle, &shell, 3);
    let editing = |cx: &mut TestAppContext| {
        cx.update(|cx| shell.read(cx).card_edit().map(|e| e.text.clone()))
    };
    assert_eq!(editing(cx).as_deref(), Some("In the beginning"));
    cx.update_window(handle, |_, window, cx| window.type_text(", God", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    assert_eq!(editing(cx).as_deref(), Some("In the beginning, God"));
    // Floated: the editor is made again in the floating window, with the text typed.
    run(cx, &shell, "tab.float", json!({ "tab": notes.0 }));
    settle(cx, handle, &shell);
    let w = window_id(cx, &shell, 0);
    let fh = window_handle(cx, &shell, w);
    frames(cx, fh, &shell, 3);
    assert_eq!(
        editing(cx).as_deref(),
        Some("In the beginning, God"),
        "kept"
    );
    assert!(
        drew(cx, fh, "Note", None),
        "the editor in the floating window"
    );
    cx.update_window(fh, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    let field = cx
        .update_window(fh, |_, window, cx| {
            window.frame(cx);
            window.find_by_label("Note").bounds().center()
        })
        .unwrap();
    cx.update_window(fh, |_, window, cx| {
        window.pointer_move(field, cx);
        window.pointer_down(field, cx);
        window.pointer_up(field, cx);
        window.press("secondary-a", cx);
        window.type_text("Created", cx);
    })
    .unwrap();
    frames(cx, fh, &shell, 2);
    assert_eq!(
        editing(cx).as_deref(),
        Some("Created"),
        "typed in its window"
    );
    // Docked back: made again in the main window, the text kept; Esc there saves it.
    run(cx, &shell, "tab.dock", json!({ "tab": notes.0 }));
    settle(cx, handle, &shell);
    frames(cx, handle, &shell, 3);
    assert_eq!(editing(cx).as_deref(), Some("Created"));
    let field = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            window.find_by_label("Note").bounds().center()
        })
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.activate_window();
        window.pointer_move(field, cx);
        window.pointer_down(field, cx);
        window.pointer_up(field, cx);
        window.press("escape", cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 3);
    assert!(editing(cx).is_none());
    let saved = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .annotation(&id)
            .unwrap()
            .body()
            .to_string()
    });
    assert_eq!(saved, "Created");
    close(cx, handle, shell, lab);
}

/// A Notebook's rename half typed in the main window is made again in the floating window the
/// Notes Tab moves to, with the name typed (#388, #395): the field no longer drawn in the main
/// window still has the keyboard there, which is not leaving it, so nothing is renamed until
/// Enter in the floating window.
#[gpui_kit::test]
fn a_notebook_rename_half_typed_moves_with_its_tab_to_a_floating_window(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "float-notebook-rename");
    frame(cx, handle, &shell);
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    run(cx, &shell, "notebook.create", json!({ "name": "Study" }));
    run(cx, &shell, "tool.notes", json!({}));
    frames(cx, handle, &shell, 3);
    let notes = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .find(|t| t.kind == obs_engine::TabKind::Tool(obs_engine::Tool::Notes))
            .map(|t| t.id)
            .unwrap()
    });
    let notebooks = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            (shell.read(cx).session().notebooks().unwrap().into_iter())
                .map(|n| n.name)
                .collect::<Vec<_>>()
        })
    };
    let name_field = obs_ui_gpui::notes::NOTEBOOK_NAME;
    let study = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            window.find_by_label("Study").bounds().center()
        })
        .unwrap();
    double_click_in(cx, handle, &shell, study);
    cx.update_window(handle, |_, window, cx| {
        window.press("secondary-a", cx);
        window.type_text("Genesis study", cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 2);
    run(cx, &shell, "tab.float", json!({ "tab": notes.0 }));
    settle(cx, handle, &shell);
    let w = window_id(cx, &shell, 0);
    let fh = window_handle(cx, &shell, w);
    frames(cx, fh, &shell, 3);
    frames(cx, handle, &shell, 2);
    assert_eq!(notebooks(cx), ["My Notebook", "Study"], "not renamed yet");
    let (value, at) = cx
        .update_window(fh, |_, window, cx| {
            window.frame(cx);
            let e = window.find_by_label(name_field);
            (e.value().map(str::to_string), e.bounds().center())
        })
        .unwrap();
    assert_eq!(value.as_deref(), Some("Genesis study"), "kept");
    // Enter there renames it.
    cx.update_window(fh, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    cx.update_window(fh, |_, window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
        window.press("enter", cx);
    })
    .unwrap();
    frames(cx, fh, &shell, 3);
    assert_eq!(notebooks(cx), ["My Notebook", "Genesis study"]);
    close(cx, handle, shell, lab);
}

/// The popup Note editor, half typed on a Bible in the main window, is made again in the
/// floating window the Bible's Tab moves to, with the text kept, and saved there (#388, #395).
#[gpui_kit::test]
fn a_popup_note_half_written_moves_with_its_bible_to_a_floating_window(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "float-popup-note");
    frame(cx, handle, &shell);
    let tb = open_tab(cx, &shell, json!({ "id": "test-bible" }));
    settle(cx, handle, &shell);
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    let [x0, y0, x1, y1] = a_word_in_view(cx, &shell, tb);
    let word = point(px((x0 + x1) / 2.0), px((y0 + y1) / 2.0));
    double_click_in(cx, handle, &shell, word);
    press_in(cx, handle, &shell, "secondary-shift-n");
    cx.update_window(handle, |_, window, cx| window.type_text("Half", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    let body = |cx: &mut TestAppContext| {
        cx.update(|cx| shell.read(cx).popup_note().map(|e| e.body.clone()))
    };
    assert_eq!(body(cx).as_deref(), Some("Half"));
    run(cx, &shell, "tab.float", json!({ "tab": tb.0 }));
    settle(cx, handle, &shell);
    let w = window_id(cx, &shell, 0);
    let fh = window_handle(cx, &shell, w);
    frames(cx, fh, &shell, 3);
    assert_eq!(body(cx).as_deref(), Some("Half"), "kept");
    assert!(drew(cx, fh, "Note editor", None), "in the floating window");
    assert!(
        !drew(cx, handle, "Note editor", None),
        "not in the main one"
    );
    let field = cx
        .update_window(fh, |_, window, cx| {
            window.frame(cx);
            window.find_by_label("Note").bounds().center()
        })
        .unwrap();
    cx.update_window(fh, |_, window, cx| {
        window.activate_window();
        window.pointer_move(field, cx);
        window.pointer_down(field, cx);
        window.pointer_up(field, cx);
        window.press("secondary-end", cx);
        window.type_text(" written", cx);
    })
    .unwrap();
    frames(cx, fh, &shell, 2);
    press_in(cx, fh, &shell, "secondary-enter");
    assert!(body(cx).is_none());
    let notes = cx.update(|cx| shell.read(cx).session().annotations(None).unwrap());
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0].body().starts_with("Half") && notes[0].body().ends_with("written"),
        "{:?}",
        notes[0].body()
    );
    close(cx, handle, shell, lab);
}

/// The Tab switcher of a Panel in a floating window shows in that window, over that Panel, as
/// egui's (`tab_switcher_ui` draws it in the window it was opened in, pivoted on its Panel's
/// centre), not in the main window (#481); letting go of Ctrl there shows the pick.
#[gpui_kit::test]
fn the_tab_switcher_shows_over_its_panel_in_a_floating_window(cx: &mut TestAppContext) {
    use obs_ui_gpui::keyboard::SWITCHER_TITLE;
    let (handle, shell, lab, _, heb, fh) = native_heb(cx, "float-switcher");
    let w = window_id(cx, &shell, 0);
    let panel = cx.update(|cx| shell.read(cx).session().workspace.panel_of(heb).unwrap());
    let hnum = open_tab(cx, &shell, json!({ "id": "heb-num", "panel": panel.0 }));
    settle(cx, handle, &shell);
    assert_eq!(
        floating(cx, &shell)[0].len(),
        2,
        "{:?}",
        floating(cx, &shell)
    );
    click_tab(cx, fh, &shell, "HNUM");
    let focused =
        |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).session().workspace.focused());
    assert_eq!(focused(cx), Some(hnum));
    let ctrl = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    cx.update_window(fh, |_, window, cx| {
        window.hold(ctrl, cx);
        window.press("ctrl-tab", cx);
    })
    .unwrap();
    frames(cx, handle, &shell, 2);
    assert!(cx.update(|cx| shell.read(cx).tab_switcher().is_some()));
    let in_main = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            (window.elements().into_iter()).any(|e| e.label() == Some(SWITCHER_TITLE))
        })
        .unwrap();
    assert!(!in_main, "the switcher is drawn in the main window");
    let switcher = cx
        .update_window(fh, |_, window, cx| {
            window.frame(cx);
            let s = window.find_by_label(SWITCHER_TITLE);
            assert!(s.visible());
            s.bounds()
        })
        .unwrap();
    let (window, bounds) = cx
        .update(|cx| shell.read(cx).panel_bounds(panel))
        .expect("the floating Panel was laid out");
    assert_eq!(window, Some(w));
    let (s, p) = (switcher.center(), bounds.center());
    assert!(
        (s.x - p.x).abs() < px(1.) && (s.y - p.y).abs() < px(1.),
        "the switcher {switcher:?} is not centred on its Panel {bounds:?}"
    );
    // Ctrl let go of in the floating window: HEB, the pick, shows.
    cx.update_window(fh, |_, window, cx| window.hold(Modifiers::default(), cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    assert!(cx.update(|cx| shell.read(cx).tab_switcher().is_none()));
    assert_eq!(focused(cx), Some(heb));
    close(cx, handle, shell, lab);
}

/// The Library floated into a window of its own, TB in the main window.
fn floating_library(
    cx: &mut TestAppContext,
    name: &str,
) -> (
    AnyWindowHandle,
    Entity<Shell>,
    support::Lab,
    TabId,
    WindowId,
    AnyWindowHandle,
) {
    let (handle, shell, lab) = open(cx, name);
    frame(cx, handle, &shell);
    open_tab(cx, &shell, json!({ "id": "test-bible" }));
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.run("library.open", &json!({ "split": true }))
                .expect("the Library opens");
            cx.notify();
        })
    });
    frames(cx, handle, &shell, 2);
    let library = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tabs()
            .find(|t| t.kind == obs_engine::TabKind::Library)
            .expect("the Library Tab")
            .id
    });
    run(cx, &shell, "tab.float", json!({ "tab": library.0 }));
    settle(cx, handle, &shell);
    let w = window_id(cx, &shell, 0);
    let fh = window_handle(cx, &shell, w);
    frames(cx, handle, &shell, 2);
    (handle, shell, lab, library, w, fh)
}

/// The centre of the Library row of Resource `abbrev` (`title`) in window `handle`.
fn library_row(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    abbrev: &str,
    title: &str,
) -> Point<Pixels> {
    let label = format!("{abbrev} {title}");
    cx.update_window(handle, |_, w, cx| {
        w.frame(cx);
        (w.elements().into_iter())
            .find(|e| e.label() == Some(label.as_str()))
            .map(|e| e.bounds().center())
    })
    .unwrap()
    .unwrap_or_else(|| panic!("{label}'s row"))
}

/// The Panels of floating window `w` as laid out there (their frames), with the Panel each is,
/// left to right (the egui tests' `window_panels`).
fn window_panels(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    w: WindowId,
) -> Vec<(Bounds<Pixels>, obs_engine::PanelId)> {
    let fh = window_handle(cx, shell, w);
    let frames: Vec<(String, Bounds<Pixels>)> = cx
        .update_window(fh, |_, window, cx| {
            window.frame(cx);
            (window.elements().into_iter())
                .map(|e| (format!("{:?}", e.path().last()), e.bounds()))
                .filter(|(last, _)| last.contains("NamedInteger(\"panel\""))
                .collect()
        })
        .unwrap();
    let groups: Vec<(u64, obs_engine::PanelId)> = cx.update(|cx| {
        let map = shell.read(cx).floating_dock_map(w).unwrap();
        (map.groups.iter()).map(|(n, p)| (n.as_u64(), *p)).collect()
    });
    let mut out: Vec<(Bounds<Pixels>, obs_engine::PanelId)> = groups
        .into_iter()
        .filter_map(|(node, panel)| {
            let id = format!("NamedInteger(\"panel\", {node})");
            let frame = frames.iter().find(|(last, _)| last.contains(&id))?.1;
            Some((frame, panel))
        })
        .collect();
    out.sort_by(|a, b| a.0.left().partial_cmp(&b.0.left()).unwrap());
    out
}

#[gpui_kit::test]
fn a_resource_dragged_out_of_a_floating_library_tab_opens_in_that_window(cx: &mut TestAppContext) {
    let (handle, shell, lab, library, w, fh) = floating_library(cx, "float-library-drag");
    let main_before = main_titles(cx, &shell);
    // HNUM's row onto the Library Panel's right edge, in the same window: a new Panel there.
    let (panel, _) = window_panels(cx, &shell, w)[0];
    let row = library_row(cx, fh, "HNUM", "Hebrew-numbered Bible");
    let edge = point(panel.right() - px(20.0), panel.center().y);
    drag_to(cx, fh, row, edge);
    release_at(cx, fh, edge);
    settle(cx, handle, &shell);
    let hnum = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tabs()
            .find(|t| t.title == "HNUM")
            .expect("HNUM opened")
            .id
    });
    let (shown_in, hnum_panel, library_panel) = cx.update(|cx| {
        let s = shell.read(cx);
        let ws = &s.session().workspace;
        (
            s.window_showing(hnum),
            ws.panel_of(hnum),
            ws.panel_of(library),
        )
    });
    assert_eq!(shown_in, Some(w), "{:?}", floating(cx, &shell));
    assert_ne!(hnum_panel, library_panel, "a Panel of its own");
    assert_eq!(
        main_titles(cx, &shell),
        main_before,
        "the main window is as it was"
    );
    assert!(cx.update(|cx| shell.read(cx).workspace_dragged(cx).is_none()));
    // HEB's row onto HNUM's tab bar: a new Tab in that Panel.
    let bar = (window_panels(cx, &shell, w).into_iter())
        .find(|(_, p)| Some(*p) == hnum_panel)
        .map(|(r, _)| point(r.left() + px(40.0), r.top() + px(12.0)))
        .unwrap();
    let row = library_row(cx, fh, "HEB", "Hebrew test Bible");
    drag_to(cx, fh, row, bar);
    release_at(cx, fh, bar);
    settle(cx, handle, &shell);
    let heb_panel = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        let heb = ws.tabs().find(|t| t.title == "HEB").expect("HEB opened").id;
        ws.panel_of(heb)
    });
    assert_eq!(heb_panel, hnum_panel);
    assert_eq!(main_titles(cx, &shell), main_before);
    // Dropped back on the Library's own list, nothing opens.
    let (list, _) = (window_panels(cx, &shell, w).into_iter())
        .find(|(_, p)| Some(*p) == library_panel)
        .unwrap();
    let tabs = |cx: &mut TestAppContext| {
        cx.update(|cx| shell.read(cx).session().workspace.window_tabs(w).len())
    };
    let before = tabs(cx);
    let row = library_row(cx, fh, "TB", "Test Bible");
    let on_list = point(list.left() + px(60.0), list.center().y + px(40.0));
    drag_to(cx, fh, row, on_list);
    release_at(cx, fh, on_list);
    settle(cx, handle, &shell);
    assert_eq!(tabs(cx), before);
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn ctrl_held_in_a_floating_library_opens_in_a_new_panel(cx: &mut TestAppContext) {
    let (handle, shell, lab, _, _, fh) = floating_library(cx, "float-library-split");
    // Ctrl/Cmd held in the floating window only.
    let row = library_row(cx, fh, "HNUM", "Hebrew-numbered Bible");
    // Ctrl, which `command_held` reads on every platform.
    let held = Modifiers {
        control: true,
        ..Default::default()
    };
    cx.update_window(fh, |_, window, cx| {
        window.pointer_move(row, cx);
        for n in 1..=2 {
            window.dispatch_event(
                MouseDownEvent {
                    button: MouseButton::Left,
                    position: row,
                    modifiers: held,
                    click_count: n,
                    first_mouse: false,
                }
                .to_platform_input(),
                cx,
            );
            window.dispatch_event(
                MouseUpEvent {
                    button: MouseButton::Left,
                    position: row,
                    modifiers: held,
                    click_count: n,
                }
                .to_platform_input(),
                cx,
            );
        }
    })
    .unwrap();
    settle(cx, handle, &shell);
    let (tb, hnum) = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        let id = |title: &str| ws.tabs().find(|t| t.title == title).map(|t| t.id);
        let (tb, hnum) = (id("TB").unwrap(), id("HNUM").expect("HNUM opened"));
        (ws.panel_of(tb), ws.panel_of(hnum))
    });
    assert_ne!(hnum, tb, "opened in a new Panel, not with the other Bible");
    close(cx, handle, shell, lab);
}

/// Where the tab titled `title` is in window `handle`.
fn tab_bounds(cx: &mut TestAppContext, handle: AnyWindowHandle, title: &str) -> Bounds<Pixels> {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        window
            .find_all_by_role(gpui_kit::Role::Tab)
            .into_iter()
            .find(|e| e.label() == Some(title))
            .unwrap_or_else(|| panic!("{title}'s tab"))
            .bounds()
    })
    .unwrap()
}

/// The room a floating window's top tab bar leaves the traffic lights, in window `handle`.
fn title_bar_room(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Option<Bounds<Pixels>> {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        (window.elements().into_iter())
            .find(|e| format!("{:?}", e.path().last()).contains("title-bar-room"))
            .map(|e| e.bounds())
    })
    .unwrap()
}

/// Port of title_bar_tests `a_floating_windows_top_tab_bar_is_its_title_bar` (#297): on macOS
/// a floating window's top tab bar is its title bar, its Tab after the traffic lights and the
/// room beside them the window's to move (`Window::start_window_move`) and double-click (the
/// system's zoom or minimize, checked by hand on a Mac). The window keeps its title; in full
/// screen the tab bar starts at the window's margin.
#[gpui_kit::test]
fn a_floating_windows_top_tab_bar_is_its_title_bar(cx: &mut TestAppContext) {
    use obs_ui_gpui::tokens::size::{TITLE_BAR, TRAFFIC_LIGHTS};
    let (handle, shell, lab, _, _, fh) = native_heb(cx, "float-title-bar");
    let title = "HEB — Open Bible Software".to_string();
    // As before without it: the system's title bar, the Tab after the window's margin.
    cx.update(|cx| shell.update(cx, |s, _| s.set_unified_title_bar(false)));
    frames(cx, handle, &shell, 3);
    let plain = obs_ui_gpui::floating::floating_window_options(None, None, title.clone(), false);
    assert!(!plain.app_owns_titlebar_drag);
    let bar = plain.titlebar.unwrap();
    assert!(!bar.appears_transparent);
    assert_eq!(bar.traffic_light_position, None);
    let before = tab_bounds(cx, fh, "HEB");
    assert!(before.left() < px(TRAFFIC_LIGHTS), "{before:?}");
    assert_eq!(title_bar_room(cx, fh), None);
    // macOS: the content fills the window to its top, the system draws only the traffic
    // lights; the title is kept, for the Window menu, Mission Control and VoiceOver.
    cx.update(|cx| shell.update(cx, |s, _| s.set_unified_title_bar(true)));
    frames(cx, handle, &shell, 3);
    let mac = obs_ui_gpui::floating::floating_window_options(None, None, title.clone(), true);
    // The app moves the window from the room beside the traffic lights, not AppKit from the
    // whole row (where a Tab's tab is dragged as a Tab).
    assert!(mac.app_owns_titlebar_drag);
    let bar = mac.titlebar.unwrap();
    assert!(bar.appears_transparent);
    assert_eq!(bar.title.as_deref(), Some(title.as_str()));
    let lights = bar
        .traffic_light_position
        .expect("the traffic lights are put");
    assert!(
        (lights.y.as_f32() + 7.0 - TITLE_BAR / 2.0).abs() < 0.5,
        "centred on the title bar: {lights:?}"
    );
    // Its tab bar is at the top, the Tab after the traffic lights, centred on them.
    let tab = tab_bounds(cx, fh, "HEB");
    assert!(tab.left() >= px(TRAFFIC_LIGHTS), "{tab:?}");
    assert!(
        tab.top() < px(TITLE_BAR),
        "the tab bar is the top row: {tab:?}"
    );
    assert!(
        (tab.center().y.as_f32() - TITLE_BAR / 2.0).abs() < 2.0,
        "{tab:?}"
    );
    // The room beside the traffic lights is the window's title bar.
    let room = title_bar_room(cx, fh).expect("the room beside the traffic lights");
    assert!(
        (room.right().as_f32() - TRAFFIC_LIGHTS).abs() < 0.5 && room.top() < px(TITLE_BAR),
        "{room:?}"
    );
    // In full screen its tab bar starts at the window's margin, and no room is left.
    cx.update_window(fh, |_, window, _| window.toggle_fullscreen())
        .unwrap();
    frames(cx, handle, &shell, 3);
    let tab = tab_bounds(cx, fh, "HEB");
    assert!(tab.left() < px(TRAFFIC_LIGHTS - 20.0), "{tab:?}");
    assert_eq!(title_bar_room(cx, fh), None);
    close(cx, handle, shell, lab);
}

/// Texts drawn in window `handle`'s last frame.
fn texts_in(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<String> {
    support::windows::all_shown(cx, handle)
}

/// As egui draws them (its Shell's `overlays` and `customize_window`, in the main viewport
/// only): a toast, the Layout-name prompt and Customize toolbar show in the main window, never
/// in a floating one, even with the floating window active and its Tab focused.
#[gpui_kit::test]
fn toasts_the_layout_name_prompt_and_customize_toolbar_show_in_the_main_window(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab, _, heb, fh) = native_heb(cx, "float-overlays");
    // The floating window is the active one, its Tab focused.
    cx.update_window(fh, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.session_mut().workspace.user_focused(heb);
            s.show_message("Copied".into(), cx);
        })
    });
    frames(cx, handle, &shell, 2);
    assert!(texts_in(cx, handle).contains(&"Copied".to_string()));
    assert!(!texts_in(cx, fh).contains(&"Copied".to_string()));
    // Save Layout as… with no name asks for one.
    run(cx, &shell, "layout.save", json!({}));
    frames(cx, handle, &shell, 2);
    let prompt = "Save layout as".to_string();
    assert!(
        texts_in(cx, handle).contains(&prompt),
        "{:?}",
        texts_in(cx, handle)
    );
    assert!(!texts_in(cx, fh).contains(&prompt));
    cx.update_window(handle, |_, window, cx| window.press("escape", cx))
        .unwrap();
    frames(cx, handle, &shell, 2);
    // Customize toolbar….
    run(cx, &shell, "view.toolbar_customize", json!({}));
    frames(cx, handle, &shell, 2);
    let customize = "Customize toolbar".to_string();
    assert!(
        texts_in(cx, handle).contains(&customize),
        "{:?}",
        texts_in(cx, handle)
    );
    assert!(!texts_in(cx, fh).contains(&customize));
    close(cx, handle, shell, lab);
}
