//! The scroll bar egui's `ScrollArea` draws over a scrolled page (#504): its default
//! `ScrollStyle::floating()`, in the egui app's colours (`theme.rs`: the handle in the
//! widgets' ink, lapis while pressed, on the field colour).
//!
//! - **Hidden** while the pointer is away from the page, and when the content fits.
//! - **Thin** (2 points) while the pointer is over the page: its handle at 60 % opacity on a
//!   40 % track.
//! - **Wide** (10 points) while the pointer is over the bar's strip at the page's right edge or
//!   the bar is pressed: its handle opaque on a 70 % track. The strip takes the pointer's
//!   clicks and hover from the content under it (the wheel still scrolls the page), as egui's
//!   bar does.
//! - **Pressing** the handle grabs it where it was pressed; pressing the track beside it moves
//!   the handle's middle there at once; either then follows the pointer, wherever it goes, until
//!   the button comes up.
//! - Widening and fading ease over the egui app's animation time (`motion::POPOVER`), at once
//!   with Reduce motion; frames are asked for only while they ease.
//!
//! The bar is drawn by [`ScrollBar`], the last child of the page's scrolled content, from the
//! page's [`ScrollHandle`]: where the viewport is, how far it is scrolled and how far it can be.
//!
//! A **solid** bar ([`ScrollBar::solid`], the Command box's list: egui's `ScrollStyle::solid()`
//! with its handle always opaque) shows whenever the content does not fit, hovered or not,
//! `size::SCROLLBAR` wide on its track in the field colour, beside the content rather than over
//! it (the content keeps [`SOLID_ROOM`] clear at its right): its handle in the muted colour at
//! half strength, the muted colour under the pointer, the ink while pressed.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, DispatchPhase, Element, ElementId, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
    InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, ScrollHandle, Style, Window, accesskit, fill, point, px, size,
};
use obs_engine::Rgb;

use crate::theme::Look;
use crate::tokens::{self, Chrome, radius};

/// egui's `ScrollStyle::floating()`, in points (scaled by the Interface size).
mod style {
    /// The bar's width while the pointer is over it (`bar_width`).
    pub const BAR_WIDTH: f32 = 10.0;
    /// Its width while the pointer is over the page only (`floating_width`).
    pub const FLOATING_WIDTH: f32 = 2.0;
    /// The handle's shortest length (`handle_min_length`).
    pub const HANDLE_MIN: f32 = 12.0;
    /// The track's and handle's opacities: over the page (`active_*`) and over the bar or
    /// pressed (`interact_*`).
    pub const ACTIVE_BACKGROUND: f32 = 0.4;
    pub const INTERACT_BACKGROUND: f32 = 0.7;
    pub const ACTIVE_HANDLE: f32 = 0.6;
    pub const INTERACT_HANDLE: f32 = 1.0;
}

/// A value easing between 0 and 1 as its target turns on and off, as egui's
/// `animate_bool_responsive`: it moves linearly over the animation time and is eased with
/// `cubic_out` (reversed going back to 0).
#[derive(Debug, Clone, Copy, Default)]
struct Eased {
    linear: f32,
    on: bool,
    at: Option<std::time::Instant>,
    /// Whether the last step left it on its way, so a frame came straight after it.
    moving: bool,
}

/// The time egui gives a frame that comes after an idle one (its `predicted_dt`): a step
/// starting after a pause moves this far, not the whole pause. A step on the way moves the
/// time since the last one, but no more than this: egui moves an animation by at most a
/// frame's time (`stable_dt`) however long it was not asked for, so a bar not drawn for a
/// while mid-ease (its Tab switched away) moves on by one frame when it is drawn again.
const IDLE_FRAME: f32 = 1.0 / 60.0;

impl Eased {
    /// Move towards `on` to `now`; the value, and whether it is still on its way.
    fn step(&mut self, on: bool, now: std::time::Instant, reduce: bool) -> (f32, bool) {
        let time = tokens::motion::POPOVER as f32;
        let dt = match self.at {
            Some(at) if self.moving => {
                (now.saturating_duration_since(at).as_secs_f32()).min(IDLE_FRAME)
            }
            _ => IDLE_FRAME,
        };
        let first = self.at.is_none();
        self.at = Some(now);
        self.on = on;
        let target = if on { 1.0 } else { 0.0 };
        if reduce || first || time <= 0.0 {
            self.linear = target;
        } else if self.linear < target {
            self.linear = (self.linear + dt / time).min(target);
        } else {
            self.linear = (self.linear - dt / time).max(target);
        }
        self.moving = self.linear > 0.0 && self.linear < 1.0;
        (self.value(), self.moving)
    }

    /// Stay where it is (egui's animation not asked for this frame): the next step moves on
    /// from here by one frame's time, not the time held.
    fn hold(&mut self) -> f32 {
        self.moving = false;
        self.value()
    }

    /// The linear progress eased with `cubic_out`, reversed going back to 0.
    fn value(&self) -> f32 {
        let l = self.linear;
        let cubic_out = |t: f32| 1.0 - (1.0 - t).powi(3);
        if self.on {
            cubic_out(l)
        } else {
            1.0 - cubic_out(1.0 - l)
        }
    }
}

/// The room a solid bar takes at its content's right: its width and egui's
/// `bar_inner_margin` (4 points) between it and the content, in points.
pub const SOLID_ROOM: f32 = tokens::size::SCROLLBAR + 4.0;

/// What a page's bar keeps between frames.
#[derive(Debug, Default)]
pub(crate) struct BarState {
    /// While the bar is pressed: how far below the handle's top the pointer holds it.
    grab: Option<f32>,
    shown: Eased,
    over_bar: Eased,
    over_page: Eased,
    /// What the last frame drew it for: the pointer over the page, over the bar, over the
    /// handle; a change redraws.
    hover: (bool, bool, bool),
    /// Where the bar was drawn last frame (its widest strip), in window points, and the
    /// window's scale then: its AccessKit node's bounds.
    strip: Option<Bounds<Pixels>>,
    scale: f32,
}

/// The bar's geometry for a viewport and offset.
#[derive(Debug, Clone, Copy)]
struct Geometry {
    view: Bounds<Pixels>,
    /// How far the content can scroll (positive).
    max: f32,
    /// The handle's length and its top.
    length: f32,
    top: f32,
}

impl Geometry {
    fn of(handle: &ScrollHandle, zoom: f32) -> Option<Self> {
        let view = handle.bounds();
        let max = f32::from(handle.max_offset().y).max(0.0);
        let height = f32::from(view.size.height);
        if max <= 0.0 || height <= 0.0 {
            return None;
        }
        let offset = (-f32::from(handle.offset().y)).clamp(0.0, max);
        let content = height + max;
        let length = (height * height / content).max(style::HANDLE_MIN * zoom);
        let top = f32::from(view.origin.y);
        let travel = (height - length).max(0.0);
        Some(Self {
            view,
            max,
            length,
            top: top + travel * offset / max,
        })
    }

    /// The strip at the viewport's right edge the bar takes when wide, `width` wide.
    fn strip(&self, width: f32) -> Bounds<Pixels> {
        let right = self.view.origin.x + self.view.size.width;
        Bounds {
            origin: point(right - px(width), self.view.origin.y),
            size: size(px(width), self.view.size.height),
        }
    }

    /// The offset that puts the handle's top at window point `top` (egui's `remap`, then
    /// clamped to the content).
    fn offset_for(&self, top: f32) -> f32 {
        let start = f32::from(self.view.origin.y);
        let travel = f32::from(self.view.size.height) - self.length;
        if travel <= 0.0 {
            return 0.0;
        }
        ((top - start) / travel * self.max).clamp(0.0, self.max)
    }
}

/// The scroll bar of a page scrolled by `handle`, drawn over its content's right edge: the
/// last child of the scrolled content, so it is drawn and hit over the rest.
pub struct ScrollBar {
    id: ElementId,
    handle: ScrollHandle,
    state: Rc<RefCell<BarState>>,
    zoom: f32,
    chrome: Chrome,
    /// Drawn solid (the module's docs), not floating.
    solid: bool,
}

impl ScrollBar {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        handle: &ScrollHandle,
        state: &Rc<RefCell<BarState>>,
        look: &Look,
    ) -> Self {
        Self {
            id: id.into(),
            handle: handle.clone(),
            state: Rc::clone(state),
            zoom: look.zoom,
            chrome: look.chrome,
            solid: false,
        }
    }

    /// A solid bar (the module's docs): its content keeps [`SOLID_ROOM`] clear at its right.
    pub(crate) fn solid(
        id: impl Into<ElementId>,
        handle: &ScrollHandle,
        state: &Rc<RefCell<BarState>>,
        look: &Look,
    ) -> Self {
        Self {
            solid: true,
            ..Self::new(id, handle, state, look)
        }
    }
}

/// What prepaint hands to paint.
pub struct BarPrepaint {
    geometry: Option<Geometry>,
    page: Option<Hitbox>,
    strip: Option<Hitbox>,
}

impl IntoElement for ScrollBar {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

fn hsla(c: Rgb, opacity: f32) -> Hsla {
    let c: Hsla = tokens::rgba(c).into();
    c.opacity(opacity)
}

impl Element for ScrollBar {
    type RequestLayoutState = ();
    type PrepaintState = BarPrepaint;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        // Out of the content's flow: it is drawn where the viewport is, not where it lies.
        let mut style = Style {
            position: gpui_kit::Position::Absolute,
            ..Style::default()
        };
        style.size.width = px(0.0).into();
        style.size.height = px(0.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _rl: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) -> BarPrepaint {
        let geometry = Geometry::of(&self.handle, self.zoom);
        let page = Some(window.insert_hitbox(self.handle.bounds(), HitboxBehavior::Normal));
        let strip = geometry.map(|g| {
            window.insert_hitbox(
                g.strip(style::BAR_WIDTH * self.zoom),
                HitboxBehavior::BlockMouseExceptScroll,
            )
        });
        BarPrepaint {
            geometry,
            page,
            strip,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _rl: &mut (),
        pp: &mut BarPrepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let zoom = self.zoom;
        let now = cx.background_executor().now();
        let reduce = cx.reduce_motion();
        let pointer = window.mouse_position();
        let pressed = self.state.borrow().grab.is_some();
        let over_strip = pp.strip.as_ref().is_some_and(|h| h.is_hovered(window));
        // The strip takes the page's hover from it, but egui's page hover is geometric
        // (`is_hovering_outer_rect`): the strip is still over the page.
        let over_page = (pp.page.as_ref().is_some_and(|h| h.is_hovered(window)) || over_strip)
            && !cx.has_active_drag();
        let over_bar = over_strip || pressed;
        let mut st = self.state.borrow_mut();
        let (shown, a) = st.shown.step(pp.geometry.is_some(), now, reduce);
        let (wide, b) = st.over_bar.step(over_bar, now, reduce);
        // egui eases the page's opacity only while the bar is neither hovered nor dragged, so
        // it is held where it was meanwhile.
        let (page_t, c) = if over_bar {
            (st.over_page.hold(), false)
        } else {
            st.over_page.step(over_page, now, reduce)
        };
        if a || b || c {
            window.request_animation_frame();
        }
        let over_handle = pp.geometry.is_some_and(|g| {
            over_strip && f32::from(pointer.y) >= g.top && f32::from(pointer.y) <= g.top + g.length
        });
        st.hover = (over_page, over_strip, over_handle);
        st.strip = pp.geometry.map(|g| g.strip(style::BAR_WIDTH * zoom));
        st.scale = window.scale_factor();
        let drawn = pp.geometry.filter(|_| shown > 0.0).map(|g| {
            if self.solid {
                return self.solid_drawn(g, pressed, over_handle);
            }
            let width = shown * lerp(style::FLOATING_WIDTH, style::BAR_WIDTH, wide) * zoom;
            let track = g.strip(width);
            let handle = Bounds {
                origin: point(track.origin.x, px(g.top)),
                size: size(track.size.width, px(g.length)),
            };
            let (handle_opacity, track_opacity) = if over_bar {
                (style::INTERACT_HANDLE, style::INTERACT_BACKGROUND)
            } else if over_page {
                (
                    lerp(0.0, style::ACTIVE_HANDLE, page_t),
                    style::ACTIVE_BACKGROUND,
                )
            } else {
                (lerp(0.0, style::ACTIVE_HANDLE, page_t), 0.0)
            };
            // egui's widget visuals: active (pressed) strokes in lapis, else in ink.
            let ink = if pressed {
                self.chrome.lapis
            } else {
                self.chrome.ink
            };
            Drawn {
                track,
                handle,
                track_color: hsla(self.chrome.field, track_opacity),
                handle_color: hsla(ink, handle_opacity),
            }
        });
        drop(st);
        if let Some(d) = &drawn {
            let corner = |b: &Bounds<Pixels>| {
                px((radius::M * zoom)
                    .min(f32::from(b.size.width) / 2.0)
                    .min(f32::from(b.size.height) / 2.0))
            };
            if d.track_color.a > 0.0 {
                window.paint_quad(fill(d.track, d.track_color).corner_radii(corner(&d.track)));
            }
            if d.handle_color.a > 0.0 {
                window.paint_quad(fill(d.handle, d.handle_color).corner_radii(corner(&d.handle)));
            }
        }
        #[cfg(feature = "test-support")]
        observed::record(
            format!("{:?}", self.id),
            observed::Bar {
                view: self.handle.bounds(),
                strip: pp.geometry.map(|g| g.strip(style::BAR_WIDTH * zoom)),
                track: drawn.as_ref().map(|d| d.track),
                handle: drawn.as_ref().map(|d| d.handle),
                track_color: drawn.as_ref().map(|d| d.track_color),
                handle_color: drawn.as_ref().map(|d| d.handle_color),
            },
        );
        self.listen(pp, window);
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        // A node only while the content overflows, as egui's bar's (`Role::ScrollBar`).
        self.state
            .borrow()
            .strip
            .map(|_| accesskit::Role::ScrollBar)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        // Where the bar is over the viewport, not where its empty box lies in the content.
        let st = self.state.borrow();
        if let Some(b) = st.strip {
            let s = f64::from(st.scale);
            node.set_bounds(accesskit::Rect {
                x0: f64::from(f32::from(b.origin.x)) * s,
                y0: f64::from(f32::from(b.origin.y)) * s,
                x1: f64::from(f32::from(b.origin.x + b.size.width)) * s,
                y1: f64::from(f32::from(b.origin.y + b.size.height)) * s,
            });
        }
    }
}

/// What a frame drew of the bar, in window points.
struct Drawn {
    track: Bounds<Pixels>,
    handle: Bounds<Pixels>,
    track_color: Hsla,
    handle_color: Hsla,
}

impl ScrollBar {
    /// A solid bar as drawn over `g`: its whole width on its track, the handle's colour by
    /// whether it is pressed or under the pointer (egui's widget visuals: active, hovered,
    /// inactive, which the Command box sets to the ink, the muted colour and the muted colour
    /// at half strength).
    fn solid_drawn(&self, g: Geometry, pressed: bool, over_handle: bool) -> Drawn {
        let track = g.strip(tokens::size::SCROLLBAR * self.zoom);
        let handle = Bounds {
            origin: point(track.origin.x, px(g.top)),
            size: size(track.size.width, px(g.length)),
        };
        let handle_color = if pressed {
            hsla(self.chrome.ink, 1.0)
        } else if over_handle {
            hsla(self.chrome.muted, 1.0)
        } else {
            hsla(self.chrome.muted, tokens::alpha::HALF)
        };
        Drawn {
            track,
            handle,
            track_color: hsla(self.chrome.field, 1.0),
            handle_color,
        }
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl ScrollBar {
    /// The pointer's listeners: a press on the strip grabs the handle (or moves it there),
    /// the pointer moving drags it, the button coming up lets go; the pointer coming onto or
    /// off the page, the bar or its handle redraws it.
    fn listen(&self, pp: &BarPrepaint, window: &mut Window) {
        let (Some(page), strip) = (pp.page.clone(), pp.strip.clone()) else {
            return;
        };
        let zoom = self.zoom;
        if let Some(strip) = strip.clone() {
            let (handle, state) = (self.handle.clone(), Rc::clone(&self.state));
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble
                    || e.button != MouseButton::Left
                    || !strip.is_hovered(window)
                {
                    return;
                }
                let Some(g) = Geometry::of(&handle, zoom) else {
                    return;
                };
                let y = f32::from(e.position.y);
                let top = if y >= g.top && y <= g.top + g.length {
                    g.top
                } else {
                    let first = f32::from(g.view.origin.y);
                    let last = first + f32::from(g.view.size.height) - g.length;
                    (y - g.length / 2.0).clamp(first, last.max(first))
                };
                let grab = y - top;
                state.borrow_mut().grab = Some(grab);
                drag_to(&handle, g, y - grab);
                cx.stop_propagation();
                window.refresh();
            });
        }
        let (handle, state) = (self.handle.clone(), Rc::clone(&self.state));
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let grab = state.borrow().grab;
            if let Some(grab) = grab {
                if e.pressed_button == Some(MouseButton::Left) {
                    if let Some(g) = Geometry::of(&handle, zoom) {
                        drag_to(&handle, g, f32::from(e.position.y) - grab);
                    }
                } else {
                    state.borrow_mut().grab = None;
                }
                window.refresh();
                return;
            }
            let over_strip = strip.as_ref().is_some_and(|s| s.is_hovered(window));
            let over_handle = over_strip
                && Geometry::of(&handle, zoom).is_some_and(|g| {
                    let y = f32::from(e.position.y);
                    y >= g.top && y <= g.top + g.length
                });
            let over_page = (page.is_hovered(window) || over_strip) && !cx.has_active_drag();
            let now = (over_page, over_strip, over_handle);
            if now != state.borrow().hover {
                window.refresh();
            }
        });
        let state = Rc::clone(&self.state);
        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, _| {
            if phase == DispatchPhase::Bubble
                && e.button == MouseButton::Left
                && state.borrow_mut().grab.take().is_some()
            {
                window.refresh();
            }
        });
        let state = Rc::clone(&self.state);
        window.on_mouse_event(move |_: &MouseExitEvent, phase, window, _| {
            if phase == DispatchPhase::Bubble && state.borrow().hover != (false, false, false) {
                window.refresh();
            }
        });
    }
}

/// Scroll so the handle's top is at window point `top`.
fn drag_to(handle: &ScrollHandle, g: Geometry, top: f32) {
    let offset = g.offset_for(top);
    let at = handle.offset();
    handle.set_offset(point(at.x, px(-offset)));
}

/// Tests (#504): what the last frame drew of each page's bar, by its element id.
#[cfg(feature = "test-support")]
pub mod observed {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use gpui_kit::{Bounds, Hsla, Pixels};

    /// One bar as a frame drew it, in window points.
    #[derive(Debug, Clone, Default)]
    pub struct Bar {
        /// The page's viewport.
        pub view: Bounds<Pixels>,
        /// The strip the bar takes the pointer in (none: the content fits).
        pub strip: Option<Bounds<Pixels>>,
        /// The track and handle as drawn (none: hidden), and their colours.
        pub track: Option<Bounds<Pixels>>,
        pub handle: Option<Bounds<Pixels>>,
        pub track_color: Option<Hsla>,
        pub handle_color: Option<Hsla>,
    }

    impl Bar {
        /// Whether any of it shows: the handle drawn with some opacity.
        pub fn visible(&self) -> bool {
            self.handle_color.is_some_and(|c| c.a > 0.0)
        }

        /// The drawn bar's width (0 when hidden).
        pub fn width(&self) -> f32 {
            self.track.map_or(0.0, |t| f32::from(t.size.width))
        }
    }

    thread_local! {
        static BARS: RefCell<HashMap<String, Bar>> = RefCell::new(HashMap::new());
    }

    pub(super) fn record(id: String, bar: Bar) {
        BARS.with(|b| b.borrow_mut().insert(id, bar));
    }

    /// The last drawing of the bar whose element id contains `name`.
    pub fn bar(name: &str) -> Option<Bar> {
        BARS.with(|b| {
            b.borrow()
                .iter()
                .find(|(id, _)| id.contains(name))
                .map(|(_, bar)| bar.clone())
        })
    }

    /// Forget every bar drawn (a test's new window).
    pub fn clear() {
        BARS.with(|b| b.borrow_mut().clear());
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// #508 review: a step on the way moves at most a frame's time (egui's `stable_dt`), so
    /// a bar not drawn for a while mid-ease moves on by one frame, not the whole gap.
    #[test]
    fn a_moving_step_is_capped_at_a_frame() {
        let mut eased = Eased::default();
        let start = Instant::now();
        let frame = Duration::from_secs_f32(IDLE_FRAME);
        let time = tokens::motion::POPOVER as f32;
        assert_eq!(eased.step(false, start, false), (0.0, false));
        let (_, moving) = eased.step(true, start + frame, false);
        assert!(moving);
        let one = eased.linear;
        assert!((one - IDLE_FRAME / time).abs() < 1e-4, "{one}");
        // Not drawn for a second, then drawn again: one frame further on.
        let (_, moving) = eased.step(true, start + frame + Duration::from_secs(1), false);
        assert!(moving, "still on its way: {eased:?}");
        assert!(
            (eased.linear - 2.0 * IDLE_FRAME / time).abs() < 1e-4,
            "one frame on: {eased:?}"
        );
        // Frames as they come, a frame apart: at the target after the animation time.
        let mut at = start + frame + Duration::from_secs(1);
        while eased.step(true, at, false).1 {
            at += frame;
        }
        assert_eq!(eased.value(), 1.0);
    }
}
