//! A window's chrome as egui's `Window` draws it (#477): a title band across its top on
//! egui's open widget fill (`widgets.open.weak_bg_fill`, the selection colour, while the window
//! is on top), its title in the heading face (`TextStyle::Heading`: the display face at
//! `text::TITLE`) centred in it, a window with Close (`Window::open`) drawing egui's × at the
//! band's right, a rule under the band, then the body on the window fill (the field colour),
//! all inside egui's window margin (`inset::WINDOW`).
//!
//! What a frame painted is read as the contrast audit reads it (`support::paint`), in the
//! Page tone tests' window (`page_tone.rs`).

#![cfg(any(target_os = "linux", target_os = "macos"))]

use crate::page_tone::{close, launch, painted, run};
use crate::support;

use gpui_kit::{Bounds, HeadlessAppContext, Hsla, Pixels, Role};
use obs_ui_gpui::tokens::{inset, text};
use serde_json::json;
use support::Driver as _;
use support::paint::PaintedFrame;

fn logical(b: Bounds<Pixels>) -> Bounds<f32> {
    Bounds::new(
        gpui_kit::point(f32::from(b.origin.x), f32::from(b.origin.y)),
        gpui_kit::size(f32::from(b.size.width), f32::from(b.size.height)),
    )
}

fn colour(c: obs_engine::Rgb) -> Hsla {
    obs_ui_gpui::tokens::rgba(c).into()
}

/// The dialog named `title` and, when it has one, its Close button, as laid out.
fn dialog(
    cx: &mut HeadlessAppContext,
    o: &crate::page_tone::Open,
    title: &str,
) -> (Bounds<f32>, Option<Bounds<f32>>) {
    cx.update_window(o.handle, |_, w, cx| {
        w.frame(cx);
        let elements = w.elements();
        let dialog = (elements.iter())
            .find(|e| e.role() == Some(Role::Dialog) && e.label() == Some(title))
            .unwrap_or_else(|| panic!("the {title:?} dialog: {elements:?}"));
        let close = (elements.iter())
            .find(|e| {
                e.role() == Some(Role::Button) && e.label() == Some(&format!("Close {title}"))
            })
            .map(|e| logical(e.bounds()));
        (logical(dialog.bounds()), close)
    })
    .unwrap()
}

/// The band: the topmost fill across the dialog's top, under its title.
fn band(frame: &PaintedFrame, dialog: &Bounds<f32>) -> Bounds<f32> {
    let at = gpui_kit::point(dialog.center().x, dialog.top() + inset::WINDOW.1);
    (frame.fills.iter())
        .filter(|f| f.bounds.contains(&at) && f.bounds.size.width > dialog.size.width * 0.9)
        .max_by_key(|f| f.order)
        .map(|f| f.bounds)
        .expect("the title band")
}

/// Check the band of the dialog `title` and its title's glyphs; its × when `closes`.
fn check(cx: &mut HeadlessAppContext, o: &crate::page_tone::Open, title: &str, closes: bool) {
    let (dialog, close) = dialog(cx, o, title);
    let frame = painted(cx, o);
    let ch = cx.update(|cx| obs_ui_gpui::theme::look(cx).chrome);
    let band = band(&frame, &dialog);
    // egui's heading row: a line of Gentium Plus at `text::TITLE`, its ascent less its
    // descent over its units per em, (2250 + 750) / 2048.
    let row = text::TITLE * 3000.0 / 2048.0;
    let band_fill = (frame.fills.iter())
        .filter(|f| f.bounds == band)
        .max_by_key(|f| f.order)
        .unwrap()
        .color;
    assert_eq!(
        band_fill,
        colour(ch.selection),
        "{title}: the band {band:?}"
    );
    // The title in the heading face, centred in the band: between its margins, and before
    // the × when there is one.
    let glyphs: Vec<_> = (frame.glyphs.iter())
        .filter(|g| band.contains(&g.bounds.center()) && (g.size - text::TITLE).abs() < 0.5)
        .collect();
    assert!(
        !glyphs.is_empty(),
        "{title}: its title at {} points",
        text::TITLE
    );
    assert!(
        glyphs.iter().all(|g| g.bold && g.color == colour(ch.ink)),
        "{title}: the title bold, in the ink: {glyphs:?}"
    );
    let left = glyphs
        .iter()
        .map(|g| g.bounds.left())
        .fold(f32::MAX, f32::min);
    let right = glyphs
        .iter()
        .map(|g| g.bounds.right())
        .fold(f32::MIN, f32::max);
    // Close's square of the title row, at the band's right inside its margin.
    let end = match close {
        Some(_) => band.right() - inset::WINDOW.0 - row - obs_ui_gpui::tokens::space::M,
        None => band.right() - inset::WINDOW.0,
    };
    let middle = (band.left() + inset::WINDOW.0 + end) / 2.0;
    assert!(
        ((left + right) / 2.0 - middle).abs() < 2.0,
        "{title}: the title {left}..{right} centred on {middle} in {band:?}"
    );
    // The band: the window's margin round the title's row.
    let top = glyphs
        .iter()
        .map(|g| g.bounds.top())
        .fold(f32::MAX, f32::min);
    assert!(
        top - band.top() >= inset::WINDOW.1 - 0.5,
        "{title}: the title {top} inside the band's margin {band:?}"
    );
    assert!(
        (band.top() - dialog.top()).abs() < 1.5
            && (band.size.width - dialog.size.width).abs() < 2.5,
        "{title}: the band {band:?} across the top of {dialog:?}"
    );
    match (closes, close) {
        (true, Some(x)) => {
            // egui's `icon_width` square, centred in the title row's square.
            let centre = gpui_kit::point(
                band.right() - inset::WINDOW.0 - row / 2.0,
                band.top() + inset::WINDOW.1 + row / 2.0,
            );
            assert!(
                (x.size.width - 14.0).abs() < 0.5
                    && (x.center().x - centre.x).abs() < 1.0
                    && (x.center().y - centre.y).abs() < 1.0,
                "{title}: × {x:?} centred on {centre:?} in {band:?}"
            );
        }
        (false, None) => {}
        _ => panic!("{title}: × {closes}: {close:?}"),
    }
    // The body on the window fill, under the band.
    let at = gpui_kit::point(dialog.left() + inset::WINDOW.0 / 2.0, band.bottom() + 2.0);
    let body = (frame.fills.iter())
        .filter(|f| f.bounds.contains(&at))
        .max_by_key(|f| f.order)
        .unwrap();
    assert_eq!(body.color, colour(ch.field), "{title}: the body {body:?}");
}

#[test]
fn a_window_has_egui_s_title_band_with_its_title_centred_and_close() {
    let mut cx = support::paint::context();
    let o = launch(&mut cx, "window-chrome");
    run(&mut cx, &o, "view.highlight_styles", json!({}));
    check(&mut cx, &o, obs_ui_gpui::highlight_styles::TITLE, true);
    close(&mut cx, o);
    // A dialog egui draws without Close: the band and the title, no ×.
    let o = launch(&mut cx, "window-chrome-layout");
    run(&mut cx, &o, "layout.save", json!({}));
    check(&mut cx, &o, "Save layout as", false);
    close(&mut cx, o);
}

/// egui's × in the widget's foreground stroke (`close_button`): a hairline in the ink at rest,
/// egui's active stroke (`stroke::MEDIUM` in lapis) while pressed.
#[test]
fn a_windows_close_is_drawn_in_egui_s_active_stroke_while_pressed() {
    let mut cx = support::paint::context();
    let o = launch(&mut cx, "window-close-pressed");
    run(&mut cx, &o, "view.highlight_styles", json!({}));
    let ch = cx.update(|cx| obs_ui_gpui::theme::look(cx).chrome);
    let (_, x) = dialog(&mut cx, &o, obs_ui_gpui::highlight_styles::TITLE);
    let x = x.expect("the ×");
    let strokes = |frame: &PaintedFrame| -> Vec<support::paint::PaintedFill> {
        (frame.paths.iter())
            .filter(|p| x.contains(&p.bounds.center()))
            .cloned()
            .collect()
    };
    let resting = strokes(&painted(&mut cx, &o));
    assert!(
        resting.len() == 2 && resting.iter().all(|p| p.color == colour(ch.ink)),
        "the × in the ink at rest: {resting:?}"
    );
    let at = gpui_kit::point(gpui_kit::px(x.center().x), gpui_kit::px(x.center().y));
    cx.update_window(o.handle, |_, w, cx| {
        w.pointer_move(at, cx);
        w.pointer_down(at, cx);
    })
    .unwrap();
    let pressed = strokes(&painted(&mut cx, &o));
    assert!(
        pressed.len() == 2 && pressed.iter().all(|p| p.color == colour(ch.lapis)),
        "the × in lapis while pressed: {pressed:?}"
    );
    assert!(
        pressed[0].bounds.size.width > resting[0].bounds.size.width,
        "egui's active stroke is wider: {pressed:?} {resting:?}"
    );
    close(&mut cx, o);
}
