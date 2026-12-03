//! What a reading pane painted of its Highlights, Note markers and Visual filters (#382), as
//! the pane records it (`obs_ui_gpui::reading::observed`), in window points: the GPUI side
//! of the egui tests' painted rects. Shared by `tests/gpui/annotations.rs`,
//! `tests/gpui/annotations_across.rs`, `tests/gpui/highlight_styles.rs`,
//! `tests/gpui/visual_filters.rs` and `tests/gpui/interlinear.rs`.

#![allow(dead_code)] // Each test binary uses part of it.

use gpui_kit::{Bounds, Pixels, TestAppContext, point, px, size};
use obs_engine::{Rgb, StyleAppearance};
use obs_reading::{DocPos, HighlightLooks, TonePalette, range_rects};
use obs_ui_gpui::marks::MarkLayer;
use obs_ui_gpui::reading::observed;

use super::pane::Open;

/// A rectangle in window points: left, top, right, bottom.
pub type Rect = [f32; 4];

pub fn rect(b: &Bounds<Pixels>) -> Rect {
    let (x, y) = (f32::from(b.origin.x), f32::from(b.origin.y));
    [
        x,
        y,
        x + f32::from(b.size.width),
        y + f32::from(b.size.height),
    ]
}

pub fn bounds([x0, y0, x1, y1]: Rect) -> Bounds<Pixels> {
    Bounds {
        origin: point(px(x0), px(y0)),
        size: size(px(x1 - x0), px(y1 - y0)),
    }
}

pub fn union(rects: &[Rect]) -> Rect {
    rects
        .iter()
        .copied()
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
        .expect("some rectangles")
}

pub fn center([x0, y0, x1, y1]: Rect) -> (f32, f32) {
    ((x0 + x1) / 2.0, (y0 + y1) / 2.0)
}

pub fn contains([x0, y0, x1, y1]: Rect, (x, y): (f32, f32)) -> bool {
    x >= x0 && x <= x1 && y >= y0 && y <= y1
}

/// A Highlight `h` covers the word drawn in line rect `w`: the same columns, and the text's
/// band of the line (the egui tests' `covers`).
pub fn covers(h: Rect, w: Rect) -> bool {
    (h[0] - w[0]).abs() < 0.6
        && (h[2] - w[2]).abs() < 0.6
        && h[1] >= w[1] - 0.1
        && h[3] <= w[3] + 0.1
        && (h[3] - h[1]) > (w[3] - w[1]) * 0.5
}

/// What the last frame's pane `i` (of the panes drawn, in the order they were drawn) painted.
pub fn layer(i: usize) -> MarkLayer {
    observed::overlays()
        .get(i)
        .map(|o| o.marks.clone())
        .unwrap_or_default()
}

/// What the last frame painted in `pane` (by its bounds).
pub fn layer_of(
    cx: &mut TestAppContext,
    pane: &gpui_kit::Entity<obs_ui_gpui::reading::ReadingPane>,
) -> MarkLayer {
    let bounds = pane.read_with(cx, |p, _| p.bounds());
    observed::overlays()
        .into_iter()
        .find(|o| o.pane == bounds)
        .map(|o| o.marks)
        .unwrap_or_default()
}

/// The backgrounds painted in `color`.
pub fn backgrounds(layer: &MarkLayer, color: Rgb) -> Vec<Rect> {
    layer
        .backgrounds
        .iter()
        .filter(|(_, c)| *c == color)
        .map(|(b, _)| rect(b))
        .collect()
}

/// The underlines painted in `color`.
pub fn underlines(layer: &MarkLayer, color: Rgb) -> Vec<Rect> {
    layer
        .underlines
        .iter()
        .filter(|(_, c)| *c == color)
        .map(|(b, _)| rect(b))
        .collect()
}

/// The boxes painted in `color`.
pub fn boxes(layer: &MarkLayer, color: Rgb) -> Vec<Rect> {
    layer
        .boxes
        .iter()
        .filter(|(_, c, _)| *c == color)
        .map(|(b, _, _)| rect(b))
        .collect()
}

/// The margin marks painted in `color`.
pub fn margins(layer: &MarkLayer, color: Rgb) -> Vec<Rect> {
    layer
        .margins
        .iter()
        .filter(|(_, c, _)| *c == color)
        .map(|(b, _, _)| rect(b))
        .collect()
}

/// A built-in style's look.
pub fn built_in(id: &str) -> StyleAppearance {
    HighlightLooks::built_in().get(id)
}

/// The colour a built-in style is drawn in on `palette`'s page.
pub fn built_in_color(palette: &TonePalette, id: &str) -> Rgb {
    palette.paint(&built_in(id)).color
}

/// The colour of a built-in style's margin mark on `palette`'s page.
pub fn built_in_mark(palette: &TonePalette, id: &str) -> Rgb {
    palette.paint(&built_in(id)).mark
}

/// The pane's palette.
pub fn palette(cx: &mut TestAppContext, o: &Open) -> TonePalette {
    o.pane.read_with(cx, |p, _| p.palette())
}

/// Window rects of a document range in `o`'s pane, as the painter places them.
pub fn screen_rects(cx: &mut TestAppContext, o: &Open, a: DocPos, b: DocPos) -> Vec<Rect> {
    o.pane.read_with(cx, |p, _| {
        let v = p.view();
        let [ox, oy] = v.text_origin;
        let height = f32::from(p.bounds().size.height);
        range_rects(v, &[(a, b)], height)
            .remove(0)
            .into_iter()
            .map(|[x0, y0, x1, y1]| [ox + x0, oy + y0, ox + x1, oy + y1])
            .collect()
    })
}

/// The middle of every cluster laid out in view in `o`'s pane, in window points, with its
/// width: the glyphs a Highlight must hold whole.
pub fn clusters(cx: &mut TestAppContext, o: &Open) -> Vec<Rect> {
    o.pane.read_with(cx, |p, _| {
        let v = p.view();
        let [ox, oy] = v.text_origin;
        let height = f32::from(p.bounds().size.height);
        let mut out = Vec::new();
        for (_, top, laid) in v.laid_in_view(height) {
            for line in &laid.lines {
                for item in &line.items {
                    for (bytes, x0, x1) in item.clusters() {
                        let text = laid.text.get(bytes.clone()).unwrap_or_default();
                        if text.trim().is_empty() {
                            continue;
                        }
                        out.push([
                            ox + x0,
                            oy + top + line.top,
                            ox + x1,
                            oy + top + line.bottom,
                        ]);
                    }
                }
            }
        }
        out
    })
}

/// The colour each glyph painted in the last frame took, where it is (its line's middle).
pub fn glyph_colors() -> Vec<((f32, f32), Rgb)> {
    observed::paragraphs()
        .into_iter()
        .flat_map(|p| p.glyph_colors)
        .map(|(at, c)| ((f32::from(at.x), f32::from(at.y)), c))
        .collect()
}
