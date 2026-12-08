//! The Timeline Tool (#185), as the egui Shell's `shell/timeline_tab.rs` draws it: Eras,
//! Lifespans and Events on a zoomable horizontal axis, read on a worker
//! ([`crate::tool_queries`]); everything shown is engine data ([`obs_engine::timeline`]).
//!
//! The axis: year ticks on top, the Eras as a band of named periods (shading the axis beneath
//! them), then rows of Lifespans and of Events, each placed in the first row where its bar or
//! marker and its label fit. Entries that fit in no row are not drawn: a row under their kind's
//! rows counts them in "+N" chips where they are, and a chip's menu lists them (#304). What
//! the Passage emphasises is drawn in full colour, the focus ringed in gilt; the rest is
//! quieter. Drag pans, the wheel or a pinch zooms. A click on an Event opens its Passage, on a
//! Lifespan its person's Factbook, on an Era fits the view to it. Each entry on the axis is a
//! button of its own, so Tab reaches it and Enter opens it, and Earlier, Later, Zoom out, Zoom
//! in and Fit move the view without a pointer.
//!
//! The axis is laid out for the width it had in the last frame (measured as it is laid out:
//! a new width asks for one frame more); it asks for no other frame.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{Button, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, DispatchPhase, Div, FocusHandle, MouseButton, MouseDownEvent,
    MouseMoveEvent, Path, PinchEvent, Pixels, Point, Role, ScrollDelta, ScrollEvent, SharedString,
    Window, canvas, div, point, px,
};
use obs_engine::timeline::{Emphasis, Timeline, TimelineEntry, TimelineView};
use obs_engine::{Rgb, TabId};
use obs_model::EventKind;
use obs_scripture::{Passage, RefStyle, Standard, format_passage};
use serde_json::json;

use crate::Shell;
use crate::atlas::{measure_size, onward, selectable_label, tool_frame, toolbar_summary};
use crate::components::{self, WithTip as _};
use crate::guide::{PageScroll, label, label_for, loading, small_button, wrapped};
use crate::icons::Icon;
use crate::reading::CLICK_SLOP;
use crate::theme::Look;
use crate::tokens::{chart, radius, rgba, share, size, space, stroke, text};

/// The Timeline's Fit button.
pub const FIT: &str = "Fit";
/// Its Passage button (back to the Passage's focus).
pub const PASSAGE: &str = "Passage";
/// Years shown around a short focus Event: its reign and the decades either side.
const FOCUS_YEARS: f64 = 160.0;
/// Most rows of Lifespans; the rest go to Events.
const LIFESPAN_ROWS: usize = 3;
/// How far Earlier and Later move the view: a third of the axis.
const PAN_SHARE: f64 = 1.0 / 3.0;
/// Most entries a chip's tooltip names before "and N more".
const MORE_NAMED: usize = 6;

/// A Timeline Tab's state between frames (the egui `TimelineUi`): where it looks and what it
/// was fitted to, the room it was laid out in, the open chip menu and its entries' keyboard
/// handles.
#[derive(Default)]
pub struct TimelineUi {
    view: Option<TimelineView>,
    /// The Passage (or none: the whole Timeline) the view was last fitted to.
    fitted: Option<Option<Passage>>,
    /// The axis width when fitted; until the user moves the view, a new width fits it again.
    fitted_width: Option<f32>,
    moved: bool,
    /// The room under the controls, measured in the last frame.
    area: Rc<Cell<(f32, f32)>>,
    /// The axis width the last frame laid out for.
    width: f32,
    /// Where the pointer pressed on the axis and where it was last, while it is held (a drag
    /// pans).
    press: Option<(Point<Pixels>, Point<Pixels>)>,
    /// The press went past [`CLICK_SLOP`]: a drag, so its release clicks no entry (egui's
    /// `clicked()` is false once the pointer is decidedly dragging). Cleared by the next press.
    dragged: bool,
    /// The chip whose menu is open, by its first entry, and its items' keyboard handles.
    chip_menu: Option<usize>,
    chip_items: Vec<FocusHandle>,
    /// A press on the open chip: its click closes the menu, not the press outside it.
    chip_pressed: bool,
    /// Each entry's and chip's keyboard handle, so the keyboard stays on it as the view moves.
    focus: HashMap<(u8, usize), FocusHandle>,
    /// The list of the Passage's events, and the Passage it is for.
    list: PageScroll,
    list_for: Option<Option<Passage>>,
    /// Where the axis was drawn in the window, for the wheel's year.
    axis_at: Rc<Cell<(f32, f32)>>,
    /// The Timeline's first and last years, as last drawn.
    bounds: Option<(f64, f64)>,
}

impl TimelineUi {
    /// Where the Tab looked last frame (tests).
    pub fn view(&self) -> Option<TimelineView> {
        self.view
    }

    /// The axis width the last frame laid out for (tests).
    pub fn axis_width(&self) -> f32 {
        self.width
    }

    /// Whether a chip's menu is open (tests).
    pub fn chip_menu_open(&self) -> bool {
        self.chip_menu.is_some()
    }

    /// The Timeline's first and last years, as last drawn (tests).
    pub fn bounds(&self) -> Option<(f64, f64)> {
        self.bounds
    }
}

/// `a` blended `t` of the way towards `b`.
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let l = |x: u8, y: u8| {
        // A blend of two bytes is a byte.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let v = (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
        v
    };
    let ([ar, ag, ab], [br, bg, bb]) = (a.0, b.0);
    Rgb::new(l(ar, br), l(ag, bg), l(ab, bb))
}

/// A rectangle on the axis, from its left and top (points).
#[derive(Debug, Clone, Copy, PartialEq)]
struct R {
    l: f32,
    t: f32,
    r: f32,
    b: f32,
}

impl R {
    fn w(&self) -> f32 {
        self.r - self.l
    }
    fn h(&self) -> f32 {
        self.b - self.t
    }
    fn union(self, o: R) -> R {
        R {
            l: self.l.min(o.l),
            t: self.t.min(o.t),
            r: self.r.max(o.r),
            b: self.b.max(o.b),
        }
    }
    fn intersect(self, o: R) -> R {
        R {
            l: self.l.max(o.l),
            t: self.t.max(o.t),
            r: self.r.min(o.r),
            b: self.b.min(o.b),
        }
    }
    fn positive(&self) -> bool {
        self.w() > 0.0 && self.h() > 0.0
    }
    fn expand(self, x: f32, y: f32) -> R {
        R {
            l: self.l - x,
            t: self.t - y,
            r: self.r + x,
            b: self.b + y,
        }
    }
    /// An absolutely placed div over it.
    fn div(&self) -> Div {
        div()
            .absolute()
            .left(px(self.l))
            .top(px(self.t))
            .w(px(self.w()))
            .h(px(self.h()))
    }
}

/// One entry laid out on the axis this frame.
struct Placed {
    index: usize,
    /// The bar (a span) or the diamond (a point).
    shape: R,
    span: bool,
    /// Its label: where, the text (cut short to fit), its colour and width.
    label: (f32, f32, String, Rgb, f32),
    fill: Rgb,
    strong: bool,
    focus: bool,
}

/// The entries of one kind laid out in rows: those drawn, how many rows they took, and those
/// that fit in no row.
struct Rows {
    placed: Vec<Placed>,
    used: usize,
    hidden: Vec<usize>,
}

/// A "+N" chip in a kind's last row: entries that fit in no row, starting around here.
struct MoreChip {
    rect: R,
    entries: Vec<usize>,
}

/// What the axis's layout needs from the frame: the Look and text widths.
struct Measure<'a> {
    look: &'a Look,
    window: &'a Window,
}

impl Measure<'_> {
    /// `t`'s width at `size_` points (the Interface size applied).
    fn width(&self, t: &str, size_: f32) -> f32 {
        crate::library::text_width(self.window, self.look, t, size_) * self.look.zoom
    }
    /// `t` cut with "…" to `room` (the Interface size applied).
    fn elided(&self, t: &str, size_: f32, room: f32) -> String {
        crate::library::elided(self.window, self.look, t, size_, room / self.look.zoom).0
    }
    fn pt(&self, v: f32) -> f32 {
        self.look.pt(v)
    }
}

/// A chip's label: how many entries it counts.
fn more_label(n: usize) -> String {
    format!("+{n}")
}

/// What a chip counts, in words: "3 more Events", "1 more Lifespan".
pub fn more_name(timeline: &Timeline, entries: &[usize]) -> String {
    let lifespans = entries
        .iter()
        .all(|&i| timeline.entries[i].kind == EventKind::Lifespan);
    let kind = match (lifespans, entries.len()) {
        (true, 1) => "Lifespan",
        (true, _) => "Lifespans",
        (false, 1) => "Event",
        (false, _) => "Events",
    };
    format!("{} more {kind}", entries.len())
}

/// What hovering a chip says: what it counts, their titles and what a click does.
fn more_tooltip(timeline: &Timeline, entries: &[usize]) -> String {
    let mut text_ = format!("{} with no room here:", more_name(timeline, entries));
    for &i in entries.iter().take(MORE_NAMED) {
        text_.push_str(&format!("\n{}", timeline.entries[i].title));
    }
    if entries.len() > MORE_NAMED {
        text_.push_str(&format!("\nand {} more", entries.len() - MORE_NAMED));
    }
    text_.push_str("\nClick to list them, or zoom in");
    text_
}

/// An entry's accessible name: what it is, its title and its dates.
pub fn entry_name(e: &TimelineEntry) -> String {
    let kind = match e.kind {
        EventKind::Era => "Era",
        EventKind::Lifespan => "Lifespan",
        EventKind::Event => "Event",
    };
    format!("{kind}: {}, {}", e.title, e.dates)
}

/// What hovering an entry says: title, dates, people (of an Event), Passages and what a click
/// does.
fn entry_tooltip(e: &TimelineEntry) -> String {
    let mut text_ = format!("{}\n{}", e.title, e.dates);
    let people: Vec<&str> = e.people.iter().map(|p| p.name.as_str()).collect();
    if !people.is_empty() && e.kind == EventKind::Event {
        text_.push_str(&format!("\n{}", people.join(", ")));
    }
    if !e.passages.is_empty() {
        let refs: Vec<String> = e
            .passages
            .iter()
            .take(3)
            .map(|p| format_passage(*p, &Standard, RefStyle::Short))
            .collect();
        text_.push_str(&format!("\n{}", refs.join("; ")));
    }
    text_.push_str(match e.kind {
        EventKind::Event => "\nClick to open its Passage",
        EventKind::Lifespan => "\nClick for their Factbook",
        EventKind::Era => "\nClick to show the whole Era",
    });
    text_
}

/// Lay out the entries of `kind` in view into at most `rows` rows from `top`: emphasised ones
/// first, so they get room, each in the first row where it and its label fit. An entry that
/// fits in no row is not drawn (it would cover others' labels, #304) but returned as hidden
/// (the egui `place_rows`).
#[allow(clippy::too_many_arguments)]
fn place_rows(
    m: &Measure<'_>,
    timeline: &Timeline,
    emphasis: &Emphasis,
    kind: EventKind,
    top: f32,
    rows: usize,
    width: f32,
    x: &dyn Fn(f64) -> f32,
) -> Rows {
    let ch = m.look.chrome;
    let (bar, strong_bar) = match kind {
        EventKind::Lifespan => (
            mix(ch.field, ch.verdigris, chart::TINT_STRONG),
            ch.verdigris,
        ),
        _ => (mix(ch.field, ch.lapis, chart::TINT_STRONG), ch.lapis),
    };
    let point_fill = (mix(ch.field, ch.muted, chart::POINT), ch.lapis);
    let (xs, xxs, xxl, gap) = (
        m.pt(space::XS),
        m.pt(space::XXS),
        m.pt(space::XXL),
        m.pt(space::M),
    );
    let (diamond, inset, row_h) = (
        m.pt(chart::DIAMOND),
        m.pt(chart::BAR_INSET),
        m.pt(chart::ROW),
    );
    let mut items: Vec<(usize, &TimelineEntry, bool)> = timeline
        .of_kind(kind)
        .filter(|(_, e)| x(e.to) >= -xs && x(e.from) <= width + xs)
        .map(|(i, e)| (i, e, emphasis.entries.contains(&i)))
        .collect();
    items.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.from.total_cmp(&b.1.from)));
    let mut taken: Vec<Vec<(f32, f32)>> = vec![Vec::new(); rows.max(1)];
    let mut out = Vec::new();
    let mut hidden = Vec::new();
    for (index, e, strong) in items {
        let focus = emphasis.focus == Some(index);
        let (x0, x1) = (x(e.from), x(e.to));
        let span = e.is_span() && x1 - x0 >= inset;
        let (start, end) = if span {
            (x0, x1)
        } else {
            (x0 - diamond, x0 + diamond)
        };
        let fill = match (span, strong) {
            (true, true) => strong_bar,
            (true, false) => bar,
            (false, true) => point_fill.1,
            (false, false) => point_fill.0,
        };
        // The label inside a bar wide enough for it (on the bar's colour), else after it, or
        // before it when there is no room after it on the axis.
        let text_color = if strong { ch.ink } else { ch.muted };
        let full = m.width(&e.title, text::SMALL);
        let visible_start = start.max(0.0);
        let inside = span && end.min(width) - visible_start >= full + gap;
        let after = end.max(visible_start) + xs;
        let (room_after, room_before) = (width - after, start - xs);
        // With no room either side, the side with more, the label cut short to fit it.
        let before = !inside && full > room_after && room_before > room_after;
        let room = if before { room_before } else { room_after };
        let (title, w) = if !inside && full > room && room > xxl {
            let cut = m.elided(&e.title, text::SMALL, room);
            let w = m.width(&cut, text::SMALL);
            (cut, w)
        } else {
            (e.title.clone(), full)
        };
        let label_x = if inside {
            visible_start + xs
        } else if before {
            start - xs - w
        } else {
            after
        };
        let wanted = if before {
            (label_x - gap, end + gap)
        } else if inside {
            (start, end + gap)
        } else {
            (start, after + w + gap)
        };
        let Some(row) = taken
            .iter()
            .position(|r| r.iter().all(|&(a, b)| wanted.1 <= a || wanted.0 >= b))
        else {
            hidden.push(index);
            continue;
        };
        taken[row].push(wanted);
        // A few dozen rows at most.
        #[allow(clippy::cast_precision_loss)]
        let y = top + row as f32 * row_h;
        let shape = if span {
            R {
                l: x0,
                t: y + inset,
                r: x1.max(x0 + inset),
                b: y + row_h - inset,
            }
        } else {
            let c = y + row_h / 2.0;
            R {
                l: x0 - diamond,
                t: c - diamond,
                r: x0 + diamond,
                b: c + diamond,
            }
        };
        let color = if inside {
            crate::theme::text_on(fill, m.look)
        } else {
            text_color
        };
        let _ = xxs;
        out.push(Placed {
            index,
            shape,
            span,
            label: (label_x, y, title, color, w),
            fill,
            strong,
            focus,
        });
    }
    // Quieter entries first, so emphasised ones are drawn over them.
    out.sort_by_key(|p| (p.strong, p.focus));
    let used = taken
        .iter()
        .rposition(|r| !r.is_empty())
        .map_or(0, |r| r + 1);
    Rows {
        placed: out,
        used,
        hidden,
    }
}

/// The "+N" chips for `hidden` entries in the row at `y`: one at the start of each group of
/// them, a group taking in every entry that starts under its chip, and no two chips touching
/// (the egui `more_chips`).
fn more_chips(
    m: &Measure<'_>,
    timeline: &Timeline,
    hidden: &[usize],
    y: f32,
    width: f32,
    x: &dyn Fn(f64) -> f32,
) -> Vec<MoreChip> {
    let chip_w = |n: usize| m.width(&more_label(n), text::CAPTION) + 2.0 * m.pt(space::S);
    let gap = m.pt(space::M);
    let mut starts: Vec<(f32, usize)> = hidden
        .iter()
        .map(|&i| (x(timeline.entries[i].from).clamp(0.0, width), i))
        .collect();
    starts.sort_by(|a, b| a.0.total_cmp(&b.0));
    // (left edge, entries), left to right.
    let mut groups: Vec<(f32, Vec<usize>)> = Vec::new();
    for (start, i) in starts {
        match groups.last_mut() {
            Some((left, entries)) if start < *left + chip_w(entries.len() + 1) + gap => {
                entries.push(i);
            }
            _ => groups.push((start, vec![i])),
        }
    }
    // Inside the axis: a chip pushed left from its right end joins the chip it then reaches.
    let (xxs, row_h) = (m.pt(space::XXS), m.pt(chart::ROW));
    let mut chips: Vec<MoreChip> = Vec::new();
    for (mut left, mut entries) in groups {
        loop {
            let w = chip_w(entries.len());
            let at = left.min(width - w).max(0.0);
            match chips.pop() {
                Some(mut prev) if at < prev.rect.r + gap => {
                    left = prev.rect.l;
                    prev.entries.append(&mut entries);
                    entries = prev.entries;
                }
                prev => {
                    chips.extend(prev);
                    chips.push(MoreChip {
                        rect: R {
                            l: at,
                            t: y + xxs,
                            r: at + w,
                            b: y + row_h - xxs,
                        },
                        entries,
                    });
                    break;
                }
            }
        }
    }
    chips
}

/// What a click on an entry (or a row of the list) asks for.
#[derive(Debug, Clone)]
enum Act {
    /// An entry on the axis or in a chip's menu: its Passage, Factbook or Era.
    Entry(usize, bool),
    /// A list row's title: the view on it.
    Show(usize),
    Passage(Passage, bool),
    Factbook(String, bool),
}

impl Shell {
    /// Timeline Tab `tab`'s state (tests: where it looks, its axis's width).
    pub fn timeline_ui(&self, tab: TabId) -> Option<&TimelineUi> {
        self.timelines.get(&tab)
    }

    /// The Timeline Tab's page: the Timeline's loading and error states, its missing-resource
    /// state with no index that has events, else the controls, the axis and the Passage's
    /// events under it.
    pub(crate) fn timeline_content(
        &mut self,
        tab: TabId,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.tab_page(tab).scroll.begin(window, cx);
        let shown = (self.session.workspace.tab(tab)).and_then(|t| t.shown_passage());
        let threaded = self.session.jobs().is_threaded();
        let timeline: Arc<Timeline> =
            match self.tool_queries.timeline(&self.session.library, threaded) {
                None => {
                    window.request_animation_frame();
                    let state = loading("Reading the Timeline…".into(), look);
                    return tool_frame(look).child(state).into_any_element();
                }
                Some(Err(e)) => {
                    let message = "The Timeline could not be read.";
                    let state = self.error_state(tab, message, &e, look, cx);
                    return tool_frame(look).child(state).into_any_element();
                }
                Some(Ok(t)) => t,
            };
        if timeline.is_empty() {
            let empty = self.session.timeline_empty_state();
            let state = self.missing_resource(tab, empty.message, &empty.missing, look, cx);
            return tool_frame(look).child(state).into_any_element();
        }
        let Some(bounds) = timeline.bounds() else {
            return tool_frame(look).into_any_element();
        };
        let emphasis = shown.map(|p| timeline.emphasis(p)).unwrap_or_default();
        let focus = emphasis.focus;
        let controls = self.timeline_controls(tab, &timeline, shown, &emphasis, look, window, cx);
        let ui = self.timelines.entry(tab).or_default();
        let area = Rc::clone(&ui.area);
        let (w, h) = area.get();
        let listed: Vec<usize> = (timeline.events_in(&emphasis).into_iter())
            .filter_map(|e| {
                (timeline.entries.iter()).position(|o| o.id == e.id && o.index_id == e.index_id)
            })
            .collect();
        let caption_h = look.pt(size::CONTROL_COMPACT);
        let list_h = if listed.is_empty() {
            0.0
        } else {
            (h * share::LIST).clamp(look.pt(size::ROW_DOUBLE), look.pt(size::SIDE_LIST))
        };
        let axis_h = (h - list_h - caption_h).max(look.pt(chart::AXIS_MIN));
        let width = f64::from(w);
        let fit_pad = f64::from(look.pt(space::XXL));
        let resized = ui.fitted_width != Some(w);
        if w > 0.0 && (ui.fitted != Some(shown) || ui.view.is_none() || (resized && !ui.moved)) {
            ui.view = Some(match focus.map(|i| &timeline.entries[i]) {
                Some(f) => TimelineView::around(f, FOCUS_YEARS, width),
                None => TimelineView::fit(bounds.0, bounds.1, width, fit_pad),
            });
            ui.fitted = Some(shown);
            ui.fitted_width = Some(w);
            ui.moved = false;
        }
        ui.width = w;
        ui.bounds = Some(bounds);
        // Another Passage's events start at their top (egui's list is the Passage's own).
        if ui.list_for != Some(shown) {
            ui.list_for = Some(shown);
            ui.list.handle.set_offset(point(px(0.0), px(0.0)));
        }
        let axis = (w > 0.0).then(|| {
            self.timeline_axis(
                tab, &timeline, &emphasis, bounds, w, axis_h, look, window, cx,
            )
        });
        let list = self.timeline_list(
            tab, &timeline, shown, &emphasis, &listed, list_h, look, window, cx,
        );
        let sources = format!(
            "Dates as {} gives them; “c.” marks a date the source gives as approximate.",
            timeline.sources.join(", ")
        );
        let room = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .gap(px(look.pt(space::XS)))
            .children(axis)
            .children(list)
            .child(crate::guide::hint_for(
                ("timeline-sources", tab.0),
                sources,
                look,
            ))
            .child(measure_size(area));
        tool_frame(look)
            .child(controls)
            .child(room)
            .into_any_element()
    }

    /// Earlier, Later, Zoom out, Zoom in, Fit, Passage (with a focus), and what the Passage
    /// brings out.
    #[allow(clippy::too_many_arguments)]
    fn timeline_controls(
        &mut self,
        tab: TabId,
        timeline: &Arc<Timeline>,
        shown: Option<Passage>,
        emphasis: &Emphasis,
        look: &Look,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bounds = timeline.bounds().unwrap_or((0.0, 1.0));
        let focus = emphasis.focus.map(|i| &timeline.entries[i]);
        let mv = move |this: &mut Shell, f: &dyn Fn(&mut TimelineUi, f64)| {
            this.session.workspace.user_focused(tab);
            if let Some(ui) = this.timelines.get_mut(&tab)
                && ui.width > 0.0
            {
                let width = f64::from(ui.width);
                f(ui, width);
                ui.moved = true;
            }
        };
        let earlier = small_button(("timeline-earlier", tab.0), "Earlier", look)
            .with_tip("Show earlier years")
            .on_click(cx.listener(move |this, _, _, cx| {
                mv(this, &|ui, w| {
                    if let Some(v) = ui.view.as_mut() {
                        v.pan(PAN_SHARE * w, bounds);
                    }
                });
                cx.notify();
            }));
        let later = small_button(("timeline-later", tab.0), "Later", look)
            .with_tip("Show later years")
            .on_click(cx.listener(move |this, _, _, cx| {
                mv(this, &|ui, w| {
                    if let Some(v) = ui.view.as_mut() {
                        v.pan(-PAN_SHARE * w, bounds);
                    }
                });
                cx.notify();
            }));
        let compact = |b: Button| {
            b.h(px(look.pt(size::CONTROL_COMPACT)))
                .w(px(look.pt(size::CONTROL_COMPACT)))
        };
        let zoom = move |factor: f64| {
            move |this: &mut Shell,
                  _: &gpui_kit::ClickEvent,
                  _: &mut Window,
                  cx: &mut Context<Shell>| {
                mv(this, &|ui, w| {
                    if let Some(v) = ui.view.as_mut() {
                        v.zoom_about(factor, w / 2.0, w, bounds);
                    }
                });
                cx.notify();
            }
        };
        let out = compact(components::icon_button(
            ("timeline-zoom-out", tab.0),
            Icon::ZoomOut,
            "Zoom out",
            look,
        ))
        .on_click(cx.listener(zoom(0.5)));
        let inn = compact(components::icon_button(
            ("timeline-zoom-in", tab.0),
            Icon::ZoomIn,
            "Zoom in",
            look,
        ))
        .on_click(cx.listener(zoom(2.0)));
        let fit_pad = f64::from(look.pt(space::XXL));
        let fit = small_button(("timeline-fit", tab.0), FIT, look)
            .with_tip("Show the whole Timeline")
            .on_click(cx.listener(move |this, _, _, cx| {
                mv(this, &|ui, w| {
                    ui.view = Some(TimelineView::fit(bounds.0, bounds.1, w, fit_pad));
                });
                cx.notify();
            }));
        let again = focus.map(|f| {
            small_button(("timeline-passage", tab.0), PASSAGE, look)
                .with_tip(format!("Show {} again", f.title))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.session.workspace.user_focused(tab);
                    if let Some(ui) = this.timelines.get_mut(&tab) {
                        ui.fitted = None;
                    }
                    cx.notify();
                }))
        });
        let room = self.timelines.get(&tab).map_or(0.0, |ui| ui.area.get().0);
        let status = match (shown, focus) {
            (Some(p), Some(_)) => {
                let n = timeline.events_in(emphasis).len();
                format!(
                    "{} · {}",
                    format_passage(emphasis.widened.unwrap_or(p), &Standard, RefStyle::Long),
                    if n == 1 {
                        "1 event".to_string()
                    } else {
                        format!("{n} events")
                    }
                )
            }
            (Some(p), None) => format!(
                "{} · no event on the Timeline",
                format_passage(p, &Standard, RefStyle::Long)
            ),
            (None, _) => {
                "Enter a Bible reference or join a Link set to bring its events out".to_string()
            }
        };
        wrapped(look)
            .child(earlier)
            .child(later)
            .child(out)
            .child(inn)
            .child(fit)
            .children(again)
            .child(toolbar_summary(
                ("timeline-status", tab.0),
                status,
                room,
                look,
                window,
            ))
            .into_any_element()
    }

    /// The keyboard handle of entry or chip `key` of Tab `tab`'s axis, made on first use.
    fn timeline_focus(
        &mut self,
        tab: TabId,
        key: (u8, usize),
        cx: &mut Context<Self>,
    ) -> FocusHandle {
        let ui = self.timelines.entry(tab).or_default();
        ui.focus
            .entry(key)
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// The axis, `width` × `height` points: drawn, and its entries and chips as buttons over it
    /// (the egui `axis`).
    #[allow(clippy::too_many_arguments)]
    fn timeline_axis(
        &mut self,
        tab: TabId,
        timeline: &Arc<Timeline>,
        emphasis: &Emphasis,
        bounds: (f64, f64),
        width: f32,
        height: f32,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let Some(v) = self.timelines.get(&tab).and_then(|u| u.view) else {
            return div().into_any_element();
        };
        let wf = f64::from(width);
        let x = |year: f64| -> f32 {
            // Screen points fit in f32.
            #[allow(clippy::cast_possible_truncation)]
            let p = v.x(year, wf) as f32;
            p
        };
        let m = Measure { look, window };
        let (from, to) = v.visible(wf);
        // A year on the axis fits in an i32.
        #[allow(clippy::cast_possible_truncation)]
        let name = format!(
            "Timeline from {} to {}",
            obs_engine::timeline::year_label(from.round() as i32),
            obs_engine::timeline::year_label(to.round() as i32)
        );
        let axis_r = R {
            l: 0.0,
            t: 0.0,
            r: width,
            b: height,
        };
        let mut art = div()
            .id(("timeline-axis", tab.0))
            .role(Role::Image)
            .aria_label(SharedString::from(name))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .bg(rgba(ch.field));
        let mut texts: Vec<AnyElement> = Vec::new();
        let text_at = |l: f32, t: f32, h: f32, s: String, color: Rgb, size_: f32| {
            div()
                .absolute()
                .left(px(l))
                .top(px(t))
                .h(px(h))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .child(label(s, color, look.pt(size_)))
                .into_any_element()
        };
        // Eras: shading down the axis, then the band of names.
        let era_top = m.pt(chart::TICKS);
        let band_h = m.pt(chart::BAND);
        let band_bottom = era_top + band_h;
        let mut hits: Vec<(R, usize)> = Vec::new();
        let eras: Vec<(usize, usize, f32, f32)> = timeline
            .of_kind(EventKind::Era)
            .enumerate()
            .map(|(n, (i, era))| (n, i, x(era.from), x(era.to)))
            .filter(|&(_, _, x0, x1)| x1 >= 0.0 && x0 <= width)
            .collect();
        let era_tint = |n: usize| {
            if n.is_multiple_of(2) {
                ch.lapis
            } else {
                ch.verdigris
            }
        };
        for &(n, i, x0, x1) in &eras {
            let strong = emphasis.entries.contains(&i);
            let shade = mix(
                ch.field,
                era_tint(n),
                if strong {
                    chart::SHADE_STRONG
                } else {
                    chart::SHADE
                },
            );
            art = art.child(
                R {
                    l: x0,
                    t: band_bottom,
                    r: x1,
                    b: height,
                }
                .div()
                .bg(rgba(shade)),
            );
        }
        // Ticks, under the Eras' names. Each grid line is a stroke (a border with no fill), as
        // egui's `line_segment`: a line the labels cross, not what they are drawn on. The line
        // is the left border of a quad twice as wide: a quad only as wide as its border drew
        // it one device pixel wide at 2x, not the hairline's two.
        let grid = mix(ch.field, ch.rule, chart::GRID);
        for (year, tick) in v.ticks(wf, f64::from(m.pt(chart::TICK_SPACING))) {
            let tx = x(year);
            art = art.child(
                R {
                    l: tx - m.pt(stroke::HAIR) / 2.0,
                    t: era_top - m.pt(chart::TICK),
                    r: tx + m.pt(stroke::HAIR) * 1.5,
                    b: height,
                }
                .div()
                .border_l(px(m.pt(stroke::HAIR)))
                .border_color(rgba(grid)),
            );
            let tw = m.width(&tick, text::CAPTION);
            let at = tx - tw / 2.0;
            if at >= 0.0 && at + tw <= width {
                texts.push(text_at(
                    at,
                    m.pt(space::XXS),
                    m.pt(text::CAPTION_LINE),
                    tick,
                    ch.muted,
                    text::CAPTION,
                ));
            }
        }
        for &(n, i, x0, x1) in &eras {
            let era = &timeline.entries[i];
            let strong = emphasis.entries.contains(&i);
            let fill = mix(
                ch.field,
                era_tint(n),
                if strong {
                    chart::TINT_STRONG
                } else {
                    chart::TINT
                },
            );
            let band = R {
                l: x0,
                t: era_top,
                r: x1,
                b: band_bottom,
            };
            let visible = band.intersect(axis_r);
            art = art.child(visible.div().bg(rgba(fill)));
            hits.push((visible, i));
            let tw = m.width(&era.title, text::SMALL);
            if tw + m.pt(space::M) <= visible.w() {
                texts.push(text_at(
                    visible.l + (visible.w() - tw) / 2.0,
                    era_top,
                    band_h,
                    era.title.clone(),
                    ch.ink,
                    text::SMALL,
                ));
            }
        }
        // Rows of Lifespans, then of Events.
        let row_h = m.pt(chart::ROW);
        let rows_top = band_bottom + m.pt(space::S);
        // The axis is a few hundred points tall: a few dozen rows.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let all_rows = (((height - rows_top) / row_h).floor() as usize).max(2);
        let place =
            |kind, top, rows| place_rows(&m, timeline, emphasis, kind, top, rows, width, &x);
        let mut chips: Vec<MoreChip> = Vec::new();
        // Lifespans that fit in none of their rows: counted in a row under them.
        let lifespans = place(
            EventKind::Lifespan,
            rows_top,
            LIFESPAN_ROWS.min(all_rows / 3).max(1),
        );
        let mut life_rows = lifespans.used;
        // A few dozen rows at most.
        #[allow(clippy::cast_precision_loss)]
        if !lifespans.hidden.is_empty() {
            let y = rows_top + life_rows as f32 * row_h;
            chips.extend(more_chips(&m, timeline, &lifespans.hidden, y, width, &x));
            life_rows += 1;
        }
        #[allow(clippy::cast_precision_loss)]
        let events_top = if life_rows == 0 {
            rows_top
        } else {
            rows_top + life_rows as f32 * row_h + m.pt(space::XS)
        };
        // Events that fit in none of the rows left: counted in the axis's last row.
        let event_rows = all_rows.saturating_sub(life_rows).max(1);
        let mut events = place(EventKind::Event, events_top, event_rows);
        if !events.hidden.is_empty() && event_rows > 1 {
            events = place(EventKind::Event, events_top, event_rows - 1);
            #[allow(clippy::cast_precision_loss)]
            let y = events_top + (event_rows - 1) as f32 * row_h;
            chips.extend(more_chips(&m, timeline, &events.hidden, y, width, &x));
        }
        let mut diamonds: Vec<(R, Rgb)> = Vec::new();
        let label_h = m.pt(text::SMALL) * 1.25;
        for p in lifespans.placed.iter().chain(&events.placed) {
            if p.span {
                art = art.child(p.shape.div().rounded(px(m.pt(radius::S))).bg(rgba(p.fill)));
            } else {
                diamonds.push((p.shape, p.fill));
            }
            if p.focus {
                let ring = m.pt(stroke::THICK);
                let out = p
                    .shape
                    .expand(m.pt(space::XXS) + ring, m.pt(space::XXS) + ring);
                art = art.child(
                    out.div()
                        .rounded(px(m.pt(radius::S) + ring))
                        .border(px(ring))
                        .border_color(rgba(ch.gilt)),
                );
            }
            let (lx, ly, ref t, color, w) = p.label;
            texts.push(text_at(lx, ly, row_h, t.clone(), color, text::SMALL));
            let ty = ly + (row_h - label_h) / 2.0;
            let hit = p.shape.expand(0.0, m.pt(space::XXS)).union(R {
                l: lx,
                t: ty,
                r: lx + w,
                b: ty + label_h,
            });
            hits.push((hit.intersect(axis_r), p.index));
        }
        let art = art
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        for (r, fill) in &diamonds {
                            let (cx_, cy) = ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0);
                            let d = r.w() / 2.0;
                            let at = |dx: f32, dy: f32| {
                                point(b.origin.x + px(cx_ + dx), b.origin.y + px(cy + dy))
                            };
                            let solid = (point(0.0, 1.0), point(0.0, 1.0), point(0.0, 1.0));
                            let mut path = Path::new(at(0.0, -d));
                            path.push_triangle((at(0.0, -d), at(d, 0.0), at(0.0, d)), solid);
                            path.push_triangle((at(0.0, -d), at(0.0, d), at(-d, 0.0)), solid);
                            window.paint_path(path, rgba(*fill));
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .children(texts)
            .test_support();
        // The axis takes drags (a pan), the wheel and a pinch (a zoom); its entries take clicks
        // and the keyboard. Where it is in the window, for the wheel's year.
        let at = Rc::clone(&self.timelines.entry(tab).or_default().axis_at);
        // While the left button is down after a press on the axis, the drag follows the
        // pointer wherever it is (the axis's own mouse-move handler hears it only over the
        // axis), as egui's drag does.
        let shell = cx.entity().downgrade();
        let record = canvas(
            move |b, _, _| at.set((b.origin.x.as_f32(), b.origin.y.as_f32())),
            move |_, _, window, _| {
                let shell = shell.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let _ = shell.update(cx, |this, cx| {
                        if this.timeline_drag(tab, e, bounds) {
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_0();
        let zoom_at = move |this: &mut Shell, factor: f64, pos: Point<Pixels>| {
            let Some(ui) = this.timelines.get_mut(&tab) else {
                return false;
            };
            let wf = f64::from(ui.width);
            let left = ui.axis_at.get().0;
            let Some(v) = ui.view.as_mut() else {
                return false;
            };
            v.zoom_about(factor, f64::from(pos.x.as_f32() - left), wf, bounds);
            ui.moved = true;
            true
        };
        let input = div()
            .id(("timeline-axis-input", tab.0))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, _| {
                    if let Some(ui) = this.timelines.get_mut(&tab) {
                        ui.press = Some((e.position, e.position));
                        ui.dragged = false;
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| {
                    if let Some(ui) = this.timelines.get_mut(&tab) {
                        ui.press = None;
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, _| {
                    if let Some(ui) = this.timelines.get_mut(&tab) {
                        ui.press = None;
                    }
                }),
            )
            .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                let speed = f64::from(this.session.appearance.scroll_speed);
                let (dx, dy) = match e.delta {
                    ScrollDelta::Pixels(p) => (p.x.as_f32(), p.y.as_f32()),
                    ScrollDelta::Lines(l) => (
                        l.x * crate::reading::LINE_STEP,
                        l.y * crate::reading::LINE_STEP,
                    ),
                };
                // Wheel zoom is the same at every Scroll speed (#293); a sideways swipe
                // scrolls the axis at it.
                let factor = (f64::from(dy) / 300.0).exp();
                let mut moved = false;
                if (factor - 1.0).abs() > 1e-6 {
                    moved |= zoom_at(this, factor, e.position);
                }
                if dx != 0.0
                    && let Some(ui) = this.timelines.get_mut(&tab)
                    && let Some(v) = ui.view.as_mut()
                {
                    v.pan(f64::from(dx) * speed, bounds);
                    ui.moved = true;
                    moved = true;
                }
                if moved {
                    cx.notify();
                }
            }))
            .on_pinch(cx.listener(move |this, e: &PinchEvent, _, cx| {
                let factor = f64::from(1.0 + e.delta);
                if factor > 0.0 && (factor - 1.0).abs() > 1e-6 && zoom_at(this, factor, e.position)
                {
                    cx.notify();
                }
            }));
        // Each entry is a button on top of the axis, in drawing order, so the last drawn under
        // the pointer takes the click; Tab reaches each one and Enter or Space opens it, and a
        // screen reader names it (#182).
        let ring = rgba(ch.lapis);
        let focus_w = look.focus_width();
        let mut buttons: Vec<AnyElement> = Vec::new();
        for (hit, i) in hits {
            if !hit.positive() {
                continue;
            }
            let e = &timeline.entries[i];
            let focus = self.timeline_focus(tab, (0, i), cx);
            let button = Button::new(SharedString::from(format!("timeline-entry-{}-{i}", tab.0)))
                .accessibility_label(entry_name(e))
                .track_focus(&focus)
                .absolute()
                .left(px(hit.l))
                .top(px(hit.t))
                .w(px(hit.w()))
                .h(px(hit.h()))
                .rounded(px(m.pt(radius::S)))
                .border(px(look.focus_width()))
                .border_color(gpui_kit::transparent_black())
                .focus_visible(move |s| s.border_color(ring))
                .cursor_pointer()
                .with_tip(entry_tooltip(e))
                .on_click(cx.listener(move |this, ev: &gpui_kit::ClickEvent, _, cx| {
                    if this.timeline_dragged(tab, ev) {
                        return;
                    }
                    let new_tab = crate::guide::new_tab(ev);
                    this.timeline_act(tab, Act::Entry(i, new_tab), ev, cx);
                }));
            buttons.push(button.into_any_element());
        }
        // Each chip is a button too; its menu lists what it counts, each item opening like a
        // click on the entry.
        // A chip whose menu is open but which is no longer drawn (the view moved) closes it, and
        // so does the keyboard leaving the menu and its chip (Tab past its last item).
        let mut open_chip = self.timelines.get(&tab).and_then(|u| u.chip_menu);
        let keyboard_in_menu = |ui: &TimelineUi, first: usize| {
            (ui.chip_items.iter())
                .chain(ui.focus.get(&(1, first)))
                .any(|f| f.is_focused(window))
        };
        if open_chip.is_some_and(|first| {
            !chips.iter().any(|c| c.entries[0] == first)
                || (self.timelines.get(&tab)).is_some_and(|ui| !keyboard_in_menu(ui, first))
        }) {
            if let Some(ui) = self.timelines.get_mut(&tab) {
                ui.chip_menu = None;
            }
            open_chip = None;
        }
        let mut menu: Option<AnyElement> = None;
        for chip in &chips {
            let first = chip.entries[0];
            let focus = self.timeline_focus(tab, (1, first), cx);
            let open = open_chip == Some(first);
            let r = chip.rect.intersect(axis_r);
            let name = more_name(timeline, &chip.entries);
            let n = chip.entries.len();
            let button = Button::new(SharedString::from(format!(
                "timeline-more-{}-{first}",
                tab.0
            )))
            .accessibility_label(name)
            .aria_expanded(open)
            .track_focus(&focus)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m.pt(radius::PILL)))
            .bg(rgba(ch.field))
            .border(px(m.pt(stroke::HAIR)))
            .border_color(rgba(ch.rule))
            .focus_visible(move |s| s.border(px(focus_w)).border_color(ring))
            .with_tip(more_tooltip(timeline, &chip.entries))
            .child(label(more_label(n), ch.ink, m.pt(text::CAPTION)))
            .on_click(cx.listener(
                move |this, ev: &gpui_kit::ClickEvent, window, cx| {
                    if this.timeline_dragged(tab, ev) {
                        return;
                    }
                    this.session.workspace.user_focused(tab);
                    let Some(ui) = this.timelines.get_mut(&tab) else {
                        return;
                    };
                    if ui.chip_menu == Some(first) {
                        ui.chip_menu = None;
                    } else {
                        ui.chip_menu = Some(first);
                        while ui.chip_items.len() < n {
                            ui.chip_items.push(cx.focus_handle());
                        }
                        let item = ui.chip_items[0].clone();
                        window.focus(&item, cx);
                    }
                    cx.notify();
                },
            ));
            buttons.push(
                div()
                    .absolute()
                    .left(px(r.l))
                    .top(px(r.t))
                    .w(px(r.w()))
                    .h(px(r.h()))
                    .capture_any_mouse_down(cx.listener(move |this, _, _, _| {
                        if let Some(ui) = this.timelines.get_mut(&tab) {
                            ui.chip_pressed = ui.chip_menu == Some(first);
                        }
                    }))
                    .child(button)
                    .into_any_element(),
            );
            if open {
                menu = Some(self.chip_menu(tab, timeline, &chip.entries, r, look, cx));
            }
        }
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .child(art)
            .child(input)
            .children(buttons)
            .children(menu)
            .child(record)
            .into_any_element()
    }

    /// A chip's menu (#304): each Event or Lifespan it counts, "title · dates", opening as a
    /// click on it would; the keyboard on its first item (↑ ↓, Enter, Esc, a press outside).
    fn chip_menu(
        &mut self,
        tab: TabId,
        timeline: &Arc<Timeline>,
        entries: &[usize],
        under: R,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(ui) = self.timelines.get(&tab) else {
            return div().into_any_element();
        };
        let items: Vec<FocusHandle> =
            ui.chip_items[..entries.len().min(ui.chip_items.len())].to_vec();
        let chip_focus = ui.focus.get(&(1, entries[0])).cloned();
        let mut list = div()
            .id(("timeline-chip-items", tab.0))
            .flex()
            .flex_col()
            .max_h(px(look.pt(size::LIST_TALL)))
            .overflow_y_scroll();
        for (k, &i) in entries.iter().enumerate() {
            let e = &timeline.entries[i];
            let mut item = components::menu_item(
                SharedString::from(format!("timeline-chip-item-{}-{i}", tab.0)),
                format!("{} · {}", e.title, e.dates),
                None,
                look,
            )
            .with_tip(entry_tooltip(e));
            if let Some(f) = items.get(k) {
                item = item.track_focus(f);
            }
            let back = chip_focus.clone();
            list = list.child(item.on_click(cx.listener(
                move |this, ev: &gpui_kit::ClickEvent, window, cx| {
                    if let Some(ui) = this.timelines.get_mut(&tab) {
                        ui.chip_menu = None;
                    }
                    if let Some(f) = &back {
                        window.focus(f, cx);
                    }
                    let new_tab = crate::guide::new_tab(ev);
                    this.timeline_act(tab, Act::Entry(i, new_tab), ev, cx);
                },
            )));
        }
        let keys = items.clone();
        let out_back = chip_focus.clone();
        let back = chip_focus;
        let m = components::menu("Entries", look)
            .occlude()
            .child(list)
            .on_key_down(
                cx.listener(move |this, e: &gpui_kit::KeyDownEvent, window, cx| {
                    let at = keys.iter().position(|f| f.is_focused(window));
                    let n = keys.len().max(1);
                    let next = match (e.keystroke.key.as_str(), at) {
                        ("escape", _) => {
                            if let Some(ui) = this.timelines.get_mut(&tab) {
                                ui.chip_menu = None;
                            }
                            if let Some(f) = &back {
                                window.focus(f, cx);
                            }
                            cx.stop_propagation();
                            cx.notify();
                            return;
                        }
                        ("down", Some(i)) => (i + 1) % n,
                        ("down", None) => 0,
                        ("up", Some(i)) => (i + n - 1) % n,
                        ("up", None) => n - 1,
                        _ => return,
                    };
                    if let Some(f) = keys.get(next) {
                        window.focus(f, cx);
                    }
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down_out(cx.listener(move |this, _, window, cx| {
                let Some(ui) = this.timelines.get_mut(&tab) else {
                    return;
                };
                if !std::mem::take(&mut ui.chip_pressed) && ui.chip_menu.is_some() {
                    ui.chip_menu = None;
                    // The keyboard leaves the menu for its chip, not for an item gone.
                    if ui.chip_items.iter().any(|f| f.is_focused(window))
                        && let Some(f) = &out_back
                    {
                        window.focus(f, cx);
                    }
                    cx.notify();
                }
            }));
        div()
            .absolute()
            .left(px(under.l))
            .top(px(under.b))
            .child(
                gpui_kit::deferred(
                    gpui_kit::anchored()
                        .position_mode(gpui_kit::AnchoredPositionMode::Local)
                        .position(point(px(0.0), px(look.pt(space::XXS))))
                        .snap_to_window()
                        .child(m),
                )
                .with_priority(1),
            )
            .into_any_element()
    }

    /// The Passage's events under the axis: each a row with its title (the view on it), dates,
    /// Passages (open them) and the people it names (their Factbooks).
    #[allow(clippy::too_many_arguments)]
    fn timeline_list(
        &mut self,
        tab: TabId,
        timeline: &Arc<Timeline>,
        shown: Option<Passage>,
        emphasis: &Emphasis,
        listed: &[usize],
        list_h: f32,
        look: &Look,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if listed.is_empty() {
            return None;
        }
        let ch = look.chrome;
        let heading = match (shown, emphasis.widened) {
            (Some(p), Some(chapter)) => format!(
                "In {} (no event tells {})",
                format_passage(chapter, &Standard, RefStyle::Long),
                format_passage(p, &Standard, RefStyle::Short)
            ),
            (Some(p), None) => format!("In {}", format_passage(p, &Standard, RefStyle::Long)),
            (None, _) => String::new(),
        };
        let scroll = self.timelines.entry(tab).or_default().list.clone();
        scroll.begin(window, cx);
        let mut rows = self
            .page_scroll(("timeline-events", tab.0), &scroll, cx)
            .flex()
            .flex_col()
            .max_h(px((list_h - look.pt(size::CONTROL_COMPACT)).max(0.0)))
            .gap(px(look.pt(space::XS)));
        for &i in listed {
            let e = &timeline.entries[i];
            let focus = emphasis.focus == Some(i);
            let title_id = SharedString::from(format!("timeline-event-{}-{i}", tab.0));
            let title = selectable_label(title_id.clone(), e.title.clone(), focus, ch.lapis, look)
                .with_tip("Show it on the Timeline")
                .on_click(cx.listener(move |this, ev, _, cx| {
                    this.timeline_act(tab, Act::Show(i), ev, cx);
                }));
            let mut row = wrapped(look)
                .child(scroll.keep(title_id, title, cx))
                .child(label(e.dates.clone(), ch.muted, look.pt(text::BODY)));
            for (k, p) in e.passages.iter().take(4).enumerate() {
                let id = SharedString::from(format!("timeline-event-passage-{}-{i}-{k}", tab.0));
                let passage = *p;
                let button = scroll
                    .link(
                        id.clone(),
                        format_passage(*p, &Standard, RefStyle::Short),
                        look,
                        cx,
                    )
                    .with_tip("Open this Passage")
                    .on_click(cx.listener(move |this, ev, _, cx| {
                        let new_tab = crate::guide::new_tab(ev);
                        this.timeline_act(tab, Act::Passage(passage, new_tab), ev, cx);
                    }));
                row = row.child(button);
            }
            for (k, person) in (e.people.iter())
                .filter(|p| p.entity.is_some())
                .take(6)
                .enumerate()
            {
                let id = SharedString::from(format!("timeline-event-person-{}-{i}-{k}", tab.0));
                let entity = person.entity.clone().unwrap_or_default();
                let button = onward(id.clone(), person.name.clone(), look)
                    .with_tip(format!("Open {}'s Factbook", person.name))
                    .on_click(cx.listener(move |this, ev, _, cx| {
                        let new_tab = crate::guide::new_tab(ev);
                        this.timeline_act(tab, Act::Factbook(entity.clone(), new_tab), ev, cx);
                    }));
                row = row.child(scroll.keep(id, button, cx));
            }
            rows = rows.child(row);
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(look.pt(space::XS)))
                .child(label_for(
                    ("timeline-heading", tab.0),
                    heading,
                    ch.lapis,
                    look.pt(text::BODY),
                ))
                .child(
                    rows.child(scroll.follow())
                        .child(scroll.bar(("timeline-events-bar", tab.0), look)),
                )
                .into_any_element(),
        )
    }

    /// Apply what was clicked on the Timeline (the egui `timeline_body`'s, after drawing). A
    /// click from the keyboard that focuses another Tab takes the keyboard there (#391's
    /// keyboard-follow).
    /// The pointer moved with a press on the axis held: the view pans with it, and past
    /// [`CLICK_SLOP`] from the press it is a drag (no click on release). A move with the
    /// button up (it came up where it was not heard) ends the press. True when it panned.
    fn timeline_drag(&mut self, tab: TabId, e: &MouseMoveEvent, bounds: (f64, f64)) -> bool {
        let Some(ui) = self.timelines.get_mut(&tab) else {
            return false;
        };
        let Some((from, last)) = ui.press else {
            return false;
        };
        if e.pressed_button != Some(MouseButton::Left) {
            ui.press = None;
            return false;
        }
        let (fx, fy) = (
            (e.position.x - from.x).as_f32(),
            (e.position.y - from.y).as_f32(),
        );
        if fx.hypot(fy) >= CLICK_SLOP {
            ui.dragged = true;
        }
        let dx = (e.position.x - last.x).as_f32();
        let Some(v) = ui.view.as_mut().filter(|_| dx != 0.0) else {
            return false;
        };
        v.pan(f64::from(dx), bounds);
        ui.moved = true;
        ui.press = Some((from, e.position));
        true
    }

    /// Whether `e` is the release of a drag on the axis, which clicks nothing.
    fn timeline_dragged(&self, tab: TabId, e: &gpui_kit::ClickEvent) -> bool {
        !e.is_keyboard() && self.timelines.get(&tab).is_some_and(|u| u.dragged)
    }

    fn timeline_act(
        &mut self,
        tab: TabId,
        act: Act,
        e: &gpui_kit::ClickEvent,
        cx: &mut Context<Self>,
    ) {
        self.session.workspace.user_focused(tab);
        let Some(timeline) = self
            .tool_queries
            .timeline(&self.session.library, self.session.jobs().is_threaded())
            .and_then(Result::ok)
        else {
            return;
        };
        let fit_pad = f64::from(crate::theme::look(cx).pt(space::XXL));
        let width = self.timelines.get(&tab).map_or(0.0, |u| f64::from(u.width));
        let act = match act {
            Act::Entry(i, new_tab) => {
                let entry = &timeline.entries[i];
                match entry.kind {
                    EventKind::Event => match entry.passages.first() {
                        Some(p) => Act::Passage(*p, new_tab),
                        None => return,
                    },
                    EventKind::Lifespan => match entry.person().and_then(|p| p.entity.clone()) {
                        Some(id) => Act::Factbook(id, new_tab),
                        None => {
                            let message = format!(
                                "{} is in no People & places index in your library",
                                entry.title
                            );
                            self.show_message(message, cx);
                            return;
                        }
                    },
                    EventKind::Era => {
                        if let Some(ui) = self.timelines.get_mut(&tab) {
                            ui.view = Some(TimelineView::fit(entry.from, entry.to, width, fit_pad));
                            ui.moved = true;
                        }
                        cx.notify();
                        return;
                    }
                }
            }
            other => other,
        };
        match act {
            Act::Show(i) => {
                if let Some(ui) = self.timelines.get_mut(&tab) {
                    ui.view = Some(TimelineView::around(
                        &timeline.entries[i],
                        FOCUS_YEARS,
                        width,
                    ));
                    ui.moved = true;
                }
            }
            Act::Passage(p, new_tab) => self.reference_navigate(tab, p, new_tab, cx),
            Act::Factbook(entity, new_tab) => {
                self.run(
                    "guide.factbook",
                    &json!({ "entity": entity, "new_tab": new_tab }),
                );
            }
            Act::Entry(..) => {}
        }
        self.keyboard_follows(tab, e);
        cx.notify();
    }
}
