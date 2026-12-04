//! The headless test driver (#379) on GPUI's TestPlatform: the Shell over a real Session of
//! fixtures, driven by engine commands, pointer and keyboard input, and found by its
//! accessible labels and roles. No display, GPU or screen reader is involved, so these run on
//! Linux, macOS and Windows alike.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Role, TestAppContext, point, px, size,
};
use obs_engine::{TabKind, Theme};
use obs_ui_gpui::Shell;
use obs_ui_gpui::home::HOME_BUTTON;
use serde_json::json;
use support::Driver;

/// The Shell over the fixtures' Session, in a window the size of the app's.
fn open(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (session, lab) = support::session(name);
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

/// Close the window and release the Shell, so its Session closes the User database, before
/// the Lab removes the scratch folder (Windows cannot remove a file that is open).
fn close(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: support::Lab,
) {
    let released = shell.downgrade();
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert!(
        released.upgrade().is_none(),
        "the Shell outlived its window"
    );
    let root = lab.root.clone();
    drop(lab);
    assert!(!root.exists(), "{} is left behind", root.display());
}

/// The menu bar's Home button, as a screen reader is given it (egui's menu bar has no Quit
/// button, #480: Home is the control these tests reach).
fn home_button(window: &mut gpui_kit::Window) -> gpui_base::test_support::ElementSnapshot {
    (window.elements().into_iter())
        .find(|e| e.label() == Some(HOME_BUTTON) && e.role() == Some(Role::Button))
        .unwrap_or_else(|| panic!("the Home button: {:?}", window.elements()))
}

fn home_is_open(cx: &mut TestAppContext, shell: &Entity<Shell>) -> bool {
    shell.read_with(cx, |s, _| {
        (s.session().workspace.tabs()).any(|t| t.kind == TabKind::Home)
    })
}

#[gpui_kit::test]
fn the_home_button_is_found_by_its_accessible_label_and_clicked(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "home-button");
    assert!(!home_is_open(cx, &shell), "Home is not open yet");
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        // The AccessKit node a screen reader is given for it.
        let home = home_button(window);
        assert_eq!(home.disabled(), None);
        assert!(home.visible(), "the Home button is in view");
        // A pointer down and up at its centre, with real hit testing.
        let at = home.bounds().center();
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(home_is_open(cx, &shell), "the click opened Home");
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn the_title_bar_and_the_empty_workspace_are_drawn(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "nodes");
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        // The menu bar's controls (#387), Home among them, each labelled.
        let buttons = window.find_all_by_role(Role::Button);
        assert!(
            buttons.iter().any(|b| b.label() == Some(HOME_BUTTON)),
            "{:?}",
            window.elements()
        );
        assert!(
            window
                .elements()
                .iter()
                .filter(|e| e.role() == Some(Role::Button))
                .all(|e| e.label().is_some_and(|l| !l.is_empty())),
            "an unnamed button: {:?}",
            window.elements()
        );
    })
    .unwrap();
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn engine_commands_run_through_the_shell(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "commands");
    // The fixtures' Library is in the Session the window draws.
    let ids: Vec<String> = shell.read_with(cx, |s, _| {
        s.session()
            .library
            .entries()
            .iter()
            .map(|e| e.manifest.resource_id.clone())
            .collect()
    });
    assert!(ids.iter().any(|id| id == "bsb"), "{ids:?}");
    assert!(ids.iter().any(|id| id == "kjv-strongs"), "{ids:?}");
    // A command, as the egui tests run them; its effect is drawn on the next frame.
    let out = shell.update(cx, |s, cx| {
        let out = s.run("view.theme", &json!({ "value": "dark" }));
        cx.notify();
        out
    });
    assert!(out.is_some(), "view.theme failed");
    assert_eq!(
        shell.read_with(cx, |s, _| s.session().appearance.theme),
        Theme::Dark
    );
    // A command that does not exist fails without a panic.
    assert_eq!(
        shell.update(cx, |s, _| s.run("no.such_command", &json!({}))),
        None
    );
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        assert_eq!(home_button(window).role(), Some(Role::Button));
    })
    .unwrap();
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn the_keyboard_reaches_and_presses_the_home_button(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys");
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        // Tab goes through the menu bar's controls to Home (the window's root holds the
        // keyboard when no control has it, so GPUI Kit's Root binding for Tab applies);
        // Enter presses it.
        for _ in 0..60 {
            if home_button(window).focused() == Some(true) {
                break;
            }
            window.press("tab", cx);
        }
        window.frame(cx);
        assert_eq!(
            home_button(window).focused(),
            Some(true),
            "{:?}",
            window.elements()
        );
        window.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(home_is_open(cx, &shell), "Enter opened Home");
    close(cx, handle, shell, lab);
}

/// The application menu's item names, as the platform was given them (none: no menus set).
fn app_menu_items(cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| cx.get_menus().unwrap_or_default())
        .iter()
        .flat_map(|m| m.items.iter())
        .filter_map(|item| match item {
            gpui_kit::OwnedMenuItem::Action { name, .. } => Some(name.to_string()),
            gpui_kit::OwnedMenuItem::SystemMenu(m) => Some(m.name.to_string()),
            _ => None,
        })
        .collect()
}

#[gpui_kit::test]
fn cmd_q_quits_on_macos_as_the_app_menu_egui_gets_from_winit(cx: &mut TestAppContext) {
    // egui on macOS has winit's default application menu, whose Quit is Cmd+Q (#480 took the
    // menu bar's Quit button out, as egui has none).
    cx.set_platform_info(gpui_kit::PlatformInfo {
        os: gpui_kit::OperatingSystem::Mac,
        target: gpui_kit::PlatformTarget::Native,
    });
    let (handle, shell, lab) = open(cx, "cmd-q");
    assert_eq!(
        app_menu_items(cx),
        [
            "Services",
            "Hide Open Bible Software",
            "Hide Others",
            "Show All",
            "Quit Open Bible Software",
        ]
    );
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        window.press("cmd-q", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(
        shell.read_with(cx, |s, _| s.quit_requested()),
        "Cmd+Q asked the app to quit"
    );
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn ctrl_q_does_not_quit_elsewhere_as_in_egui(cx: &mut TestAppContext) {
    // On Windows and Linux egui has no application menu and no quit key: closing the main
    // window (Alt+F4 is the window manager's) quits.
    cx.set_platform_info(gpui_kit::PlatformInfo {
        os: gpui_kit::OperatingSystem::Linux,
        target: gpui_kit::PlatformTarget::Native,
    });
    let (handle, shell, lab) = open(cx, "ctrl-q");
    assert!(app_menu_items(cx).is_empty(), "no application menu");
    cx.update_window(handle, |_, window, cx| {
        window.frame(cx);
        window.press("ctrl-q", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!shell.read_with(cx, |s, _| s.quit_requested()));
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn the_fixed_clock_holds_in_tests(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "clock");
    assert_eq!(obs_store::clock::now_ms(), support::NOW_MS);
    close(cx, handle, shell, lab);
}

#[gpui_kit::test]
fn the_shell_redraws_when_the_window_appearance_changes(cx: &mut TestAppContext) {
    // Follow system draws in the window's appearance, so the Shell observes it. GPUI's test
    // windows cannot change appearance from outside GPUI, but GPUI reports the appearance to
    // a window's observers once just after it opens: the Shell is notified then.
    let (session, lab) = support::session("appearance");
    let notified = std::rc::Rc::new(std::cell::Cell::new(0));
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let options = obs_ui_gpui::main_window_options(None, cx);
        let (handle, shell) = obs_ui_gpui::open_main_window(session, options, cx).unwrap();
        let count = notified.clone();
        cx.observe(&shell, move |_, _| count.set(count.get() + 1))
            .detach();
        (handle, shell)
    });
    cx.run_until_parked();
    assert!(
        notified.get() > 0,
        "the Shell was not notified of the appearance"
    );
    close(cx, handle, shell, lab);
}
