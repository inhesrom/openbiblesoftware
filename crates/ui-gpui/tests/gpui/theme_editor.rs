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
use support::Driver as _;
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

// egui's colour picker beside each hex field (#504): egui's tests drive the hex fields only, so
// these are the GPUI checks of its `color_edit_button_srgb`.

/// Where the element named `name` was drawn last frame.
fn bounds_of(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    name: &str,
) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    with_window(cx, handle, |w, _| w.find_by_label(name).bounds())
}

/// The accessible value of the element named `name`.
fn value_of(cx: &mut TestAppContext, handle: AnyWindowHandle, name: &str) -> Option<String> {
    with_window(cx, handle, |w, _| {
        w.find_by_label(name).value().map(str::to_string)
    })
}

/// Press at `from`, then move the button held through `through`, drawing after each, and let
/// go at the last unless `hold`.
fn press_through(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    from: gpui_kit::Point<gpui_kit::Pixels>,
    through: &[gpui_kit::Point<gpui_kit::Pixels>],
    hold: bool,
) {
    use gpui_kit::{InputEvent as _, MouseButton, MouseMoveEvent, MouseUpEvent};
    with_window(cx, handle, |window, cx| {
        window.pointer_move(from, cx);
        window.pointer_down(from, cx);
        for &p in through {
            window.dispatch_event(
                MouseMoveEvent {
                    position: p,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: gpui_kit::Modifiers::default(),
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
        }
        if !hold {
            let at = through.last().copied().unwrap_or(from);
            window.dispatch_event(
                MouseUpEvent {
                    button: MouseButton::Left,
                    position: at,
                    modifiers: gpui_kit::Modifiers::default(),
                    click_count: 1,
                }
                .to_platform_input(),
                cx,
            );
        }
    });
    settle(cx, handle);
}

fn let_go(cx: &mut TestAppContext, handle: AnyWindowHandle, at: gpui_kit::Point<gpui_kit::Pixels>) {
    with_window(cx, handle, |window, cx| window.pointer_up(at, cx));
    settle(cx, handle);
}

/// The Custom theme as the User database has it (the app opened again over it).
fn saved(cx: &mut TestAppContext, lab: &support::Lab) -> CustomTheme {
    let (h2, s2) = reopen(cx, lab);
    let saved = custom(cx, &s2);
    close_window(cx, h2, s2);
    saved
}

/// #504: each colour role has egui's colour button (a `ColorWell` named for the role, its value
/// as egui writes it) beside its hex field. Enter opens egui's picker, the keyboard on its first
/// control: the 0–255 / 0–1 switch, Copy, the R, G and B values, the colour picked, the
/// saturation and value square and the hue strip. Esc closes it, the keyboard back on the
/// button, and leaves the window open; the colour is as it was.
#[gpui_kit::test]
fn a_colour_button_opens_eguis_picker_and_esc_closes_it(cx: &mut TestAppContext) {
    use obs_ui_gpui::colour_picker::{COPY, HUE, SATURATION_VALUE};
    let (handle, shell, lab) = open(cx, "theme-picker-keys");
    open_from_settings(cx, handle, &shell);
    start_from(cx, handle, "Light");
    tab_to(cx, handle, "Text colour");
    // Light's ink, #202629.
    assert_eq!(
        value_of(cx, handle, "Text colour").as_deref(),
        Some("#202629ff")
    );
    let role = with_window(cx, handle, |w, _| w.find_by_label("Text colour").role());
    assert_eq!(role, Some(gpui_kit::Role::ColorWell));
    press(cx, handle, "enter");
    assert_eq!(focused_label(cx, handle).as_deref(), Some("U8"));
    for name in [COPY, "R value", "G value", "B value", SATURATION_VALUE, HUE] {
        assert!(
            with_window(cx, handle, |w, _| w.find_by_label(name).visible()),
            "{name} in the picker"
        );
    }
    assert_eq!(value_of(cx, handle, "R value").as_deref(), Some("R 32"));
    assert_eq!(value_of(cx, handle, "B value").as_deref(), Some("B 41"));
    // ↓ moves through the popup's controls, as through a menu's.
    press(cx, handle, "down");
    assert_eq!(focused_label(cx, handle).as_deref(), Some(COPY));
    press(cx, handle, "escape");
    assert!(!shows(cx, handle, "R 32"), "the picker closed");
    assert_eq!(focused_label(cx, handle).as_deref(), Some("Text colour"));
    assert!(
        cx.update(|cx| shell.read(cx).theme_editor().is_some()),
        "the window stays"
    );
    assert_eq!(custom(cx, &shell).colors.get(&ThemeRole::Ink), None);
    close(cx, handle, shell, lab);
}

/// #504: dragging in the square shows the colour at once, in the whole window, without saving
/// it; letting go saves it (egui's `save_dragged_color`). The hue strip changes a grey's hue
/// without changing the grey, and the square then picks in that hue (egui's colour cache).
#[gpui_kit::test]
fn the_picker_previews_a_drag_live_and_saves_it_when_let_go(cx: &mut TestAppContext) {
    use obs_engine::Rgb;
    use obs_ui_gpui::colour_picker::{HUE, SATURATION_VALUE};
    let (handle, shell, lab) = open(cx, "theme-picker-drag");
    open_from_settings(cx, handle, &shell);
    start_from(cx, handle, "Light");
    type_hex(cx, handle, "Text hex colour", "#808080");
    let grey = Rgb::new(0x80, 0x80, 0x80);
    assert_eq!(custom(cx, &shell).colors[&ThemeRole::Ink], grey);
    click_label(cx, handle, "Text colour");
    let strip = bounds_of(cx, handle, HUE);
    // Half way along the strip: cyan's hue. The grey stays grey.
    let half = gpui_kit::point(strip.center().x, strip.center().y);
    press_through(cx, handle, half, &[half], false);
    assert_eq!(custom(cx, &shell).colors[&ThemeRole::Ink], grey);
    // The square's top right corner: full saturation and value, in that hue, held.
    let square = bounds_of(cx, handle, SATURATION_VALUE);
    let corner = gpui_kit::point(
        square.right() - gpui_kit::px(1.0),
        square.top() + gpui_kit::px(1.0),
    );
    let past = gpui_kit::point(
        square.right() + gpui_kit::px(40.0),
        square.top() - gpui_kit::px(40.0),
    );
    press_through(cx, handle, square.center(), &[corner, past], true);
    let cyan = Rgb::new(0, 255, 255);
    assert_eq!(
        custom(cx, &shell).colors[&ThemeRole::Ink],
        cyan,
        "dragged past the corner"
    );
    assert_eq!(chrome(cx).ink, cyan, "the whole window is the preview");
    assert_eq!(
        saved(cx, &lab).colors[&ThemeRole::Ink],
        grey,
        "not saved while held"
    );
    let_go(cx, handle, past);
    assert_eq!(
        saved(cx, &lab).colors[&ThemeRole::Ink],
        cyan,
        "saved when let go"
    );
    close(cx, handle, shell, lab);
}

/// #507 review: Esc closing the picker while its square is held does not lose the colour: it
/// stays shown, unsaved, and letting the pointer go saves it (egui's `dragging`, saved at the
/// first frame the pointer is up whether or not the picker is still open).
#[gpui_kit::test]
fn a_drag_the_picker_closed_on_is_saved_when_let_go(cx: &mut TestAppContext) {
    use obs_engine::Rgb;
    use obs_ui_gpui::colour_picker::SATURATION_VALUE;
    let (handle, shell, lab) = open(cx, "theme-picker-drag-closed");
    open_from_settings(cx, handle, &shell);
    start_from(cx, handle, "Light");
    type_hex(cx, handle, "Text hex colour", "#c90000");
    let red = Rgb::new(0xc9, 0, 0);
    click_label(cx, handle, "Text colour");
    let square = bounds_of(cx, handle, SATURATION_VALUE);
    let corner = gpui_kit::point(
        square.right() + gpui_kit::px(40.0),
        square.top() - gpui_kit::px(40.0),
    );
    press_through(cx, handle, square.center(), &[corner], true);
    let bright = Rgb::new(255, 0, 0);
    assert_eq!(custom(cx, &shell).colors[&ThemeRole::Ink], bright);
    press(cx, handle, "escape");
    assert!(
        !with_window(cx, handle, |w, _| (w.elements().iter())
            .any(|e| e.label() == Some(SATURATION_VALUE))),
        "the picker closed"
    );
    assert!(cx.update(|cx| shell.read(cx).theme_editor().is_some()));
    assert_eq!(
        custom(cx, &shell).colors[&ThemeRole::Ink],
        bright,
        "still shown"
    );
    assert_eq!(
        saved(cx, &lab).colors[&ThemeRole::Ink],
        red,
        "not saved while held"
    );
    let_go(cx, handle, corner);
    assert_eq!(
        saved(cx, &lab).colors[&ThemeRole::Ink],
        bright,
        "saved when let go"
    );
    close(cx, handle, shell, lab);
}

/// #508 review: the Theme editor itself closed (a second Esc) while the picker's square is
/// held does not lose the colour either: letting the pointer go saves it, as egui saves the
/// dragged colour before it asks whether the editor is open.
#[gpui_kit::test]
fn a_drag_the_theme_editor_closed_on_is_saved_when_let_go(cx: &mut TestAppContext) {
    use obs_engine::Rgb;
    use obs_ui_gpui::colour_picker::SATURATION_VALUE;
    let (handle, shell, lab) = open(cx, "theme-editor-drag-closed");
    open_from_settings(cx, handle, &shell);
    start_from(cx, handle, "Light");
    type_hex(cx, handle, "Text hex colour", "#c90000");
    let red = Rgb::new(0xc9, 0, 0);
    click_label(cx, handle, "Text colour");
    let square = bounds_of(cx, handle, SATURATION_VALUE);
    let corner = gpui_kit::point(
        square.right() + gpui_kit::px(40.0),
        square.top() - gpui_kit::px(40.0),
    );
    press_through(cx, handle, square.center(), &[corner], true);
    let bright = Rgb::new(255, 0, 0);
    press(cx, handle, "escape");
    assert!(cx.update(|cx| shell.read(cx).theme_editor().is_some()));
    press(cx, handle, "escape");
    assert!(
        cx.update(|cx| shell.read(cx).theme_editor().is_none()),
        "the Theme editor closed"
    );
    assert_eq!(
        custom(cx, &shell).colors[&ThemeRole::Ink],
        bright,
        "still shown"
    );
    assert_eq!(
        saved(cx, &lab).colors[&ThemeRole::Ink],
        red,
        "not saved while held"
    );
    let_go(cx, handle, corner);
    assert_eq!(
        saved(cx, &lab).colors[&ThemeRole::Ink],
        bright,
        "saved when let go"
    );
    close(cx, handle, shell, lab);
}

/// #504: a value of the picker (egui's `DragValue`) is edited as text when the keyboard comes
/// to it: ↑ steps it as egui's does (half a unit, rounded), Enter applies what is typed, Esc
/// applies nothing and closes the picker. Dragged sideways it changes by half a unit a point,
/// shown at once and saved when let go, and is not edited.
#[gpui_kit::test]
fn the_pickers_values_take_steps_typing_and_drags_as_eguis(cx: &mut TestAppContext) {
    use obs_engine::Rgb;
    let (handle, shell, lab) = open(cx, "theme-picker-values");
    open_from_settings(cx, handle, &shell);
    start_from(cx, handle, "Light");
    type_hex(cx, handle, "Text hex colour", "#c90000");
    tab_to(cx, handle, "Text colour");
    press(cx, handle, "enter");
    press(cx, handle, "down");
    press(cx, handle, "down");
    // R is edited: its text field has the keyboard.
    assert_eq!(focused_label(cx, handle).as_deref(), Some("R value"));
    let ink = |cx: &mut TestAppContext| custom(cx, &shell).colors[&ThemeRole::Ink];
    // 201 + ½ rounds to 202; 202 + ½ rounds back to 202 (egui rounds half to even).
    press(cx, handle, "up");
    assert_eq!(ink(cx), Rgb::new(202, 0, 0));
    press(cx, handle, "up");
    assert_eq!(ink(cx), Rgb::new(202, 0, 0));
    press(cx, handle, "secondary-a");
    type_text(cx, handle, "17");
    press(cx, handle, "enter");
    assert_eq!(ink(cx), Rgb::new(17, 0, 0));
    assert_eq!(
        saved(cx, &lab).colors[&ThemeRole::Ink],
        Rgb::new(17, 0, 0),
        "typed: saved"
    );
    // Esc: what is typed is not applied, and the picker closes.
    press(cx, handle, "secondary-a");
    type_text(cx, handle, "99");
    press(cx, handle, "escape");
    assert_eq!(ink(cx), Rgb::new(17, 0, 0));
    assert_eq!(focused_label(cx, handle).as_deref(), Some("Text colour"));
    // G dragged 50 points right (a drag once past the click distance): 25 more.
    press(cx, handle, "enter");
    let g = bounds_of(cx, handle, "G value");
    let from = g.center();
    let steps: Vec<_> = (1..=8)
        .map(|k| gpui_kit::point(from.x + gpui_kit::px(10.0 + 5.0 * k as f32), from.y))
        .collect();
    press_through(cx, handle, from, &steps, false);
    assert_eq!(ink(cx), Rgb::new(17, 25, 0));
    assert_eq!(
        saved(cx, &lab).colors[&ThemeRole::Ink],
        Rgb::new(17, 25, 0),
        "saved when let go"
    );
    // The drag did not edit it.
    assert_eq!(value_of(cx, handle, "G value").as_deref(), Some("G 25"));
    close(cx, handle, shell, lab);
}
