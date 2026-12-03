//! View → Highlight styles (#181) on GPUI (#396): the window parts of the egui
//! `highlight_styles_tests.rs`, by the same names, on GPUI's TestPlatform over a real User
//! database. Deleting a used style in the window moves its Highlight and Ctrl+Z brings both
//! back; a tone adjustment that fails WCAG AA is refused; a rename typed in the window follows
//! undo and redo; a new colour empties the tone fields; a palette exported from the window
//! imports as a new active palette.
//!
//! What the reading pane paints (the gold box on Rom 8:28 in each Page tone, Alt+1…9 and the
//! right-click menu following the palette, a text colour over a background) is the egui
//! tests' other half: Highlights in the GPUI pane come with #382, which ports those.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use obs_engine::testing::bibles::{bible, v};
use obs_engine::{Content, HighlightLook, Rgb, StyleAppearance};
use obs_reading::palette::TonePalette;
use obs_scripture::Book;
use obs_ui_gpui::Shell;
use obs_ui_gpui::highlight_styles::{HEX_HINT, TITLE};
use serde_json::{Value, json};
use support::Driver;
use support::windows::*;

const ROM_8: [&str; 3] = [
    "And he that searcheth the hearts knoweth what is the mind of the Spirit, because he maketh intercession for the saints according to the will of God.",
    "And we know that all things work together for good to them that love God, to them who are the called according to his purpose.",
    "For whom he did foreknow, he also did predestinate to be conformed to the image of his Son, that he might be the firstborn among many brethren.",
];

/// The window over the fixtures plus a KJV of Rom 8:27-29, open at 8:28.
fn launch(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, support::Lab) {
    let (mut session, lab) = support::session(name);
    let kjv = bible(
        "kjv-rom",
        "KJV",
        &(27..=29)
            .map(|n| (v(Book::Romans, 8, n), ROM_8[n as usize - 27]))
            .collect::<Vec<_>>(),
        None,
        &[],
    );
    support::add_resource(&mut session, &lab, &kjv);
    let (handle, shell) = open_session(cx, session, obs_ui_gpui::tokens::WINDOW_WIDTH);
    run(cx, &shell, "resource.open", json!({ "id": "kjv-rom" }));
    settle(cx, handle);
    let tab = cx.update(|cx| shell.read(cx).session().workspace.focused().unwrap());
    run(
        cx,
        &shell,
        "tab.go",
        json!({ "tab": tab.0, "text": "Rom 8:28" }),
    );
    settle(cx, handle);
    (handle, shell, lab)
}

/// Rom 8:28 as `annotation.highlight` params.
fn rom_8_28(cx: &mut TestAppContext, shell: &Entity<Shell>) -> Value {
    cx.update(|cx| {
        let s = shell.read(cx);
        let tab = s.session().workspace.focused().unwrap();
        let pane = s.pane(tab).unwrap().read(cx);
        let doc = &pane.view().doc;
        let (unit, start) = doc.verse_position(v(Book::Romans, 8, 28)).unwrap();
        let range = doc.verse_range_at(unit, start).unwrap();
        let unit_id = doc.units[unit].id.as_str();
        json!({
            "resource": "kjv-rom", "start_unit": unit_id, "start": range.start,
            "end_unit": unit_id, "end": range.end,
        })
    })
}

fn create_promises(cx: &mut TestAppContext, shell: &Entity<Shell>) -> String {
    cx.update(|cx| {
        shell.update(cx, |s, _| {
            let out = s
                .run(
                    "highlight_style.create",
                    &json!({ "name": "Promises", "look": "box", "color": "#c9a227" }),
                )
                .unwrap();
            out["id"].as_str().unwrap().to_string()
        })
    })
}

fn style_of(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str) -> String {
    cx.update(
        |cx| match shell.read(cx).session().annotation(id).unwrap().content {
            Content::Highlight { style } => style,
            Content::Note { .. } => panic!("not a Highlight"),
        },
    )
}

/// View → Highlight styles.
fn open_window(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: &Entity<Shell>) {
    run(cx, shell, "view.highlight_styles", json!({}));
    settle(cx, handle);
    assert!(
        cx.update(|cx| shell.read(cx).styles_window().is_some()),
        "the window opened"
    );
    assert!(shows(cx, handle, TITLE), "{:?}", all_shown(cx, handle));
}

/// The value of the text field named `name`.
fn field(cx: &mut TestAppContext, handle: AnyWindowHandle, name: &str) -> Option<String> {
    with_window(cx, handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| e.label() == Some(name) && e.visible())
            .map(|e| e.value().unwrap_or_default().to_string())
    })
}

/// Type `text` into the field named `name` (after what it holds) and press Enter.
fn type_into(cx: &mut TestAppContext, handle: AnyWindowHandle, name: &str, text: &str) {
    click_label(cx, handle, name);
    press(cx, handle, "end");
    type_text(cx, handle, text);
    press(cx, handle, "enter");
}

/// The tone fields (Paper, Sepia, Dark) of the style shown, by their placeholders' fields
/// that are empty: those whose colour is derived.
fn empty_tone_fields(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) -> usize {
    ["Paper", "Sepia", "Dark"]
        .into_iter()
        .filter(|tone| {
            field(cx, handle, &format!("{tone} colour of {label}")).is_some_and(|v| v.is_empty())
        })
        .count()
}

fn style(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str) -> obs_engine::HighlightStyle {
    cx.update(|cx| shell.read(cx).session().highlight_style(id).unwrap())
}

/// Deleting a used style in the window asks where its Highlight goes, moves it there, and
/// Ctrl+Z restores both. (Whether the pane draws the Highlight in its new colour is #382's.)
#[gpui_kit::test]
fn deleting_a_used_style_in_the_window_moves_its_highlight_and_ctrl_z_restores_both(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = launch(cx, "styles-delete");
    let style_id = create_promises(cx, &shell);
    let mut params = rom_8_28(cx, &shell);
    params["style"] = json!(style_id);
    let out = cx.update(|cx| shell.update(cx, |s, _| s.run("annotation.highlight", &params)));
    let highlight = out.unwrap()["ids"][0].as_str().unwrap().to_string();
    open_window(cx, handle, &shell);
    // One Delete… per style: Promises is the sixth.
    let deletes = with_window(cx, handle, |w, _| {
        w.elements()
            .into_iter()
            .filter(|e| {
                e.label().is_some_and(|l| l.starts_with("Delete "))
                    && e.role() == Some(gpui_kit::Role::Button)
            })
            .filter(|e| {
                e.label() != Some("Delete palette…") && e.label() != Some("Delete and move")
            })
            .count()
    });
    assert_eq!(deletes, 6, "{:?}", all_shown(cx, handle));
    click_label(cx, handle, "Delete Promises");
    let question = "1 Highlight(s) use “Promises”. Move them to:";
    assert!(shows(cx, handle, question), "{:?}", all_shown(cx, handle));
    assert!(
        cx.update(|cx| shell.read(cx).session().highlight_style(&style_id).is_ok()),
        "not yet"
    );
    click_label(cx, handle, "Delete and move");
    assert!(!shows(cx, handle, question));
    assert!(cx.update(|cx| shell.read(cx).session().highlight_style(&style_id).is_err()));
    assert_eq!(style_of(cx, &shell, &highlight), "yellow");

    press(cx, handle, "secondary-z");
    assert_eq!(style(cx, &shell, &style_id).name, "Promises");
    assert_eq!(style_of(cx, &shell, &highlight), style_id);
    close(cx, handle, shell, lab);
}

/// A tone adjustment that fails WCAG AA is refused with the reason and never saved; one that
/// passes is saved and drawn as typed; one stored without the window's check is drawn derived.
#[gpui_kit::test]
fn a_tone_adjustment_that_fails_aa_is_refused_and_never_drawn(cx: &mut TestAppContext) {
    let (handle, shell, lab) = launch(cx, "styles-adjust");
    open_window(cx, handle, &shell);
    click_label(cx, handle, "+ New style");
    let made = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .active_highlight_styles()
            .unwrap()
            .last()
            .unwrap()
            .clone()
    });
    let book = cx.update(|cx| shell.read(cx).session().active_highlight_styles().unwrap());
    assert_eq!(book.len(), 6);
    assert_eq!(made.appearance.look, HighlightLook::Background);
    let label = made.name.clone();
    let label = if label.is_empty() {
        "Style 6".to_string()
    } else {
        label
    };
    // Its tone fields are empty: the colours are derived.
    assert_eq!(
        empty_tone_fields(cx, handle, &label),
        3,
        "{:?}",
        all_shown(cx, handle)
    );
    let paper = format!("Paper colour of {label}");
    // Near-black behind dark ink: refused, nothing saved.
    type_into(cx, handle, &paper, "#202020");
    let refused = all_shown(cx, handle)
        .into_iter()
        .find(|t| t.contains("does not meet WCAG AA"));
    assert!(refused.is_some(), "{:?}", all_shown(cx, handle));
    assert!(refused.unwrap().contains("not saved"));
    assert_eq!(style(cx, &shell, &made.id).appearance.paper, None);
    // A light rose passes: saved, and drawn as typed.
    with_window(cx, handle, |w, cx| {
        let f = w.find_by_label(&paper).bounds().center();
        w.pointer_move(f, cx);
        w.pointer_down(f, cx);
        w.pointer_up(f, cx);
        w.press("secondary-a", cx);
        w.press("backspace", cx);
    });
    type_text(cx, handle, "#ffe0f0");
    press(cx, handle, "enter");
    let now = style(cx, &shell, &made.id);
    assert_eq!(now.appearance.paper, Some(Rgb::new(0xff, 0xe0, 0xf0)));
    assert_eq!(
        TonePalette::PAPER.paint(&now.appearance).color,
        Rgb::new(0xff, 0xe0, 0xf0)
    );
    // Stored without the window's check: drawn derived, never the failing colour.
    let faint = StyleAppearance {
        paper: Some(Rgb::new(0x20, 0x20, 0x20)),
        ..now.appearance
    };
    let drawn = TonePalette::PAPER.paint(&faint).color;
    assert_ne!(drawn, Rgb::new(0x20, 0x20, 0x20));
    assert_eq!(
        TonePalette::PAPER.check(HighlightLook::Background, drawn),
        Ok(())
    );
    close(cx, handle, shell, lab);
}

/// A rename typed in the window, undone with Ctrl+Z outside the field: the field shows the
/// old name again, and focusing and leaving it without typing neither renames nor loses redo.
#[gpui_kit::test]
fn undoing_a_rename_typed_in_the_window_refreshes_the_field_and_keeps_redo(
    cx: &mut TestAppContext,
) {
    let (handle, shell, lab) = launch(cx, "styles-undo-rename");
    open_window(cx, handle, &shell);
    let name_of = |cx: &mut TestAppContext| {
        field(cx, handle, "Name of Yellow").or_else(|| field(cx, handle, "Name of Yellowish"))
    };
    assert_eq!(name_of(cx).as_deref(), Some("Yellow"));
    type_into(cx, handle, "Name of Yellow", "ish");
    let name = |cx: &mut TestAppContext| style(cx, &shell, "yellow").name;
    assert_eq!(name(cx), "Yellowish");
    assert_eq!(name_of(cx).as_deref(), Some("Yellowish"));

    // Ctrl+Z outside the field.
    cx.update_window(handle, |_, window, cx| window.blur(cx))
        .unwrap();
    press(cx, handle, "secondary-z");
    assert_eq!(name(cx), "Yellow");
    assert_eq!(name_of(cx).as_deref(), Some("Yellow"));
    let redo = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            shell
                .read(cx)
                .session()
                .undo_history()
                .redo_label()
                .map(str::to_string)
        })
    };
    assert_eq!(redo(cx).as_deref(), Some("Edit Highlight style"));
    // In and out of the field without typing: nothing is saved, redo still there.
    click_label(cx, handle, "Name of Yellow");
    press(cx, handle, "enter");
    cx.update_window(handle, |_, window, cx| window.blur(cx))
        .unwrap();
    settle(cx, handle);
    assert_eq!(name(cx), "Yellow");
    assert_eq!(redo(cx).as_deref(), Some("Edit Highlight style"));
    run(cx, &shell, "edit.redo", json!({}));
    settle(cx, handle);
    assert_eq!(name(cx), "Yellowish");
    assert_eq!(name_of(cx).as_deref(), Some("Yellowish"));
    close(cx, handle, shell, lab);
}

/// A new colour clears a style's tone adjustments: the tone field empties with it, and
/// focusing and leaving it does not bring the old adjustment back.
#[gpui_kit::test]
fn a_new_colour_empties_the_adjusted_tone_field_for_good(cx: &mut TestAppContext) {
    let (handle, shell, lab) = launch(cx, "styles-colour-reset");
    open_window(cx, handle, &shell);
    click_label(cx, handle, "+ New style");
    let made = cx.update(|cx| {
        (shell.read(cx).session().active_highlight_styles().unwrap())
            .last()
            .unwrap()
            .clone()
    });
    let label = if made.name.is_empty() {
        "Style 6".to_string()
    } else {
        made.name.clone()
    };
    let paper = format!("Paper colour of {label}");
    type_into(cx, handle, &paper, "#ffe0f0");
    assert_eq!(
        style(cx, &shell, &made.id).appearance.paper,
        Some(Rgb::new(0xff, 0xe0, 0xf0))
    );
    assert_eq!(
        empty_tone_fields(cx, handle, &label),
        2,
        "Paper shows its adjustment"
    );
    assert_eq!(field(cx, handle, &paper).as_deref(), Some("#ffe0f0"));
    // The style's colour field shows its colour.
    let lavender = made.appearance.color.to_string();
    let colour = format!("Colour of {label}");
    assert_eq!(field(cx, handle, &colour), Some(lavender.clone()));
    cx.update_window(handle, |_, window, cx| window.blur(cx))
        .unwrap();
    settle(cx, handle);

    run(
        cx,
        &shell,
        "highlight_style.edit",
        json!({ "id": made.id, "color": "#c8eebe" }),
    );
    settle(cx, handle);
    assert_eq!(
        style(cx, &shell, &made.id).appearance.paper,
        None,
        "a new colour clears it"
    );
    assert_eq!(
        empty_tone_fields(cx, handle, &label),
        3,
        "{:?}",
        all_shown(cx, handle)
    );
    assert_eq!(field(cx, handle, &colour).as_deref(), Some("#c8eebe"));
    click_label(cx, handle, &paper);
    press(cx, handle, "enter");
    cx.update_window(handle, |_, window, cx| window.blur(cx))
        .unwrap();
    settle(cx, handle);
    assert_eq!(
        style(cx, &shell, &made.id).appearance.paper,
        None,
        "not brought back"
    );
    let undo = cx.update(|cx| {
        shell
            .read(cx)
            .session()
            .undo_history()
            .undo_label()
            .map(str::to_string)
    });
    assert_eq!(undo.as_deref(), Some("Edit Highlight style"));
    // Undo brings the adjustment back, and the field shows it again.
    press(cx, handle, "secondary-z");
    assert_eq!(
        style(cx, &shell, &made.id).appearance.paper,
        Some(Rgb::new(0xff, 0xe0, 0xf0))
    );
    assert_eq!(field(cx, handle, &paper).as_deref(), Some("#ffe0f0"));
    assert_eq!(field(cx, handle, &colour), Some(lavender));
    close(cx, handle, shell, lab);
}

/// Export the active palette to a JSON file and import it back, as the window's file dialogs
/// would: the copy is a new palette, made active.
#[gpui_kit::test]
fn a_palette_exported_from_the_window_imports_as_a_new_active_palette(cx: &mut TestAppContext) {
    let (handle, shell, lab) = launch(cx, "styles-files");
    create_promises(cx, &shell);
    open_window(cx, handle, &shell);
    let file = lab.root.join("standard.highlights.json");
    let window = cx.update(|cx| shell.read(cx).styles_window().cloned().unwrap());
    window.update(cx, |w, cx| {
        w.palette_file_chosen(Some("standard".into()), &file, cx)
    });
    assert!(file.is_file());
    window.update(cx, |w, cx| w.palette_file_chosen(None, &file, cx));
    cx.update(|cx| {
        let s = shell.read(cx).session();
        let active = s.active_highlight_palette().unwrap();
        assert_eq!(active.name, "Standard (2)");
        let styles = s.active_highlight_styles().unwrap();
        assert_eq!(styles.len(), 6);
        assert_eq!(styles[5].name, "Promises");
    });
    close(cx, handle, shell, lab);
}

/// The window's symbols are in the chrome fonts (no missing-glyph boxes): the bundled
/// Interface font has "…".
#[test]
fn the_styles_window_symbols_are_in_the_chrome_fonts() {
    let interface = obs_ui_gpui::bundled_fonts()
        .pop()
        .expect("the Interface font");
    let id = obs_fonts::load_user_face(std::sync::Arc::new(interface.to_vec()), 0).unwrap();
    let face = obs_fonts::face(id).unwrap();
    let missing: Vec<char> = ['…'].into_iter().filter(|c| !face.covers(*c)).collect();
    obs_fonts::unload_user_face(id);
    assert!(missing.is_empty(), "{missing:?}");
}

/// Esc in the window, or its Close button, closes it; the keyboard is not left in it.
#[gpui_kit::test]
fn the_styles_window_closes_with_escape_and_its_close_button(cx: &mut TestAppContext) {
    let (handle, shell, lab) = launch(cx, "styles-close");
    open_window(cx, handle, &shell);
    press(cx, handle, "escape");
    assert!(cx.update(|cx| shell.read(cx).styles_window().is_none()));
    open_window(cx, handle, &shell);
    click_label(cx, handle, &format!("Close {TITLE}"));
    assert!(cx.update(|cx| shell.read(cx).styles_window().is_none()));
    assert!(!shows(cx, handle, HEX_HINT));
    close(cx, handle, shell, lab);
}

/// #396 review N4 (egui's `escape_closes_window`): with the keyboard in a Panel or nowhere, Esc
/// closes the appearance window in front, then the next.
#[gpui_kit::test]
fn escape_outside_the_windows_closes_the_one_in_front(cx: &mut TestAppContext) {
    let (handle, shell, lab) = launch(cx, "styles-escape-front");
    open_window(cx, handle, &shell);
    run(cx, &shell, "view.visual_filters", json!({}));
    settle(cx, handle);
    assert!(cx.update(|cx| shell.read(cx).filters_window().is_some()));
    // The keyboard in the reading pane.
    let tab = cx.update(|cx| shell.read(cx).session().workspace.focused().unwrap());
    let pane = cx.update(|cx| shell.read(cx).pane(tab).cloned().unwrap());
    with_window(cx, handle, |w, cx| {
        let f = pane.read(cx).focus_handle().clone();
        w.focus(&f, cx);
    });
    press(cx, handle, "escape");
    assert!(
        cx.update(|cx| shell.read(cx).filters_window().is_none()),
        "the window in front closed"
    );
    assert!(cx.update(|cx| shell.read(cx).styles_window().is_some()));
    // The keyboard nowhere.
    cx.update_window(handle, |_, window, cx| window.blur(cx))
        .unwrap();
    press(cx, handle, "escape");
    assert!(cx.update(|cx| shell.read(cx).styles_window().is_none()));
    close(cx, handle, shell, lab);
}

/// The keyboard alone: Tab reaches a style's Look, Enter opens its drop-down on its first
/// item, Down and Enter choose another, and Esc closes the window.
#[gpui_kit::test]
fn the_styles_window_works_from_the_keyboard_alone(cx: &mut TestAppContext) {
    let (handle, shell, lab) = launch(cx, "styles-keyboard");
    open_window(cx, handle, &shell);
    for _ in 0..40 {
        if focused_label(cx, handle).as_deref() == Some("Look of Yellow") {
            break;
        }
        press(cx, handle, "tab");
    }
    assert_eq!(focused_label(cx, handle).as_deref(), Some("Look of Yellow"));
    press(cx, handle, "enter");
    assert_eq!(focused_label(cx, handle).as_deref(), Some("Background"));
    press(cx, handle, "down");
    assert_eq!(focused_label(cx, handle).as_deref(), Some("Underline"));
    press(cx, handle, "enter");
    assert_eq!(
        style(cx, &shell, "yellow").appearance.look,
        HighlightLook::Underline
    );
    assert_eq!(focused_label(cx, handle).as_deref(), Some("Look of Yellow"));
    press(cx, handle, "escape");
    assert!(cx.update(|cx| shell.read(cx).styles_window().is_none()));
    close(cx, handle, shell, lab);
}
