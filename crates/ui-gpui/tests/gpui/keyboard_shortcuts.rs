//! Help → Keyboard shortcuts (#177) on GPUI (#396), on GPUI's TestPlatform: the egui
//! `keyboard_shortcuts_tests.rs`, by the same names. A key recorded for Larger text works at
//! once and after a restart, Reset brings back Ctrl+= (the default Ctrl+Plus, #137), and a key
//! in use offers Swap keys or Cancel before anything is saved.
//!
//! Ctrl is pressed as `secondary-` (Cmd on macOS), and keys are named as this computer writes
//! them (`workspace::key_label`), so the tests run on every host.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use obs_engine::{HeaderBox, TabKind};
use obs_ui_gpui::Shell;
use obs_ui_gpui::keys::{PRESS_A_KEY, shortcut_name};
use obs_ui_gpui::workspace::key_label;
use serde_json::json;
use support::Driver;
use support::windows::*;

/// Help → Keyboard shortcuts, filtered to `filter`.
fn open_keys(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    filter: &str,
) -> obs_engine::TabId {
    run(cx, shell, "help.keyboard_shortcuts", json!({}));
    settle(cx, handle);
    let tab = tab_titled(cx, shell, "Keyboard shortcuts");
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        assert_eq!(ws.focused(), Some(tab));
        let t = ws.tab(tab).unwrap();
        assert_eq!(t.kind, TabKind::KeyboardShortcuts);
        assert_eq!(t.header_box(), HeaderBox::Filter);
    });
    if !filter.is_empty() {
        // Typed into the header's filter box, as the user would.
        click_label(cx, handle, "Filter Keyboard shortcuts");
        type_text(cx, handle, filter);
    }
    tab
}

fn text_size(cx: &mut TestAppContext, shell: &Entity<Shell>) -> f32 {
    cx.update(|cx| shell.read(cx).session().text.size)
}

fn shortcut(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str) -> Option<String> {
    cx.update(|cx| shell.read(cx).session().shortcut(id).map(str::to_string))
}

fn recording(cx: &mut TestAppContext, shell: &Entity<Shell>) -> bool {
    cx.update(|cx| shell.read(cx).keys_ui().is_recording())
}

/// Whether `key` runs Larger text now (the size goes up a step). The keyboard is put in the
/// window first, out of any field.
fn is_larger_text(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
    key: &str,
) -> bool {
    cx.update_window(handle, |_, window, cx| window.blur(cx))
        .unwrap();
    let before = text_size(cx, shell);
    press(cx, handle, key);
    text_size(cx, shell) > before
}

/// The name of Larger text's shortcut button now.
fn larger(key: &str) -> String {
    shortcut_name("Larger text", &key_label(key))
}

/// Open the View menu from the menu bar, as the user would, and read the key written on its
/// item `label` (the text drawn inside the item).
fn view_menu_key(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) -> Option<String> {
    let at = with_window(cx, handle, |w, _| {
        (w.elements().into_iter())
            .find(|e| {
                e.visible()
                    && e.label() == Some("View")
                    && format!("{:?}", e.path()).contains("menu-View")
            })
            .expect("the View menu in the menu bar")
            .bounds()
            .center()
    });
    click_at(cx, handle, at);
    with_window(cx, handle, |w, _| {
        let item = (w.elements().into_iter())
            .find(|e| {
                e.visible()
                    && e.label() == Some(label)
                    && matches!(e.role(), Some(gpui_kit::Role::MenuItem))
            })?
            .bounds();
        gpui_base::test_support::texts(w)
            .into_iter()
            .filter(|t| t.visible() && t.text() != label)
            .find(|t| item.contains(&t.bounds().center()))
            .map(|t| t.text().to_string())
    })
}

/// Acceptance: Larger text rebound to Ctrl+Up works at once and after a restart; Reset
/// restores Ctrl+=.
#[gpui_kit::test]
fn rebinding_larger_text_to_ctrl_up_works_at_once_survives_a_restart_and_reset_restores_it(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(cx, "keys-larger");
    open_keys(cx, handle, &shell, "larger");
    assert!(
        shows(cx, handle, "Larger text"),
        "{:?}",
        all_shown(cx, handle)
    );
    // Only what the filter matches is listed, under its menu.
    assert!(!shows(cx, handle, "Smaller text"));
    assert!(shows(cx, handle, "View"));
    click_label(cx, handle, &larger("Ctrl+Plus"));
    assert!(shows(
        cx,
        handle,
        &shortcut_name("Larger text", PRESS_A_KEY)
    ));
    // Recording: the key runs nothing else.
    let size = text_size(cx, &shell);
    press(cx, handle, "secondary-up");
    assert_eq!(text_size(cx, &shell), size);
    assert_eq!(
        shortcut(cx, &shell, "view.text_larger").as_deref(),
        Some("Ctrl+Up")
    );
    assert!(
        shows(cx, handle, &larger("Ctrl+Up")),
        "{:?}",
        all_shown(cx, handle)
    );

    // At once: Ctrl+Up is Larger text, Ctrl+= no longer is.
    assert!(is_larger_text(cx, handle, &shell, "secondary-up"));
    assert!(!is_larger_text(cx, handle, &shell, "secondary-="));
    assert!(!is_larger_text(cx, handle, &shell, "secondary-shift-="));
    // The View menu shows the new key.
    assert_eq!(
        view_menu_key(cx, handle, "Larger text").as_deref(),
        Some(key_label("Ctrl+Up").as_str())
    );
    press(cx, handle, "escape");
    close_window(cx, handle, shell);

    // After a restart.
    let (handle, shell) = reopen(cx, &lab);
    assert_eq!(
        shortcut(cx, &shell, "view.text_larger").as_deref(),
        Some("Ctrl+Up")
    );
    assert!(is_larger_text(cx, handle, &shell, "secondary-up"));
    assert!(!is_larger_text(cx, handle, &shell, "secondary-="));

    // Reset: Ctrl+= (and Ctrl++) again, Ctrl+Up nothing.
    open_keys(cx, handle, &shell, "larger");
    click_label(cx, handle, "Reset the Larger text shortcut");
    assert_eq!(
        shortcut(cx, &shell, "view.text_larger").as_deref(),
        Some("Ctrl+Plus")
    );
    assert!(shows(cx, handle, &larger("Ctrl+Plus")));
    assert!(is_larger_text(cx, handle, &shell, "secondary-="));
    assert!(is_larger_text(cx, handle, &shell, "secondary-shift-="));
    assert!(!is_larger_text(cx, handle, &shell, "secondary-up"));
    close_window(cx, handle, shell);
    let (handle, shell) = reopen(cx, &lab);
    assert!(is_larger_text(cx, handle, &shell, "secondary-="));
    close(cx, handle, shell, lab);
}

/// Acceptance: a key already in use shows the conflict and offers to swap or cancel; nothing
/// is saved until one is chosen.
#[gpui_kit::test]
fn binding_a_key_in_use_shows_the_conflict_and_offers_swap_or_cancel(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-conflict");
    open_keys(cx, handle, &shell, "larger");
    let conflict = format!(
        "{} is already the key of “Find in Resource”.",
        key_label("Ctrl+F")
    );

    // Cancel: both keep their keys.
    click_label(cx, handle, &larger("Ctrl+Plus"));
    press(cx, handle, "secondary-f");
    assert!(shows(cx, handle, &conflict), "{:?}", all_shown(cx, handle));
    assert!(shows(cx, handle, "Swap keys"));
    assert_eq!(
        shortcut(cx, &shell, "view.text_larger").as_deref(),
        Some("Ctrl+Plus")
    );
    assert_eq!(shortcut(cx, &shell, "tab.find").as_deref(), Some("Ctrl+F"));
    click_label(cx, handle, "Cancel");
    assert!(!shows(cx, handle, &conflict));
    assert_eq!(
        shortcut(cx, &shell, "view.text_larger").as_deref(),
        Some("Ctrl+Plus")
    );
    assert_eq!(shortcut(cx, &shell, "tab.find").as_deref(), Some("Ctrl+F"));

    // Swap keys: Larger text gets Ctrl+F, Find in Resource Ctrl+Plus.
    click_label(cx, handle, &larger("Ctrl+Plus"));
    press(cx, handle, "secondary-f");
    click_label(cx, handle, "Swap keys");
    assert!(!shows(cx, handle, &conflict));
    assert_eq!(
        shortcut(cx, &shell, "view.text_larger").as_deref(),
        Some("Ctrl+F")
    );
    assert_eq!(
        shortcut(cx, &shell, "tab.find").as_deref(),
        Some("Ctrl+Plus")
    );
    assert!(is_larger_text(cx, handle, &shell, "secondary-f"));
    close_window(cx, handle, shell);
    let (handle, shell) = reopen(cx, &lab);
    assert_eq!(
        shortcut(cx, &shell, "view.text_larger").as_deref(),
        Some("Ctrl+F")
    );
    assert_eq!(
        shortcut(cx, &shell, "tab.find").as_deref(),
        Some("Ctrl+Plus")
    );
    close(cx, handle, shell, lab);
}

/// Swap keys is offered only when the other binding may take the old key: Unpin Word Info's
/// Esc stays its own, so Ctrl+F for it says why and leaves both keys as they were.
#[gpui_kit::test]
fn swap_keys_never_hands_esc_to_another_command(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-reserved-swap");
    open_keys(cx, handle, &shell, "unpin");
    let label = cx.update(|cx| {
        (shell.read(cx).session().key_bindings().into_iter())
            .find(|b| b.id == "word_info.unpin")
            .unwrap()
            .label
    });
    click_label(cx, handle, &shortcut_name(label, &key_label("Escape")));
    press(cx, handle, "secondary-f");
    let conflict = format!(
        "{} is already the key of “Find in Resource”.",
        key_label("Ctrl+F")
    );
    assert!(shows(cx, handle, &conflict), "{:?}", all_shown(cx, handle));
    let why = "“Find in Resource” cannot take Esc: Esc is kept for closing and cancelling; \
               pick another key.";
    assert!(shows(cx, handle, why), "{:?}", all_shown(cx, handle));
    // Swap keys is refused (disabled): a click does nothing.
    click_label(cx, handle, "Swap keys");
    assert_eq!(
        shortcut(cx, &shell, "word_info.unpin").as_deref(),
        Some("Escape")
    );
    assert_eq!(shortcut(cx, &shell, "tab.find").as_deref(), Some("Ctrl+F"));
    assert!(shows(cx, handle, &conflict));
    click_label(cx, handle, "Cancel");
    assert!(!shows(cx, handle, &conflict));
    close_window(cx, handle, shell);
    let (handle, shell) = reopen(cx, &lab);
    assert_eq!(shortcut(cx, &shell, "tab.find").as_deref(), Some("Ctrl+F"));
    close(cx, handle, shell, lab);
}

/// Esc cancels recording; Enter and keys without Ctrl or Alt are refused with the reason;
/// Clear leaves the command without a key.
#[gpui_kit::test]
fn esc_cancels_reserved_keys_are_refused_and_clear_removes_the_key(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-reserved");
    let tab = open_keys(cx, handle, &shell, "");
    // Unfiltered, the menus come first, each with its commands.
    for group in ["File", "Edit", "View"] {
        assert!(
            shows(cx, handle, group),
            "{group}: {:?}",
            all_shown(cx, handle)
        );
    }
    cx.update(|cx| shell.update(cx, |s, _| s.set_tab_filter(tab, "larger")));
    settle(cx, handle);
    click_label(cx, handle, &larger("Ctrl+Plus"));
    press(cx, handle, "escape");
    assert!(!shows(
        cx,
        handle,
        &shortcut_name("Larger text", PRESS_A_KEY)
    ));
    assert_eq!(
        shortcut(cx, &shell, "view.text_larger").as_deref(),
        Some("Ctrl+Plus")
    );

    click_label(cx, handle, &larger("Ctrl+Plus"));
    press(cx, handle, "secondary-enter");
    assert!(
        shows(cx, handle, "Enter is kept for text fields and buttons"),
        "{:?}",
        all_shown(cx, handle)
    );
    click_label(cx, handle, &larger("Ctrl+Plus"));
    press(cx, handle, "q");
    let typing =
        obs_engine::key_bindings::not_bindable_as("Q", obs_ui_gpui::keys::key_style()).unwrap();
    assert!(
        shows(cx, handle, &typing),
        "{typing}: {:?}",
        all_shown(cx, handle)
    );
    assert_eq!(
        shortcut(cx, &shell, "view.text_larger").as_deref(),
        Some("Ctrl+Plus")
    );

    click_label(cx, handle, "Clear the Larger text shortcut");
    assert_eq!(shortcut(cx, &shell, "view.text_larger"), None);
    assert!(shows(cx, handle, &shortcut_name("Larger text", "None")));
    assert!(!is_larger_text(cx, handle, &shell, "secondary-="));
    click_label(cx, handle, "Reset all");
    assert!(is_larger_text(cx, handle, &shell, "secondary-="));
    close(cx, handle, shell, lab);
}

/// Switching away from the Tab while recording stops it: keys work again.
#[gpui_kit::test]
fn recording_stops_when_the_tab_is_not_shown(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-hidden");
    let tab = open_keys(cx, handle, &shell, "larger");
    click_label(cx, handle, &larger("Ctrl+Plus"));
    assert!(recording(cx, &shell));
    run(cx, &shell, "tab.close", json!({ "tab": tab.0 }));
    settle(cx, handle);
    assert!(!recording(cx, &shell));
    assert!(is_larger_text(cx, handle, &shell, "secondary-="));
    close(cx, handle, shell, lab);
}

/// The GPUI counterpart of egui's `every_key_name_the_engine_accepts_is_an_egui_key`: every
/// key name the engine accepts is read back from GPUI's key as itself, so a key recorded from
/// GPUI is saved as itself.
#[gpui_kit::test]
fn every_key_name_the_engine_accepts_is_a_gpui_key(_: &mut TestAppContext) {
    for name in obs_engine::key_bindings::key_names() {
        let key = format!("Ctrl+{name}");
        let canonical = obs_engine::key_bindings::canonical_key(&key).unwrap();
        let typed = obs_ui_gpui::workspace::gpui_keys(&name);
        assert!(!typed.is_empty(), "{name}");
        let keystroke = gpui_kit::Keystroke {
            modifiers: gpui_kit::Modifiers {
                control: true,
                ..Default::default()
            },
            key: typed[0].clone(),
            key_char: None,
        };
        assert_eq!(
            obs_ui_gpui::keys::key_text(&keystroke, false).as_deref(),
            Ok(canonical.as_str()),
            "{name} typed as {typed:?}"
        );
    }
    for (given, sc) in [("Ctrl+Up", "Ctrl+Up"), ("Ctrl+Shift+Plus", "Ctrl+Plus")] {
        let canonical = obs_engine::key_bindings::canonical_key(given).unwrap();
        assert_eq!(canonical, sc);
    }
}

/// Every row's buttons are inside the Tab, in a wide Panel (name beside them) and in a
/// narrow one (name above them).
#[gpui_kit::test]
fn every_row_fits_in_wide_and_narrow_panels(cx: &mut TestAppContext) {
    // A Tab alone in the window: 420 points leaves too little room for the name column
    // (egui's test used 900, where its default arrangement puts the Tab in a Panel).
    for width in [1400.0, 420.0] {
        let (session, lab) = support::session(&format!("keys-fit-{width}"));
        let (handle, shell) = open_session(cx, session, width);
        let tab = open_keys(cx, handle, &shell, "");
        settle(cx, handle);
        // The page's pane: where the egui test's `pane.contains_rect` looks.
        let page = cx.update(|cx| {
            let page = shell.read(cx).settings_page(tab).cloned().unwrap();
            page.read(cx).bounds()
        });
        let buttons = with_window(cx, handle, |w, _| {
            w.elements()
                .into_iter()
                .filter(|e| {
                    e.visible()
                        && e.label().is_some_and(|l| {
                            l.starts_with("Clear the ") || l.starts_with("Reset the ")
                        })
                })
                .map(|e| e.bounds())
                .collect::<Vec<gpui_kit::Bounds<gpui_kit::Pixels>>>()
        });
        assert!(buttons.len() >= 10, "{width}: {buttons:?}");
        for b in &buttons {
            assert!(
                b.origin.x >= page.origin.x
                    && b.right() <= page.right()
                    && b.right() <= gpui_kit::px(width),
                "{width}: {b:?} outside the pane {page:?}"
            );
        }
        let key = label_at(
            cx,
            handle,
            &shortcut_name("Library", &key_label("Ctrl+Shift+L")),
        )
        .expect("its shortcut");
        // The row's name: the "Library" nearest above or beside its shortcut (the toolbar's
        // Launcher is another).
        let library = with_window(cx, handle, |w, _| {
            gpui_base::test_support::texts(w)
                .into_iter()
                .filter(|t| t.visible() && t.text() == "Library")
                .map(|t| t.bounds())
                .filter(|b| b.origin.y <= key.bottom())
                .max_by(|a, b| f32::from(a.origin.y).total_cmp(&f32::from(b.origin.y)))
        })
        .expect("Library's row");
        let beside = (library.center().y - key.center().y).abs() < gpui_kit::px(4.0);
        assert_eq!(
            beside,
            width > 1000.0,
            "{width}: name {library:?}, key {key:?}"
        );
        close(cx, handle, shell, lab);
    }
}

/// Recording stops once the user goes on in another OS window: the main window losing the
/// keyboard stops it, and its keys run as usual again. (The egui test's floating windows
/// come to GPUI with #388; a key typed in another window stops recording there too.)
#[gpui_kit::test]
fn recording_stops_when_another_os_window_is_used(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-other-window");
    cx.update_window(handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    open_keys(cx, handle, &shell, "larger");
    click_label(cx, handle, &larger("Ctrl+Plus"));
    assert!(recording(cx, &shell));
    gpui_kit::VisualTestContext::from_window(handle, cx).deactivate_window();
    settle(cx, handle);
    assert!(!recording(cx, &shell));
    assert_eq!(
        shortcut(cx, &shell, "view.text_larger").as_deref(),
        Some("Ctrl+Plus")
    );
    close(cx, handle, shell, lab);
}

/// Port of keyboard_navigation_tests `every_navigation_key_shows_in_help_keyboard_shortcuts`
/// (#215, left for this ticket by #386): Help → Keyboard shortcuts lists the navigation keys,
/// each named with its key as this computer writes it, and no key is bound twice.
#[gpui_kit::test]
fn every_navigation_key_shows_in_help_keyboard_shortcuts(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-navigation");
    open_keys(cx, handle, &shell, "");
    for (label, key) in [
        ("Next Tab in Panel", "Ctrl+Tab"),
        ("Previous Tab in Panel", "Ctrl+Shift+Tab"),
        ("Go to Panel 1", "Ctrl+1"),
        ("Go to Panel 9", "Ctrl+9"),
        ("Back", "Alt+Left"),
        ("Forward", "Alt+Right"),
        ("Previous chapter", "Ctrl+PageUp"),
        ("Next chapter", "Ctrl+PageDown"),
        ("Next area of the window", "F6"),
        ("Previous area of the window", "Shift+F6"),
        ("Highlight with the palette's style 1", "Alt+1"),
    ] {
        let want = shortcut_name(label, &key_label(key));
        let shown = cx
            .update_window(handle, |_, window, _| {
                window
                    .elements()
                    .iter()
                    .any(|e| e.label() == Some(want.as_str()))
            })
            .unwrap();
        assert!(shown, "{want} is not in Help → Keyboard shortcuts");
    }
    assert!(cx.update(|cx| shell.read(cx).session().key_conflicts().is_empty()));
    close(cx, handle, shell, lab);
}

/// #396 review N2: only Settings' search box takes the keyboard when its Tab is focused (egui
/// `shell.rs`, `settings && …`); a Keyboard shortcuts Tab's box takes it on a click.
#[gpui_kit::test]
fn the_keyboard_shortcuts_box_takes_the_keyboard_only_when_clicked(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "keys-box-focus");
    open_keys(cx, handle, &shell, "");
    let focused = |cx: &mut TestAppContext| {
        with_window(cx, handle, |w, _| {
            (w.find_all_by_role(gpui_kit::Role::TextInput).into_iter())
                .find(|e| e.label() == Some("Filter Keyboard shortcuts"))
                .expect("the Tab's box")
                .focused()
        })
    };
    assert_eq!(focused(cx), Some(false));
    click_label(cx, handle, "Filter Keyboard shortcuts");
    assert_eq!(focused(cx), Some(true));
    close(cx, handle, shell, lab);
}
