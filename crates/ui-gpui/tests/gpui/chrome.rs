//! The app's top-level chrome on GPUI (#387): the menu bar, the toolbar, the Command box, Home,
//! toasts and the Update notice, driven headlessly (#379). Each test names the egui test whose
//! behaviour it ports.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_base::test_support::{ElementSnapshot, texts};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Pixels, Point, Role, TestAppContext, Window,
    point, px, size,
};
use obs_engine::{
    COMMANDS_PREFIX, CommandBoxAction, HomeCard, Launcher, MENUS, MenuItem, TabKind,
    ToolbarPosition,
};
use obs_ui_gpui::Shell;
use obs_ui_gpui::command_box::{BOX_LABEL, Row};
use obs_ui_gpui::toolbar::{CUSTOMIZE_TITLE, MORE_LABEL, pop_out_name};
use serde_json::json;
use support::Driver;

fn open_sized(
    cx: &mut TestAppContext,
    name: &str,
    width: f32,
) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (session, lab) = support::session(name);
    let (handle, shell) = open_session(cx, session, width, obs_ui_gpui::tokens::WINDOW_HEIGHT);
    (handle, shell, lab)
}

/// The main window over `session`, `width` by `height`.
fn open_session(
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
    settle(cx, handle);
    (handle, shell)
}

/// The main window over a Session whose Library is only `resources` (the egui search tests'
/// `harness_of`), `width` by `height`.
fn open_library(
    cx: &mut TestAppContext,
    name: &str,
    resources: &[obs_model::Resource],
    (width, height): (f32, f32),
) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (mut session, lab) = support::session(name);
    support::only(&mut session, &lab, resources);
    let (handle, shell) = open_session(cx, session, width, height);
    (handle, shell, lab)
}

const WINDOW: (f32, f32) = (
    obs_ui_gpui::tokens::WINDOW_WIDTH,
    obs_ui_gpui::tokens::WINDOW_HEIGHT,
);

fn open(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    open_sized(cx, name, obs_ui_gpui::tokens::WINDOW_WIDTH)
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

/// Every element labelled `label` in the last frame.
fn labelled(window: &Window, label: &str) -> Vec<ElementSnapshot> {
    window
        .elements()
        .into_iter()
        .filter(|e| e.label() == Some(label))
        .collect()
}

/// The element labelled `label` whose GPUI path names `id` (a menu trigger, a Launcher).
fn labelled_in(window: &Window, label: &str, id: &str) -> ElementSnapshot {
    let found: Vec<ElementSnapshot> = labelled(window, label)
        .into_iter()
        .filter(|e| format!("{:?}", e.path()).contains(id))
        .collect();
    assert!(
        found.len() == 1,
        "{} elements labelled {label:?} in {id}: {:?}",
        found.len(),
        labelled(window, label)
    );
    found.into_iter().next().unwrap()
}

/// Whether the keyboard is in the Command box (its field or the box around it).
fn box_focused(window: &Window) -> bool {
    labelled(window, BOX_LABEL)
        .iter()
        .any(|e| e.focused() == Some(true))
}

/// The paths of the elements that have the keyboard, for failure messages.
fn focused_paths(window: &Window) -> Vec<String> {
    window
        .elements()
        .into_iter()
        .filter(|e| e.focused() == Some(true))
        .map(|e| format!("{:?} {:?}", e.label(), e.path()))
        .collect()
}

fn click_at(cx: &mut TestAppContext, handle: AnyWindowHandle, at: gpui_kit::Point<Pixels>) {
    with_window(cx, handle, |window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    });
    settle(cx, handle);
}

/// Open the menu bar's `title` menu with a click on its trigger.
fn open_menu(cx: &mut TestAppContext, handle: AnyWindowHandle, title: &str) {
    let at = with_window(cx, handle, |w, _| {
        labelled_in(w, title, &format!("menu-{title}"))
            .bounds()
            .center()
    });
    click_at(cx, handle, at);
}

/// F6 until the keyboard is on a Tab (past the menu bar's and the Toolbar's stops, #504).
fn f6_to_a_tab(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    for _ in 0..8 {
        press(cx, handle, "f6");
        let on_tab = cx
            .update_window(handle, |_, window, cx| {
                shell.read(cx).keyboard_tab(window, cx).is_some()
            })
            .unwrap();
        if on_tab {
            return;
        }
    }
    panic!("F6 never reached a Tab");
}

fn press(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &str) {
    with_window(cx, handle, |w, cx| w.press(key, cx));
    settle(cx, handle);
}

fn type_text(cx: &mut TestAppContext, handle: AnyWindowHandle, text: &str) {
    with_window(cx, handle, |w, cx| w.type_text(text, cx));
    settle(cx, handle);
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

fn menu_items(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<String> {
    with_window(cx, handle, |w, _| {
        w.elements()
            .into_iter()
            .filter(|e| matches!(e.role(), Some(Role::MenuItem | Role::MenuItemCheckBox)))
            .filter_map(|e| e.label().map(str::to_string))
            .collect()
    })
}

/// The named controls of the open Launcher pane (#478): its rows, links and fields.
fn pane_items(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<String> {
    with_window(cx, handle, |w, _| {
        w.elements()
            .into_iter()
            .filter(|e| e.visible() && format!("{:?}", e.path()).contains("launcher-pane-frame"))
            .filter_map(|e| e.label().map(str::to_string))
            .collect()
    })
}

/// Port of menu_audit_tests `the_menu_bar_is_file_edit_view_go_tools_window_help`: the menus
/// in that order, left to right, and the Launchers after Help (the toolbar is at the Top by
/// default).
#[gpui_kit::test]
fn the_menu_bar_is_file_edit_view_go_tools_window_help(cx: &mut TestAppContext) {
    let titles: Vec<&str> = MENUS.iter().map(|m| m.title).collect();
    assert_eq!(
        titles,
        ["File", "Edit", "View", "Go", "Tools", "Window", "Help"]
    );
    let (handle, shell, lab) = open(cx, "chrome-menus");
    let (lefts, library) = with_window(cx, handle, |w, _| {
        let lefts: Vec<f32> = titles
            .iter()
            .map(|t| {
                labelled_in(w, t, &format!("menu-{t}"))
                    .bounds()
                    .origin
                    .x
                    .as_f32()
            })
            .collect();
        let library = labelled_in(w, "Library", "launcher-library")
            .bounds()
            .origin
            .x;
        (lefts, library.as_f32())
    });
    assert!(lefts.windows(2).all(|w| w[0] < w[1]), "{lefts:?}");
    assert!(library > lefts[6], "Launchers after Help");
    close(cx, handle, shell, lab);
}

/// Port of menu_audit_tests `every_menu_item_shows_its_label_and_shortcut`: each menu opens
/// from its trigger, shows every command item by its label with its Keyboard shortcut, and
/// Escape closes it.
#[gpui_kit::test]
fn every_menu_item_shows_its_label_and_shortcut(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-items");
    for m in MENUS {
        open_menu(cx, handle, m.title);
        let items = menu_items(cx, handle);
        let shown = shown_texts(cx, handle);
        for item in m.items {
            if let MenuItem::Command(id) = item {
                let (label, key) = cx.update(|cx| {
                    let s = shell.read(cx).session();
                    let spec = s.commands().get(id).copied().unwrap();
                    (
                        spec.label.to_string(),
                        obs_ui_gpui::menus::shortcut_label(s, id),
                    )
                });
                assert!(
                    items.iter().any(|t| t.starts_with(&label)),
                    "{id} ({label}) not in {}: {items:?}",
                    m.title
                );
                if let Some(key) = key {
                    assert!(
                        shown.contains(&key),
                        "{id}'s {key} not shown in {}",
                        m.title
                    );
                }
            }
        }
        press(cx, handle, "escape");
        assert!(
            menu_items(cx, handle).is_empty(),
            "Escape closes {}",
            m.title
        );
    }
    close(cx, handle, shell, lab);
}

/// Port of menu_audit_tests `a_tab_command_in_a_menu_runs_on_the_focused_tab`: Window → Close
/// Tab closes the focused Tab; the Go menu shows the movement keys.
#[gpui_kit::test]
fn a_tab_command_in_a_menu_runs_on_the_focused_tab(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-tab-command");
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    let bsb = cx.update(|cx| shell.read(cx).session().workspace.focused().unwrap());
    open_menu(cx, handle, "Window");
    let at = with_window(cx, handle, |w, _| {
        w.find_by_label("Close Tab").bounds().center()
    });
    click_at(cx, handle, at);
    assert!(cx.update(|cx| shell.read(cx).session().workspace.tab(bsb).is_none()));
    assert!(menu_items(cx, handle).is_empty(), "the menu closed");
    open_menu(cx, handle, "Go");
    // Alt+← on Linux and Windows, ⌥← on macOS: as the menus write it.
    let back = cx.update(|cx| {
        obs_ui_gpui::menus::shortcut_label(shell.read(cx).session(), "tab.back").unwrap()
    });
    assert_eq!(
        back,
        obs_engine::key_bindings::key_label("Alt+Left", obs_ui_gpui::menus::key_style())
    );
    assert!(
        shown_texts(cx, handle).contains(&back),
        "{back} in {:?}",
        shown_texts(cx, handle)
    );
    press(cx, handle, "escape");
    close(cx, handle, shell, lab);
}

/// #432's criterion for the menus: a menu opened from the keyboard takes the keyboard, ↓ moves
/// through its items, Escape closes it and the keyboard goes back to its trigger.
#[gpui_kit::test]
fn a_menu_opens_from_the_keyboard_and_escape_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-menu-keys");
    // Tab to the File menu's trigger, and open it with Enter.
    for _ in 0..20 {
        let on_file = with_window(cx, handle, |w, _| {
            labelled_in(w, "File", "menu-File").focused() == Some(true)
        });
        if on_file {
            break;
        }
        press(cx, handle, "tab");
    }
    let focused = with_window(cx, handle, |w, _| focused_paths(w));
    assert!(
        with_window(cx, handle, |w, _| {
            labelled_in(w, "File", "menu-File").focused() == Some(true)
        }),
        "Tab reaches File; the keyboard is on {focused:?}"
    );
    press(cx, handle, "enter");
    assert!(!menu_items(cx, handle).is_empty(), "Enter opens the menu");
    press(cx, handle, "down");
    let focused_item = with_window(cx, handle, |w, _| {
        w.elements()
            .into_iter()
            .any(|e| e.role() == Some(Role::MenuItem) && e.focused() == Some(true))
    });
    assert!(focused_item, "↓ puts the keyboard on an item");
    press(cx, handle, "escape");
    assert!(menu_items(cx, handle).is_empty(), "Escape closes it");
    assert!(
        with_window(cx, handle, |w, _| {
            labelled_in(w, "File", "menu-File").focused() == Some(true)
        }),
        "the keyboard is back on File"
    );
    close(cx, handle, shell, lab);
}

/// #432's criterion for the menu bar: with a menu open, → opens the next menu and ← the one
/// before, wrapping at the ends, and Escape closes it.
#[gpui_kit::test]
fn left_and_right_move_between_the_menu_bars_menus(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-menu-across");
    let label = |cx: &mut TestAppContext, id: &str| {
        cx.update(|cx| {
            let s = shell.read(cx).session();
            s.commands().get(id).copied().unwrap().label.to_string()
        })
    };
    let (open_library, undo, user_guide) = (
        label(cx, "library.open"),
        label(cx, "edit.undo"),
        label(cx, "help.user_guide"),
    );
    open_menu(cx, handle, "File");
    assert!(menu_items(cx, handle).contains(&open_library));
    press(cx, handle, "right");
    let items = menu_items(cx, handle);
    assert!(items.contains(&undo), "→ opens Edit: {items:?}");
    assert!(!items.contains(&open_library), "and closes File");
    press(cx, handle, "left");
    press(cx, handle, "left");
    let items = menu_items(cx, handle);
    assert!(
        items.contains(&user_guide),
        "← from File wraps to Help: {items:?}"
    );
    press(cx, handle, "escape");
    assert!(menu_items(cx, handle).is_empty(), "Escape closes it");
    close(cx, handle, shell, lab);
}

/// #504, as egui's `SubMenu`: → on a submenu's item opens the submenu (it does not move to the
/// next menu), and ← in the submenu closes it, the keyboard back on its item, its menu still
/// open.
#[gpui_kit::test]
fn right_on_a_submenus_item_opens_it_and_left_closes_it(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-submenu-keys");
    open_menu(cx, handle, "View");
    press(cx, handle, "down");
    let on_submenu = |cx: &mut TestAppContext| {
        with_window(cx, handle, |w, _| {
            w.elements()
                .into_iter()
                .find(|e| e.focused() == Some(true) && format!("{:?}", e.path()).contains("-sub-"))
                .and_then(|e| e.label().map(str::to_string))
        })
    };
    let mut row = None;
    for _ in 0..40 {
        row = on_submenu(cx);
        if row.is_some() {
            break;
        }
        press(cx, handle, "down");
    }
    let row = row.expect("↓ reaches a submenu's item in View");
    let view = menu_items(cx, handle);
    press(cx, handle, "right");
    let opened = menu_items(cx, handle);
    assert!(
        opened.len() > view.len() && view.iter().all(|i| opened.contains(i)),
        "→ on {row} opens its submenu beside View: {opened:?}"
    );
    assert_eq!(on_submenu(cx), None, "the keyboard went into the submenu");
    press(cx, handle, "left");
    assert_eq!(
        menu_items(cx, handle),
        view,
        "← closes the submenu, View stays open"
    );
    assert_eq!(
        on_submenu(cx),
        Some(row),
        "the keyboard is back on its item"
    );
    press(cx, handle, "escape");
    close(cx, handle, shell, lab);
}

/// Port of menu_audit_tests `all_commands_lists_them_in_the_command_box_and_runs_one`: Help →
/// All commands puts the keyboard in the Command box listing the commands; typing filters them
/// and Enter runs the first on the focused Tab.
#[gpui_kit::test]
fn all_commands_lists_them_in_the_command_box_and_runs_one(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-all-commands");
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    let bsb = cx.update(|cx| shell.read(cx).session().workspace.focused().unwrap());
    open_menu(cx, handle, "Help");
    let at = with_window(cx, handle, |w, _| {
        w.find_by_label("All commands").bounds().center()
    });
    click_at(cx, handle, at);
    let (text, count) = cx.update(|cx| {
        let s = shell.read(cx);
        (s.command_box().text(cx), s.command_box().suggestions.len())
    });
    assert_eq!(text, COMMANDS_PREFIX);
    assert!(count > 60, "{count}");
    assert!(with_window(cx, handle, |w, _| box_focused(w)));
    assert!(
        shown_texts(cx, handle)
            .iter()
            .any(|t| t.starts_with("Command · ")),
        "each with its key"
    );
    type_text(cx, handle, "close tab");
    let first = cx.update(|cx| shell.read(cx).command_box().suggestions[0].clone());
    assert_eq!(first.action, CommandBoxAction::Command("tab.close"));
    assert_eq!(first.detail, "Command · Ctrl+W");
    // Each platform's way of writing the key, whichever this test runs on.
    let detail_in = |cx: &mut TestAppContext, style| {
        cx.update(|cx| {
            obs_ui_gpui::command_box::shown_detail_in(shell.read(cx).session(), &first, style)
        })
    };
    use obs_engine::key_bindings::KeyStyle;
    assert_eq!(detail_in(cx, KeyStyle::Mac), "Command · ⌘W");
    assert_eq!(detail_in(cx, KeyStyle::Pc), "Command · Ctrl+W");
    // Drawn with the key as the platform writes it (#262): `⌘W` on macOS.
    let shown = format!(
        "Command · {}",
        obs_engine::key_bindings::key_label("Ctrl+W", obs_ui_gpui::menus::key_style())
    );
    assert!(
        shown_texts(cx, handle).contains(&shown),
        "{shown} in {:?}",
        shown_texts(cx, handle)
    );
    press(cx, handle, "enter");
    assert!(cx.update(|cx| shell.read(cx).session().workspace.tab(bsb).is_none()));
    close(cx, handle, shell, lab);
}

/// Port of command_box_tests
/// `ctrl_l_focuses_the_box_typing_suggests_and_enter_goes_to_the_reference`:
/// `command_box.focus` puts the keyboard in the box, typing a reference suggests Go to, ↓
/// moves the highlight, Escape leaves the box with the keyboard back where it was, and Enter
/// goes to the reference. (The click: `clicking_a_suggestion_runs_it_and_esc_leaves_the_box`.)
#[gpui_kit::test]
fn the_command_box_suggests_as_you_type_and_enter_goes_to_the_reference(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-command-box");
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    assert!(with_window(cx, handle, |w, _| box_focused(w)));
    type_text(cx, handle, "Gen 1:3");
    let (first, rows) = cx.update(|cx| {
        let s = shell.read(cx);
        (
            s.command_box().suggestions[0].clone(),
            s.command_box().rows.len(),
        )
    });
    assert!(
        matches!(first.action, CommandBoxAction::GoTo(_)),
        "{first:?}"
    );
    assert!(rows > 1, "the dropdown shows under its headings");
    assert!(
        shown_texts(cx, handle)
            .iter()
            .any(|t| t.starts_with("Go to"))
    );
    press(cx, handle, "down");
    assert_eq!(cx.update(|cx| shell.read(cx).command_box().selected), 1);
    press(cx, handle, "up");
    press(cx, handle, "enter");
    let at = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        let t = ws.focused().unwrap();
        ws.tab(t).unwrap().history.current()
    });
    assert_eq!(at.map(|v| (v.chapter, v.verse)), Some((1, 3)), "{at:?}");
    assert_eq!(cx.update(|cx| shell.read(cx).command_box().text(cx)), "");
    // Escape leaves the box.
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "gen");
    press(cx, handle, "escape");
    assert!(with_window(cx, handle, |w, _| !box_focused(w)));
    close(cx, handle, shell, lab);
}

/// Port of toolbar_tests `each_launcher_is_a_named_button_with_a_shortcut`, and its panes: each
/// Launcher is a button named for it with its shortcut; its command opens its pane, and Escape
/// closes it.
#[gpui_kit::test]
fn each_launcher_is_a_named_button_and_its_command_opens_its_pane(cx: &mut TestAppContext) {
    // Wide enough for every Launcher beside the menus: in a narrower window some go into the »
    // button (a_small_window_puts_the_launchers_it_has_no_room_for_in_a_more_button).
    let (handle, shell, lab) = open_sized(cx, "chrome-launchers", 1600.0);
    for which in Launcher::ALL {
        let b = with_window(cx, handle, |w, _| {
            labelled_in(w, which.title(), &format!("launcher-{}", which.id()))
        });
        assert_eq!(b.role(), Some(Role::Button));
        run(cx, &shell, which.command(), json!({}));
        settle(cx, handle);
        let items = pane_items(cx, handle);
        assert!(!items.is_empty(), "{which:?}'s pane opens");
        press(cx, handle, "escape");
        assert!(pane_items(cx, handle).is_empty(), "Escape closes it");
        assert_eq!(cx.update(|cx| shell.read(cx).toolbar().open), None);
    }
    // The Tools pane runs a Tool with one click.
    run(cx, &shell, "toolbar.tools", json!({}));
    settle(cx, handle);
    let at = with_window(cx, handle, |w, _| {
        labelled(w, "Search")
            .into_iter()
            .find(|e| format!("{:?}", e.path()).contains("launcher-pane-frame"))
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, handle, at);
    let search = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tabs()
            .any(|t| matches!(t.kind, TabKind::Tool(obs_engine::Tool::Search)))
    });
    assert!(search, "Search opened");
    close(cx, handle, shell, lab);
}

/// A Launcher's key opens its pane and, pressed again, closes it (the egui Shell's
/// `Effect::OpenLauncher`, `toolbar.toggle`), through the window's shortcuts (#386).
#[gpui_kit::test]
fn a_launchers_key_opens_its_pane_and_pressed_again_closes_it(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_sized(cx, "chrome-launcher-toggle", 1600.0);
    let key =
        cx.update(|cx| (shell.read(cx).session().shortcut("toolbar.library")).map(str::to_string));
    assert_eq!(key.as_deref(), Some("Alt+L"));
    press(cx, handle, "alt-l");
    assert_eq!(
        cx.update(|cx| shell.read(cx).toolbar().open),
        Some(Launcher::Library)
    );
    assert!(
        !pane_items(cx, handle).is_empty(),
        "the Library's pane opens"
    );
    press(cx, handle, "alt-l");
    assert_eq!(cx.update(|cx| shell.read(cx).toolbar().open), None);
    assert!(pane_items(cx, handle).is_empty(), "and closes");
    // Its command toggles it too (the Command box's "Library launcher").
    run(cx, &shell, "toolbar.library", json!({}));
    run(cx, &shell, "toolbar.library", json!({}));
    settle(cx, handle);
    assert_eq!(cx.update(|cx| shell.read(cx).toolbar().open), None);
    close(cx, handle, shell, lab);
}

/// Customize toolbar… closes the open Launcher pane first (the egui Shell's
/// `Effect::CustomizeToolbar`).
#[gpui_kit::test]
fn customize_toolbar_closes_the_open_launcher_pane_first(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_sized(cx, "chrome-customize-closes-pane", 1600.0);
    run(cx, &shell, "toolbar.guides", json!({}));
    settle(cx, handle);
    assert_eq!(
        cx.update(|cx| shell.read(cx).toolbar().open),
        Some(Launcher::Guides)
    );
    run(cx, &shell, "view.toolbar_customize", json!({}));
    settle(cx, handle);
    assert_eq!(cx.update(|cx| shell.read(cx).toolbar().open), None);
    assert!(cx.update(|cx| shell.read(cx).toolbar().customizing.is_some()));
    assert!(pane_items(cx, handle).is_empty(), "the Guides pane closed");
    with_window(cx, handle, |w, _| {
        assert_eq!(w.find_by_label(CUSTOMIZE_TITLE).role(), Some(Role::Dialog))
    });
    close(cx, handle, shell, lab);
}

/// When the Customize toolbar window closes, the keyboard goes back where it was (a Tab), but
/// not to a Launcher pane Customize toolbar… closed, which is no longer drawn: then the window
/// takes it (the egui Customize window gives it back where it was, else to the window). The
/// #387 rebase review's P2.
#[gpui_kit::test]
fn customize_toolbar_closed_after_a_pane_gives_the_keyboard_to_something_drawn(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open_sized(cx, "chrome-customize-keyboard", 1600.0);
    // From a Tab the keyboard is on (F6), it goes back there.
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    f6_to_a_tab(cx, handle, &shell);
    let keyboard_tab = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            shell.read(cx).keyboard_tab(window, cx)
        })
        .unwrap()
    };
    let tab = keyboard_tab(cx);
    assert!(tab.is_some(), "F6 puts the keyboard on the Tab");
    run(cx, &shell, "view.toolbar_customize", json!({}));
    settle(cx, handle);
    assert_eq!(keyboard_tab(cx), None, "the window has the keyboard");
    press(cx, handle, "escape");
    assert_eq!(keyboard_tab(cx), tab, "the keyboard goes back to the Tab");
    // From a Launcher's pane Customize closed, it goes to the window.
    run(cx, &shell, "toolbar.guides", json!({}));
    settle(cx, handle);
    assert!(!pane_items(cx, handle).is_empty(), "the Guides pane opens");
    run(cx, &shell, "view.toolbar_customize", json!({}));
    settle(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).toolbar().customizing.is_some()));
    press(cx, handle, "escape");
    assert!(cx.update(|cx| shell.read(cx).toolbar().customizing.is_none()));
    let drawn = cx
        .update_window(handle, |_, window, cx| {
            shell.read(cx).keyboard_is_drawn(window, cx)
        })
        .unwrap();
    assert!(drawn, "the keyboard went to the closed Guides pane");
    // And from the window, Tab reaches the first control.
    press(cx, handle, "tab");
    assert!(
        with_window(cx, handle, |w, _| w
            .elements()
            .iter()
            .any(|e| e.focused() == Some(true))),
        "Tab reaches no control"
    );
    close(cx, handle, shell, lab);
}

/// A command run from the Command box that shows another Tab leaves the keyboard on that Tab's
/// tab, so the keys act on it as egui's act on the focused Tab: from a Bible, Ctrl+L `pg gen
/// 1`, Enter, Ctrl+W closes the Passage Guide, not the Bible. One that keeps the Tab (Go to)
/// gives the keyboard back where it was. The #391 review's B1.
#[gpui_kit::test]
fn a_command_box_command_that_shows_another_tab_takes_the_keyboard_there(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-command-keyboard");
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    f6_to_a_tab(cx, handle, &shell);
    let keyboard_tab = |cx: &mut TestAppContext| {
        cx.update_window(handle, |_, window, cx| {
            shell.read(cx).keyboard_tab(window, cx)
        })
        .unwrap()
    };
    let bible = keyboard_tab(cx);
    assert!(bible.is_some(), "F6 puts the keyboard on the Bible");
    // Go to stays in the Bible: the keyboard goes back there.
    press(cx, handle, "secondary-l");
    type_text(cx, handle, "Gen 1:3");
    press(cx, handle, "enter");
    assert_eq!(location(cx, &shell, bible.unwrap()).map(|l| l.2), Some(3));
    assert_eq!(
        keyboard_tab(cx),
        bible,
        "the keyboard goes back to the Bible"
    );
    // A Passage Guide opened: the keyboard goes to it, and Ctrl+W closes it.
    press(cx, handle, "secondary-l");
    type_text(cx, handle, "pg gen 1");
    press(cx, handle, "enter");
    let guide = tab_of(cx, &shell, &TabKind::Guide(obs_engine::Guide::PassageGuide))
        .expect("a Passage Guide");
    assert_eq!(focused_tab(cx, &shell), Some(guide));
    assert_eq!(keyboard_tab(cx), Some(guide), "the keyboard follows");
    press(cx, handle, "secondary-w");
    assert_eq!(
        tab_of(cx, &shell, &TabKind::Guide(obs_engine::Guide::PassageGuide)),
        None,
        "Ctrl+W left the Passage Guide open"
    );
    assert!(
        tab_of(cx, &shell, &TabKind::Resource("bsb".into())).is_some(),
        "Ctrl+W closed the Bible"
    );
    close(cx, handle, shell, lab);
}

/// The Command box's key (Ctrl+L, Cmd+L on macOS) puts the keyboard in it through the
/// window's shortcuts (#386); there its arrows and Escape are its own, before the shortcuts.
#[gpui_kit::test]
fn the_command_box_key_puts_the_keyboard_in_it_and_the_box_keeps_its_keys(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-command-box-key");
    assert!(!with_window(cx, handle, |w, _| box_focused(w)));
    press(cx, handle, "secondary-l");
    assert!(
        with_window(cx, handle, |w, _| box_focused(w)),
        "{:?}",
        with_window(cx, handle, |w, _| focused_paths(w))
    );
    type_text(cx, handle, ">");
    let before = cx.update(|cx| shell.read(cx).command_box().selected);
    press(cx, handle, "down");
    assert_eq!(
        cx.update(|cx| shell.read(cx).command_box().selected),
        before + 1
    );
    press(cx, handle, "escape");
    assert!(!with_window(cx, handle, |w, _| box_focused(w)));
    close(cx, handle, shell, lab);
}

fn toolbar_bounds(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Bounds<Pixels> {
    with_window(cx, handle, |w, _| {
        w.find_all_by_role(Role::Toolbar)
            .first()
            .expect("the toolbar is drawn")
            .bounds()
    })
}

/// A right click at `at`.
fn right_click_at(cx: &mut TestAppContext, handle: AnyWindowHandle, at: Point<Pixels>) {
    use gpui_kit::{InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent};
    with_window(cx, handle, |window, cx| {
        window.pointer_move(at, cx);
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Right,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Right,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    });
    settle(cx, handle);
}

/// Click the toolbar menu's Position ▸, then its `label` item.
fn toolbar_menu_position(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) {
    click_label_in(cx, handle, "Position", "Toolbar-sub-0");
    click_label_in(cx, handle, label, "toolbar-menu");
}

/// Port of toolbar_position_tests
/// `right_click_moves_the_toolbar_and_the_grip_drags_it_to_an_edge` (#141): a right-click on a
/// Launcher opens the toolbar's menu, whose Position ▸ moves it; dragging the grip marks the
/// window edge nearest the pointer and letting go moves the toolbar there; the docked
/// toolbar's menu opens on its background too.
#[gpui_kit::test]
fn right_click_moves_the_toolbar_and_the_grip_drags_it_to_an_edge(cx: &mut TestAppContext) {
    use gpui_kit::{InputEvent as _, Modifiers, MouseButton, MouseMoveEvent};
    let (handle, shell, lab) = open(cx, "chrome-toolbar-right-click");
    let (w, h) = (
        obs_ui_gpui::tokens::WINDOW_WIDTH,
        obs_ui_gpui::tokens::WINDOW_HEIGHT,
    );
    let position =
        |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).session().toolbar.position);
    let library = with_window(cx, handle, |w, _| {
        labelled_in(w, "Library", "launcher-library")
            .bounds()
            .center()
    });
    right_click_at(cx, handle, library);
    toolbar_menu_position(cx, handle, "Bottom");
    assert_eq!(position(cx), ToolbarPosition::Bottom);
    let bar = toolbar_bounds(cx, handle);
    assert!(bar.bottom().as_f32() > h - 60.0, "{bar:?}");

    // Drag the grip (the toolbar's start) towards the right edge: the edge is marked while
    // dragging, and letting go moves the toolbar there.
    let grip = with_window(cx, handle, |w, _| {
        labelled_in(w, obs_ui_gpui::toolbar::GRIP_LABEL, "toolbar-grip")
            .bounds()
            .center()
    });
    let to = point(px(w - 20.0), px(450.0));
    with_window(cx, handle, |window, cx| {
        window.pointer_move(grip, cx);
        window.pointer_down(grip, cx);
    });
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        let at = point(grip.x + (to.x - grip.x) * t, grip.y + (to.y - grip.y) * t);
        with_window(cx, handle, |window, cx| {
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
        });
    }
    let target = cx.update(|cx| shell.read(cx).toolbar().grip.and_then(|g| g.target));
    assert_eq!(target, Some(ToolbarPosition::Right));
    let marked = with_window(cx, handle, |w, _| {
        (w.elements().into_iter())
            .find(|e| format!("{:?}", e.path()).contains("toolbar-drop-edge"))
            .map(|e| e.bounds())
    })
    .expect("the right edge is marked");
    assert!(
        marked.right().as_f32() >= w - 1.0
            && marked.size.height.as_f32() > 600.0
            && marked.size.width.as_f32() < 60.0,
        "{marked:?}"
    );
    assert_eq!(
        position(cx),
        ToolbarPosition::Bottom,
        "not moved before letting go"
    );
    with_window(cx, handle, |window, cx| window.pointer_up(to, cx));
    settle(cx, handle);
    assert_eq!(position(cx), ToolbarPosition::Right);
    assert!(cx.update(|cx| shell.read(cx).toolbar().grip.is_none()));
    let bar = toolbar_bounds(cx, handle);
    assert!(
        bar.right().as_f32() > w - 20.0 && bar.size.height > bar.size.width,
        "{bar:?}"
    );

    // The right-click menu on the docked toolbar's background too.
    let empty = point(bar.center().x, bar.center().y);
    right_click_at(cx, handle, empty);
    toolbar_menu_position(cx, handle, "Top");
    assert_eq!(position(cx), ToolbarPosition::Top);
    close(cx, handle, shell, lab);
}

/// Port of toolbar_position_tests `every_position_works_and_survives_a_restart`: the toolbar
/// sits at the Top in the menu bar, and at the Bottom, Left and Right edges when moved there.
#[gpui_kit::test]
fn every_toolbar_position_puts_the_toolbar_at_its_edge(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-positions");
    let (w, h) = (
        obs_ui_gpui::tokens::WINDOW_WIDTH,
        obs_ui_gpui::tokens::WINDOW_HEIGHT,
    );
    let top = toolbar_bounds(cx, handle);
    assert!(top.origin.y.as_f32() < 60.0, "in the menu bar: {top:?}");
    for (edge, id) in [
        (ToolbarPosition::Bottom, "bottom"),
        (ToolbarPosition::Left, "left"),
        (ToolbarPosition::Right, "right"),
        (ToolbarPosition::Top, "top"),
    ] {
        run(cx, &shell, "view.toolbar_position", json!({ "value": id }));
        settle(cx, handle);
        assert_eq!(
            cx.update(|cx| shell.read(cx).session().toolbar.position),
            edge
        );
        let b = toolbar_bounds(cx, handle);
        match edge {
            ToolbarPosition::Bottom => assert!(b.bottom().as_f32() > h - 60.0, "{b:?}"),
            ToolbarPosition::Left => {
                assert!(
                    b.origin.x.as_f32() < 20.0 && b.size.height > b.size.width,
                    "{b:?}"
                )
            }
            ToolbarPosition::Right => {
                assert!(
                    b.right().as_f32() > w - 20.0 && b.size.height > b.size.width,
                    "{b:?}"
                )
            }
            ToolbarPosition::Top => assert!(b.origin.y.as_f32() < 60.0, "{b:?}"),
        }
    }
    close(cx, handle, shell, lab);
}

/// Port of toolbar_position_tests
/// `one_click_on_the_pop_out_control_expands_and_collapses_a_side_toolbar` (#291): at the Left,
/// the pop-out control, named for its state, expands the column to show each Launcher's label
/// and collapses it again.
#[gpui_kit::test]
fn one_click_on_the_pop_out_control_expands_and_collapses_a_side_toolbar(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-expanded");
    run(
        cx,
        &shell,
        "view.toolbar_position",
        json!({ "value": "left" }),
    );
    settle(cx, handle);
    let collapsed = toolbar_bounds(cx, handle);
    let at = with_window(cx, handle, |w, _| {
        w.find_by_label(pop_out_name(false)).bounds().center()
    });
    click_at(cx, handle, at);
    assert!(cx.update(|cx| shell.read(cx).session().toolbar.expanded));
    let expanded = toolbar_bounds(cx, handle);
    assert!(
        expanded.size.width > collapsed.size.width,
        "{expanded:?} wider than {collapsed:?}"
    );
    assert!(shown_texts(cx, handle).iter().any(|t| t == "Library"));
    let at = with_window(cx, handle, |w, _| {
        w.find_by_label(pop_out_name(true)).bounds().center()
    });
    click_at(cx, handle, at);
    assert!(!cx.update(|cx| shell.read(cx).session().toolbar.expanded));
    close(cx, handle, shell, lab);
}

/// Port of toolbar_position_tests
/// `a_small_window_puts_the_launchers_it_has_no_room_for_in_a_more_button`: in a narrow window
/// the Launchers that do not fit are in the » button's menu, which opens their panes.
#[gpui_kit::test]
fn a_small_window_puts_the_launchers_it_has_no_room_for_in_a_more_button(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_sized(cx, "chrome-overflow", 900.0);
    let at = with_window(cx, handle, |w, _| {
        w.find_by_label(MORE_LABEL).bounds().center()
    });
    click_at(cx, handle, at);
    let items = menu_items(cx, handle);
    assert!(items.iter().any(|t| t == "Layouts"), "{items:?}");
    let at = with_window(cx, handle, |w, _| {
        labelled(w, "Layouts")
            .into_iter()
            .find(|e| e.role() == Some(Role::MenuItem))
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, handle, at);
    settle(cx, handle);
    assert_eq!(
        cx.update(|cx| shell.read(cx).toolbar().open),
        Some(Launcher::Layouts)
    );
    close(cx, handle, shell, lab);
}

/// The labelled buttons in view in `o`'s window, with their bounds.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn buttons_in_view(
    cx: &mut gpui_kit::HeadlessAppContext,
    o: &crate::page_tone::Open,
) -> Vec<(String, Bounds<f32>)> {
    cx.update_window(o.handle, |_, w, cx| {
        w.frame(cx);
        (w.elements().into_iter())
            .filter(|e| e.visible() && e.role() == Some(Role::Button))
            .filter_map(|e| {
                let b = e.bounds();
                let b = Bounds::new(
                    point(f32::from(b.origin.x), f32::from(b.origin.y)),
                    size(f32::from(b.size.width), f32::from(b.size.height)),
                );
                Some((e.label()?.to_string(), b))
            })
            .collect()
    })
    .unwrap()
}

/// The main window `width` points wide with the bundled fonts (the gallery's), its menu bar
/// laid out as on Linux and Windows (no traffic lights before it).
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn menu_bar_at(
    cx: &mut gpui_kit::HeadlessAppContext,
    name: &str,
    width: f32,
) -> crate::page_tone::Open {
    let o = crate::page_tone::launch_with(cx, name, width, &[]);
    cx.update(|cx| o.shell.update(cx, |s, _| s.set_unified_title_bar(false)));
    crate::page_tone::settle(cx, &o);
    o
}

/// egui's menu bar at the gallery's 1400 points (#480): every Launcher in view and no »,
/// since egui's right side is only Home, Today's reading and the Command box (no Quit button,
/// no search icon before the box, which is `size::FIELD_WIDE` wide), and the Launchers have
/// the room it leaves as measured in the last frame (egui's `menu_bar`, `reserve`).
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn the_menu_bar_has_room_for_every_launcher_at_1400_points() {
    let mut cx = support::paint::context();
    let o = menu_bar_at(&mut cx, "chrome-menu-bar-room", 1400.0);
    let buttons = buttons_in_view(&mut cx, &o);
    let has = |label: &str| buttons.iter().any(|(l, _)| l == label);
    assert!(!has(MORE_LABEL), "no » at 1400 points: {buttons:?}");
    for launcher in ["Library", "Guides", "Tools", "Layouts"] {
        assert!(has(launcher), "{launcher} in the menu bar: {buttons:?}");
    }
    assert!(
        !buttons.iter().any(|(l, _)| l.starts_with("Quit")),
        "egui's menu bar has no Quit: {buttons:?}"
    );
    let text = cx
        .update_window(o.handle, |_, w, cx| {
            w.frame(cx);
            w.find_by_label(BOX_LABEL).bounds()
        })
        .unwrap();
    // The box's frame: the smallest fill painted round its text.
    let frame = crate::page_tone::painted(&mut cx, &o);
    let at = point(f32::from(text.center().x), f32::from(text.center().y));
    let field = (frame.fills.iter())
        .filter(|f| f.bounds.contains(&at))
        .min_by(|a, b| a.bounds.size.width.total_cmp(&b.bounds.size.width))
        .expect("the box's frame");
    assert!(
        (field.bounds.size.width - obs_ui_gpui::tokens::size::FIELD_WIDE).abs() < 0.5,
        "the Command box is egui's {} wide: {field:?}",
        obs_ui_gpui::tokens::size::FIELD_WIDE
    );
    // Nothing before it but the gap from Home (no search icon).
    let home = (buttons.iter())
        .find(|(l, _)| l == "Home")
        .map(|(_, b)| *b)
        .expect("Home");
    assert!(
        field.bounds.left() - home.right() <= obs_ui_gpui::tokens::space::M + 0.5,
        "the box follows Home: {field:?} {home:?}"
    );
    crate::page_tone::close(&mut cx, o);
}

/// egui's Launchers take the room the menu bar's right side leaves, measured in the last
/// frame (egui's `menu_bar`: `available_width - reserve`, #480): at every window width, a
/// Launcher is in the » menu only when the room between the toolbar and Home could not hold
/// it, and those shown stay clear of Home by egui's gaps. egui's room is the width between
/// the menus and Home less `space::M` on each side and three of its `space::XS` item spacings
/// (one after the menus, two in `reserve`).
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_launcher_goes_into_the_more_button_only_without_room_for_it() {
    use obs_ui_gpui::tokens::space;
    let mut cx = support::paint::context();
    let launchers = ["Library", "Guides", "Tools", "Layouts"];
    let find = |buttons: &[(String, Bounds<f32>)], label: &str| {
        (buttons.iter()).find(|(l, _)| l == label).map(|(_, b)| *b)
    };
    // The nearest the toolbar's end may come to Home.
    let clear = space::M + 3.0 * space::XS;
    // Each Launcher's width with room for all.
    let o = menu_bar_at(&mut cx, "chrome-launcher-room-wide", 1800.0);
    let wide = buttons_in_view(&mut cx, &o);
    let widths: Vec<f32> = (launchers.iter())
        .map(|l| find(&wide, l).expect("every Launcher").size.width)
        .collect();
    crate::page_tone::close(&mut cx, o);
    // The laid-out Launchers are whole points wide, a little wider than their measured labels
    // (`toolbar::fit`): up to this much in all.
    let rounding = 2.0;
    // The narrowest window that holds all four, from the wide one: the right side keeps its
    // width, so Home moves with the window's right edge. Narrower by `space::XS` (the item
    // spacing egui's room leaves out), it holds three and ».
    let home = find(&wide, "Home").expect("Home");
    let layouts = find(&wide, "Layouts").expect("Layouts");
    let narrowest = 1800.0 - (home.left() - clear - layouts.right());
    for (width, all) in [(narrowest + 1.0, true), (narrowest - rounding - 1.0, false)] {
        let o = menu_bar_at(&mut cx, "chrome-launcher-room-edge", width);
        let buttons = buttons_in_view(&mut cx, &o);
        crate::page_tone::close(&mut cx, o);
        assert_eq!(
            find(&buttons, MORE_LABEL).is_none(),
            all,
            "{width} points (all four fit from {narrowest}): {buttons:?}"
        );
    }
    let mut overflowed = 0;
    for width in (900..=1400).step_by(25) {
        #[allow(clippy::cast_precision_loss)]
        let o = menu_bar_at(
            &mut cx,
            &format!("chrome-launcher-room-{width}"),
            width as f32,
        );
        let buttons = buttons_in_view(&mut cx, &o);
        crate::page_tone::close(&mut cx, o);
        // The toolbar's end (» or the last Launcher shown) stays clear of Home, while the room
        // holds a Launcher (narrower, egui's grip and » still take their width and reach
        // under Home, as GPUI's do).
        let home = find(&buttons, "Home").expect("Home");
        let end = (launchers.iter().chain([&MORE_LABEL]))
            .filter_map(|l| find(&buttons, l))
            .map(|b| b.right())
            .fold(0.0, f32::max);
        assert!(
            find(&buttons, launchers[0]).is_none() || end <= home.left() - clear + rounding,
            "{width} points: the toolbar ends at {end}, {clear} clear of Home {home:?} {buttons:?}"
        );
        let Some(more) = find(&buttons, MORE_LABEL) else {
            continue;
        };
        overflowed += 1;
        let shown = (launchers.iter())
            .take_while(|l| find(&buttons, l).is_some())
            .count();
        // The room left after », and the gap the next Launcher would add.
        let free = home.left() - more.right();
        let next = widths[shown];
        assert!(
            free < next + 2.0 * obs_ui_gpui::tokens::space::M + more.size.width,
            "{width} points: {} in », with {free} points free between » {more:?} and Home \
             {home:?}",
            launchers[shown]
        );
    }
    assert!(overflowed > 0, "a narrow window overflows");
}

/// Port of toolbar_position_tests `customize_hides_reorders_and_picks_icons_or_labels`:
/// Customize toolbar… (egui's sections, #478) hides Guides, moves Layouts first with its Move
/// up, picks Icons only and Labels only, and Done closes it; opened again, Reset brings the
/// toolbar back as it was.
#[gpui_kit::test]
fn customize_hides_reorders_and_picks_icons_or_labels(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_sized(cx, "chrome-customize", 1600.0);
    let library = |cx: &mut TestAppContext| {
        with_window(cx, handle, |w, _| {
            labelled_in(w, "Library", "launcher-library").bounds()
        })
    };
    let library_width = library(cx).size.width;
    run(cx, &shell, "view.toolbar_customize", json!({}));
    settle(cx, handle);
    with_window(cx, handle, |w, _| {
        assert_eq!(w.find_by_label(CUSTOMIZE_TITLE).role(), Some(Role::Dialog))
    });
    let texts = shown_texts(cx, handle);
    for section in [
        "Launchers",
        "Buttons show",
        "At the left or right",
        "Position",
    ] {
        assert!(texts.iter().any(|t| t == section), "{section}: {texts:?}");
    }
    // Hide Guides.
    let switch = |cx: &mut TestAppContext, label: &str| {
        with_window(cx, handle, |w, _| {
            labelled(w, label)
                .into_iter()
                .find(|e| e.role() == Some(Role::Switch))
                .unwrap()
                .bounds()
                .center()
        })
    };
    let at = switch(cx, "Guides");
    click_at(cx, handle, at);
    assert!(!cx.update(|cx| shell.read(cx).session().toolbar.is_shown(Launcher::Guides)));
    // Layouts first: its Move up three times.
    for _ in 0..3 {
        let at = with_window(cx, handle, |w, _| {
            w.find_by_label("Move Layouts up").bounds().center()
        });
        click_at(cx, handle, at);
    }
    let shown = cx.update(|cx| shell.read(cx).session().toolbar.shown());
    assert_eq!(
        shown,
        [Launcher::Layouts, Launcher::Library, Launcher::Tools]
    );
    // Icons only: a narrower Library, no label; Labels only: its label again.
    let radio = |cx: &mut TestAppContext, label: &str| {
        with_window(cx, handle, |w, _| {
            labelled(w, label)
                .into_iter()
                .find(|e| e.role() == Some(Role::RadioButton))
                .unwrap_or_else(|| panic!("no {label} choice"))
                .bounds()
                .center()
        })
    };
    let at = radio(cx, "Icons only");
    click_at(cx, handle, at);
    assert!(library(cx).size.width < library_width - px(30.0));
    let at = radio(cx, "Labels only");
    click_at(cx, handle, at);
    assert!(library(cx).size.width < library_width);
    let at = with_window(cx, handle, |w, _| w.find_by_label("Done").bounds().center());
    click_at(cx, handle, at);
    assert!(cx.update(|cx| shell.read(cx).toolbar().customizing.is_none()));

    // Reset brings everything back (View → Customize toolbar…'s command opens it again: the
    // View menu's item is past the bottom of this window, where the menu scrolls).
    run(cx, &shell, "view.toolbar_customize", json!({}));
    settle(cx, handle);
    let at = with_window(cx, handle, |w, _| {
        w.find_by_label("Reset").bounds().center()
    });
    click_at(cx, handle, at);
    assert_eq!(
        cx.update(|cx| shell.read(cx).session().toolbar.clone()),
        obs_engine::ToolbarSettings::default()
    );
    press(cx, handle, "escape");
    assert!(cx.update(|cx| shell.read(cx).toolbar().customizing.is_none()));
    close(cx, handle, shell, lab);
}

/// Port of toolbar_position_tests
/// `right_click_customize_the_command_box_and_the_shortcut_expand_and_collapse_it`, its
/// Customize toolbar… part (#478): At the left or right's Expanded and Collapsed; and the
/// window's Position and Auto-hide, egui's other sections.
#[gpui_kit::test]
fn customize_toolbar_s_sections_set_expanded_the_position_and_auto_hide(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_sized(cx, "chrome-customize-sections", 1600.0);
    run(
        cx,
        &shell,
        "view.toolbar_position",
        json!({ "value": "left" }),
    );
    run(cx, &shell, "view.toolbar_customize", json!({}));
    settle(cx, handle);
    let settings =
        |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).session().toolbar.clone());
    let choose = |cx: &mut TestAppContext, label: &str, role: Role| {
        let at = with_window(cx, handle, |w, _| {
            labelled(w, label)
                .into_iter()
                .find(|e| e.role() == Some(role))
                .unwrap_or_else(|| panic!("no {label}"))
                .bounds()
                .center()
        });
        click_at(cx, handle, at);
    };
    choose(cx, "Expanded", Role::RadioButton);
    assert!(settings(cx).is_expanded(), "Customize: Expanded");
    choose(cx, "Collapsed", Role::RadioButton);
    assert!(!settings(cx).is_expanded(), "Customize: Collapsed");
    choose(cx, "Bottom", Role::RadioButton);
    assert_eq!(settings(cx).position, ToolbarPosition::Bottom);
    choose(cx, obs_ui_gpui::toolbar::AUTO_HIDE_LABEL, Role::Switch);
    assert!(settings(cx).auto_hide, "Auto-hide on");
    choose(cx, obs_ui_gpui::toolbar::AUTO_HIDE_LABEL, Role::Switch);
    assert!(!settings(cx).auto_hide, "Auto-hide off");
    let at = with_window(cx, handle, |w, _| w.find_by_label("Done").bounds().center());
    click_at(cx, handle, at);
    assert!(cx.update(|cx| shell.read(cx).toolbar().customizing.is_none()));
    close(cx, handle, shell, lab);
}

/// Customize toolbar's radio buttons are spaced as egui's: `space::M` from one to the next,
/// and 10.5 points from a circle's centre to its label (egui's `icon_width` / 2 +
/// `icon_spacing`).
#[gpui_kit::test]
fn customize_toolbar_s_radio_buttons_are_spaced_as_egui_s(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_sized(cx, "chrome-customize-radios", 1600.0);
    run(cx, &shell, "view.toolbar_customize", json!({}));
    settle(cx, handle);
    let ring = cx.update(|cx| obs_ui_gpui::theme::look(cx).focus_width());
    let dot = obs_ui_gpui::tokens::size::ICON;
    let laid = |cx: &mut TestAppContext, label: &str| {
        with_window(cx, handle, |w, _| {
            let radio = (labelled(w, label).into_iter())
                .find(|e| e.role() == Some(Role::RadioButton))
                .unwrap_or_else(|| panic!("no {label}"))
                .bounds();
            let text = (texts(w).into_iter())
                .find(|t| t.visible() && t.text() == label && radio.contains(&t.bounds().center()))
                .unwrap_or_else(|| panic!("no {label} text"))
                .bounds();
            (radio, text)
        })
    };
    let (both, both_text) = laid(cx, "Icons and labels");
    let (icons, _) = laid(cx, "Icons only");
    let centre = both.left().as_f32() + ring + dot / 2.0;
    let to_label = both_text.left().as_f32() - centre;
    assert!((to_label - 10.5).abs() < 0.5, "circle to label {to_label}");
    let between = icons.left().as_f32() + ring - both_text.right().as_f32();
    assert!((between - 8.0).abs() < 0.5, "radio to radio {between}");
    close(cx, handle, shell, lab);
}

/// Customize toolbar's × in its title band (egui's `Window::open`, #477) closes it.
#[gpui_kit::test]
fn customize_closes_from_its_close_button(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-customize-close");
    run(cx, &shell, "view.toolbar_customize", json!({}));
    settle(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).toolbar().customizing.is_some()));
    let at = with_window(cx, handle, |w, _| {
        (w.find_by_label(&format!("Close {CUSTOMIZE_TITLE}"))
            .bounds())
        .center()
    });
    click_at(cx, handle, at);
    assert!(cx.update(|cx| shell.read(cx).toolbar().customizing.is_none()));
    close(cx, handle, shell, lab);
}

/// Port of home_tests `cards_move_and_hide_from_their_headers_and_home_can_open_at_every_launch`
/// (its UI part): Home's cards hide and move from their headers' buttons, and a hidden card
/// shows again.
#[gpui_kit::test]
fn home_cards_move_and_hide_from_their_headers(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-home");
    run(cx, &shell, "home.open", json!({}));
    settle(cx, handle);
    let order = |cx: &mut TestAppContext| -> Vec<HomeCard> {
        cx.update(|cx| shell.read(cx).session().home_settings().visible().collect())
    };
    let before = order(cx);
    let quick = HomeCard::QuickStart.title();
    let at = with_window(cx, handle, |w, _| {
        w.find_by_label(&format!("Hide {quick}")).bounds().center()
    });
    click_at(cx, handle, at);
    assert!(
        !order(cx).contains(&HomeCard::QuickStart),
        "{:?}",
        order(cx)
    );
    let at = with_window(cx, handle, |w, _| {
        w.find_by_label(&format!("Show {quick}")).bounds().center()
    });
    click_at(cx, handle, at);
    assert_eq!(order(cx), before);
    let second = before[1].title();
    let at = with_window(cx, handle, |w, _| {
        w.find_by_label(&format!("Move {second} up"))
            .bounds()
            .center()
    });
    click_at(cx, handle, at);
    assert_eq!(order(cx)[0], before[1], "Move {second} up at {at:?}");
    close(cx, handle, shell, lab);
}

/// #486: with no Reading plan, Today's reading is egui's empty state (`home_tab.rs`
/// `todays_reading_card` calls `components::empty_state`): "No Reading plan yet." as a Label,
/// and "Start a Reading plan…" a Button of a control's height under it at its left,
/// `EMPTY_STATE_GAP` below it (egui's item spacing and the `space::XS` its `empty_state` adds),
/// not a muted line over a link. The Button opens Reading plans.
#[gpui_kit::test]
fn todays_reading_without_a_plan_is_an_empty_state(cx: &mut TestAppContext) {
    use obs_ui_gpui::components::EMPTY_STATE_GAP;
    let (handle, shell, lab) = open(cx, "chrome-home-no-plan");
    run(cx, &shell, "home.open", json!({}));
    settle(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).session().home_plans().is_empty()));
    let (text, start) = with_window(cx, handle, |w, _| {
        (
            w.find_by_label("No Reading plan yet."),
            w.find_by_label("Start a Reading plan…"),
        )
    });
    assert_eq!(text.role(), Some(Role::Label), "{text:?}");
    assert_eq!(start.role(), Some(Role::Button), "{start:?}");
    let (text, start) = (text.bounds(), start.bounds());
    assert!(
        (start.left() - text.left()).abs() < px(0.5),
        "the Button is at the text's left: {start:?} {text:?}"
    );
    assert!(
        (start.top() - text.bottom() - px(EMPTY_STATE_GAP)).abs() < px(0.5),
        "the Button is EMPTY_STATE_GAP under the text: {start:?} {text:?}"
    );
    assert!(
        (start.size.height - px(obs_ui_gpui::tokens::size::CONTROL)).abs() < px(0.5),
        "the Button is a control's height: {start:?}"
    );
    click_at(cx, handle, start.center());
    let focused = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.focused().and_then(|t| ws.tab(t)).map(|t| t.kind.clone())
    });
    assert_eq!(focused, Some(TabKind::Tool(obs_engine::Tool::ReadingPlans)));
    close(cx, handle, shell, lab);
}

/// The Home button on the menu bar opens Home (home_tests `click_home_button`).
#[gpui_kit::test]
fn the_home_button_opens_home(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-home-button");
    let at = with_window(cx, handle, |w, _| {
        labelled_in(w, "Home", "home-button").bounds().center()
    });
    click_at(cx, handle, at);
    let focused = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.focused().and_then(|t| ws.tab(t)).map(|t| t.kind.clone())
    });
    assert_eq!(focused, Some(TabKind::Home));
    assert!(shown_texts(cx, handle).iter().any(|t| t == "Quick start"));
    close(cx, handle, shell, lab);
}

/// Home's cards in a narrow Panel stack in one column, in their order; with room, two columns
/// take them in turn (egui's `home_body`: one column below `size::TWO_COLUMNS`).
#[gpui_kit::test]
fn home_stacks_its_cards_in_one_column_in_a_narrow_panel(cx: &mut TestAppContext) {
    for (width, two) in [(700.0, false), (2400.0, true)] {
        let (handle, shell, lab) = open_sized(cx, &format!("chrome-home-columns-{two}"), width);
        run(cx, &shell, "home.open", json!({}));
        settle(cx, handle);
        let visible: Vec<HomeCard> =
            cx.update(|cx| shell.read(cx).session().home_settings().visible().collect());
        // Each card by its title, at the card's top left.
        let cards: Vec<Bounds<Pixels>> = with_window(cx, handle, |w, _| {
            let titles = texts(w);
            visible
                .iter()
                .map(|c| {
                    let id = format!("home-card-{}", c.id());
                    (titles.iter())
                        .find(|t| t.text() == c.title() && format!("{:?}", t.path()).contains(&id))
                        .unwrap_or_else(|| panic!("no {id}"))
                        .bounds()
                })
                .collect()
        });
        let lefts: Vec<f32> = cards.iter().map(|b| f32::from(b.left())).collect();
        if two {
            for (i, b) in cards.iter().enumerate() {
                let column = &cards[i % 2];
                assert!((b.left() - column.left()).abs() < px(0.5), "{lefts:?}");
            }
            assert!(cards[1].left() > cards[0].right(), "{cards:?}");
        } else {
            assert!(
                lefts.iter().all(|l| (l - lefts[0]).abs() < 0.5),
                "one column: {lefts:?}"
            );
            assert!(
                cards.windows(2).all(|w| w[0].bottom() <= w[1].top()),
                "in their order: {cards:?}"
            );
        }
        close(cx, handle, shell, lab);
    }
}

/// A toast (an engine Message) shows, and goes after its time.
#[gpui_kit::test]
fn a_toast_shows_then_goes(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-toast");
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.session_mut()
                .workspace
                .push_effect(obs_engine::Effect::Message("Saved".into()));
            cx.notify();
        })
    });
    settle(cx, handle);
    assert_eq!(
        cx.update(|cx| shell.read(cx).toast().map(str::to_string)),
        Some("Saved".into())
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_secs_f64(
            obs_ui_gpui::notices::TOAST_SECS + 0.1,
        ));
    settle(cx, handle);
    assert_eq!(
        cx.update(|cx| shell.read(cx).toast().map(str::to_string)),
        None
    );
    close(cx, handle, shell, lab);
}

/// #387 review B1 (the egui toolbar keeps the Layouts' `cards` while its pane is open): with
/// no menu open, frames make no menu's rows, so the User database is not read for the
/// Notebooks or the Layouts; the Layouts pane reads its cards once while it is open.
#[gpui_kit::test]
fn closed_menus_make_no_rows_and_the_layouts_pane_reads_its_cards_once(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_sized(cx, "chrome-lazy-rows", 1600.0);
    let before = obs_ui_gpui::menus::user_reads();
    for _ in 0..10 {
        cx.update(|cx| shell.update(cx, |_, cx| cx.notify()));
        settle(cx, handle);
    }
    assert_eq!(
        obs_ui_gpui::menus::user_reads(),
        before,
        "closed menus read nothing"
    );
    run(cx, &shell, "toolbar.layouts", json!({}));
    settle(cx, handle);
    assert!(!pane_items(cx, handle).is_empty(), "the Layouts pane opens");
    for _ in 0..10 {
        cx.update(|cx| shell.update(cx, |_, cx| cx.notify()));
        settle(cx, handle);
    }
    assert_eq!(
        obs_ui_gpui::menus::user_reads(),
        before + 1,
        "its cards are read once"
    );
    press(cx, handle, "escape");
    open_menu(cx, handle, "View");
    assert!(
        obs_ui_gpui::menus::user_reads() > before + 1,
        "View's Notebooks in text, read while it is open"
    );
    press(cx, handle, "escape");
    close(cx, handle, shell, lab);
}

/// The leftmost Tab's left edge: where the Workspace starts.
fn workspace_left(cx: &mut TestAppContext, handle: AnyWindowHandle) -> f32 {
    with_window(cx, handle, |w, _| {
        w.find_all_by_role(Role::Tab)
            .iter()
            .map(|t| t.bounds().origin.x.as_f32())
            .fold(f32::MAX, f32::min)
    })
}

fn toolbar_shown(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Option<Bounds<Pixels>> {
    with_window(cx, handle, |w, _| {
        w.find_all_by_role(Role::Toolbar)
            .first()
            .map(|t| t.bounds())
    })
}

fn pointer_to(cx: &mut TestAppContext, handle: AnyWindowHandle, at: gpui_kit::Point<Pixels>) {
    with_window(cx, handle, |w, cx| w.pointer_move(at, cx));
    settle(cx, handle);
}

/// Port of toolbar_position_tests `auto_hide_shows_the_toolbar_at_its_edge_or_while_alt_is_held`:
/// with Auto-hide on the toolbar leaves its edge and the Workspace takes its room; the pointer
/// at the edge shows it over the Workspace, and it stays while the pointer is on it; Alt held
/// shows it; a Launcher's command opens its pane by its button, the toolbar showing while it is
/// open; at the Top it shows under the menu bar, which stays.
#[gpui_kit::test]
fn auto_hide_shows_the_toolbar_at_its_edge_or_while_alt_is_held(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-auto-hide");
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    run(
        cx,
        &shell,
        "view.toolbar_position",
        json!({ "value": "left" }),
    );
    settle(cx, handle);
    let docked = workspace_left(cx, handle);
    open_menu(cx, handle, "View");
    let at = with_window(cx, handle, |w, _| {
        labelled(w, "Auto-hide toolbar")
            .into_iter()
            .find(|e| e.role() == Some(Role::MenuItemCheckBox))
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, handle, at);
    let middle = point(px(700.0), px(450.0));
    pointer_to(cx, handle, middle);
    assert!(cx.update(|cx| shell.read(cx).session().toolbar.auto_hide));
    assert_eq!(toolbar_shown(cx, handle), None, "hidden");
    assert!(
        workspace_left(cx, handle) < docked,
        "the Workspace takes the toolbar's room"
    );

    // The pointer at the left edge: it shows, over the Workspace, and stays while the pointer
    // is on it.
    pointer_to(cx, handle, point(px(1.0), px(450.0)));
    let shown = toolbar_shown(cx, handle).expect("shown at the edge");
    assert!(shown.origin.x.as_f32() <= 10.0, "{shown:?}");
    let guides = with_window(cx, handle, |w, _| {
        labelled_in(w, "Guides", "launcher-guides")
            .bounds()
            .center()
    });
    pointer_to(cx, handle, guides);
    assert!(
        toolbar_shown(cx, handle).is_some(),
        "stays while pointed at"
    );
    click_at(cx, handle, guides);
    assert_eq!(
        cx.update(|cx| shell.read(cx).toolbar().open),
        Some(Launcher::Guides)
    );
    press(cx, handle, "escape");
    pointer_to(cx, handle, middle);
    assert_eq!(toolbar_shown(cx, handle), None, "hidden again");

    // Alt held shows it.
    with_window(cx, handle, |w, cx| w.hold(gpui_kit::Modifiers::alt(), cx));
    settle(cx, handle);
    assert!(
        toolbar_shown(cx, handle).is_some(),
        "shown while Alt is held"
    );
    with_window(cx, handle, |w, cx| w.hold(gpui_kit::Modifiers::none(), cx));
    settle(cx, handle);
    assert_eq!(toolbar_shown(cx, handle), None);

    // Alt+T (toolbar.tools): the pane opens by its button, the toolbar showing while it is
    // open.
    run(cx, &shell, "toolbar.tools", json!({}));
    settle(cx, handle);
    assert_eq!(
        cx.update(|cx| shell.read(cx).toolbar().open),
        Some(Launcher::Tools)
    );
    let tools = with_window(cx, handle, |w, _| {
        labelled_in(w, "Tools", "launcher-tools").bounds()
    });
    assert!(!pane_items(cx, handle).is_empty(), "its pane is open");
    let pane_left = with_window(cx, handle, |w, _| {
        labelled(w, "Search")
            .into_iter()
            .find(|e| format!("{:?}", e.path()).contains("launcher-pane-frame"))
            .unwrap()
            .bounds()
            .origin
            .x
    });
    assert!(pane_left >= tools.right(), "beside its button");
    press(cx, handle, "escape");

    // Auto-hide at the Top: the Launchers leave the menu bar and show under it.
    run(
        cx,
        &shell,
        "view.toolbar_position",
        json!({ "value": "top" }),
    );
    pointer_to(cx, handle, middle);
    assert_eq!(toolbar_shown(cx, handle), None);
    // The menu bar stays.
    let menus_bottom = with_window(cx, handle, |w, _| {
        labelled_in(w, "View", "menu-View").bounds().bottom()
    });
    pointer_to(cx, handle, point(px(700.0), px(1.0)));
    let bar = toolbar_shown(cx, handle).expect("shown at the top edge");
    assert!(bar.top() >= menus_bottom, "{bar:?} under the menus");
    close(cx, handle, shell, lab);
}

/// Port of toolbar_position_tests
/// `hidden_launchers_stay_reachable_by_shortcut_and_the_command_box`:
/// a Launcher hidden from the toolbar still opens its pane, from the toolbar's start, by its
/// command (Alt+G) and from the Command box.
#[gpui_kit::test]
fn hidden_launchers_stay_reachable_by_shortcut_and_the_command_box(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_sized(cx, "chrome-hidden-launchers", 1600.0);
    for which in [Launcher::Guides, Launcher::Layouts] {
        run(
            cx,
            &shell,
            "toolbar.show_launcher",
            json!({ "launcher": which.id(), "shown": false }),
        );
    }
    settle(cx, handle);
    assert!(
        !shown_texts(cx, handle).iter().any(|t| t == "Guides"),
        "{:?}",
        shown_texts(cx, handle)
    );
    // Its shortcut drops it down from the toolbar's start.
    run(cx, &shell, "toolbar.guides", json!({}));
    settle(cx, handle);
    assert_eq!(
        cx.update(|cx| shell.read(cx).toolbar().open),
        Some(Launcher::Guides)
    );
    let passage_guide = cx.update(|cx| {
        let s = shell.read(cx).session();
        s.commands()
            .get("guide.passage_guide")
            .unwrap()
            .label
            .to_string()
    });
    assert!(
        pane_items(cx, handle).contains(&passage_guide),
        "{:?}",
        pane_items(cx, handle)
    );
    press(cx, handle, "escape");
    assert!(pane_items(cx, handle).is_empty());

    // The Command box finds it by name.
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "Layouts launcher");
    press(cx, handle, "enter");
    assert_eq!(
        cx.update(|cx| shell.read(cx).toolbar().open),
        Some(Launcher::Layouts)
    );
    assert!(!pane_items(cx, handle).is_empty(), "its pane is open");
    press(cx, handle, "escape");

    // With Auto-hide on too, the Command box's Library opens its pane.
    run(cx, &shell, "view.toolbar_auto_hide", json!({}));
    settle(cx, handle);
    run(cx, &shell, "toolbar.library", json!({}));
    settle(cx, handle);
    // Its footer's first link, as egui's pane names it.
    let open_library = "Open full Library".to_string();
    assert!(
        pane_items(cx, handle).contains(&open_library),
        "{:?}",
        pane_items(cx, handle)
    );
    close(cx, handle, shell, lab);
}

/// The Command box's options, top to bottom: their accessible names and where they are.
fn options(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<ElementSnapshot> {
    with_window(cx, handle, |w, _| w.find_all_by_role(Role::ListBoxOption))
}

/// The Command box list's scroll bar as the last frame drew it, if it showed.
fn command_box_bar(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
) -> Option<obs_ui_gpui::scroll_bar::observed::Bar> {
    with_window(cx, handle, |_, _| ());
    obs_ui_gpui::scroll_bar::observed::bar("command-box-scroll-bar").filter(|b| b.visible())
}

/// Port of command_box_tests `rows_that_overflow_show_a_scroll_bar_and_how_many_more_follow`
/// (#295): rows that do not fit show a scroll bar and, at the bottom edge, how many more
/// follow; with every row shown there is neither.
#[gpui_kit::test]
fn rows_that_overflow_show_a_scroll_bar_and_how_many_more_follow(cx: &mut TestAppContext) {
    obs_ui_gpui::scroll_bar::observed::clear();
    let (handle, shell, lab) = open(cx, "chrome-command-box-more");
    let more = |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).command_box().more());
    let more_shown = |cx: &mut TestAppContext| {
        shown_texts(cx, handle)
            .into_iter()
            .any(|t| t.ends_with(" more"))
    };
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, ">");
    settle(cx, handle);
    let n = more(cx).expect("the commands overflow");
    assert!(n > 10, "{n}");
    assert!(
        shows(cx, handle, &format!("{n} more")),
        "{:?}",
        shown_texts(cx, handle)
    );
    let bar = command_box_bar(cx, handle).expect("an always-visible scroll bar");
    // Beside the rows, not over them.
    let list = dropdown_bounds(cx, handle);
    let track = bar.track.expect("its track");
    assert!(contains(list, track), "{track:?} in {list:?}");
    for row in options(cx, handle).iter().filter(|r| r.visible()) {
        assert!(
            row.bounds().right() <= track.left(),
            "{row:?} clear of {track:?}"
        );
    }
    // At the end nothing more follows: the bar stays, the cue goes.
    press(cx, handle, "end");
    settle(cx, handle);
    assert_eq!(more(cx), Some(0));
    assert!(!more_shown(cx), "{:?}", shown_texts(cx, handle));
    assert!(command_box_bar(cx, handle).is_some());

    press(cx, handle, "escape");
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "zzz");
    settle(cx, handle);
    assert!(shows(cx, handle, "Search for “zzz”"));
    assert_eq!(more(cx), None);
    assert!(!more_shown(cx));
    assert!(
        command_box_bar(cx, handle).is_none(),
        "no scroll bar when everything shows"
    );
    close(cx, handle, shell, lab);
}

/// Port of command_box_tests `long_labels_are_cut_and_shown_whole_on_hover` (#295): long
/// labels are cut with "…" before their detail and shown whole on hover; a Resource title
/// fits whole at a normal window width.
#[gpui_kit::test]
fn long_labels_are_cut_and_shown_whole_on_hover(cx: &mut TestAppContext) {
    let title = "The Psalms of Ascent with the Hebrew text beside it, two commentaries, a lexicon and notes on every verse";
    let mut psalms = obs_engine::testing::bibles::psalms(12);
    psalms.manifest.title = title.to_string();
    let (handle, shell, lab) = open_library(
        cx,
        "chrome-command-box-long",
        &[psalms, obs_engine::testing::kjv_love()],
        WINDOW,
    );
    let tips_after_hover = |cx: &mut TestAppContext, at: Point<Pixels>| -> Vec<String> {
        with_window(cx, handle, |w, cx| w.pointer_move(at, cx));
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        settle(cx, handle);
        with_window(cx, handle, |w, _| {
            (w.find_all_by_role(Role::Tooltip).into_iter())
                .filter_map(|t| t.label().map(str::to_string))
                .collect()
        })
    };
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "king james");
    let whole = "KJV — King James Version with Strong's (test)";
    let row = option(cx, handle, whole).bounds();
    let label = text_at(cx, handle, whole).expect("its label");
    assert!(
        !tips_after_hover(cx, label.center()).contains(&whole.to_string()),
        "it fits whole: no tooltip"
    );
    assert!(contains(row, label));
    press(cx, handle, "escape");

    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "psa");
    let long = format!("PSA — {title}");
    let label = text_at(cx, handle, &long).expect("the Bible's row");
    let row = option(cx, handle, &long).bounds();
    let detail = with_window(cx, handle, |w, _| {
        (texts(w).into_iter())
            .find(|t| t.visible() && t.text() == "Open Bible" && contains(row, t.bounds()))
            .expect("its detail")
            .bounds()
    });
    let d = dropdown_bounds(cx, handle);
    assert!(
        label.right() < detail.left(),
        "cut before the detail: {label:?} {detail:?}"
    );
    assert!(contains(d, label));
    assert!(
        tips_after_hover(cx, label.center()).contains(&long),
        "the row's tooltip shows it whole"
    );
    close(cx, handle, shell, lab);
}

/// The dropdown's list.
fn dropdown_bounds(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Bounds<Pixels> {
    with_window(cx, handle, |w, _| {
        w.find_all_by_role(Role::ListBox)
            .into_iter()
            .find(|e| e.label() == Some(obs_ui_gpui::command_box::DROPDOWN_LABEL))
            .expect("the dropdown is open")
            .bounds()
    })
}

/// The option whose accessible name starts `label, `: the suggestion labelled `label`; or
/// `label · `: the Search preview Verse whose reference is `label` (named with its text, as
/// egui's).
fn option(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) -> ElementSnapshot {
    let (start, verse) = (format!("{label}, "), format!("{label} · "));
    options(cx, handle)
        .into_iter()
        .find(|e| {
            e.label()
                .is_some_and(|l| l.starts_with(&start) || l.starts_with(&verse))
        })
        .unwrap_or_else(|| panic!("{label} is an option"))
}

fn contains(outer: Bounds<Pixels>, inner: Bounds<Pixels>) -> bool {
    inner.top() >= outer.top() - px(0.5)
        && inner.bottom() <= outer.bottom() + px(0.5)
        && inner.left() >= outer.left() - px(0.5)
        && inner.right() <= outer.right() + px(0.5)
}

/// Port of menu_audit_tests `all_commands_reopened_after_a_scroll_shows_its_first_command`:
/// All commands opened again after its list was scrolled down shows its first command, the one
/// highlighted, not the rows it was scrolled to.
#[gpui_kit::test]
fn all_commands_reopened_after_a_scroll_shows_its_first_command(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-commands-scroll");
    run(cx, &shell, "app.commands", json!({}));
    settle(cx, handle);
    let first = cx.update(|cx| shell.read(cx).command_box().suggestions[0].label.clone());
    let top = option(cx, handle, &first).bounds().top();
    for _ in 0..40 {
        press(cx, handle, "down");
    }
    assert_eq!(cx.update(|cx| shell.read(cx).command_box().selected), 40);
    let row = obs_ui_gpui::tokens::size::ROW;
    assert!(
        option(cx, handle, &first).bounds().top() < top - px(20.0 * row),
        "scrolled down"
    );
    press(cx, handle, "escape");
    assert!(options(cx, handle).is_empty(), "the list closed");
    run(cx, &shell, "app.commands", json!({}));
    settle(cx, handle);
    assert_eq!(cx.update(|cx| shell.read(cx).command_box().selected), 0);
    assert_eq!(option(cx, handle, &first).bounds().top(), top);
    close(cx, handle, shell, lab);
}

/// Port of command_box_tests `the_keys_reach_every_row_and_screen_readers_hear_the_count`:
/// ↑/↓, Page Up/Down and Home/End reach every row and keep the highlight in view; a page is the
/// rows that fit; Escape closes; screen readers hear where it is ("3 of 99", #295).
#[gpui_kit::test]
fn the_keys_reach_every_row_and_screen_readers_hear_the_count(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-command-box-keys");
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, ">");
    let n = cx.update(|cx| shell.read(cx).command_box().suggestions.len());
    let in_view = |cx: &mut TestAppContext| {
        let label = cx.update(|cx| {
            let cb = shell.read(cx).command_box();
            let Some(obs_ui_gpui::command_box::Row::Suggestion(i)) = cb.selected_row() else {
                panic!("a suggestion is highlighted");
            };
            cb.suggestions[*i].label.clone()
        });
        let row = option(cx, handle, &label);
        row.visible() && contains(dropdown_bounds(cx, handle), row.bounds())
    };
    press(cx, handle, "pagedown");
    let page = cx.update(|cx| shell.read(cx).command_box().selected);
    assert!(page > 10, "a page is the rows that fit: {page}");
    assert!(in_view(cx));
    press(cx, handle, "end");
    assert_eq!(cx.update(|cx| shell.read(cx).command_box().selected), n - 1);
    assert!(in_view(cx), "the last row scrolled into view");
    let names: Vec<String> = options(cx, handle)
        .iter()
        .filter_map(|e| e.label().map(str::to_string))
        .collect();
    assert!(
        names.iter().any(|l| l.ends_with(&format!(", {n} of {n}"))),
        "{names:?}"
    );
    press(cx, handle, "pageup");
    // A page back from the end: the rows that fit there, one more than under the heading at
    // the top.
    let back = n - 1 - cx.update(|cx| shell.read(cx).command_box().selected);
    assert!(back.abs_diff(page) <= 1, "{back} back, a page of {page}");
    assert!(in_view(cx));
    press(cx, handle, "home");
    assert_eq!(cx.update(|cx| shell.read(cx).command_box().selected), 0);
    assert!(in_view(cx));
    let heading = with_window(cx, handle, |w, _| {
        texts(w)
            .into_iter()
            .find(|t| t.text().starts_with("Commands · "))
            .is_some_and(|t| t.visible())
    });
    assert!(heading, "the heading scrolled back too");
    press(cx, handle, "up");
    assert_eq!(cx.update(|cx| shell.read(cx).command_box().selected), 0);
    press(cx, handle, "escape");
    assert!(options(cx, handle).is_empty());
    close(cx, handle, shell, lab);
}

/// Where Tab `tab` is: its Bible book, chapter and verse.
fn location(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    tab: obs_engine::TabId,
) -> Option<(obs_scripture::Book, u16, u16)> {
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tab(tab)
            .and_then(|t| t.history.current())
            .map(|v| (v.book, v.chapter, v.verse))
    })
}

fn focused_tab(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Option<obs_engine::TabId> {
    cx.update(|cx| shell.read(cx).session().workspace.focused())
}

fn click_label_in(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str, id: &str) {
    let at = with_window(cx, handle, |w, _| {
        labelled_in(w, label, id).bounds().center()
    });
    click_at(cx, handle, at);
}

/// Port of home_tests
/// `with_a_reading_plan_and_favorites_home_shows_todays_reading_and_places_each_one_click`
/// (#147, #178): with a Reading plan and places visited and starred, the menu bar's Today's
/// reading and Home's Today's reading open the Reading in the plan's Bible with one click; a
/// Favorite, Continue where you left off and a History row each open with one click, and a
/// Ctrl/Cmd-click opens one in a new split.
#[gpui_kit::test]
fn with_a_reading_plan_and_favorites_home_shows_todays_reading_and_places_each_one_click(
    cx: &mut TestAppContext,
) {
    use obs_scripture::Book::Genesis;
    let (handle, shell, lab) = open_sized(cx, "chrome-home-places", 1600.0);
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            let session = s.session_mut();
            session.library.set_preferred_order(vec!["bsb".into()]);
            session.pretend_today(obs_engine::PlanDate::parse("2026-11-05").unwrap());
        })
    });
    run(
        cx,
        &shell,
        "reading_plan.create",
        json!({ "template": "bible-canonical", "bible": "bsb" }),
    );
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    let bsb = focused_tab(cx, &shell).unwrap();
    for (place, star) in [("Gen 1:2", true), ("Gen 1:3", false)] {
        run(cx, &shell, "tab.go", json!({ "tab": bsb.0, "text": place }));
        settle(cx, handle);
        if star {
            run(cx, &shell, "favorite.add", json!({ "tab": bsb.0 }));
            settle(cx, handle);
        }
    }
    let (reading, plan) = cx.update(|cx| {
        let plans = shell.read(cx).session().home_plans();
        (plans[0].readings[0].label.clone(), plans[0].name.clone())
    });
    assert!(reading.starts_with("Gen 1-"), "{reading}");

    // The menu bar's Today's reading: one click opens it in the plan's Bible.
    let today = format!("Today: {reading}");
    assert!(
        shown_texts(cx, handle).contains(&today),
        "{today} on the menu bar: {:?}",
        shown_texts(cx, handle)
    );
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": bsb.0, "text": "Gen 1:3" }),
    );
    settle(cx, handle);
    click_label_in(cx, handle, &today, "todays-reading");
    settle(cx, handle);
    assert_eq!(focused_tab(cx, &shell), Some(bsb));
    assert_eq!(location(cx, &shell, bsb), Some((Genesis, 1, 1)));

    // Home, from the menu bar.
    click_label_in(cx, handle, "Home", "home-button");
    let shown = shown_texts(cx, handle);
    for t in [
        reading.as_str(),
        plan.as_str(),
        "Genesis 1:2 · BSB",
        "Genesis 1:3 · BSB",
    ] {
        assert!(shown.iter().any(|s| s == t), "{t:?} missing: {shown:?}");
    }

    // Today's reading: one click opens it in the plan's Bible.
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": bsb.0, "text": "Gen 1:3" }),
    );
    click_label_in(cx, handle, "Home", "home-button");
    click_label_in(cx, handle, &reading, "home-reading");
    settle(cx, handle);
    assert_eq!(focused_tab(cx, &shell), Some(bsb));
    assert_eq!(location(cx, &shell, bsb), Some((Genesis, 1, 1)));

    // A Favorite: one click.
    click_label_in(cx, handle, "Home", "home-button");
    click_label_in(cx, handle, "Genesis 1:2 · BSB", "home-favorite");
    settle(cx, handle);
    assert_eq!(focused_tab(cx, &shell), Some(bsb));
    assert_eq!(location(cx, &shell, bsb), Some((Genesis, 1, 2)));

    // Continue where you left off: one click.
    click_label_in(cx, handle, "Home", "home-button");
    let last = cx.update(|cx| {
        let s = shell.read(cx).session();
        s.home_continue().unwrap().label.clone()
    });
    click_label_in(cx, handle, &last, "home-continue");
    settle(cx, handle);
    assert_eq!(focused_tab(cx, &shell), Some(bsb));

    // A History row with Ctrl/Cmd held: in a new split.
    let panels = |cx: &mut TestAppContext| {
        cx.update(|cx| shell.read(cx).session().workspace.panels().count())
    };
    let before = panels(cx);
    click_label_in(cx, handle, "Home", "home-button");
    let row = cx.update(|cx| {
        let s = shell.read(cx).session();
        s.home_history()[0].label.clone()
    });
    let secondary = gpui_kit::Modifiers {
        control: true,
        platform: true,
        ..Default::default()
    };
    with_window(cx, handle, |w, cx| w.hold(secondary, cx));
    click_label_in(cx, handle, &row, "home-history");
    with_window(cx, handle, |w, cx| w.hold(gpui_kit::Modifiers::none(), cx));
    settle(cx, handle);
    assert_eq!(panels(cx), before + 1, "{row} opened in a new split");
    close(cx, handle, shell, lab);
}

/// The engine's job events are applied once a frame, before the Tabs draw, also while the
/// Command box shows its Search preview: the engine cancels a pending Guide or Word Study job
/// no Tab has asked for since the last poll, so a second poll in the same frame would cancel
/// them all (#390).
#[gpui_kit::test]
fn job_events_are_applied_once_a_frame_with_the_command_box_open(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_library(
        cx,
        "chrome-one-poll-a-frame",
        &[obs_engine::testing::kjv_love()],
        WINDOW,
    );
    pump(cx, handle, &shell, 20);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "love");
    typing_stops(cx, handle);
    for frame in 0..5 {
        let before = obs_ui_gpui::job_polls();
        cx.update_window(handle, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
        .unwrap();
        assert_eq!(
            obs_ui_gpui::job_polls() - before,
            1,
            "frame {frame} applied the job events more than once"
        );
    }
    close(cx, handle, shell, lab);
}

/// The Word Study case of the one poll a frame (#390): while a Word Study's header and
/// sections wait on the job queue, each frame applies the job events once, so the jobs its
/// Tab asked for are not cancelled and its sections arrive.
#[gpui_kit::test]
fn job_events_are_applied_once_a_frame_with_a_word_study_loading(cx: &mut TestAppContext) {
    let mut resources = vec![obs_engine::testing::kjv_love()];
    resources.extend(obs_engine::testing::starter_lexicon_excerpts());
    let (handle, shell, lab) = open_library(cx, "chrome-one-poll-word-study", &resources, WINDOW);
    run(
        cx,
        &shell,
        "guide.word_study",
        json!({ "strongs": "G26", "split": true }),
    );
    settle(cx, handle);
    assert!(
        cx.update(|cx| {
            let s = shell.read(cx).session();
            s.word_study.is_busy() || s.guides.is_busy()
        }),
        "the Word Study waits on its jobs"
    );
    for frame in 0..5 {
        let before = obs_ui_gpui::job_polls();
        cx.update_window(handle, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
        .unwrap();
        assert_eq!(
            obs_ui_gpui::job_polls() - before,
            1,
            "frame {frame} applied the job events more than once"
        );
    }
    for _ in 0..200 {
        if shown_texts(cx, handle)
            .iter()
            .any(|t| t == "Brief lexicon of Extended Strongs for Greek")
        {
            break;
        }
        pump(cx, handle, &shell, 1);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let shown = shown_texts(cx, handle);
    assert!(shown.iter().any(|t| t == "Lexicon entries"), "{shown:?}");
    assert!(
        shown
            .iter()
            .any(|t| t == "Brief lexicon of Extended Strongs for Greek"),
        "the Word Study's Lexicon entries never came: {shown:?}"
    );
    close(cx, handle, shell, lab);
}

/// The engine's job events are applied once a frame, before the Tabs draw, also with the
/// Library, Get Resources and the Starter library open: right after that one poll the Shell
/// loads a restored Starter library Tab's list and asks for the frames their jobs need, and
/// none of them polls again (#389 review B2).
#[gpui_kit::test]
fn job_events_are_applied_once_a_frame_with_the_library_surfaces_open(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_library(
        cx,
        "chrome-one-poll-a-frame-library",
        &[obs_engine::testing::kjv_love()],
        WINDOW,
    );
    for id in ["library.open", "library.get_resources", "library.starter"] {
        run(cx, &shell, id, json!({}));
        settle(cx, handle);
    }
    let kinds = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tabs().map(|t| t.kind.clone()).collect::<Vec<_>>()
    });
    for kind in [
        obs_engine::TabKind::Library,
        obs_engine::TabKind::GetBibles,
        obs_engine::TabKind::StarterLibrary,
    ] {
        assert!(kinds.contains(&kind), "{kind:?} not open: {kinds:?}");
    }
    for frame in 0..5 {
        let before = obs_ui_gpui::job_polls();
        cx.update_window(handle, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
        .unwrap();
        assert_eq!(
            obs_ui_gpui::job_polls() - before,
            1,
            "frame {frame} applied the job events other than once"
        );
    }
    close(cx, handle, shell, lab);
}

/// Run the Session's background jobs (Inline: the test runs them) and draw, `n` times.
fn pump(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>, n: usize) {
    for _ in 0..n {
        cx.update(|cx| shell.read(cx).session().jobs().pump(16));
        settle(cx, handle);
    }
}

/// Let the Search preview's debounce pass on the executor's clock, and draw.
fn typing_stops(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.executor()
        .advance_clock(std::time::Duration::from_secs_f64(
            obs_engine::PREVIEW_DEBOUNCE + 0.01,
        ));
    settle(cx, handle);
}

fn shows(cx: &mut TestAppContext, handle: AnyWindowHandle, text: &str) -> bool {
    shown_texts(cx, handle).iter().any(|t| t == text)
}

fn selected_row(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Option<Row> {
    cx.update(|cx| shell.read(cx).command_box().selected_row().cloned())
}

fn tab_of(
    cx: &mut TestAppContext,
    shell: &Entity<Shell>,
    kind: &TabKind,
) -> Option<obs_engine::TabId> {
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tabs().find(|t| t.kind == *kind).map(|t| t.id)
    })
}

fn click_option(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) {
    let at = option(cx, handle, label).bounds().center();
    click_at(cx, handle, at);
}

/// A key down and up with no frame drawn before it: as a key the platform sends in the frame
/// that new rows arrive in, before they are drawn.
fn press_before_drawing(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &str) {
    use gpui_kit::InputEvent as _;
    cx.update_window(handle, |_, w, cx| {
        let keystroke = gpui_kit::Keystroke::parse_with_os(key, cx.platform_info().os).unwrap();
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
    })
    .unwrap();
    settle(cx, handle);
}

fn search_query(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Option<String> {
    let tab = tab_of(cx, shell, &TabKind::Tool(obs_engine::Tool::Search))?;
    cx.update(|cx| (shell.read(cx).session().search_tab(tab)).map(|t| t.query.clone()))
}

/// Port of command_box_tests `clicking_a_suggestion_runs_it_and_esc_leaves_the_box`: Escape
/// leaves the box and closes the dropdown; `command_box.focus` selects the text left in the
/// box, so typing replaces it; a click on a suggestion runs it.
#[gpui_kit::test]
fn clicking_a_suggestion_runs_it_and_esc_leaves_the_box(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-click-suggestion");
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "zzz");
    assert!(
        shows(cx, handle, "Search for “zzz”"),
        "{:?}",
        shown_texts(cx, handle)
    );
    press(cx, handle, "escape");
    assert!(!with_window(cx, handle, |w, _| box_focused(w)));
    assert!(
        !shows(cx, handle, "Search for “zzz”"),
        "the dropdown closed"
    );

    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    assert!(with_window(cx, handle, |w, _| box_focused(w)));
    type_text(cx, handle, "pg gen 1");
    assert_eq!(
        cx.update(|cx| shell.read(cx).command_box().text(cx)),
        "pg gen 1"
    );
    let label = cx.update(|cx| {
        let cb = shell.read(cx).command_box();
        (cb.suggestions.iter())
            .find(|s| matches!(s.action, CommandBoxAction::PassageGuide(_)))
            .map(|s| s.label.clone())
            .unwrap_or_else(|| panic!("a Passage Guide suggestion: {:?}", cb.suggestions))
    });
    click_option(cx, handle, &label);
    let guide = tab_of(cx, &shell, &TabKind::Guide(obs_engine::Guide::PassageGuide))
        .expect("a Passage Guide");
    assert_eq!(focused_tab(cx, &shell), Some(guide));
    let at = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tab(guide).unwrap().history.current()
    });
    assert_eq!(at.map(|v| (v.chapter, v.verse)), Some((1, 1)), "{at:?}");
    close(cx, handle, shell, lab);
}

/// Port of command_box_tests `arrows_pick_a_suggestion_and_alt_enter_opens_a_new_tab`: ↓ and ↑
/// move the highlight, stopping at the ends; Alt+Enter goes to the reference in a new Tab of
/// the focused Bible, which joins its Link set; ↓ then Enter runs the row below (Search).
#[gpui_kit::test]
fn arrows_pick_a_suggestion_and_alt_enter_opens_a_new_tab(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-alt-enter");
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    let bsb = focused_tab(cx, &shell).unwrap();
    let bsb_tabs = |cx: &mut TestAppContext| -> Vec<obs_engine::TabId> {
        cx.update(|cx| {
            let ws = &shell.read(cx).session().workspace;
            (ws.tabs())
                .filter(|t| t.kind == TabKind::Resource("bsb".into()))
                .map(|t| t.id)
                .collect()
        })
    };
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "gen 1:3");
    let selected = |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).command_box().selected);
    let picks = cx.update(|cx| {
        let rows = &shell.read(cx).command_box().rows;
        rows.iter().filter(|r| r.is_pickable()).count()
    });
    assert_eq!(selected(cx), 0);
    press(cx, handle, "up");
    assert_eq!(selected(cx), 0, "stops at the first");
    press(cx, handle, "down");
    assert_eq!(selected(cx), 1);
    for _ in 0..picks {
        press(cx, handle, "down");
    }
    assert_eq!(selected(cx), picks - 1, "stops at the last");
    press(cx, handle, "home");
    assert_eq!(selected(cx), 0);

    // Alt+Enter: the reference in a new Tab of the focused Bible, in its Link set.
    press(cx, handle, "alt-enter");
    let tabs = bsb_tabs(cx);
    assert_eq!(tabs.len(), 2, "{tabs:?}");
    let new = tabs.into_iter().find(|t| *t != bsb).unwrap();
    assert_eq!(location(cx, &shell, new).map(|l| (l.1, l.2)), Some((1, 3)));
    let (a, b) = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        (ws.tab(new).unwrap().link, ws.tab(bsb).unwrap().link)
    });
    assert_eq!(a, b);

    // ↓ to the Search row, then Enter runs it.
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "gen 1:2");
    let search = cx.update(|cx| {
        let cb = shell.read(cx).command_box();
        let picks: Vec<&Row> = cb.rows.iter().filter(|r| r.is_pickable()).collect();
        picks
            .iter()
            .position(|r| {
                matches!(r, Row::Suggestion(i)
                    if matches!(cb.suggestions[*i].action, CommandBoxAction::Search(_)))
            })
            .expect("a Search row")
    });
    assert!(search > 0, "below the reference");
    for _ in 0..search {
        press(cx, handle, "down");
    }
    press(cx, handle, "enter");
    assert_eq!(search_query(cx, &shell).as_deref(), Some("gen 1:2"));
    close(cx, handle, shell, lab);
}

/// Port of command_box_tests `an_empty_box_lists_recent_entries_kept_across_a_restart`: the
/// entries run from the box are listed, newest first, under Recent when it is empty, after a
/// restart too; a click on one runs it again.
#[gpui_kit::test]
fn an_empty_box_lists_recent_entries_kept_across_a_restart(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-recent");
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    for text in ["gen 1:2", "gen 1:3"] {
        run(cx, &shell, "command_box.focus", json!({}));
        settle(cx, handle);
        type_text(cx, handle, text);
        press(cx, handle, "enter");
    }
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();

    // The next launch.
    let (handle, shell) = open_session(cx, support::reopen(&lab), WINDOW.0, WINDOW.1);
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    let bsb = focused_tab(cx, &shell).unwrap();
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": bsb.0, "text": "Gen 1:1" }),
    );
    settle(cx, handle);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    let newest = option(cx, handle, "gen 1:3").bounds().top();
    let older = option(cx, handle, "gen 1:2").bounds().top();
    assert!(newest < older, "newest first");
    assert!(
        shown_texts(cx, handle)
            .iter()
            .any(|t| t.starts_with("Recent")),
        "{:?}",
        shown_texts(cx, handle)
    );
    click_option(cx, handle, "gen 1:2");
    assert_eq!(location(cx, &shell, bsb).map(|l| (l.1, l.2)), Some((1, 2)));
    let recent = cx.update(|cx| shell.update(cx, |s, _| s.session_mut().command_box_recent()));
    assert_eq!(recent, ["gen 1:2", "gen 1:3"]);
    close(cx, handle, shell, lab);
}

/// Port of command_box_tests `the_hint_names_the_current_command_box_key` (#177): the box's
/// placeholder names the key the user has for it, as the platform writes it, or none once
/// cleared.
#[gpui_kit::test]
fn the_hint_names_the_current_command_box_key(cx: &mut TestAppContext) {
    use obs_ui_gpui::command_box::HINT;
    let (handle, shell, lab) = open(cx, "chrome-hint");
    // The placeholder the empty box shows.
    let placeholder = |cx: &mut TestAppContext| {
        settle(cx, handle);
        cx.update(|cx| {
            let input = shell.read(cx).command_box().input.clone().unwrap();
            input.read(cx).presentation().placeholder().to_string()
        })
    };
    let key = |k: &str| obs_engine::key_bindings::key_label(k, obs_ui_gpui::menus::key_style());
    assert_eq!(placeholder(cx), format!("{HINT} ({})", key("Ctrl+L")));
    run(
        cx,
        &shell,
        "keys.set",
        json!({ "command": "command_box.focus", "key": "Ctrl+Shift+K" }),
    );
    settle(cx, handle);
    assert_eq!(placeholder(cx), format!("{HINT} ({})", key("Ctrl+Shift+K")));
    run(
        cx,
        &shell,
        "keys.clear",
        json!({ "command": "command_box.focus" }),
    );
    settle(cx, handle);
    assert_eq!(placeholder(cx), HINT);
    close(cx, handle, shell, lab);
}

/// Port of menu_audit_tests `all_commands_run_from_the_command_box_keeps_its_list`: All
/// commands run from the Command box keeps the list it asked for: the box is not emptied after
/// it, and keeps the keyboard; typing filters the list again.
#[gpui_kit::test]
fn all_commands_run_from_the_command_box_keeps_its_list(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-commands-keep");
    run(cx, &shell, "app.commands", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "all commands");
    let first = cx.update(|cx| shell.read(cx).command_box().suggestions[0].label.clone());
    assert_eq!(first, "All commands");
    press(cx, handle, "enter");
    let (text, count) = cx.update(|cx| {
        let cb = shell.read(cx).command_box();
        (cb.text(cx), cb.suggestions.len())
    });
    assert_eq!(text, COMMANDS_PREFIX);
    assert!(with_window(cx, handle, |w, _| box_focused(w)));
    assert!(count > 60, "{count}");
    option(cx, handle, "Close Tab");
    type_text(cx, handle, "close tab");
    assert_eq!(
        cx.update(|cx| shell.read(cx).command_box().text(cx)),
        ">close tab"
    );
    assert_eq!(
        cx.update(|cx| shell.read(cx).command_box().suggestions[0].action.clone()),
        CommandBoxAction::Command("tab.close")
    );
    close(cx, handle, shell, lab);
}

/// The egui command box tests' `love_harness`: Psalms with "love" in 12 Verses (★) and a KJV
/// with "love".
fn love_library() -> Vec<obs_model::Resource> {
    vec![
        obs_engine::testing::bibles::psalms(12),
        obs_engine::testing::kjv_love(),
    ]
}

/// Port of command_box_tests `the_search_preview_shows_the_star_bibles_hits_as_you_type`
/// (#295): the ★ Bible's first five Verses show under the Search row once the typing stops,
/// with how many match and Show all; the keys reach them, Enter opens one, a click opens one,
/// and Show all opens the Search Tool.
#[gpui_kit::test]
fn the_search_preview_shows_the_star_bibles_hits_as_you_type(cx: &mut TestAppContext) {
    use obs_ui_gpui::command_box::show_all_label;
    let (handle, shell, lab) = open_library(cx, "chrome-preview", &love_library(), WINDOW);
    pump(cx, handle, &shell, 20);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "love");
    pump(cx, handle, &shell, 1);
    // Not yet: the typing may go on.
    assert!(
        !shows(cx, handle, "Psalms 119:1"),
        "{:?}",
        shown_texts(cx, handle)
    );
    typing_stops(cx, handle);
    pump(cx, handle, &shell, 2);
    for text in [
        "Search for “love”",
        "Verses in PSA · 12",
        "Psalms 119:1",
        "Psalms 119:5",
        &show_all_label(12),
    ] {
        assert!(
            shows(cx, handle, text),
            "{text}: {:?}",
            shown_texts(cx, handle)
        );
    }
    assert!(!shows(cx, handle, "Psalms 119:6"), "five only");
    let search = option(cx, handle, "Search for “love”").bounds().top();
    let first = option(cx, handle, "Psalms 119:1").bounds().top();
    assert!(search < first, "under the Search row");
    assert_eq!(
        show_all_label(1),
        "Show all 1 result in Search",
        "one result"
    );

    // The keys reach the hits: Search, then the five Verses.
    press(cx, handle, "down");
    press(cx, handle, "down");
    let Some(Row::Hit(hit)) = selected_row(cx, &shell) else {
        panic!("a Verse is highlighted: {:?}", selected_row(cx, &shell));
    };
    assert_eq!(hit.reference, "Psalms 119:2");
    press(cx, handle, "enter");
    let ps = tab_of(cx, &shell, &TabKind::Resource("psalms".into())).expect("the ★ Bible opened");
    use obs_scripture::Book::Psalms;
    assert_eq!(location(cx, &shell, ps), Some((Psalms, 119, 2)));
    assert_eq!(cx.update(|cx| shell.read(cx).command_box().text(cx)), "");
    assert!(!with_window(cx, handle, |w, _| box_focused(w)));

    // A click on a hit, then Show all.
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "love");
    typing_stops(cx, handle);
    pump(cx, handle, &shell, 2);
    click_option(cx, handle, "Psalms 119:4");
    assert_eq!(location(cx, &shell, ps), Some((Psalms, 119, 4)));
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "love");
    typing_stops(cx, handle);
    pump(cx, handle, &shell, 2);
    click_option(cx, handle, &show_all_label(12));
    assert_eq!(search_query(cx, &shell).as_deref(), Some("love"));
    close(cx, handle, shell, lab);
}

fn has_hits(cx: &mut TestAppContext, shell: &Entity<Shell>) -> bool {
    cx.update(|cx| (shell.read(cx).command_box().rows.iter()).any(|r| matches!(r, Row::Hit(_))))
}

/// Port of command_box_tests `the_search_preview_arriving_keeps_the_highlighted_row` (#295):
/// the Search preview's Verses arriving under the Search row move the highlight with the row
/// it was on, and scroll it to where it went, in a window too small to show them all; Enter
/// pressed as they arrive runs the row the user saw highlighted, not the Verse now in its
/// place.
#[gpui_kit::test]
fn the_search_preview_arriving_keeps_the_highlighted_row(cx: &mut TestAppContext) {
    let word_study_tabs = |cx: &mut TestAppContext, shell: &Entity<Shell>| {
        cx.update(|cx| {
            (shell.read(cx).session().workspace.tabs())
                .filter(|t| t.kind == TabKind::Guide(obs_engine::Guide::WordStudy))
                .count()
        })
    };
    for enter_as_they_arrive in [false, true] {
        let (handle, shell, lab) = open_library(
            cx,
            &format!("chrome-preview-arriving-{enter_as_they_arrive}"),
            &love_library(),
            (900.0, 420.0),
        );
        pump(cx, handle, &shell, 20);
        run(cx, &shell, "command_box.focus", json!({}));
        settle(cx, handle);
        type_text(cx, handle, "love");
        // Before the Verses: Search, then Word Study for the English word.
        press(cx, handle, "down");
        let word_study = selected_row(cx, &shell);
        let Some(Row::Suggestion(i)) = word_study.clone() else {
            panic!("a suggestion is highlighted: {word_study:?}");
        };
        let (action, label) = cx.update(|cx| {
            let s = &shell.read(cx).command_box().suggestions[i];
            (s.action.clone(), s.label.clone())
        });
        assert_eq!(action, CommandBoxAction::WordStudyWords("love".into()));
        assert_eq!(cx.update(|cx| shell.read(cx).command_box().selected), 1);
        // The typing stopped: the search is queued, its Verses not yet back.
        typing_stops(cx, handle);
        assert!(cx.update(|cx| shell.read(cx).session().search_preview_running()));
        assert!(!has_hits(cx, &shell));
        cx.update(|cx| shell.read(cx).session().jobs().pump(16));
        if enter_as_they_arrive {
            press_before_drawing(cx, handle, "enter");
            pump(cx, handle, &shell, 3);
            assert_eq!(word_study_tabs(cx, &shell), 1, "Word Study ran");
            let psalms = tab_of(cx, &shell, &TabKind::Resource("psalms".into()));
            assert_eq!(psalms, None, "no Verse was opened");
        } else {
            settle(cx, handle);
            assert!(has_hits(cx, &shell));
            assert_eq!(selected_row(cx, &shell), word_study);
            // Search, five Verses and Show all above it now.
            assert_eq!(cx.update(|cx| shell.read(cx).command_box().selected), 7);
            let d = dropdown_bounds(cx, handle);
            let outside = (options(cx, handle).iter()).any(|o| !contains(d, o.bounds()));
            assert!(outside, "the rows do not all fit");
            let row = option(cx, handle, &label);
            assert!(
                row.visible() && contains(d, row.bounds()),
                "the highlight in view: {:?} in {d:?}",
                row.bounds()
            );
            assert_eq!(word_study_tabs(cx, &shell), 0);
        }
        close(cx, handle, shell, lab);
    }
}

/// Port of command_box_tests `enter_on_a_search_preview_verse_opens_it_when_new_verses_replace_it`
/// (#295): a Verse highlighted under the last text's Search preview, which stays until the new
/// text's Verses arrive: Enter pressed as they replace it opens the Verse the user saw, not the
/// new Verse in its place.
#[gpui_kit::test]
fn enter_on_a_search_preview_verse_opens_it_when_new_verses_replace_it(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_library(
        cx,
        "chrome-preview-replaced",
        &[obs_engine::testing::kjv_love()],
        WINDOW,
    );
    pump(cx, handle, &shell, 20);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "love");
    typing_stops(cx, handle);
    pump(cx, handle, &shell, 2);
    assert!(
        shows(cx, handle, "Matthew 6:5"),
        "{:?}",
        shown_texts(cx, handle)
    );
    // Another text: until its search is back, the Verses for "love" stay.
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "created");
    typing_stops(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).session().search_preview_running()));
    press(cx, handle, "down");
    let Some(Row::Hit(hit)) = selected_row(cx, &shell) else {
        panic!("a Verse is highlighted: {:?}", selected_row(cx, &shell));
    };
    assert_eq!(hit.reference, "Matthew 6:5");
    // Its Verses (Genesis 1:1) arrive just before the Enter.
    cx.update(|cx| shell.read(cx).session().jobs().pump(16));
    press_before_drawing(cx, handle, "enter");
    pump(cx, handle, &shell, 3);
    let kjv =
        tab_of(cx, &shell, &TabKind::Resource("kjv-love".into())).expect("the ★ Bible opened");
    assert_eq!(
        location(cx, &shell, kjv),
        Some((obs_scripture::Book::Matthew, 6, 5))
    );
    close(cx, handle, shell, lab);
}

/// Port of command_box_tests `a_click_on_a_search_preview_verse_replaced_mid_press_opens_nothing`
/// (#295): a press on a Verse of the last text's Search preview that the new text's Verses
/// replace before the release, in a frame drawn before it or with no frame between: the click
/// opens nothing, not the new Verse drawn where the pressed one was.
#[gpui_kit::test]
fn a_click_on_a_search_preview_verse_replaced_mid_press_opens_nothing(cx: &mut TestAppContext) {
    for arrive_with_release in [false, true] {
        let (handle, shell, lab) = open_library(
            cx,
            &format!("chrome-preview-click-replaced-{arrive_with_release}"),
            &[obs_engine::testing::kjv_love()],
            WINDOW,
        );
        pump(cx, handle, &shell, 20);
        run(cx, &shell, "command_box.focus", json!({}));
        settle(cx, handle);
        type_text(cx, handle, "love");
        typing_stops(cx, handle);
        pump(cx, handle, &shell, 2);
        run(cx, &shell, "command_box.focus", json!({}));
        settle(cx, handle);
        type_text(cx, handle, "created");
        typing_stops(cx, handle);
        assert!(cx.update(|cx| shell.read(cx).session().search_preview_running()));
        let pressed = option(cx, handle, "Matthew 6:5").bounds().center();
        with_window(cx, handle, |w, cx| {
            w.pointer_move(pressed, cx);
            w.pointer_down(pressed, cx);
        });
        // The Verses for "created" arrive while the button is down.
        cx.update(|cx| shell.read(cx).session().jobs().pump(16));
        if !arrive_with_release {
            settle(cx, handle);
            let genesis = option(cx, handle, "Genesis 1:1").bounds();
            assert!(genesis.contains(&pressed), "in its place: {genesis:?}");
            assert!(
                !shows(cx, handle, "Matthew 6:5"),
                "{:?}",
                shown_texts(cx, handle)
            );
        }
        // No frame drawn before the release.
        cx.update_window(handle, |_, w, cx| w.pointer_up(pressed, cx))
            .unwrap();
        pump(cx, handle, &shell, 3);
        let opened = tab_of(cx, &shell, &TabKind::Resource("kjv-love".into()));
        assert_eq!(
            opened, None,
            "arriving with the release: {arrive_with_release}"
        );
        close(cx, handle, shell, lab);
    }
}

/// The other side of `a_click_on_a_search_preview_verse_replaced_mid_press_opens_nothing`: Show
/// all is the same row whatever its count (egui's id for it is the Search suggestion's), so a
/// click on it whose release comes with the next Verses, no frame between, still opens the
/// Search Tool on what was typed.
#[gpui_kit::test]
fn show_all_clicked_as_the_next_verses_arrive_still_opens_search(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_library(
        cx,
        "chrome-preview-show-all-arrives",
        &[obs_engine::testing::kjv_love()],
        WINDOW,
    );
    pump(cx, handle, &shell, 20);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "love");
    typing_stops(cx, handle);
    pump(cx, handle, &shell, 2);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "created");
    typing_stops(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).session().search_preview_running()));
    let at = options(cx, handle)
        .into_iter()
        .find(|e| e.label().is_some_and(|l| l.starts_with("Show all ")))
        .expect("Show all is an option")
        .bounds()
        .center();
    with_window(cx, handle, |w, cx| {
        w.pointer_move(at, cx);
        w.pointer_down(at, cx);
    });
    // The Verses for "created" (a new count) arrive while the button is down; no frame drawn
    // before the release.
    cx.update(|cx| shell.read(cx).session().jobs().pump(16));
    cx.update_window(handle, |_, w, cx| w.pointer_up(at, cx))
        .unwrap();
    pump(cx, handle, &shell, 3);
    assert_eq!(search_query(cx, &shell).as_deref(), Some("created"));
    close(cx, handle, shell, lab);
}

/// Port of command_box_tests `the_search_preview_without_a_bible_and_while_indexing` (#295):
/// without a Bible the preview offers Get Bibles; while the ★ Bible is indexed it says so and
/// fills in when the index is ready. The Search row stays in both.
#[gpui_kit::test]
fn the_search_preview_without_a_bible_and_while_indexing(cx: &mut TestAppContext) {
    use obs_ui_gpui::command_box::ADD_A_BIBLE;
    let (handle, shell, lab) = open_library(cx, "chrome-preview-no-bible", &[], WINDOW);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "love");
    typing_stops(cx, handle);
    pump(cx, handle, &shell, 3);
    assert!(shows(cx, handle, "Search for “love”"));
    click_option(cx, handle, ADD_A_BIBLE);
    let focused = cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.focused().and_then(|t| ws.tab(t)).map(|t| t.kind.clone())
    });
    assert_eq!(focused, Some(TabKind::GetBibles));
    close(cx, handle, shell, lab);

    // A library whose ★ Bible's index is being built in the background.
    let (handle, shell, lab) = open_library(
        cx,
        "chrome-preview-indexing",
        &[obs_engine::testing::bibles::psalms(12)],
        WINDOW,
    );
    assert!(cx.update(|cx| shell.read(cx).session().search.is_building()));
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "love");
    typing_stops(cx, handle);
    let indexing = "Indexing PSA… results will appear here";
    assert!(shows(cx, handle, indexing), "{:?}", shown_texts(cx, handle));
    assert!(shows(cx, handle, "Search for “love”"));
    for _ in 0..200 {
        pump(cx, handle, &shell, 1);
        if shows(cx, handle, "Psalms 119:1") {
            break;
        }
    }
    assert!(
        shows(cx, handle, "Psalms 119:1"),
        "{:?}",
        shown_texts(cx, handle)
    );
    assert!(!shows(cx, handle, indexing));
    close(cx, handle, shell, lab);
}

/// Port of home_tests `the_verse_of_the_day_opens_in_the_star_bible_not_in_another_open_bible`:
/// with only another Bible open, one click on Home's Verse of the day reads it in the ★
/// Bible, leaving the other where it was; again from Home, the ★ Bible's Tab moves there.
#[gpui_kit::test]
fn the_verse_of_the_day_opens_in_the_star_bible_not_in_another_open_bible(cx: &mut TestAppContext) {
    use obs_engine::testing::bibles::{bible, v};
    use obs_scripture::Book::Genesis;
    let today = obs_engine::PlanDate::parse("2026-11-05").unwrap();
    let votd = obs_engine::verse_of_the_day_on(today).start();
    let verses = [
        (
            v(Genesis, 1, 1),
            "In the beginning God created the heavens.",
        ),
        (v(Genesis, 1, 2), "And the earth was without form."),
        (votd, "God is our refuge and strength, a very present help."),
    ];
    let (handle, shell, lab) = open_library(
        cx,
        "chrome-votd",
        &[
            bible("star", "STAR", &verses, None, &[]),
            bible("web", "WEB", &verses, None, &[]),
        ],
        WINDOW,
    );
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().pretend_today(today)));
    run(cx, &shell, "resource.open", json!({ "id": "web" }));
    settle(cx, handle);
    let web = focused_tab(cx, &shell).unwrap();
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": web.0, "text": "Gen 1:1" }),
    );
    settle(cx, handle);
    let label = cx.update(|cx| {
        let votd = shell.read(cx).session().verse_of_the_day();
        assert_eq!(votd.bible.as_deref(), Some("star"));
        votd.label
    });
    click_label_in(cx, handle, "Home", "home-button");
    // Home previews it in the ★ Bible: its name by a star, then its text (egui's `preview`).
    let text = "God is our refuge and strength, a very present help.";
    for _ in 0..50 {
        if shows(cx, handle, text) {
            break;
        }
        settle(cx, handle);
    }
    assert!(shows(cx, handle, text), "{:?}", shown_texts(cx, handle));
    let (bible, preview) = with_window(cx, handle, |w, _| {
        let bible = texts(w)
            .into_iter()
            .find(|t| t.visible() && t.text() == "STAR")
            .expect("the ★ Bible's name");
        assert!(
            format!("{:?}", bible.path()).contains("home-votd-preview-bible"),
            "{bible:?}"
        );
        (bible.bounds(), w.find_by_label(text).bounds())
    });
    assert!(
        bible.bottom() <= preview.top(),
        "{bible:?} over {preview:?}"
    );
    click_label_in(cx, handle, &label, "home-votd");
    let star = tab_of(cx, &shell, &TabKind::Resource("star".into())).expect("the ★ Bible opened");
    let at = |cx: &mut TestAppContext, t| {
        cx.update(|cx| {
            let ws = &shell.read(cx).session().workspace;
            ws.tab(t).and_then(|t| t.history.current())
        })
    };
    assert_eq!(focused_tab(cx, &shell), Some(star));
    assert_eq!(at(cx, star), Some(votd));
    assert_eq!(at(cx, web), Some(v(Genesis, 1, 1)));

    // Again from Home, with WEB the most recent Bible Tab: the ★ Bible's Tab moves there.
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": star.0, "text": "Gen 1:2" }),
    );
    cx.update(|cx| shell.update(cx, |s, _| s.session_mut().workspace.focus(web)));
    settle(cx, handle);
    click_label_in(cx, handle, "Home", "home-button");
    click_label_in(cx, handle, &label, "home-votd");
    assert_eq!(
        tab_of(cx, &shell, &TabKind::Resource("star".into())),
        Some(star)
    );
    assert_eq!(focused_tab(cx, &shell), Some(star));
    assert_eq!(at(cx, star), Some(votd));
    assert_eq!(at(cx, web), Some(v(Genesis, 1, 1)));
    close(cx, handle, shell, lab);
}

/// The app as the macOS desktop has it (#297): the menu bar is the window's title bar.
fn mac(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (handle, shell, lab) = open(cx, name);
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.set_unified_title_bar(true);
            cx.notify();
        })
    });
    settle(cx, handle);
    (handle, shell, lab)
}

fn menu_bar_bounds(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Bounds<Pixels> {
    with_window(cx, handle, |w, _| {
        w.find_all_by_role(Role::MenuBar)
            .first()
            .expect("the menu bar is drawn")
            .bounds()
    })
}

fn app_name(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Bounds<Pixels> {
    with_window(cx, handle, |w, _| {
        texts(w)
            .into_iter()
            .find(|t| t.text() == obs_ui_gpui::menu_bar::APP_NAME)
            .expect("the app's name")
            .bounds()
    })
}

fn overlaps(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let w = a.right().min(b.right()) - a.left().max(b.left());
    let h = a.bottom().min(b.bottom()) - a.top().max(b.top());
    w > px(0.5) && h > px(0.5)
}

/// What the menu bar draws (its texts and controls) over `room`.
fn drawn_in(cx: &mut TestAppContext, handle: AnyWindowHandle, room: Bounds<Pixels>) -> Vec<String> {
    with_window(cx, handle, |w, _| {
        let in_bar =
            |path: &[gpui_kit::ElementId]| format!("{path:?}").contains("Name(\"menu-bar\")");
        let texts = texts(w)
            .into_iter()
            .filter(|t| t.visible() && in_bar(t.path()) && overlaps(t.bounds(), room))
            .map(|t| t.text().to_string());
        let controls = (w.elements().into_iter())
            .filter(|e| e.role() != Some(Role::MenuBar) && e.visible() && in_bar(e.path()))
            .filter(|e| overlaps(e.bounds(), room))
            .map(|e| format!("{:?}", e.label()));
        texts.chain(controls).collect()
    })
}

/// Port of title_bar_tests `the_menu_bar_leaves_the_traffic_lights_room_at_every_interface_size`
/// (#297): as the title bar, the menu bar leaves the traffic lights their room at every
/// Interface size; the app's name starts just after them; it is at the window's top, as tall
/// as the system's title bar or its controls, with the menus and the traffic lights centred
/// on it; the Command box is on its right, in the row.
#[gpui_kit::test]
fn the_menu_bar_leaves_the_traffic_lights_room_at_every_interface_size(cx: &mut TestAppContext) {
    use obs_ui_gpui::tokens::{TITLE_BAR_HEIGHT, inset, size::TRAFFIC_LIGHTS};
    let (handle, shell, lab) = mac(cx, "chrome-title-bar");
    for (id, z) in [("smaller", 0.9), ("default", 1.0), ("larger", 1.25)] {
        run(cx, &shell, "view.interface_size", json!({ "value": id }));
        settle(cx, handle);
        let bar = menu_bar_bounds(cx, handle);
        let tall = (TITLE_BAR_HEIGHT * z).max(TITLE_BAR_HEIGHT);
        let room = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(TRAFFIC_LIGHTS), px(tall)),
        };
        let under = drawn_in(cx, handle, room);
        assert!(under.is_empty(), "{id}: {under:?} under the traffic lights");
        // The app's name, then the menus, start just after them.
        let name = app_name(cx, handle);
        assert!(
            name.left().as_f32() >= TRAFFIC_LIGHTS - 0.5,
            "{id}: {name:?}"
        );
        assert!(
            name.left().as_f32() < TRAFFIC_LIGHTS + inset::MENU_BAR.0 * z + 1.0,
            "{id}: {name:?}"
        );
        // The menu bar is the title bar: at the window's top, as tall as the system's (or its
        // controls), its menus and the traffic lights centred on it.
        assert_eq!(bar.top(), px(0.), "{id}");
        assert!(
            (bar.size.height.as_f32() - tall).abs() <= 0.5,
            "{id}: {bar:?}"
        );
        let centre = bar.center().y.as_f32();
        let file = with_window(cx, handle, |w, _| {
            labelled_in(w, "File", "menu-File").bounds()
        });
        assert!(
            (file.center().y.as_f32() - centre).abs() < 1.5,
            "{id}: File at {file:?}"
        );
        let lights = cx
            .update(|cx| shell.read(cx).traffic_lights_at())
            .expect("put");
        assert!(
            (lights.y.as_f32() + 7.0 - centre).abs() < 0.5,
            "{id}: the traffic lights at {lights:?}, the bar's centre {centre}"
        );
        // The Command box is still on the right, in the row.
        let commands = with_window(cx, handle, |w, _| {
            labelled(w, BOX_LABEL)
                .into_iter()
                .find(|e| e.role() == Some(Role::TextInput))
                .unwrap()
                .bounds()
        });
        assert!(
            commands.top() >= bar.top() && commands.bottom() <= bar.bottom(),
            "{id}: {commands:?} in {bar:?}"
        );
        assert!(
            commands.left().as_f32() > TRAFFIC_LIGHTS,
            "{id}: {commands:?}"
        );
    }
    close(cx, handle, shell, lab);
}

/// Port of title_bar_tests `without_it_the_menu_bar_is_drawn_as_before` (#297): under the
/// system's own title bar (Linux, Windows), the menu bar starts at the window's edge, as tall
/// as its controls and margins, and leaves no room for traffic lights.
#[gpui_kit::test]
fn without_it_the_menu_bar_is_drawn_as_before(cx: &mut TestAppContext) {
    use obs_ui_gpui::tokens::{TITLE_BAR_HEIGHT, inset};
    let (handle, shell, lab) = open(cx, "chrome-no-title-bar");
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            s.set_unified_title_bar(false);
            cx.notify();
        })
    });
    settle(cx, handle);
    let name = app_name(cx, handle);
    assert!(
        (name.left().as_f32() - inset::MENU_BAR.0).abs() < 0.5,
        "{name:?}"
    );
    let bar = menu_bar_bounds(cx, handle);
    assert!(
        (bar.size.height.as_f32() - TITLE_BAR_HEIGHT).abs() < 0.5,
        "its controls and margins: {bar:?}"
    );
    close(cx, handle, shell, lab);
}

/// Port of title_bar_tests `in_full_screen_the_menu_bar_starts_at_the_left_edge` (#297): full
/// screen has no title bar, so no room for the traffic lights; out of it, the room is back.
#[gpui_kit::test]
fn in_full_screen_the_menu_bar_starts_at_the_left_edge(cx: &mut TestAppContext) {
    use obs_ui_gpui::tokens::{inset, size::TRAFFIC_LIGHTS};
    let (handle, shell, lab) = mac(cx, "chrome-full-screen");
    with_window(cx, handle, |w, _| w.toggle_fullscreen());
    settle(cx, handle);
    let name = app_name(cx, handle);
    assert!(
        (name.left().as_f32() - inset::MENU_BAR.0).abs() < 0.5,
        "{name:?}"
    );
    with_window(cx, handle, |w, _| w.toggle_fullscreen());
    settle(cx, handle);
    assert!(app_name(cx, handle).left().as_f32() >= TRAFFIC_LIGHTS - 0.5);
    close(cx, handle, shell, lab);
}

/// #387 review N4: a menu's trigger tells a screen reader whether its menu is open: the menu
/// bar's, and a submenu's in its menu.
#[gpui_kit::test]
fn a_menus_trigger_says_whether_its_menu_is_open(cx: &mut TestAppContext) {
    use obs_ui_gpui::toolbar::GRIP_LABEL;
    let (handle, shell, lab) = open(cx, "chrome-expanded-triggers");
    let expanded = |cx: &mut TestAppContext, label: &str, id: &str| {
        with_window(cx, handle, |w, _| labelled_in(w, label, id).expanded())
    };
    assert_eq!(expanded(cx, "File", "menu-File"), Some(false));
    open_menu(cx, handle, "File");
    assert_eq!(expanded(cx, "File", "menu-File"), Some(true));
    press(cx, handle, "escape");
    assert_eq!(expanded(cx, "File", "menu-File"), Some(false));

    let grip = with_window(cx, handle, |w, _| {
        labelled_in(w, GRIP_LABEL, "toolbar-grip").bounds().center()
    });
    right_click_at(cx, handle, grip);
    assert_eq!(expanded(cx, "Position", "Toolbar-sub-0"), Some(false));
    click_label_in(cx, handle, "Position", "Toolbar-sub-0");
    assert_eq!(expanded(cx, "Position", "Toolbar-sub-0"), Some(true));
    assert!(menu_items(cx, handle).contains(&"Bottom".to_string()));
    press(cx, handle, "escape");
    press(cx, handle, "escape");
    close(cx, handle, shell, lab);
}

/// #528 review: egui's grip (`toolbar_look::grip`) draws its dots in the accent while the
/// pointer is on it or it is dragged, else muted; the pointer coming onto the grip turns
/// them lapis, and leaving it turns them back.
#[gpui_kit::test]
fn the_toolbar_grips_dots_turn_lapis_under_the_pointer(cx: &mut TestAppContext) {
    use obs_ui_gpui::tokens::rgba;
    use obs_ui_gpui::toolbar::{GRIP_LABEL, observed::grip_dots};
    let (handle, shell, lab) = open(cx, "chrome-grip-hover");
    let ch = cx.update(|cx| obs_ui_gpui::theme::look(cx).chrome);
    let grip = with_window(cx, handle, |w, _| {
        labelled_in(w, GRIP_LABEL, "toolbar-grip").bounds()
    });
    let away = point(grip.right() + px(200.0), grip.bottom() + px(200.0));
    with_window(cx, handle, |w, cx| w.pointer_move(away, cx));
    settle(cx, handle);
    assert_eq!(grip_dots(), Some(rgba(ch.muted)), "away from the grip");
    with_window(cx, handle, |w, cx| w.pointer_move(grip.center(), cx));
    settle(cx, handle);
    assert_eq!(grip_dots(), Some(rgba(ch.lapis)), "the pointer on the grip");
    with_window(cx, handle, |w, cx| w.pointer_move(away, cx));
    settle(cx, handle);
    assert_eq!(grip_dots(), Some(rgba(ch.muted)), "the pointer gone again");
    close(cx, handle, shell, lab);
}

/// #387 review N3 (the egui menus' `on_disabled_hover_text`): a menu item that cannot run says
/// why when the pointer rests on it, as its description says to a screen reader.
#[gpui_kit::test]
fn a_disabled_menu_item_says_why_on_hover(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-disabled-why");
    let mut found = None;
    for m in MENUS {
        open_menu(cx, handle, m.title);
        found = with_window(cx, handle, |w, _| {
            (w.elements().into_iter())
                .find(|e| {
                    matches!(e.role(), Some(Role::MenuItem | Role::MenuItemCheckBox))
                        && e.disabled() == Some(true)
                })
                .map(|item| {
                    let why = item.description().expect("it says why").to_string();
                    (item.bounds().center(), why)
                })
        });
        if found.is_some() {
            break;
        }
        press(cx, handle, "escape");
    }
    let (at, why) = found.expect("a disabled menu item");
    with_window(cx, handle, |w, cx| w.pointer_move(at, cx));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    settle(cx, handle);
    let tips: Vec<String> = with_window(cx, handle, |w, _| {
        (w.find_all_by_role(Role::Tooltip).into_iter())
            .filter_map(|t| t.label().map(str::to_string))
            .collect()
    });
    assert!(tips.contains(&why), "{why:?} in {tips:?}");
    assert_eq!(obs_ui_gpui::menus::NOT_YET, "Not available yet");
    press(cx, handle, "escape");
    close(cx, handle, shell, lab);
}

/// Port of command_box_tests `the_dropdown_is_wider_and_taller_and_stays_in_the_window` (#295,
/// #387 review N5): the dropdown is half the window wide (at most 640 pt) and at most 60 % of
/// it tall, opens under the box with its right edge under the box's, and stays inside the
/// window, in a small window and at every Interface size.
#[gpui_kit::test]
fn the_dropdown_is_wider_and_taller_and_stays_in_the_window(cx: &mut TestAppContext) {
    for (width, size_id) in [(1600.0, "default"), (900.0, "default"), (1280.0, "larger")] {
        let (handle, shell, lab) = open_sized(cx, &format!("chrome-dropdown-{width}"), width);
        run(
            cx,
            &shell,
            "view.interface_size",
            json!({ "value": size_id }),
        );
        settle(cx, handle);
        run(cx, &shell, "app.commands", json!({}));
        settle(cx, handle);
        let field = with_window(cx, handle, |w, _| {
            labelled(w, BOX_LABEL)
                .into_iter()
                .find(|e| e.role() == Some(Role::TextInput))
                .unwrap()
                .bounds()
        });
        let d = dropdown_bounds(cx, handle);
        let (w, h) = (width, obs_ui_gpui::tokens::WINDOW_HEIGHT);
        let zoom = if size_id == "larger" { 1.25 } else { 1.0 };
        let wide = (w / 2.0).min(640.0 * zoom);
        // The list, inside the dropdown's padding.
        assert!(
            d.size.width.as_f32() <= wide && d.size.width.as_f32() > wide - 24.0 * zoom,
            "{width} {size_id}: {d:?}"
        );
        assert!(d.size.height.as_f32() <= h * 0.6 + 0.5, "{width}: {d:?}");
        assert!(d.top() >= field.bottom(), "{width}: {d:?} under {field:?}");
        // Its right edge under the box's, unless that is past the window's.
        let under = field.right().as_f32().min(w);
        assert!(
            (under - d.right().as_f32()).abs() < 16.0 * zoom,
            "{width} {size_id}: its right edge under the box's: {d:?}, {field:?}"
        );
        assert!(
            d.top() < field.bottom() + px(16.0 * zoom),
            "{width} {size_id}: just under the box: {d:?}, {field:?}"
        );
        assert!(
            d.left().as_f32() >= 0.0 && d.right().as_f32() <= w,
            "{width}: {d:?} inside the window"
        );
        close(cx, handle, shell, lab);
    }
}

/// The tooltips shown where the pointer rests at `at`.
fn tooltips_at(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    at: gpui_kit::Point<Pixels>,
) -> Vec<String> {
    with_window(cx, handle, |w, cx| w.pointer_move(at, cx));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    settle(cx, handle);
    with_window(cx, handle, |w, _| {
        (w.find_all_by_role(Role::Tooltip).into_iter())
            .filter_map(|t| t.label().map(str::to_string))
            .collect()
    })
}

/// #387 review N9 (the egui Home's hover hints): Home's places say what a click does, and that
/// a Ctrl/Cmd-click opens them in a new split.
#[gpui_kit::test]
fn homes_places_say_ctrl_or_cmd_click_opens_a_new_split(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "chrome-home-hints");
    run(cx, &shell, "resource.open", json!({ "id": "bsb" }));
    settle(cx, handle);
    let bsb = focused_tab(cx, &shell).unwrap();
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": bsb.0, "text": "Gen 1:2" }),
    );
    settle(cx, handle);
    click_label_in(cx, handle, "Home", "home-button");
    let last = cx.update(|cx| {
        let s = shell.read(cx).session();
        s.home_continue().unwrap().label.clone()
    });
    let at = with_window(cx, handle, |w, _| {
        labelled_in(w, &last, "home-continue").bounds().center()
    });
    let tips = tooltips_at(cx, handle, at);
    assert!(
        tips.iter()
            .any(|t| t == "Open it again (Ctrl/Cmd-click: in a new split)"),
        "{tips:?}"
    );
    let votd = cx.update(|cx| shell.read(cx).session().verse_of_the_day().label);
    let at = with_window(cx, handle, |w, _| {
        labelled_in(w, &votd, "home-votd").bounds().center()
    });
    let tips = tooltips_at(cx, handle, at);
    assert!(
        tips.iter()
            .any(|t| t.ends_with("(Ctrl/Cmd-click: in a new split)")),
        "{tips:?}"
    );
    close(cx, handle, shell, lab);
}

/// Where text `text` was drawn last frame, if it shows.
fn text_at(cx: &mut TestAppContext, handle: AnyWindowHandle, text: &str) -> Option<Bounds<Pixels>> {
    with_window(cx, handle, |w, _| {
        texts(w)
            .into_iter()
            .find(|t| t.visible() && t.text() == text)
            .map(|t| t.bounds())
    })
}

/// Draw until the Search preview's Verses are laid out and drawn (the layout workers lay them
/// out off the UI thread): the egui tests' `settle_verses`.
fn settle_verses(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    for _ in 0..400 {
        pump(cx, handle, shell, 1);
        let (hits, drawn) = cx.update(|cx| {
            let s = shell.read(cx);
            let hits = match s.session().search_preview() {
                obs_engine::SearchPreview::Hits(p) => p.hits.len(),
                _ => 0,
            };
            (hits, s.command_box().verses_drawn)
        });
        if hits > 0 && drawn == hits {
            settle(cx, handle);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("the Verses were never drawn");
}

/// What the dropdown drew last frame of the Search preview's Verses (the egui tests'
/// `verse_paint`): the glyphs of their text that show, with their ink, and the tints under
/// their matches, in window points.
fn verse_paint(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: &Entity<Shell>,
) -> (obs_ui_gpui::reading::observed::Glyphs, Vec<Bounds<Pixels>>) {
    let d = dropdown_bounds(cx, handle);
    let verses: Vec<String> = cx.update(|cx| match shell.read(cx).session().search_preview() {
        obs_engine::SearchPreview::Hits(p) => {
            p.hits.iter().map(|h| h.snippet.text.clone()).collect()
        }
        _ => Vec::new(),
    });
    let glyphs = (obs_ui_gpui::reading::observed::snippet_glyphs().into_iter())
        .filter(|(text, _)| verses.contains(text))
        .flat_map(|(_, g)| g)
        .filter(|(p, _)| d.contains(p))
        .collect();
    let tints = (obs_ui_gpui::reading::observed::tints().into_iter())
        .filter(|t| d.contains(&t.center()))
        .collect();
    (glyphs, tints)
}

/// Port of command_box_tests `the_search_preview_highlights_read_in_every_theme_and_page_tone`
/// (#295, #504): the Search preview's Verses are Resource text drawn by the text pipeline in
/// [`obs_ui_gpui::command_box::hit_palette`]: their ink and the tint behind their matches are
/// a pair (WCAG AA, AAA in High contrast) that also reads on the dropdown, whatever the Page
/// tone.
#[gpui_kit::test]
fn the_search_preview_highlights_read_in_every_theme_and_page_tone(cx: &mut TestAppContext) {
    use obs_reading::palette::contrast;
    let (handle, shell, lab) = open_library(cx, "chrome-hit-contrast", &love_library(), WINDOW);
    pump(cx, handle, &shell, 20);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "love");
    typing_stops(cx, handle);
    settle_verses(cx, handle, &shell);
    assert!(
        shows(cx, handle, "Psalms 119:1"),
        "{:?}",
        shown_texts(cx, handle)
    );
    let mut checked = 0;
    for theme in ["light", "dark", "high_contrast_light", "high_contrast_dark"] {
        for (_, tone, _) in obs_engine::PageTone::ALL {
            run(cx, &shell, "view.theme", json!({ "value": theme }));
            run(cx, &shell, "view.page_tone", json!({ "value": tone }));
            settle_verses(cx, handle, &shell);
            let chrome = cx.update(|cx| obs_ui_gpui::theme::look(cx).chrome);
            assert_eq!(chrome.high_contrast, theme.starts_with("high_contrast"));
            let needs = if chrome.high_contrast { 7.0 } else { 4.5 };
            let palette = obs_ui_gpui::command_box::hit_palette(&chrome);
            let (glyphs, tints) = verse_paint(cx, handle, &shell);
            assert!(tints.len() >= 5, "{theme}, {tone}: the matches are tinted");
            assert!(!glyphs.is_empty(), "{theme}, {tone}: no Verse text");
            for (glyph, ink) in &glyphs {
                assert_eq!(*ink, palette.ink, "{theme}, {tone}: {glyph:?}");
            }
            let marked = (glyphs.iter())
                .filter(|(g, _)| tints.iter().any(|t| t.contains(g)))
                .count();
            assert!(
                marked >= 5 * 4,
                "{theme}, {tone}: \"love\" on its tint: {marked}"
            );
            // The tint, and the dropdown's fill (egui's popover is the field colour; GPUI's
            // floating frames are the surface's).
            for (on, background) in [
                ("tint", palette.search_hit),
                ("field", chrome.field),
                ("surface", chrome.surface),
            ] {
                let ratio = contrast(palette.ink, background);
                assert!(
                    ratio >= needs,
                    "{theme}, {tone}: {:?} on the {on} {background:?} is {ratio:.2}:1",
                    palette.ink
                );
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 4 * obs_engine::PageTone::ALL.len());
    close(cx, handle, shell, lab);
}

/// Port of command_box_tests `a_right_to_left_bibles_hits_are_laid_out_from_the_right` (#295,
/// #504): a Search preview Verse is Resource text (ADR 0004), drawn by the text pipeline and
/// never as chrome text, and a right-to-left Bible's laid out from the right: in a Hebrew Verse
/// that begins with the Latin "love", the tinted "love" is at the right end of the line and
/// the Hebrew to its left. A left-to-right Bible's Verses start at the left.
#[gpui_kit::test]
fn a_right_to_left_bibles_hits_are_laid_out_from_the_right(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open_library(
        cx,
        "chrome-preview-rtl",
        &[
            obs_engine::testing::bibles::hebrew_love(),
            obs_engine::testing::bibles::psalms(12),
        ],
        WINDOW,
    );
    pump(cx, handle, &shell, 20);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "love");
    typing_stops(cx, handle);
    settle_verses(cx, handle, &shell);
    assert!(
        shown_texts(cx, handle)
            .iter()
            .any(|t| t.starts_with("Verses in HEB")),
        "{:?}",
        shown_texts(cx, handle)
    );
    assert!(
        !shown_texts(cx, handle)
            .iter()
            .any(|t| t.contains('\u{05d0}') || t.contains("love \u{05d1}")),
        "no Verse text as chrome text: {:?}",
        shown_texts(cx, handle)
    );
    let d = dropdown_bounds(cx, handle);
    let reference = text_at(cx, handle, "Genesis 1:1").expect("the first Verse");
    let next = text_at(cx, handle, "Genesis 1:2").expect("the second Verse");
    let (glyphs, tints) = verse_paint(cx, handle, &shell);
    let line = |y: Pixels| y > reference.bottom() && y < next.top();
    let glyphs: Vec<Point<Pixels>> = glyphs
        .iter()
        .map(|(g, _)| *g)
        .filter(|g| line(g.y))
        .collect();
    let tint = tints
        .iter()
        .find(|t| line(t.center().y))
        .copied()
        .expect("\"love\" is tinted");
    let (marked, hebrew): (Vec<Point<Pixels>>, Vec<Point<Pixels>>) =
        glyphs.iter().partition(|g| tint.contains(g));
    assert_eq!(marked.len(), 4, "l o v e: {marked:?}");
    assert!(hebrew.len() >= 10, "{hebrew:?}");
    let right = tint.right();
    let left = glyphs
        .iter()
        .map(|g| g.x)
        .fold(px(f32::MAX), |a, b| a.min(b));
    let row = px(obs_ui_gpui::tokens::size::ROW);
    assert!(
        d.right() - right < row * 2.0,
        "flush right: {right:?} in {d:?}"
    );
    assert!(
        left > d.center().x,
        "a short line, not from the left: {left:?} in {d:?}"
    );
    for g in &hebrew {
        assert!(
            g.x <= tint.left() + px(1.0),
            "the Hebrew left of \"love\": {g:?} {tint:?}"
        );
    }

    // A left-to-right Bible's Verses start at the left.
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.session_mut()
                .library
                .set_preferred_order(["psalms", "heb-love"].map(String::from).to_vec())
        })
    });
    press(cx, handle, "escape");
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "law");
    typing_stops(cx, handle);
    settle_verses(cx, handle, &shell);
    assert!(
        shown_texts(cx, handle)
            .iter()
            .any(|t| t.starts_with("Verses in PSA")),
        "{:?}",
        shown_texts(cx, handle)
    );
    let d = dropdown_bounds(cx, handle);
    let (glyphs, _) = verse_paint(cx, handle, &shell);
    let left = glyphs
        .iter()
        .map(|(g, _)| g.x)
        .fold(px(f32::MAX), |a, b| a.min(b));
    assert!(left - d.left() < row * 2.0, "flush left: {left:?} in {d:?}");
    close(cx, handle, shell, lab);
}

/// #507 review, the egui `paint_hit`: a right-to-left Verse's text starts after the room for
/// "…" at its left, its placeholder bar there too, an x-height bar (egui's `text_placeholder`)
/// until the text is laid out; and the line ends inside the row's padding, the dropdown's border
/// off its room.
#[gpui_kit::test]
fn a_right_to_left_verses_placeholder_and_text_keep_eguis_room(cx: &mut TestAppContext) {
    use obs_ui_gpui::tokens::{scale, size, space, text};
    let (handle, shell, lab) = open_library(
        cx,
        "chrome-preview-rtl-room",
        &[
            obs_engine::testing::bibles::hebrew_love(),
            obs_engine::testing::bibles::psalms(12),
        ],
        WINDOW,
    );
    pump(cx, handle, &shell, 20);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    obs_ui_gpui::command_box::observed::take_placeholders();
    type_text(cx, handle, "love");
    typing_stops(cx, handle);
    settle_verses(cx, handle, &shell);
    let bars = obs_ui_gpui::command_box::observed::take_placeholders();
    let reference = text_at(cx, handle, "Genesis 1:1").expect("the first Verse");
    let next = text_at(cx, handle, "Genesis 1:2").expect("the second Verse");
    let bar = (bars.iter())
        .find(|b| b.top() > reference.bottom() && b.bottom() < next.top())
        .copied()
        .unwrap_or_else(|| panic!("a placeholder under Genesis 1:1: {bars:?}"));
    let room = f32::from(bar.left() - reference.left());
    assert!(
        room > space::XS && room < 3.0 * text::BODY,
        "the bar starts after the room for \"…\": {bar:?}, the reference at {reference:?}"
    );
    assert!(
        f32::from(bar.size.width) <= size::POPOVER_TEXT + 0.5,
        "{bar:?}"
    );
    let line = text::BODY * cx.update(|cx| shell.read(cx).session().text.line_spacing);
    assert!(
        (f32::from(bar.size.height) - line * scale::PLACEHOLDER_HEIGHT).abs() < 0.5,
        "an x-height bar: {bar:?}, the line {line}"
    );
    // The line laid out from the right ends at the row's padding (the list is inside the
    // dropdown's border and padding, which its text room takes off too).
    let d = dropdown_bounds(cx, handle);
    let (_, tints) = verse_paint(cx, handle, &shell);
    let tint = (tints.iter())
        .find(|t| t.center().y > reference.bottom() && t.center().y < next.top())
        .copied()
        .expect("\"love\" is tinted");
    let padding = f32::from(d.right() - tint.right());
    assert!(
        padding >= space::M - 0.5,
        "{padding} from the list's right: {tint:?} in {d:?}"
    );
    close(cx, handle, shell, lab);
}

/// Port of command_box_tests `a_cut_hit_is_shown_whole_on_hover_through_the_text_pipeline`
/// (#295, #504): a Verse too long for its row shows its first line ended with "…"; hovering it
/// shows the whole Verse, drawn by the text pipeline too.
#[gpui_kit::test]
fn a_cut_hit_is_shown_whole_on_hover_through_the_text_pipeline(cx: &mut TestAppContext) {
    use obs_engine::testing::bibles::{bible, v};
    use obs_scripture::Book;
    let long = "Blessed are the undefiled in the way, who walk in the law of the LORD, who love it \
                and keep his testimonies, and that seek him with the whole heart, all the day long, \
                every morning and every evening, in the house and by the way, love without end.";
    let verses = [(v(Book::Psalms, 119, 1), long)];
    let (handle, shell, lab) = open_library(
        cx,
        "chrome-preview-cut",
        &[bible("long", "LNG", &verses, None, &[])],
        WINDOW,
    );
    pump(cx, handle, &shell, 20);
    run(cx, &shell, "command_box.focus", json!({}));
    settle(cx, handle);
    type_text(cx, handle, "love");
    typing_stops(cx, handle);
    settle_verses(cx, handle, &shell);
    let reference = text_at(cx, handle, "Psalms 119:1").expect("the Verse");
    let dots = with_window(cx, handle, |w, _| {
        texts(w)
            .into_iter()
            .filter(|t| t.visible() && t.text() == "…")
            .map(|t| t.bounds())
            .collect::<Vec<_>>()
    });
    let row = px(obs_ui_gpui::tokens::size::ROW);
    assert!(
        dots.iter()
            .any(|b| b.top() >= reference.bottom() - px(1.0) && b.top() < reference.bottom() + row),
        "the line ends with \"…\": {:?}",
        shown_texts(cx, handle)
    );
    let shown_in_row = verse_paint(cx, handle, &shell).0.len();
    // Hover the row: its tooltip shows the whole Verse through the pipeline.
    with_window(cx, handle, |w, cx| w.pointer_move(reference.center(), cx));
    let mut whole = 0;
    for _ in 0..120 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(100));
        settle(cx, handle);
        whole = (obs_ui_gpui::reading::observed::snippet_glyphs().into_iter())
            .filter(|(text, _)| text == long)
            .map(|(_, g)| g.len())
            .sum::<usize>()
            .saturating_sub(shown_in_row);
        if whole > shown_in_row {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(
        whole > shown_in_row,
        "the whole Verse ({whole} more glyphs) beyond the row's {shown_in_row}"
    );
    assert!(
        !shown_texts(cx, handle)
            .iter()
            .any(|t| t.contains("undefiled")),
        "not as chrome text: {:?}",
        shown_texts(cx, handle)
    );
    close(cx, handle, shell, lab);
}
