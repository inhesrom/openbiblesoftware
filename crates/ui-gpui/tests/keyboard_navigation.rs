//! Keyboard navigation across Panels and Tabs (#215) on GPUI (#386), with key events through
//! the window: the Tab switcher while Ctrl is held (Ctrl+Tab, Ctrl+Shift+Tab), Ctrl+1…9 to the
//! Panels in screen order, Alt+←/→, Ctrl+Page Up/Down, and F6 / Shift+F6 round the Panels,
//! each landing with the keyboard on the Tab's tab. Ported from the egui
//! `keyboard_navigation_tests.rs`, each test naming the one it ports. Also Panel motion
//! (#225), from the egui `shell::panel_motion` tests.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::collections::HashMap;
use std::time::Instant;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers,
    ModifiersChangedEvent, TestAppContext, point, px, size,
};
use obs_engine::{PanelId, TabId};
use obs_scripture::{Book, Verse};
use obs_ui_gpui::Shell;
use obs_ui_gpui::keyboard::SWITCHER_TITLE;
use obs_ui_gpui::workspace::panel_changes;
use serde_json::json;
use support::Driver;

fn open(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (mut session, lab) = support::session(name);
    let tb = support::numbered_bible("test-bible", "Test Bible", "TB", false);
    support::add_resource(&mut session, &lab, &tb);
    session.appearance.reduce_motion = true;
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
    (handle, shell, lab)
}

fn close(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
) {
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    for _ in 0..4 {
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

fn run(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    id: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            cx.notify();
            s.run(id, &params)
        })
    })
    .unwrap_or_else(|| panic!("{id} failed"))
}

fn tab_of(v: serde_json::Value) -> TabId {
    TabId(v["tab"].as_u64().unwrap())
}

/// Two Panels: TB, then a Panel at its right with the KJV, the Library, Search and History
/// (most recent last). Returns TB and the second Panel's four Tabs.
fn two_panels(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
) -> (TabId, Vec<TabId>) {
    settle(cx, handle);
    let tb = tab_of(run(
        cx,
        shell,
        "resource.open",
        json!({ "id": "test-bible" }),
    ));
    let kjv = tab_of(run(
        cx,
        shell,
        "resource.open",
        json!({ "id": "kjv-strongs", "split": true }),
    ));
    settle(cx, handle);
    let panel = cx.update(|cx| shell.read(cx).session().workspace.panel_of(kjv).unwrap());
    let mut tabs = vec![kjv];
    for id in ["library.open", "tool.search", "tool.history"] {
        tabs.push(tab_of(run(cx, shell, id, json!({ "panel": panel.0 }))));
    }
    settle(cx, handle);
    (tb, tabs)
}

fn focused_tab(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Option<TabId> {
    cx.update(|cx| shell.read(cx).session().workspace.focused())
}

/// Whether the keyboard is on `tab`'s tab in its Panel's tab bar.
fn keyboard_on(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
) -> bool {
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        let s = shell.read(cx);
        s.dock_map().views[&tab]
            .read(cx)
            .tab_button
            .is_focused(window)
    })
    .unwrap()
}

fn modifiers(cx: &mut TestAppContext, handle: AnyWindowHandle, m: Modifiers) {
    cx.update_window(handle, |_, window, cx| {
        window.dispatch_event(
            ModifiersChangedEvent {
                modifiers: m,
                capslock: Default::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn ctrl() -> Modifiers {
    Modifiers {
        control: true,
        ..Modifiers::default()
    }
}

fn press(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &str) {
    cx.update_window(handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    settle(cx, handle);
}

/// A key pressed with Ctrl held, then Ctrl let go (the egui tests' `key` with Ctrl).
fn ctrl_key(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &str) {
    modifiers(cx, handle, ctrl());
    press(cx, handle, key);
    modifiers(cx, handle, Modifiers::default());
    settle(cx, handle);
}

/// Put the keyboard on `tab`'s tab, as a click on it would.
fn keyboard_to(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    tab: TabId,
) {
    cx.update_window(handle, |_, window, cx| {
        let button = shell.read(cx).dock_map().views[&tab]
            .read(cx)
            .tab_button
            .clone();
        window.focus(&button, cx);
        window.frame(cx);
    })
    .unwrap();
}

/// Port of keyboard_navigation_tests
/// `ctrl_tab_shows_the_tab_switcher_while_ctrl_is_held_and_letting_go_shows_the_pick`.
#[gpui_kit::test]
fn ctrl_tab_shows_the_tab_switcher_while_ctrl_is_held_and_letting_go_shows_the_pick(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(cx, "keys-switcher");
    let (_, tabs) = two_panels(cx, handle, &shell);
    let (library, search, history) = (tabs[1], tabs[2], tabs[3]);
    assert_eq!(focused_tab(cx, &shell), Some(history));
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            let ws = &mut s.session_mut().workspace;
            ws.user_focused(library);
            ws.user_focused(search);
            ws.user_focused(history);
        })
    });
    let order = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab_switcher_order(history)
    });
    assert_eq!(&order[..3], &[history, search, library]);
    keyboard_to(cx, handle, &shell, history);
    // Ctrl down, Tab: the switcher lists the Panel's Tabs, last used first, the one before
    // picked; nothing changes yet.
    modifiers(cx, handle, ctrl());
    press(cx, handle, "ctrl-tab");
    let at = cx.update(|cx| shell.read(cx).tab_switcher().map(|s| s.at));
    assert_eq!(at, Some(1));
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        assert!(window.find_by_label(SWITCHER_TITLE).visible());
    })
    .unwrap();
    assert_eq!(focused_tab(cx, &shell), Some(history));
    // Tab again, Ctrl still held: one further down.
    press(cx, handle, "ctrl-tab");
    let at = cx.update(|cx| shell.read(cx).tab_switcher().map(|s| s.at));
    assert_eq!(at, Some(2));
    // Let go: the picked Tab shows, with the keyboard on its tab.
    modifiers(cx, handle, Modifiers::default());
    settle(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).tab_switcher().is_none()));
    assert_eq!(focused_tab(cx, &shell), Some(library));
    assert!(keyboard_on(cx, handle, &shell, library));
    // A quick Ctrl+Tab goes back to the Tab used before.
    ctrl_key(cx, handle, "ctrl-tab");
    assert_eq!(focused_tab(cx, &shell), Some(history));
    ctrl_key(cx, handle, "ctrl-tab");
    assert_eq!(focused_tab(cx, &shell), Some(library));
    // Ctrl+Shift+Tab goes up the list, from the least recently used.
    let order = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .workspace
            .tab_switcher_order(library)
    });
    ctrl_key(cx, handle, "ctrl-shift-tab");
    assert_eq!(focused_tab(cx, &shell), order.last().copied());
    // Esc, Ctrl still held, closes the switcher and leaves things as they were.
    let before = focused_tab(cx, &shell);
    modifiers(cx, handle, ctrl());
    press(cx, handle, "ctrl-tab");
    assert!(cx.update(|cx| shell.read(cx).tab_switcher().is_some()));
    press(cx, handle, "ctrl-escape");
    modifiers(cx, handle, Modifiers::default());
    settle(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).tab_switcher().is_none()));
    assert_eq!(focused_tab(cx, &shell), before);
    close(cx, handle, shell, lab);
}

/// Port of keyboard_navigation_tests
/// `on_macos_the_control_key_runs_ctrl_tab_since_cmd_tab_switches_apps`: on macOS Ctrl is Cmd,
/// but the Control key still runs Ctrl+Tab (the Tab switcher's key), since Cmd+Tab switches
/// apps; with any other key the Control key runs nothing. Elsewhere Ctrl is the Control key.
#[test]
fn on_macos_the_control_key_runs_ctrl_tab_since_cmd_tab_switches_apps() {
    use obs_ui_gpui::keyboard::shortcut_of;
    let key = |s: &'static str| gpui_kit::Keystroke::parse(s).unwrap();
    let mac = |s| shortcut_of(&key(s), true);
    assert_eq!(mac("ctrl-tab").as_deref(), Some("Ctrl+Tab"));
    assert_eq!(mac("ctrl-shift-tab").as_deref(), Some("Ctrl+Shift+Tab"));
    assert_eq!(mac("cmd-]").as_deref(), Some("Ctrl+CloseBracket"));
    assert_eq!(mac("ctrl-]"), None, "the Control key is not Ctrl on macOS");
    let other = |s| shortcut_of(&key(s), false);
    assert_eq!(other("ctrl-tab").as_deref(), Some("Ctrl+Tab"));
    assert_eq!(other("ctrl-]").as_deref(), Some("Ctrl+CloseBracket"));
    assert_eq!(other("cmd-]"), None, "the Super key runs nothing");
    // The Tab switcher's commands are bound to Ctrl+Tab and Ctrl+Shift+Tab.
    let session = obs_engine::Session::new(obs_engine::JobMode::Inline);
    let keys: Vec<_> = obs_ui_gpui::keyboard::SWITCHER_COMMANDS
        .iter()
        .map(|c| session.shortcut(c).map(str::to_string))
        .collect();
    assert_eq!(
        keys,
        [
            Some("Ctrl+Tab".to_string()),
            Some("Ctrl+Shift+Tab".to_string())
        ]
    );
}

/// Port of keyboard_navigation_tests `ctrl_1_to_9_put_the_keyboard_on_the_nth_panel_in_screen_order`.
#[gpui_kit::test]
fn ctrl_1_to_9_put_the_keyboard_on_the_nth_panel_in_screen_order(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-panels");
    let (tb, tabs) = two_panels(cx, handle, &shell);
    // A third Panel, split off to the right.
    run(cx, &shell, "tool.word_info", json!({ "split": true }));
    settle(cx, handle);
    let order = cx.update(|cx| shell.read(cx).session().workspace.panels_in_order());
    assert_eq!(order.len(), 3);
    let active = |cx: &mut TestAppContext, n: usize| {
        cx.update(|cx| {
            shell
                .read(cx)
                .session()
                .workspace
                .active_in(order[n])
                .unwrap()
        })
    };
    assert_eq!(active(cx, 0), tb);
    assert_eq!(active(cx, 1), tabs[3]);
    keyboard_to(cx, handle, &shell, tb);
    ctrl_key(cx, handle, "ctrl-1");
    let first = active(cx, 0);
    assert_eq!(focused_tab(cx, &shell), Some(first));
    assert!(keyboard_on(cx, handle, &shell, first));
    ctrl_key(cx, handle, "ctrl-3");
    let third = active(cx, 2);
    assert_eq!(focused_tab(cx, &shell), Some(third));
    assert!(keyboard_on(cx, handle, &shell, third));
    // Digits need Shift on AZERTY: Ctrl+2 arrives as 2 with Shift held.
    ctrl_key(cx, handle, "ctrl-shift-2");
    assert_eq!(focused_tab(cx, &shell), Some(active(cx, 1)));
    // Ctrl+Alt+1 is AltGr+1 on Windows, which types: not Ctrl+1.
    ctrl_key(cx, handle, "ctrl-alt-1");
    assert_eq!(focused_tab(cx, &shell), Some(active(cx, 1)));
    // No fourth Panel: nothing happens.
    ctrl_key(cx, handle, "ctrl-4");
    assert_eq!(focused_tab(cx, &shell), Some(active(cx, 1)));
    // While a text field has the keyboard, Ctrl+1 still goes to Panel 1.
    cx.update_window(handle, |_, window, cx| {
        window.click_label("Go to a reference in TB", cx);
    })
    .unwrap();
    ctrl_key(cx, handle, "ctrl-2");
    cx.update_window(handle, |_, window, cx| {
        window.click_label("Go to a reference in TB", cx);
    })
    .unwrap();
    ctrl_key(cx, handle, "ctrl-1");
    assert!(keyboard_on(cx, handle, &shell, tb));
    close(cx, handle, shell, lab);
}

fn at(cx: &mut TestAppContext, shell: &Entity<Shell>, tab: TabId) -> Option<Verse> {
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tab(tab).unwrap().history.current()
    })
}

fn ge(c: u16, v: u16) -> Option<Verse> {
    Some(Verse::new(Book::Genesis, c, v))
}

/// Port of keyboard_navigation_tests
/// `ctrl_page_keys_move_a_bible_by_chapter_and_alt_arrows_go_back_and_forward`: with the
/// keyboard in TB's text, Ctrl+Page Down and Up are the next and previous chapter (not a page
/// of scrolling), and Alt+← and Alt+→ are Back and Forward.
#[gpui_kit::test]
fn ctrl_page_keys_move_a_bible_by_chapter_and_alt_arrows_go_back_and_forward(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(cx, "keys-chapters");
    settle(cx, handle);
    let tb = cx
        .update_window(handle, |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.open_reading("test-bible", Some("Gen 30:12"), window, cx)
                    .unwrap();
                s.session().workspace.focused().unwrap()
            })
        })
        .unwrap();
    settle(cx, handle);
    assert_eq!(at(cx, &shell, tb), ge(30, 12));
    press(cx, handle, "ctrl-pagedown");
    assert_eq!(at(cx, &shell, tb), ge(31, 1));
    press(cx, handle, "ctrl-pagedown");
    assert_eq!(at(cx, &shell, tb), ge(32, 1));
    press(cx, handle, "ctrl-pageup");
    assert_eq!(at(cx, &shell, tb), ge(31, 1));
    press(cx, handle, "alt-left");
    assert_eq!(at(cx, &shell, tb), ge(32, 1));
    press(cx, handle, "alt-left");
    assert_eq!(at(cx, &shell, tb), ge(31, 1));
    press(cx, handle, "alt-right");
    assert_eq!(at(cx, &shell, tb), ge(32, 1));
    // The pane is where the Tab is.
    let shown = cx.update(|cx| {
        let pane = shell.read(cx).pane(tb).unwrap().clone();
        pane.update(cx, |p, _| p.view_mut().current_location())
    });
    assert_eq!(shown, ge(32, 1));
    close(cx, handle, shell, lab);
}

/// Port of keyboard_navigation_tests
/// `f6_and_shift_f6_move_the_keyboard_round_the_menu_bar_the_toolbar_and_the_panels`: round
/// the Panels in screen order (the menu bar and the Toolbar, egui's other stops, come with
/// their tickets); a Panel reached by F6 is the focused one.
#[gpui_kit::test]
fn f6_and_shift_f6_move_the_keyboard_round_the_panels(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-f6");
    let (tb, tabs) = two_panels(cx, handle, &shell);
    let history = tabs[3];
    keyboard_to(cx, handle, &shell, history);
    press(cx, handle, "f6");
    assert_eq!(focused_tab(cx, &shell), Some(tb));
    assert!(keyboard_on(cx, handle, &shell, tb));
    press(cx, handle, "f6");
    assert_eq!(focused_tab(cx, &shell), Some(history));
    assert!(keyboard_on(cx, handle, &shell, history));
    press(cx, handle, "shift-f6");
    assert_eq!(focused_tab(cx, &shell), Some(tb));
    assert!(keyboard_on(cx, handle, &shell, tb));
    close(cx, handle, shell, lab);
}

fn r(x: f32, w: f32) -> Bounds<gpui_kit::Pixels> {
    Bounds {
        origin: point(px(x), px(0.0)),
        size: size(px(w), px(500.0)),
    }
}

/// Port of panel_motion `a_panel_split_off_fades_in_and_its_neighbour_settles_from_its_old_size`.
#[test]
fn a_panel_split_off_fades_in_and_its_neighbour_settles_from_its_old_size() {
    let (a, b) = (PanelId(1), PanelId(2));
    let last = HashMap::from([(a, r(0.0, 800.0))]);
    let now = HashMap::from([(a, r(0.0, 400.0)), (b, r(400.0, 400.0))]);
    let mut got = panel_changes(&last, &now, Instant::now());
    got.sort_by_key(|(p, _)| p.0);
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].1.from, r(0.0, 800.0));
    assert_eq!(got[0].1.to, r(0.0, 400.0));
    assert!(!got[0].1.new);
    assert!(got[1].1.new);
}

/// Port of panel_motion `only_a_change_of_panels_settles_not_a_resize`.
#[test]
fn only_a_change_of_panels_settles_not_a_resize() {
    let a = PanelId(1);
    let last = HashMap::from([(a, r(0.0, 800.0))]);
    // The window or a divider resized it: it follows at once.
    assert!(panel_changes(&last, &HashMap::from([(a, r(0.0, 600.0))]), Instant::now()).is_empty());
    // The first frame, a whole Layout: nothing to settle from.
    assert!(panel_changes(&HashMap::new(), &last, Instant::now()).is_empty());
}

/// Port of motion_tests `with_motion_popups_scale_in_and_a_new_panel_settles_in` (its Panel
/// part): with motion, a Panel split off settles in (its neighbour's outline eases from its old
/// bounds, the new Panel fades in) and is done after the Panel duration; with Reduce motion,
/// nothing settles.
#[gpui_kit::test]
fn with_motion_a_new_panel_settles_in_and_reduce_motion_makes_it_instant(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-motion");
    settle(cx, handle);
    let tb = tab_of(run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "test-bible" }),
    ));
    settle(cx, handle);
    // Motion on (the app's setting; the system's is not reduced on the TestPlatform).
    run(cx, &shell, "view.reduce_motion", json!({ "on": false }));
    settle(cx, handle);
    let kjv = tab_of(run(
        cx,
        &shell,
        "resource.open",
        json!({ "id": "kjv-strongs", "split": true }),
    ));
    settle(cx, handle);
    let (settling, tb_panel, kjv_panel) = cx.update(|cx| {
        let s = shell.read(cx);
        let ws = &s.session().workspace;
        (
            s.panel_motion().settling.clone(),
            ws.panel_of(tb).unwrap(),
            ws.panel_of(kjv).unwrap(),
        )
    });
    assert!(
        !settling[&tb_panel].new,
        "TB's Panel settles from its old bounds"
    );
    assert!(settling[&tb_panel].from.size.width > settling[&tb_panel].to.size.width);
    assert!(settling[&kjv_panel].new, "the new Panel fades in");
    std::thread::sleep(std::time::Duration::from_secs_f64(
        obs_ui_gpui::tokens::motion::PANEL + 0.05,
    ));
    settle(cx, handle);
    assert!(
        cx.update(|cx| shell.read(cx).panel_motion().settling.is_empty()),
        "settled"
    );
    // Reduce motion: a Panel split off settles at once.
    run(cx, &shell, "view.reduce_motion", json!({ "on": true }));
    settle(cx, handle);
    run(cx, &shell, "tool.word_info", json!({ "split": true }));
    settle(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).panel_motion().settling.is_empty()));
    close(cx, handle, shell, lab);
}
