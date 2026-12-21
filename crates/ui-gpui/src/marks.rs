//! Highlights, Note markers and Visual filters' matches as a GPUI reading pane draws them
//! (#62, #63, #181, #211 on GPUI #382), as the egui pane does in `reading_pane`:
//!
//! - **Under the glyphs:** each Visual filter's and Highlight's background, oldest first so the
//!   newest is on top (filters first, so a Highlight shows over them), over the text's band of
//!   the line, not the line spacing round it.
//! - **The glyphs:** a text-colour Highlight recolours the glyphs inside its rectangles, the
//!   newest on top, deepened until it reads on what is actually painted under the glyph
//!   ([`obs_reading::TonePalette::text_on`]).
//! - **Over the glyphs:** underlines and boxes, unbroken along each line of their range; Note
//!   markers just past their Note's last word, in the room the text leaves there; and marks
//!   for a verse number (a Highlight over part of a Verse made in another Bible, a Note from
//!   another Bible) in the column's margin on the number's line, laid outward one after
//!   another (right of the column in right-to-left text), never under the scroll bar or
//!   outside the pane.
//!
//! Every colour comes from the Page tone's palette when drawn (`TonePalette::paint`), so a
//! theme switch lays nothing out again. The Marks are made by the Shell
//! ([`crate::annotate::MarkCache`]) from the engine's Annotations.

use std::collections::HashMap;

use gpui_kit::{Bounds, Pixels, Point, point, px, size};
use obs_engine::{HighlightLook, NoteDisplay, Rgb, StyleAppearance};
use obs_reading::reading_tokens::space;
use obs_reading::{Mark, MarkKind, ReadingView, StylePaint, TonePalette, range_rects};

use crate::filters::FilterRects;
use crate::tokens::mark;

/// A Note marker as a pane drew it.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteMarker {
    /// The Note's id.
    pub id: String,
    /// The marker, in window points.
    pub bounds: Bounds<Pixels>,
    /// Beside a verse number (a Note from another Bible) rather than after its last word.
    pub at_verse_number: bool,
}

/// What a pane draws of its Marks and Visual filters this frame, in window points.
#[derive(Debug, Clone, Default)]
pub struct MarkLayer {
    /// Highlight and Visual filter backgrounds, under the glyphs, in paint order.
    pub backgrounds: Vec<(Bounds<Pixels>, Rgb)>,
    /// Text-colour Highlights: a glyph whose middle is inside one takes its colour (the last
    /// one holding it), made to read on its ground.
    pub recolour: Vec<(Bounds<Pixels>, Rgb)>,
    /// Underlines: filled bars over the glyphs.
    pub underlines: Vec<(Bounds<Pixels>, Rgb)>,
    /// Boxes: outlines round a line's run of words, with their line's width.
    pub boxes: Vec<(Bounds<Pixels>, Rgb, f32)>,
    /// Margin marks beside verse numbers, with their corner radius.
    pub margins: Vec<(Bounds<Pixels>, Rgb, f32)>,
    /// Note markers, in Mark order.
    pub notes: Vec<NoteMarker>,
}

impl MarkLayer {
    /// The Note marker under `p`, with the hover slop round it.
    pub fn note_at(&self, p: Point<Pixels>) -> Option<&NoteMarker> {
        self.notes
            .iter()
            .rev()
            .find(|n| n.bounds.dilate(px(mark::HIT_SLOP)).contains(&p))
    }
}

/// The Marks a pane shows with `display` (#210): every one, but Hidden draws no Notes. Margin
/// marks Notes in the text as Icons does; their cards are the Note margin's (#383).
pub fn shown(marks: &[Mark], display: NoteDisplay) -> Vec<Mark> {
    match display {
        NoteDisplay::Hidden => marks
            .iter()
            .filter(|m| !m.kind.is_note())
            .cloned()
            .collect(),
        NoteDisplay::Margin | NoteDisplay::Icons => marks.to_vec(),
    }
}

/// Where the text leaves room for a Note marker (#305): the end of each Note shown in text.
pub fn note_ends(marks: &[Mark]) -> Vec<obs_reading::DocPos> {
    marks
        .iter()
        .filter(|m| m.kind == MarkKind::Note)
        .map(|m| m.end)
        .collect()
}

/// The part of a line rectangle `[x0, y0, x1, y1]` that text of `size` occupies: a band
/// [`mark::BAND_EMS`] tall round the line's middle (all of it in tight lines).
pub fn text_band([x0, y0, x1, y1]: [f32; 4], size: f32) -> [f32; 4] {
    let inset = ((y1 - y0 - size * mark::BAND_EMS) / 2.0).max(0.0);
    [x0, y0 + inset, x1, y1 - inset]
}

/// `rects` (in order) with neighbours on the same line and at most `gap` apart joined into
/// one, so a box or underline over several words is one, not one per word.
pub fn line_runs(rects: &[[f32; 4]], gap: f32) -> Vec<[f32; 4]> {
    let mut out: Vec<[f32; 4]> = Vec::new();
    for &[x0, y0, x1, y1] in rects {
        if let Some(last) = out.last_mut()
            && (last[1] - y0).abs() < 0.5
            && (last[3] - y1).abs() < 0.5
            && x0 <= last[2] + gap
            && x1 >= last[0] - gap
        {
            last[0] = last[0].min(x0);
            last[2] = last[2].max(x1);
        } else {
            out.push([x0, y0, x1, y1]);
        }
    }
    out
}

/// The pane's geometry a layer is laid in, in window points.
#[derive(Debug, Clone, Copy)]
pub struct Room {
    /// The text's left edge and the viewport's top.
    pub origin: [f32; 2],
    /// The viewport's height.
    pub height: f32,
    /// The pane's left edge, and the scroll bar's track's left edge: marks stay between.
    pub pane_left: f32,
    pub track_left: f32,
}

/// What `marks` (oldest first) and the Visual filters' matches `filtered` draw in `view` this
/// frame, in `palette`'s colours.
pub fn layer(
    view: &ReadingView,
    marks: &[Mark],
    filtered: &[FilterRects],
    palette: &TonePalette,
    room: Room,
) -> MarkLayer {
    let mut out = MarkLayer::default();
    if marks.is_empty() && filtered.is_empty() {
        return out;
    }
    let [ox, oy] = room.origin;
    let to_window = |[x0, y0, x1, y1]: [f32; 4]| Bounds {
        origin: point(px(ox + x0), px(oy + y0)),
        size: size(px((x1 - x0).max(0.0)), px((y1 - y0).max(0.0))),
    };
    let size = view.settings().size;
    let rtl = view.doc.direction() == obs_model::Direction::Rtl;
    let ranges: Vec<_> = marks.iter().map(|m| (m.start, m.end)).collect();
    let mark_rects = range_rects(view, &ranges, room.height);
    // Each style's colours in this tone, worked out once per frame (#181).
    let mut paints: HashMap<StyleAppearance, StylePaint> = HashMap::new();
    let mut paint = |a: StyleAppearance| *paints.entry(a).or_insert_with(|| palette.paint(&a));
    // Visual filters (#211) first, so a Highlight shows over them.
    let filter_looks = filtered.iter().map(|(a, rects)| (*a, rects));
    let mark_looks = marks
        .iter()
        .zip(&mark_rects)
        .filter_map(|(m, rects)| match m.kind {
            MarkKind::Highlight(a) => Some((a, rects)),
            _ => None,
        });
    for (a, rects) in filter_looks.chain(mark_looks) {
        let p = paint(a);
        for r in rects {
            let b = to_window(text_band(*r, size));
            match p.look {
                HighlightLook::Background => out.backgrounds.push((b, p.color)),
                HighlightLook::TextColor => out.recolour.push((b, p.color)),
                HighlightLook::Underline | HighlightLook::Box => {}
            }
        }
    }
    let line_or_box = |p: StylePaint, rects: &[[f32; 4]], out: &mut MarkLayer| {
        if !matches!(p.look, HighlightLook::Underline | HighlightLook::Box) {
            return;
        }
        for r in line_runs(rects, size * mark::JOIN_EMS) {
            let [x0, _, x1, y1] = text_band(r, size);
            if p.look == HighlightLook::Underline {
                let w = (size * mark::UNDERLINE_EMS).max(mark::LINE_MIN);
                let y = y1 - (size * mark::UNDERLINE_DROP_EMS).max(mark::LINE_MIN);
                out.underlines
                    .push((to_window([x0, y - w / 2.0, x1, y + w / 2.0]), p.color));
            } else {
                let w = (size * mark::BOX_EMS).max(mark::LINE_MIN);
                // Outside the band, as egui's outside stroke.
                let band = text_band(r, size);
                out.boxes.push((
                    to_window([band[0] - w, band[1] - w, band[2] + w, band[3] + w]),
                    p.color,
                    w,
                ));
            }
        }
    };
    for (a, rects) in filtered {
        line_or_box(paint(*a), rects, &mut out);
    }
    let in_view: Vec<usize> = if marks
        .iter()
        .any(|m| m.kind.is_note() || m.kind.at_verse_number())
    {
        view.laid_in_view(room.height)
            .iter()
            .map(|(i, _, _)| *i)
            .collect()
    } else {
        Vec::new()
    };
    // Space taken so far in each line's margin, keyed by the line's top.
    let mut beside: HashMap<i64, f32> = HashMap::new();
    let gap = (size * mark::GAP_EMS).max(mark::GAP_MIN);
    let (room_left, room_right) = (
        room.pane_left - ox + space::PX,
        room.track_left - ox - space::PX,
    );
    let width = view.width();
    for (m, rects) in marks.iter().zip(&mark_rects) {
        match m.kind {
            MarkKind::Highlight(a) => line_or_box(paint(a), rects, &mut out),
            MarkKind::Note => {
                if let Some(r) = note_marker(view, &in_view, m, rects, size, rtl) {
                    out.notes.push(NoteMarker {
                        id: m.id.clone(),
                        bounds: to_window(r),
                        at_verse_number: false,
                    });
                }
            }
            MarkKind::Margin(_) | MarkKind::VerseNote => {
                let Some(band) = verse_number_line(view, &in_view, m, rects, size) else {
                    continue;
                };
                // Laid outward from the column, one after another, in Mark order.
                let used = beside.entry((band[1] * 4.0).round() as i64).or_insert(0.0);
                let (w, h, round) = match m.kind {
                    MarkKind::Margin(_) => {
                        let w = (size * mark::MARGIN_EMS).max(mark::MARGIN_MIN);
                        (w, band[3] - band[1], w / 2.0)
                    }
                    _ => (
                        size * mark::NOTE_WIDTH_EMS,
                        size * mark::NOTE_HEIGHT_EMS,
                        mark::RADIUS,
                    ),
                };
                let x = if rtl {
                    (width + gap + *used).min(room_right - w)
                } else {
                    (-gap - *used - w).max(room_left)
                };
                *used += w + gap;
                let r = to_window([x, band[1], x + w, band[1] + h]);
                match m.kind {
                    MarkKind::Margin(a) => out.margins.push((r, paint(a).mark, round)),
                    _ => out.notes.push(NoteMarker {
                        id: m.id.clone(),
                        bounds: r,
                        at_verse_number: true,
                    }),
                }
            }
        }
    }
    out
}

/// Where a Note's marker goes, relative to the text's left edge and the viewport top: just
/// past the end of its range (to the left of it in right-to-left text), in the room the text
/// leaves there for it ([`ReadingView::set_note_ends`]), raised like a superscript. `None`
/// while the range's end is not laid out in view.
fn note_marker(
    view: &ReadingView,
    in_view: &[usize],
    m: &Mark,
    rects: &[[f32; 4]],
    size: f32,
    rtl: bool,
) -> Option<[f32; 4]> {
    let last = rects.last()?;
    // The last rectangle is the range's end only if the end's block is in view.
    let end_block = view
        .doc
        .block_at(m.end.unit, m.end.byte.saturating_sub(1))?;
    if !in_view.contains(&end_block) {
        return None;
    }
    let (w, h) = (size * mark::NOTE_WIDTH_EMS, size * mark::NOTE_HEIGHT_EMS);
    let x = if rtl {
        last[0] - w - space::PX
    } else {
        last[2] + space::PX
    };
    // Raised like a superscript: its top at the text band's top.
    let y = text_band(*last, size)[1];
    Some([x, y, x + w, y + h])
}

/// The text band of the line that holds the verse number of the Verse a Mark covers: its
/// range starts at the Verse, where the number is laid out, so that is the range's first
/// line. `None` while the Verse's start is not laid out in view.
fn verse_number_line(
    view: &ReadingView,
    in_view: &[usize],
    m: &Mark,
    rects: &[[f32; 4]],
    size: f32,
) -> Option<[f32; 4]> {
    let first = rects.first()?;
    let start_block = view.doc.block_at(m.start.unit, m.start.byte)?;
    if !in_view.contains(&start_block) {
        return None;
    }
    Some(text_band(*first, size))
}

/// The colour a glyph whose middle is at `at` is painted in: its role's, unless a text-colour
/// Highlight holds it, then that colour made to read on the ground under it (the last of
/// `grounds` holding it, else the page).
pub fn glyph_color(
    palette: &TonePalette,
    role: obs_layout::ColorRole,
    at: Point<Pixels>,
    recolour: &[(Bounds<Pixels>, Rgb)],
    grounds: &[(Bounds<Pixels>, Rgb)],
) -> Rgb {
    match recolour.iter().rev().find(|(r, _)| r.contains(&at)) {
        None => palette.color(role),
        Some((_, c)) => {
            let ground = grounds
                .iter()
                .rev()
                .find(|(r, _)| r.contains(&at))
                .map_or(palette.page, |(_, g)| *g);
            palette.text_on(*c, ground)
        }
    }
}
