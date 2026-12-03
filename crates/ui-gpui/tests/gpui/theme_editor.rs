//! The Theme editor (#224) on GPUI (#396), on GPUI's TestPlatform: the egui
//! `theme_editor_tests.rs`, by the same names. It opens from Settings, starts from a built-in
//! theme, changes a colour role from its hex field with the whole window as the live preview,
//! warns as soon as a colour does not read, and exports and imports the Custom theme as its
//! file dialogs would, across a restart. Driven from the keyboard, as the egui tests are.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};
use obs_engine::{CustomTheme, Theme, ThemeRole};
use obs_ui_gpui::Shell;
use obs_ui_gpui::theme_editor::PREVIEW;
use obs_ui_gpui::tokens::{self, Chrome};
use serde_json::json;
use support::windows::*;

/// Open the Theme editor from the Settings Tab's Theme editor button, found by its search.
fn open_from_settings(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    press(cx, handle, "secondary-,");
    type_text(cx, handle, "theme editor");
    let label = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .commands()
            .get("view.theme_editor")
            .unwrap()
            .label
            .to_string()
    });
    click_label(cx, handle, &label);
    assert!(
        cx.update(|cx| shell.read(cx).theme_editor().is_some()),
        "{:?}",
        all_shown(cx, handle)
    );
}

/// Press Tab until the control named `name` has the keyboard.
fn tab_to(cx: &mut TestAppContext, handle: AnyWindowHandle, name: &str) {
    for _ in 0..80 {
        if focused_label(cx, handle).as_deref() == Some(name) {
            return;
        }
        press(cx, handle, "tab");
    }
    panic!(
        "Tab never reached {name:?}: {:?}",
        focused_label(cx, handle)
    );
}

/// Type `text` into the hex field named `name`, replacing what it shows, and press Enter.
fn type_hex(cx: &mut TestAppContext, handle: AnyWindowHandle, name: &str, text: &str) {
    tab_to(cx, handle, name);
    press(cx, handle, "secondary-a");
    type_text(cx, handle, text);
    press(cx, handle, "enter");
}

/// Press the Theme editor's Start from button for theme `label`.
fn start_from(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) {
    tab_to(cx, handle, &format!("Start from {label}"));
    press(cx, handle, "enter");
}

/// Press the button named `name` from the keyboard.
fn press_named(cx: &mut TestAppContext, handle: AnyWindowHandle, name: &str) {
    tab_to(cx, handle, name);
    press(cx, handle, "enter");
}

fn warnings(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<String> {
    all_shown(cx, handle)
        .into_iter()
        .filter(|t| t.starts_with("Low contrast: "))
        .collect()
}

fn chrome(cx: &mut TestAppContext) -> Chrome {
    cx.update(|cx| obs_ui_gpui::theme::look(cx).chrome)
}

fn custom(cx: &mut TestAppContext, shell: &Entity<Shell>) -> CustomTheme {
    cx.update(|cx| shell.read(cx).session().custom_theme.clone())
}

fn theme(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Theme {
    cx.update(|cx| shell.read(cx).session().appearance.theme)
}

/// Start from High contrast dark, then change the Text colour in its hex field: the Custom
/// theme becomes the Theme and the whole window draws in it on the next frame; a colour that
/// does not read is warned of at once, with its ratio and what it needs (AAA, as the base is
/// High contrast); Reset puts the base's colour back and the warnings go.
#[gpui_kit::test]
fn the_editor_previews_live_and_warns_as_the_user_edits(cx: &mut TestAppContext) {
    let (handle, shell, lab) = open(cx, "theme-live");
    open_from_settings(cx, handle, &shell);
    assert_eq!(theme(cx, &shell), Theme::System);
    assert!(shows(cx, handle, "Your Theme is not the Custom theme now."));
    assert!(
        shows(
            cx,
            handle,
            "Contrast: every text colour reads at WCAG AA on every background."
        ),
        "{:?}",
        all_shown(cx, handle)
    );

    start_from(cx, handle, "High contrast dark");
    assert_eq!(theme(cx, &shell), Theme::Custom);
    assert_eq!(chrome(cx), tokens::HIGH_CONTRAST_DARK, "used at once");
    assert!(shows(
        cx,
        handle,
        "Contrast: every text colour reads at WCAG AAA on every background."
    ));

    type_hex(cx, handle, "Text hex colour", "#5a5a5a");
    let ink = obs_engine::Rgb::new(0x5a, 0x5a, 0x5a);
    assert_eq!(custom(cx, &shell).colors[&ThemeRole::Ink], ink);
    assert_eq!(chrome(cx).ink, ink, "the whole window is the preview");
    let shown = warnings(cx, handle);
    assert!(
        shown.iter().any(
            |w| w.starts_with("Low contrast: Text on Window background:")
                && w.ends_with("needs 7.0:1")
        ),
        "{shown:?}"
    );
    assert!(
        all_shown(cx, handle)
            .iter()
            .any(|t| t.starts_with("Contrast warnings (") && t.ends_with("WCAG AAA")),
        "{:?}",
        all_shown(cx, handle)
    );

    // The Text row's Reset.
    press_named(cx, handle, "Reset Text");
    assert!(custom(cx, &shell).colors.is_empty());
    assert_eq!(chrome(cx), tokens::HIGH_CONTRAST_DARK);
    assert!(
        warnings(cx, handle).is_empty(),
        "{:?}",
        warnings(cx, handle)
    );

    // The preview is a named picture.
    let picture = with_window(cx, handle, |w, _| {
        use support::Driver as _;
        w.elements()
            .into_iter()
            .any(|e| e.role() == Some(gpui_kit::Role::Image) && e.label() == Some(PREVIEW))
    });
    assert!(picture);
    close(cx, handle, shell, lab);
}

/// Acceptance (#224): a custom theme round-trips through export and import, and survives a
/// restart. Made in the window, exported and imported as its file dialogs would, then the app
/// is launched again on the same User database and draws the same chrome.
#[gpui_kit::test]
fn a_custom_theme_round_trips_through_export_and_import_and_survives_a_restart(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(cx, "theme-round-trip");
    let file = lab.root.join("custom.theme.json");
    open_from_settings(cx, handle, &shell);
    start_from(cx, handle, "Dark");
    type_hex(cx, handle, "Window background hex colour", "#10141c");
    type_hex(
        cx,
        handle,
        "Links, focus and Link set A hex colour",
        "#9cc4ff",
    );
    let made = custom(cx, &shell);
    let drawn = chrome(cx);
    assert_eq!(made.base, Theme::Dark);
    assert_eq!(made.colors.len(), 2);
    assert_eq!(drawn.shell, obs_engine::Rgb::new(0x10, 0x14, 0x1c));

    let editor = cx.update(|cx| shell.read(cx).theme_editor().cloned().unwrap());
    editor.update(cx, |e, cx| e.theme_file_chosen(true, &file, cx));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"base\": \"dark\""), "{text}");
    assert!(text.contains("\"shell\": \"#10141c\""), "{text}");

    // Somewhere else entirely (replacing the changed colours, as asked), then the file back.
    start_from(cx, handle, "Light");
    assert_eq!(custom(cx, &shell), made, "asked first");
    press_named(cx, handle, "Replace");
    assert_eq!(custom(cx, &shell).base, Theme::Light);
    run(cx, &shell, "view.theme", json!({ "value": "light" }));
    settle(cx, handle);
    assert_eq!(chrome(cx), tokens::LIGHT);
    editor.update(cx, |e, cx| e.theme_file_chosen(false, &file, cx));
    settle(cx, handle);
    assert_eq!(custom(cx, &shell), made);
    assert_eq!(theme(cx, &shell), Theme::Custom);
    assert_eq!(chrome(cx), drawn);
    drop(editor);
    close_window(cx, handle, shell);

    let (handle, shell) = reopen(cx, &lab);
    assert_eq!(custom(cx, &shell), made, "after a restart");
    assert_eq!(theme(cx, &shell), Theme::Custom);
    assert_eq!(chrome(cx), drawn, "drawn in it after a restart");
    close(cx, handle, shell, lab);
}

/// Start from never throws changed colours away unasked: with some changed it asks, and Keep
/// my colours keeps them; with none changed it starts at once. Escape in a hex field drops
/// what was typed rather than applying it.
#[gpui_kit::test]
fn start_from_asks_before_replacing_changed_colours_and_escape_cancels_a_hex_field(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = open(cx, "theme-start-from");
    open_from_settings(cx, handle, &shell);
    start_from(cx, handle, "Dark");
    assert_eq!(custom(cx, &shell).base, Theme::Dark);
    type_hex(cx, handle, "Text hex colour", "#e0e0e0");
    let made = custom(cx, &shell);
    assert_eq!(made.colors.len(), 1);

    start_from(cx, handle, "Light");
    assert_eq!(custom(cx, &shell), made, "asked first");
    assert!(
        shows(
            cx,
            handle,
            "Start from Light? Your 1 changed colour will be lost."
        ),
        "{:?}",
        all_shown(cx, handle)
    );
    press_named(cx, handle, "Keep my colours");
    assert_eq!(custom(cx, &shell), made);
    assert!(
        !all_shown(cx, handle)
            .iter()
            .any(|t| t.starts_with("Start from Light?"))
    );

    // Typed, then Escape: nothing applied (and the window closes, as Escape does).
    tab_to(cx, handle, "Window background hex colour");
    press(cx, handle, "secondary-a");
    type_text(cx, handle, "#ff0000");
    press(cx, handle, "escape");
    assert_eq!(custom(cx, &shell), made, "Escape cancels");
    assert!(cx.update(|cx| shell.read(cx).theme_editor().is_none()));

    open_from_settings(cx, handle, &shell);
    press_named(cx, handle, "Reset Text");
    assert!(custom(cx, &shell).colors.is_empty());
    start_from(cx, handle, "Light");
    assert_eq!(custom(cx, &shell), CustomTheme::default());
    assert!(
        !all_shown(cx, handle)
            .iter()
            .any(|t| t.starts_with("Start from Light?")),
        "none changed: not asked"
    );
    close(cx, handle, shell, lab);
}
