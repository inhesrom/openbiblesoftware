//! Keyboard navigation across Panels and Tabs (#215) on GPUI (#386), with key events through
//! the window: the Tab switcher while Ctrl is held (Ctrl+Tab, Ctrl+Shift+Tab), Ctrl+1…9 to the
//! Panels in screen order, Alt+←/→, Ctrl+Page Up/Down, and F6 / Shift+F6 round the menu bar,
//! the Toolbar and the Panels, a Panel's landing with the keyboard on the Tab's tab. Ported from the egui
//! `keyboard_navigation_tests.rs`, each test naming the one it ports. Also Panel motion
//! (#225), from the egui `shell::panel_motion` tests.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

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

/// Press `key`, as GPUI writes it: `secondary-` is the app's Ctrl (Cmd on macOS, where the
/// Control key is Ctrl only for Ctrl+Tab), so the tests run on every host.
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

/// Esc with Ctrl held closes the Tab switcher and leaves things as they were, also while Word
/// Info is pinned or the Find bar is open and the keyboard is in the reading pane: the Tab's own
/// Esc (unpin, close Find, #381) does not take it first.
#[gpui_kit::test]
fn esc_closes_the_tab_switcher_before_the_tab_takes_it(cx: &mut TestAppContext) {
    // Word Info pinned, keyboard in the pane; the Find bar open, keyboard in the pane; the Find
    // bar open, keyboard in its field (its row's own Esc).
    for (case, find, in_field) in [
        ("pinned", false, false),
        ("find, pane", true, false),
        ("find, field", true, true),
    ] {
        let (handle, shell, lab) = open(cx, &format!("keys-switcher-esc-{find}-{in_field}"));
        let (_, tabs) = two_panels(cx, handle, &shell);
        // A reading Tab on show in the Panel of five: the BSB, opened last in KJV's Panel.
        cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.user_focused(tabs[0])));
        let bsb = tab_of(run(cx, &shell, "resource.open", json!({ "id": "bsb" })));
        settle(cx, handle);
        if find {
            // The bar opens with the keyboard in its field.
            run(cx, &shell, "tab.find", json!({ "tab": bsb.0 }));
        } else {
            cx.update(|cx| shell.update(cx, |s, _| s.session_mut().word_info.pinned = true));
        }
        settle(cx, handle);
        let pane = cx.update(|cx| shell.read(cx).pane(bsb).expect("the BSB's pane").clone());
        if !in_field {
            cx.update_window(handle, |_, window, cx| {
                let focus = pane.read(cx).focus_handle().clone();
                window.focus(&focus, cx);
                window.frame(cx);
            })
            .unwrap();
        }
        // What the Tab's own Esc would undo, and where the keyboard is.
        let state = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, cx| {
                let p = pane.read(cx);
                let view = shell.read(cx).dock_map().views[&bsb].read(cx);
                (
                    p.find().is_some(),
                    shell.read(cx).session().word_info.pinned,
                    p.focus_handle().is_focused(window),
                    view.has_keyboard(window, cx),
                )
            })
            .unwrap()
        };
        let set = state(cx);
        assert_eq!(
            set,
            (find, !find, !in_field, true),
            "{case}: (find open, pinned, pane has the keyboard, Tab has it)"
        );
        let before = focused_tab(cx, &shell);
        modifiers(cx, handle, ctrl());
        press(cx, handle, "ctrl-tab");
        assert!(
            cx.update(|cx| shell.read(cx).tab_switcher().is_some()),
            "{case}"
        );
        press(cx, handle, "ctrl-escape");
        modifiers(cx, handle, Modifiers::default());
        settle(cx, handle);
        assert!(
            cx.update(|cx| shell.read(cx).tab_switcher().is_none()),
            "{case}"
        );
        assert_eq!(focused_tab(cx, &shell), before, "{case}");
        let after = state(cx);
        assert_eq!(
            (after.0, after.1),
            (set.0, set.1),
            "{case}: Esc left the rest as it was"
        );
        close(cx, handle, shell, lab);
    }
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
    ctrl_key(cx, handle, "secondary-1");
    let first = active(cx, 0);
    assert_eq!(focused_tab(cx, &shell), Some(first));
    assert!(keyboard_on(cx, handle, &shell, first));
    ctrl_key(cx, handle, "secondary-3");
    let third = active(cx, 2);
    assert_eq!(focused_tab(cx, &shell), Some(third));
    assert!(keyboard_on(cx, handle, &shell, third));
    // Digits need Shift on AZERTY: Ctrl+2 arrives as 2 with Shift held.
    ctrl_key(cx, handle, "secondary-shift-2");
    assert_eq!(focused_tab(cx, &shell), Some(active(cx, 1)));
    // Ctrl+Alt+1 is AltGr+1 on Windows, which types: not Ctrl+1.
    ctrl_key(cx, handle, "secondary-alt-1");
    assert_eq!(focused_tab(cx, &shell), Some(active(cx, 1)));
    // No fourth Panel: nothing happens.
    ctrl_key(cx, handle, "secondary-4");
    assert_eq!(focused_tab(cx, &shell), Some(active(cx, 1)));
    // While a text field has the keyboard, Ctrl+1 still goes to Panel 1.
    cx.update_window(handle, |_, window, cx| {
        window.click_label("Go to a reference in TB", cx);
    })
    .unwrap();
    ctrl_key(cx, handle, "secondary-2");
    cx.update_window(handle, |_, window, cx| {
        window.click_label("Go to a reference in TB", cx);
    })
    .unwrap();
    ctrl_key(cx, handle, "secondary-1");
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
    press(cx, handle, "secondary-pagedown");
    assert_eq!(at(cx, &shell, tb), ge(31, 1));
    press(cx, handle, "secondary-pagedown");
    assert_eq!(at(cx, &shell, tb), ge(32, 1));
    press(cx, handle, "secondary-pageup");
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

/// The label of the control with the keyboard, in the frame last drawn.
fn keyboard_label(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Option<String> {
    cx.update_window(handle, |_, window, _| {
        window
            .elements()
            .into_iter()
            .find(|e| e.focused() == Some(true))
            .and_then(|e| e.label().map(str::to_string))
    })
    .unwrap()
}

/// F6's stops (or Shift+F6's, `key`), read from where the keyboard is after each press: a
/// Panel's as its Tab, the menu bar's and the Toolbar's as their control's label (the egui
/// `f6_round`).
fn f6_round(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    key: &str,
    presses: usize,
) -> Vec<String> {
    (0..presses)
        .map(|_| {
            press(cx, handle, key);
            match focused_tab(cx, shell).filter(|t| keyboard_on(cx, handle, shell, *t)) {
                Some(t) => format!("Tab {}", t.0),
                None => keyboard_label(cx, handle).expect("the keyboard is on a control"),
            }
        })
        .collect()
}

/// Port of keyboard_navigation_tests
/// `f6_and_shift_f6_move_the_keyboard_round_the_menu_bar_the_toolbar_and_the_panels`: round
/// the menu bar's first menu, the Toolbar's first Launcher and the Panels in screen order
/// (#504); a Panel reached by F6 is the focused one.
#[gpui_kit::test]
fn f6_and_shift_f6_move_the_keyboard_round_the_menu_bar_the_toolbar_and_the_panels(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(cx, "keys-f6");
    let (tb, tabs) = two_panels(cx, handle, &shell);
    let history = tabs[3];
    let panel = |t: TabId| format!("Tab {}", t.0);
    // From the second Panel.
    keyboard_to(cx, handle, &shell, history);
    let round = f6_round(cx, handle, &shell, "f6", 4);
    assert_eq!(
        round,
        [
            "File".to_string(),
            "Library".to_string(),
            panel(tb),
            panel(history)
        ]
    );
    assert_eq!(focused_tab(cx, &shell), Some(history));
    // A Panel reached by F6 is the focused one: its Tab's keys act there.
    press(cx, handle, "shift-f6");
    assert_eq!(focused_tab(cx, &shell), Some(tb));
    assert!(keyboard_on(cx, handle, &shell, tb));
    let back = f6_round(cx, handle, &shell, "shift-f6", 3);
    assert_eq!(
        back,
        ["Library".to_string(), "File".to_string(), panel(history)]
    );
    close(cx, handle, shell, lab);
}

/// Port of keyboard_navigation_tests `f6_stops_on_more_launchers_when_every_launcher_overflows`:
/// in a window too narrow for any Launcher, F6's Toolbar stop is the » button.
#[gpui_kit::test]
fn f6_stops_on_more_launchers_when_every_launcher_overflows(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-f6-more");
    let (tb, tabs) = two_panels(cx, handle, &shell);
    gpui_kit::VisualTestContext::from_window(handle, cx)
        .simulate_resize(size(px(560.0), px(600.0)));
    settle(cx, handle);
    let paths = cx
        .update_window(handle, |_, window, _| {
            window
                .elements()
                .into_iter()
                .map(|e| format!("{:?}", e.path()))
                .collect::<Vec<_>>()
        })
        .unwrap();
    assert!(
        paths.iter().any(|p| p.contains("toolbar-more"))
            && !paths.iter().any(|p| p.contains("launcher-library")),
        "every Launcher overflows: {paths:?}"
    );
    // From the last Panel: the menu bar, then the Toolbar's » button, then the first Panel.
    keyboard_to(cx, handle, &shell, tabs[3]);
    let round = f6_round(cx, handle, &shell, "f6", 3);
    assert_eq!(
        round,
        [
            "File".to_string(),
            obs_ui_gpui::toolbar::MORE_LABEL.to_string(),
            format!("Tab {}", tb.0)
        ]
    );
    close(cx, handle, shell, lab);
}

/// Port of toolbar_position_tests `f6_lands_on_the_pop_out_control_when_every_launcher_is_hidden`:
/// with every Launcher hidden, F6 still reaches a side Toolbar: its pop-out control.
#[gpui_kit::test]
fn f6_lands_on_the_pop_out_control_when_every_launcher_is_hidden(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-f6-pop-out");
    run(
        cx,
        &shell,
        "view.toolbar_position",
        json!({ "value": "left" }),
    );
    for which in obs_engine::Launcher::ALL {
        run(
            cx,
            &shell,
            "toolbar.show_launcher",
            json!({ "launcher": which.id(), "shown": false }),
        );
    }
    settle(cx, handle);
    let name = obs_ui_gpui::toolbar::pop_out_name(false);
    for _ in 0..4 {
        press(cx, handle, "f6");
        if keyboard_label(cx, handle).as_deref() == Some(name) {
            break;
        }
    }
    assert_eq!(keyboard_label(cx, handle).as_deref(), Some(name));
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
            s.panel_motion().settling(),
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
        cx.update(|cx| shell.read(cx).panel_motion().settling().is_empty()),
        "settled"
    );
    // Reduce motion: a Panel split off settles at once.
    run(cx, &shell, "view.reduce_motion", json!({ "on": true }));
    settle(cx, handle);
    run(cx, &shell, "tool.word_info", json!({ "split": true }));
    settle(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).panel_motion().settling().is_empty()));
    close(cx, handle, shell, lab);
}

/// Draw the frame GPUI would draw next, without forcing one: only what was notified or asked
/// for with `request_animation_frame` is drawn again. Returns how many next-frame requests
/// there were.
fn scheduled_frame(cx: &mut TestAppContext, handle: AnyWindowHandle) -> usize {
    let asked = cx
        .update_window(handle, |_, window, cx| {
            let asked = window.simulate_next_frame(cx);
            window.draw(cx).clear(cx);
            asked
        })
        .unwrap();
    cx.run_until_parked();
    asked
}

/// Run command `id` and draw the one frame that shows it, nothing in between: what is
/// settling as that frame is drawn.
fn settling_in_the_frame_of(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    id: &str,
    params: serde_json::Value,
) -> HashMap<PanelId, obs_ui_gpui::workspace::Settling> {
    let now = cx
        .update_window(handle, |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.run(id, &params).unwrap_or_else(|| panic!("{id} failed"));
                cx.notify();
            });
            window.draw(cx).clear(cx);
            shell.read(cx).panel_motion().settling()
        })
        .unwrap();
    cx.run_until_parked();
    now
}

fn settling(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
) -> HashMap<PanelId, obs_ui_gpui::workspace::Settling> {
    cx.update(|cx| shell.read(cx).panel_motion().settling())
}

/// TB with motion on, and the KJV split off to its right: the two Panels settled.
fn two_panels_with_motion(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
) -> (TabId, TabId) {
    settle(cx, handle);
    let tb = tab_of(run(
        cx,
        shell,
        "resource.open",
        json!({ "id": "test-bible" }),
    ));
    settle(cx, handle);
    run(cx, shell, "view.reduce_motion", json!({ "on": false }));
    settle(cx, handle);
    let kjv = tab_of(run(
        cx,
        shell,
        "resource.open",
        json!({ "id": "kjv-strongs", "split": true }),
    ));
    settle(cx, handle);
    std::thread::sleep(std::time::Duration::from_secs_f64(
        obs_ui_gpui::tokens::motion::PANEL + 0.05,
    ));
    settle(cx, handle);
    assert!(settling(cx, shell).is_empty());
    (tb, kjv)
}

/// The egui `panel_motion::after_tree`, which settles in the frame the Panels change: a Tool
/// split off starts settling in the very frame that lays the new arrangement out (no frame
/// shows the new Panel uncovered first), and that frame asks for the frames the motion takes,
/// so it plays out and ends without anything else drawing a frame. Only Tools are open (the
/// Library and Word info), so no reading pane asks for frames of its own.
#[gpui_kit::test]
fn a_panel_split_off_settles_from_the_frame_it_shows_in_with_the_frames_it_asks_for(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(cx, "motion-frame");
    settle(cx, handle);
    run(cx, &shell, "view.reduce_motion", json!({ "on": false }));
    run(cx, &shell, "library.open", json!({}));
    settle(cx, handle);
    std::thread::sleep(std::time::Duration::from_secs_f64(
        obs_ui_gpui::tokens::motion::PANEL + 0.05,
    ));
    settle(cx, handle);
    assert!(settling(cx, &shell).is_empty());
    let library = cx.update(|cx| {
        let panels = shell.read(cx).session().workspace.panels_in_order();
        assert_eq!(panels.len(), 1);
        panels[0]
    });
    let now = settling_in_the_frame_of(
        cx,
        handle,
        &shell,
        "tool.word_info",
        json!({ "split": true }),
    );
    let word_info = cx.update(|cx| {
        let panels = shell.read(cx).session().workspace.panels_in_order();
        assert_eq!(panels.len(), 2);
        panels[1]
    });
    assert!(
        now.get(&word_info).is_some_and(|s| s.new),
        "the new Panel is covered, fading in, in the frame it first shows: {now:?}"
    );
    assert!(
        now.get(&library)
            .is_some_and(|s| !s.new && s.from.size.width > s.to.size.width),
        "the Panel it was split from settles from its old bounds in that frame: {now:?}"
    );
    // Only the frames the motion asks for from here.
    let mut asked = 0;
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        let n = scheduled_frame(cx, handle);
        if n == 0 {
            break;
        }
        asked += n;
    }
    assert!(asked > 0, "the motion asked for no frame");
    assert!(settling(cx, &shell).is_empty(), "the motion never ended");
    close(cx, handle, shell, lab);
}

/// The egui `panel_motion` on a close ("a Tab split off, docked or closed"): when a Panel
/// closes, its neighbour settles from its old bounds into the room left, from that frame on;
/// the closed Panel's bounds are forgotten.
#[gpui_kit::test]
fn a_closed_panels_neighbour_settles_into_the_room_it_leaves(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "motion-close");
    let (tb, kjv) = two_panels_with_motion(cx, handle, &shell);
    let (tb_panel, kjv_panel) = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        (ws.panel_of(tb).unwrap(), ws.panel_of(kjv).unwrap())
    });
    let now = settling_in_the_frame_of(cx, handle, &shell, "tab.close", json!({ "tab": kjv.0 }));
    let s = now
        .get(&tb_panel)
        .unwrap_or_else(|| panic!("TB's Panel does not settle: {now:?}"));
    assert!(!s.new);
    assert!(
        s.from.size.width < s.to.size.width,
        "TB's Panel grows: {s:?}"
    );
    assert!(!now.contains_key(&kjv_panel), "the closed Panel is gone");
    close(cx, handle, shell, lab);
}

fn text_size_of(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str) -> f32 {
    cx.update(|cx| shell.read(cx).session().text_size_of(id))
}

/// The egui `annotate::TEXT_FIELD_KEYS` (#292): while the reference box has the keyboard,
/// Alt+← and Alt+→ (GPUI's field binds them on macOS only) do not go Back or Forward, and
/// Ctrl+Alt+0, Ctrl+Alt+Minus and Ctrl+Alt+= (AltGr on Windows, which types } \ ~ on some
/// layouts) do not change the Resource text size. Outside the box they do.
#[gpui_kit::test]
fn a_focused_text_field_keeps_alt_arrows_and_altgr_keys(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-text-field");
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
    press(cx, handle, "secondary-pagedown");
    assert_eq!(at(cx, &shell, tb), ge(31, 1));
    run(cx, &shell, "view.resource_text_larger", json!({}));
    settle(cx, handle);
    let size = text_size_of(cx, &shell, "test-bible");
    cx.update_window(handle, |_, window, cx| {
        window.click_label("Go to a reference in TB", cx);
        window.type_text("Gen", cx);
    })
    .unwrap();
    for key in [
        "alt-left",
        "alt-right",
        "secondary-alt-0",
        "secondary-alt-minus",
        "secondary-alt-=",
    ] {
        press(cx, handle, key);
        assert_eq!(at(cx, &shell, tb), ge(31, 1), "{key} moved the Tab");
        assert_eq!(text_size_of(cx, &shell, "test-bible"), size, "{key}");
    }
    // Outside the box, the same keys are the shortcuts.
    let pane = cx.update(|cx| {
        shell
            .read(cx)
            .pane(tb)
            .unwrap()
            .read(cx)
            .focus_handle()
            .clone()
    });
    cx.update_window(handle, |_, window, cx| window.focus(&pane, cx))
        .unwrap();
    press(cx, handle, "alt-left");
    assert_eq!(at(cx, &shell, tb), ge(30, 12));
    press(cx, handle, "secondary-alt-0");
    assert_ne!(text_size_of(cx, &shell, "test-bible"), size);
    close(cx, handle, shell, lab);
}

/// The egui `TEXT_FIELD_KEYS` and #292: the keys a text field keeps, and keys that type a
/// character: AltGr (Windows reports it as Ctrl+Alt with the character) and, on macOS, Option
/// with a letter.
#[test]
fn text_fields_keep_their_keys_altgr_and_macos_option_letters() {
    use obs_ui_gpui::keyboard::{TEXT_FIELD_KEYS, yields_to_text_field};
    let key = |s: &'static str, typed: Option<&str>| {
        let mut k = gpui_kit::Keystroke::parse(s).unwrap();
        k.key_char = typed.map(str::to_string);
        k
    };
    for (s, bound) in [
        ("alt-left", "Alt+Left"),
        ("alt-right", "Alt+Right"),
        ("ctrl-z", "Ctrl+Z"),
        ("ctrl-shift-z", "Ctrl+Shift+Z"),
        ("escape", "Escape"),
        ("ctrl-alt-0", "Ctrl+Alt+0"),
        ("ctrl-alt-minus", "Ctrl+Alt+Minus"),
        ("ctrl-alt-=", "Ctrl+Alt+Plus"),
    ] {
        assert!(TEXT_FIELD_KEYS.contains(&bound));
        assert!(yields_to_text_field(&key(s, None), bound, false), "{s}");
    }
    // AltGr+Q types @ on a German layout.
    assert!(yields_to_text_field(
        &key("ctrl-alt-q", Some("@")),
        "Ctrl+Alt+Q",
        false
    ));
    // Option+H types ˙ on macOS; elsewhere Alt+H is the shortcut.
    assert!(yields_to_text_field(
        &key("alt-h", Some("˙")),
        "Alt+H",
        true
    ));
    assert!(!yields_to_text_field(&key("alt-h", None), "Alt+H", false));
    assert!(!yields_to_text_field(&key("ctrl-1", None), "Ctrl+1", false));
    assert!(!yields_to_text_field(
        &key("cmd-alt-h", Some("˙")),
        "Ctrl+Alt+H",
        true
    ));
}

/// The egui `pressed_as` (#137): Ctrl+Plus is pressed as Ctrl++, Ctrl+= and Ctrl+Shift+=, and
/// Ctrl+Alt+Plus (the Resource text size) as Ctrl+Alt+=.
#[gpui_kit::test]
fn ctrl_plus_is_pressed_as_ctrl_equals_too(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-plus");
    settle(cx, handle);
    cx.update_window(handle, |_, window, cx| {
        shell.update(cx, |s, cx| {
            s.open_reading("test-bible", Some("Gen 30:12"), window, cx)
                .unwrap();
        })
    })
    .unwrap();
    settle(cx, handle);
    let global = |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).session().text.size);
    for key in ["secondary-+", "secondary-=", "secondary-shift-="] {
        let before = global(cx);
        press(cx, handle, key);
        assert!(global(cx) > before, "{key} did not make the text larger");
    }
    let before = text_size_of(cx, &shell, "test-bible");
    press(cx, handle, "secondary-alt-=");
    assert!(text_size_of(cx, &shell, "test-bible") > before);
    use obs_ui_gpui::keyboard::shortcut_of;
    let plus = gpui_kit::Keystroke::parse("ctrl-+").unwrap();
    assert_eq!(shortcut_of(&plus, false).as_deref(), Some("Ctrl+Plus"));
    close(cx, handle, shell, lab);
}

/// The Tab switcher closes when the window loses the keyboard: Ctrl let go of in another
/// window never reaches it.
#[gpui_kit::test]
fn the_tab_switcher_closes_when_the_window_loses_the_keyboard(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-switcher-inactive");
    let (_, tabs) = two_panels(cx, handle, &shell);
    let history = tabs[3];
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    keyboard_to(cx, handle, &shell, history);
    modifiers(cx, handle, ctrl());
    press(cx, handle, "ctrl-tab");
    assert!(cx.update(|cx| shell.read(cx).tab_switcher().is_some()));
    gpui_kit::VisualTestContext::from_window(handle, cx).deactivate_window();
    settle(cx, handle);
    assert!(
        cx.update(|cx| shell.read(cx).tab_switcher().is_none()),
        "the switcher stays up in an inactive window"
    );
    close(cx, handle, shell, lab);
}

/// The Tab switcher stays inside its window, as egui's Area is kept on screen: a title wider
/// than its Panel near the window's right edge, and a list taller than a short window, do not
/// put it past the window's edges (#485 review N4).
#[gpui_kit::test]
fn the_tab_switcher_stays_inside_its_window(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-switcher-inside");
    let (_, tabs) = two_panels(cx, handle, &shell);
    let history = tabs[3];
    let long = "A Tab title much wider than the right Panel it is in, so the switcher's list is \
                wider than that Panel and would pass the window's right edge if centred on it";
    shell.update(cx, |s, cx| {
        s.session_mut().workspace.tab_mut(tabs[0]).unwrap().title = long.into();
        cx.notify();
    });
    settle(cx, handle);
    let inside = |cx: &mut TestAppContext, what: &str| {
        keyboard_to(cx, handle, &shell, history);
        modifiers(cx, handle, ctrl());
        press(cx, handle, "ctrl-tab");
        let (switcher, viewport) = cx
            .update_window(handle, |_, window, cx| {
                window.frame(cx);
                let switcher = window.find_by_label(SWITCHER_TITLE);
                (switcher.bounds(), window.viewport_size())
            })
            .unwrap();
        assert!(
            switcher.left() >= px(0.)
                && switcher.right() <= viewport.width
                && switcher.top() >= px(0.)
                && switcher.bottom() <= viewport.height,
            "{what}: the switcher {switcher:?} is not inside the window {viewport:?}"
        );
        modifiers(cx, handle, Modifiers::default());
        settle(cx, handle);
    };
    inside(cx, "a wide title");
    gpui_kit::VisualTestContext::from_window(handle, cx).simulate_resize(gpui_kit::size(
        px(obs_ui_gpui::tokens::WINDOW_WIDTH),
        px(180.),
    ));
    settle(cx, handle);
    inside(cx, "a short window");
    close(cx, handle, shell, lab);
}

/// The Tab switcher is drawn over its Panel, centred on it, as egui's (`tab_switcher_ui`
/// pivots it on the Panel's centre), not over the window's middle (#481).
#[gpui_kit::test]
fn the_tab_switcher_shows_over_its_panel(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-switcher-place");
    let (_, tabs) = two_panels(cx, handle, &shell);
    let history = tabs[3];
    keyboard_to(cx, handle, &shell, history);
    modifiers(cx, handle, ctrl());
    press(cx, handle, "ctrl-tab");
    let panel = cx.update(|cx| {
        let s = shell.read(cx);
        let panel = s.session().workspace.panel_of(history).unwrap();
        s.panel_bounds(panel)
    });
    let (window, panel) = panel.expect("the right Panel was laid out");
    assert_eq!(window, None, "in the main window");
    let (switcher, divider, width) = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            let divider = (window.elements().into_iter())
                .find(|e| e.label() == Some(obs_ui_gpui::separators::SEPARATOR))
                .map(|e| e.bounds().center().x);
            let switcher = window.find_by_label(SWITCHER_TITLE);
            assert!(switcher.visible());
            (switcher.bounds(), divider, window.viewport_size().width)
        })
        .unwrap();
    // The right Panel: right of the divider between the two, its middle right of the window's.
    let divider = divider.expect("the divider between the Panels");
    assert!(panel.origin.x >= divider - px(8.), "{panel:?} {divider:?}");
    assert!(panel.center().x > width / 2. + px(100.), "{panel:?}");
    let (s, p) = (switcher.center(), panel.center());
    assert!(
        (s.x - p.x).abs() < px(1.) && (s.y - p.y).abs() < px(1.),
        "the switcher {switcher:?} is not centred on its Panel {panel:?}"
    );
    modifiers(cx, handle, Modifiers::default());
    settle(cx, handle);
    close(cx, handle, shell, lab);
}
