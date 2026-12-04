//! macOS's application menu, as egui has it: eframe opens its window through winit, which
//! gives the app winit's default application menu (`winit` `platform_impl/macos/menu.rs`):
//! Services, Hide (Cmd+H), Hide Others (Cmd+Option+H), Show All and Quit (Cmd+Q). winit's About
//! item (macOS's standard About panel) is left out: Help → About is the app's own. Windows and
//! Linux get none, as in egui: closing the main window quits there (Alt+F4 is the window
//! manager's).
//!
//! GPUI builds the menu only through `set_menus`, and GPUI Kit leaves Cmd+Q unbound for the
//! application, so both are set here. Quit saves a Note being written first, or the app stays
//! (#395), as closing the main window does.

use gpui_kit::{App, KeyBinding, Menu, MenuItem, SystemMenuType, WeakEntity};

use crate::{APP_TITLE, Shell};

gpui_kit::actions!(
    app_menu,
    [
        /// Quit the app (Cmd+Q).
        Quit,
        /// Hide the app (Cmd+H).
        Hide,
        /// Hide the other apps (Cmd+Option+H).
        HideOthers,
        /// Show every app again.
        ShowAll,
    ]
);

/// On macOS, set the application menu and its keys, and what Hide, Hide Others and Show All
/// do. Run once, from [`crate::install`].
pub fn install(cx: &mut App) {
    if !cx.platform_info().is_mac() {
        return;
    }
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
    ]);
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.set_menus([Menu::new(APP_TITLE).items([
        MenuItem::os_submenu("Services", SystemMenuType::Services),
        MenuItem::action(format!("Hide {APP_TITLE}"), Hide),
        MenuItem::action("Hide Others", HideOthers),
        MenuItem::action("Show All", ShowAll),
        MenuItem::separator(),
        MenuItem::action(format!("Quit {APP_TITLE}"), Quit),
    ])]);
}

/// Quit (from the menu or Cmd+Q) runs on `shell`, the main window's: a Note being written is
/// saved first, or the app stays (#395); then the app quits, which writes the Last session
/// (`on_app_quit`).
pub(crate) fn quit_with(shell: WeakEntity<Shell>, cx: &mut App) {
    cx.on_action(move |_: &Quit, cx| {
        let quits = shell
            .update(cx, |s, cx| {
                if !s.may_close(cx) {
                    return false;
                }
                s.quit_requested = true;
                true
            })
            .unwrap_or(true);
        if quits {
            cx.quit();
        }
    });
}
