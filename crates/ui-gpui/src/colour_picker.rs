//! egui's colour picker on GPUI (#504): the button `color_edit_button_srgb` draws beside each
//! hex field of the Theme editor, and the popup it opens (egui's `color_picker_hsvag_2d`, for an
//! opaque colour).
//!
//! - **The button** (`color_button`): the colour, inside a 1-point edge in the button's fill
//!   (the field colour; the hover colour hovered; the selection while its popup is open). A
//!   `ColorWell` named for its role, its value the colour as egui writes it (`#rrggbbff`). A click,
//!   Enter or Space opens the popup, and closes it again.
//! - **The popup**, 275 points wide (egui's `COLOR_SLIDER_WIDTH`): a row with the switch between
//!   0–255 gamma values and 0–1 linear ones ("U8" / "F"), a button that copies the values, and
//!   the R, G and B values (egui's `DragValue`s); the colour picked; the saturation and value
//!   square; the hue strip. The square and the strip are drawn as egui draws them: a 37 × 37
//!   (37 × 1) grid of colours, filtered between its points in linear light.
//! - **A value** shows "R 45"; dragged sideways (or up) it changes by half a unit a point (a
//!   tenth of that with Shift); a click, or the keyboard coming to it, edits it as text, ↑ and ↓
//!   stepping it, Enter or leaving it applying what was typed.
//! - **Live**: each change is applied at once; while the pointer is held (a drag in the square,
//!   the strip or a value) it is shown without being saved, and saved when let go (the egui
//!   Theme editor's `save_dragged_color`).
//! - A grey keeps the hue it was given (egui's colour cache): the strip does not jump back to red.
//! - Esc, a press outside the popup or a second press on the button closes it.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::Focusable as _;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, Corners, DispatchPhase, Div, Element, ElementId, Entity, FocusHandle,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Path, PathBuilder, Pixels, RenderImage, Role,
    SharedString, Stateful, Style, WeakEntity, Window, div, fill, point, px, size,
};
use obs_engine::Rgb;

use crate::components::{self, WithTip as _};
use crate::icons::Icon;
use crate::popups::{self, HasPopups};
use crate::theme::Look;
use crate::tokens::{radius, rgba, size, space, stroke};

/// The width of the popup's sliders and of the colour picked (egui's `COLOR_SLIDER_WIDTH`).
pub const SLIDER_WIDTH: f32 = 275.0;
/// The points of the square's and the strip's colour grids along a side, less one (egui's `N`).
const N: usize = 6 * 6;
/// The tooltips and names egui gives the popup's parts.
pub const SELECTED: &str = "Selected color";
pub const HUE: &str = "Hue";
/// The square's name: egui gives it none (and no tooltip); a screen reader needs one.
pub const SATURATION_VALUE: &str = "Saturation and value";
pub const COPY: &str = "Click to copy color values";
const GAMMA_BYTE_TIP: &str = "Showing color values in 0-255 gamma space";
const LINEAR_TIP: &str = "Showing color values in 0-1 linear space";

// ---------------------------------------------------------------------------------------------
// Colours, as egui's `ecolor` converts them.

/// sRGB gamma 0–255 to linear 0–1 (ecolor's `linear_f32_from_gamma_u8`).
pub fn linear_from_byte(s: u8) -> f32 {
    if s <= 10 {
        f32::from(s) / 3294.6
    } else {
        ((f32::from(s) + 14.025) / 269.025).powf(2.4)
    }
}

/// Linear 0–1 to sRGB gamma 0–255 (ecolor's `gamma_u8_from_linear_f32`).
pub fn byte_from_linear(l: f32) -> u8 {
    let round = |r: f32| (r + 0.5) as u8;
    if l <= 0.0 {
        0
    } else if l <= 0.003_130_8 {
        round(3294.6 * l)
    } else if l <= 1.0 {
        round(269.025 * l.powf(1.0 / 2.4) - 14.025)
    } else {
        255
    }
}

fn linear_from_gamma(g: f32) -> f32 {
    if g < 0.0 {
        -linear_from_gamma(-g)
    } else if g <= 0.04045 {
        g / 12.92
    } else {
        ((g + 0.055) / 1.055).powf(2.4)
    }
}

fn gamma_from_linear(l: f32) -> f32 {
    if l < 0.0 {
        -gamma_from_linear(-l)
    } else if l <= 0.003_130_8 {
        12.92 * l
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

/// A colour as egui's picker holds it (`HsvaGamma`, opaque): hue, saturation and value in
/// 0–1, the hue and saturation of the linear colour, the value gamma-encoded.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HsvGamma {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl HsvGamma {
    /// From linear red, green and blue (ecolor's `hsv_from_rgb`).
    pub fn from_linear([r, g, b]: [f32; 3]) -> Self {
        let min = r.min(g.min(b));
        let max = r.max(g.max(b));
        let range = max - min;
        let h = if max == min {
            0.0
        } else if max == r {
            (g - b) / (6.0 * range)
        } else if max == g {
            (b - r) / (6.0 * range) + 1.0 / 3.0
        } else {
            (r - g) / (6.0 * range) + 2.0 / 3.0
        };
        let h = (h + 1.0).fract();
        let s = if max == 0.0 { 0.0 } else { 1.0 - min / max };
        Self {
            h,
            s,
            v: gamma_from_linear(max),
        }
    }

    pub fn from_rgb(c: Rgb) -> Self {
        let [r, g, b] = c.0;
        Self::from_linear([r, g, b].map(linear_from_byte))
    }

    /// Linear red, green and blue (ecolor's `rgb_from_hsv`).
    pub fn to_linear(self) -> [f32; 3] {
        let h = (self.h.fract() + 1.0).fract();
        let s = self.s.clamp(0.0, 1.0);
        let v = linear_from_gamma(self.v);
        let f = h * 6.0 - (h * 6.0).floor();
        let p = v * (1.0 - s);
        let q = v * (1.0 - f * s);
        let t = v * (1.0 - (1.0 - f) * s);
        match (h * 6.0).floor() as i32 % 6 {
            0 => [v, t, p],
            1 => [q, v, p],
            2 => [p, v, t],
            3 => [p, q, v],
            4 => [t, p, v],
            _ => [v, p, q],
        }
    }

    pub fn to_rgb(self) -> Rgb {
        let [r, g, b] = self.to_linear().map(byte_from_linear);
        Rgb::new(r, g, b)
    }
}

/// White on a dark colour, black on a light one (egui's `contrast_color`).
fn contrast(c: Rgb) -> Rgb {
    let [r, g, b] = c.0.map(linear_from_byte);
    if 0.3 * r + 0.59 * g + 0.11 * b < 0.5 {
        Rgb::new(255, 255, 255)
    } else {
        Rgb::new(0, 0, 0)
    }
}

fn hsla(c: Rgb) -> Hsla {
    rgba(c).into()
}

// ---------------------------------------------------------------------------------------------
// State.

/// How the R, G and B values are shown (egui's `NumericColorSpace`, which it keeps for the app,
/// not each picker).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Values {
    /// 0–255, gamma-encoded ("U8").
    #[default]
    GammaByte,
    /// 0–1, linear ("F"), three decimals.
    Linear,
}

impl Values {
    fn label(self) -> &'static str {
        match self {
            Values::GammaByte => "U8",
            Values::Linear => "F",
        }
    }

    /// How much a value changes a point dragged, or a step of ↑ or ↓ (egui's `speed`).
    fn speed(self) -> f64 {
        match self {
            Values::GammaByte => 0.5,
            Values::Linear => 0.003,
        }
    }

    fn decimals(self) -> usize {
        match self {
            Values::GammaByte => 0,
            Values::Linear => 3,
        }
    }

    fn max(self) -> f64 {
        match self {
            Values::GammaByte => 255.0,
            Values::Linear => 1.0,
        }
    }

    /// Channel `i` of `c` as shown.
    fn of(self, c: Rgb, i: usize) -> f64 {
        match self {
            Values::GammaByte => f64::from(c.0[i]),
            Values::Linear => f64::from(linear_from_byte(c.0[i])),
        }
    }

    /// `c` with channel `i` set to `value`, as shown.
    fn with(self, c: Rgb, i: usize, value: f64) -> Rgb {
        let value = value.clamp(0.0, self.max());
        let mut out = c.0;
        out[i] = match self {
            Values::GammaByte => value as u8,
            Values::Linear => byte_from_linear(value as f32),
        };
        Rgb::new(out[0], out[1], out[2])
    }

    fn text(self, value: f64) -> String {
        round_text(value, self.decimals())
    }
}

/// `value` with `decimals` decimals, as egui's `round_to_decimals` and its formatter write it.
fn round_text(value: f64, decimals: usize) -> String {
    format!("{value:.decimals$}")
}

fn rounded(value: f64, decimals: usize) -> f64 {
    round_text(value, decimals).parse().unwrap_or(value)
}

/// The square or the strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    SaturationValue,
    Hue,
}

/// A value being dragged: which, where it was pressed and where the pointer was last, and the
/// value before rounding.
#[derive(Debug, Clone, Copy)]
struct ValueDrag {
    channel: usize,
    from: gpui_kit::Point<Pixels>,
    at: gpui_kit::Point<Pixels>,
    /// Past the click distance: a drag, not a click.
    dragging: bool,
    precise: f64,
}

/// What the picker keeps between frames: one popup is open at a time.
#[derive(Default)]
pub struct ColourPicker {
    /// The colour last picked and the picker's own reading of it, so a grey keeps its hue.
    cache: Option<(Rgb, HsvGamma)>,
    /// The square or strip the pointer is pressed on.
    pressed: Option<Part>,
    values: Values,
    drag: Option<ValueDrag>,
    /// The values' text fields, made with the first edit, and the one being edited.
    fields: Vec<Entity<InputState>>,
    editing: Option<usize>,
    /// The value just dragged, which keeps the keyboard its press gave it without being
    /// edited (egui's drag does not edit).
    dragged: Option<usize>,
    /// The square's and the strip's pictures, by what they were drawn for.
    images: Rc<RefCell<Images>>,
}

#[derive(Default)]
struct Images {
    /// The square's, by the bits of its hue.
    square: Option<(u32, Arc<RenderImage>)>,
    /// The strip's, by its width in device pixels.
    strip: Option<(u32, Arc<RenderImage>)>,
}

impl ColourPicker {
    /// `c` as the picker shows it: its last pick's reading while `c` is that pick.
    pub fn reading(&self, c: Rgb) -> HsvGamma {
        match self.cache {
            Some((at, hsv)) if at == c => hsv,
            _ => HsvGamma::from_rgb(c),
        }
    }

    /// A pick: kept, so a grey keeps its hue.
    fn pick(&mut self, hsv: HsvGamma) -> Rgb {
        let c = hsv.to_rgb();
        self.cache = Some((c, hsv));
        c
    }

    /// Whether the pointer is held on the picker (a drag under way).
    pub fn held(&self) -> bool {
        self.pressed.is_some() || self.drag.is_some_and(|d| d.dragging)
    }

    /// The popup closed: what was under way stops.
    pub fn closed(&mut self) {
        self.pressed = None;
        self.drag = None;
        self.editing = None;
        self.dragged = None;
    }
}

/// A view with colour pickers in drop-downs.
pub trait PicksColours: HasPopups {
    fn picker(&mut self) -> &mut ColourPicker;
    /// The colour of the open picker changed to `c`: shown at once; saved unless `held`.
    fn picked(&mut self, c: Rgb, held: bool, cx: &mut Context<Self>);
    /// The pointer was let go after picking: save the colour shown.
    fn let_go(&mut self, cx: &mut Context<Self>);
}

// ---------------------------------------------------------------------------------------------
// The button.

/// egui's colour button for a colour `c` named `name` (egui's `color_button`), which opens
/// drop-down `p` with the picker in it while it is open.
#[allow(clippy::too_many_arguments)]
pub fn colour_button<V: PicksColours>(
    this: &mut V,
    p: V::Popup,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    c: Rgb,
    look: &Look,
    window: &mut Window,
    cx: &mut Context<V>,
) -> gpui_kit::Div {
    let ch = look.chrome;
    let open = this.popups().open() == Some(&p);
    // egui strokes its edge in the button's fill: none at rest in the egui theme's field colour.
    let edge = if open { ch.selection } else { ch.field };
    let [r, g, b] = c.0;
    let ring = hsla(ch.lapis);
    let ring_width = look.focus_width();
    let button = gpui_kit::base::Button::new(id)
        .role(Role::ColorWell)
        .accessibility_label(name.into())
        .aria_value(SharedString::from(format!("#{r:02x}{g:02x}{b:02x}ff")))
        .w(px(look.pt(40.0)))
        .h(px(look.pt(size::CONTROL)))
        .rounded(px(look.pt(radius::M)))
        .border(px(stroke::HAIR))
        .border_color(hsla(edge))
        .when(!open, |b| b.hover(move |s| s.border_color(hsla(ch.hover))))
        .focus_visible(move |s| s.border(px(ring_width)).border_color(ring))
        .child(
            div()
                .size_full()
                .rounded(px(look.pt(radius::M) - stroke::HAIR))
                .bg(hsla(c)),
        );
    let shown = c;
    popups::with_popup(
        this,
        p,
        button,
        move |this, look, window, cx| picker_popup(this, shown, look, window, cx),
        look,
        window,
        cx,
    )
}

// ---------------------------------------------------------------------------------------------
// The popup.

/// The items of the popup that take the keyboard, in order: the switch, Copy, R, G, B, the
/// square and the strip.
const ITEMS: usize = 7;

fn picker_popup<V: PicksColours>(
    this: &mut V,
    c: Rgb,
    look: &Look,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Stateful<Div> {
    // The colour as the picker reads it, kept for the edits to start from (egui's colour cache).
    let hsv = this.picker().reading(c);
    this.picker().cache = Some((c, hsv));
    let values = this.picker().values;
    let width = look.pt(SLIDER_WIDTH);
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(look.pt(space::M)));
    let switch_focus = this.popups().item_focus(0, ITEMS, cx);
    row = row.child(
        components::button("colour-picker-values", values.label(), look)
            .track_focus(&switch_focus)
            .with_tip(match values {
                Values::GammaByte => GAMMA_BYTE_TIP,
                Values::Linear => LINEAR_TIP,
            })
            .on_click(cx.listener(|this: &mut V, _, _, cx| {
                let p = this.picker();
                p.values = match p.values {
                    Values::GammaByte => Values::Linear,
                    Values::Linear => Values::GammaByte,
                };
                p.editing = None;
                cx.notify();
            })),
    );
    let copy_focus = this.popups().item_focus(1, ITEMS, cx);
    row = row.child(
        components::icon_button("colour-picker-copy", Icon::Copy, COPY, look)
            .track_focus(&copy_focus)
            .on_click(cx.listener(move |this: &mut V, _, _, cx| {
                let values = this.picker().values;
                let text = (0..3)
                    .map(|i| values.text(values.of(c, i)))
                    .collect::<Vec<_>>()
                    .join(", ");
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
            })),
    );
    for i in 0..3 {
        row = row.child(value(this, c, i, look, window, cx));
    }
    let selected = div()
        .id("colour-picker-selected")
        .w(px(width))
        .h(px(look.pt(size::CONTROL)))
        .rounded(px(look.pt(radius::M)))
        .bg(hsla(c))
        .tooltip(|_, cx| components::tip_view(SELECTED, cx))
        .test_support();
    let square_focus = this.popups().item_focus(5, ITEMS, cx);
    let strip_focus = this.popups().item_focus(6, ITEMS, cx);
    let pressed = this.picker().pressed;
    let images = Rc::clone(&this.picker().images);
    let view = cx.weak_entity();
    let area = |part: Part, name: &'static str, focus: &FocusHandle, h: f32| {
        let ring = hsla(look.chrome.lapis);
        let ring_width = look.focus_width();
        div()
            .id(match part {
                Part::SaturationValue => "colour-picker-square",
                Part::Hue => "colour-picker-hue",
            })
            .role(Role::Slider)
            .aria_label(SharedString::from(name))
            .test_support()
            .track_focus(&focus.clone().tab_stop(true))
            .w(px(width))
            .h(px(h))
            .rounded(px(look.pt(radius::M)))
            .focus_visible(move |s| s.border(px(ring_width)).border_color(ring))
            .child(Gradient {
                part,
                hsv,
                pressed: pressed == Some(part),
                images: Rc::clone(&images),
                view: view.clone(),
                look: look.clone(),
            })
    };
    let square = area(
        Part::SaturationValue,
        SATURATION_VALUE,
        &square_focus,
        width,
    );
    let strip = area(Part::Hue, HUE, &strip_focus, look.pt(size::CONTROL))
        .tooltip(|_, cx| components::tip_view(HUE, cx));
    components::menu("Color picker", look)
        .gap(px(look.pt(space::S)))
        .child(row)
        .child(selected)
        .child(square)
        .child(strip)
}

/// R, G or B (`i`): egui's `DragValue` with its prefix, or its text field while it is edited.
fn value<V: PicksColours>(
    this: &mut V,
    c: Rgb,
    i: usize,
    look: &Look,
    window: &mut Window,
    cx: &mut Context<V>,
) -> gpui_kit::AnyElement {
    let prefix = ["R", "G", "B"][i];
    let values = this.picker().values;
    let now = values.of(c, i);
    let focus = this.popups().item_focus(2 + i, ITEMS, cx);
    // The keyboard coming to it edits it (egui's `is_kb_editing`), its text selected; the
    // press of a drag gives it the keyboard without editing it.
    let focused = focus.is_focused(window);
    if !focused && this.picker().dragged == Some(i) {
        this.picker().dragged = None;
    }
    if focused && this.picker().drag.is_none() && this.picker().dragged != Some(i) {
        let field = field(this, i, window, cx);
        let text = values.text(now);
        field.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        this.picker().editing = Some(i);
    }
    if this.picker().editing == Some(i) {
        let field = field(this, i, window, cx);
        if field.read(cx).focus_handle(cx).is_focused(window) {
            let step = cx.listener(
                move |this: &mut V, e: &gpui_kit::KeyDownEvent, window, cx| {
                    let values = this.picker().values;
                    let at = this.picker().cache.map_or(c, |(at, _)| at);
                    let dir = match e.keystroke.key.as_str() {
                        "up" => 1.0,
                        "down" => -1.0,
                        "escape" => {
                            // Esc applies nothing typed, and closes the popup (the drop-down's
                            // own Esc, which gives the keyboard back to the button from the
                            // value's place in it).
                            let text = values.text(values.of(at, i));
                            this.picker().fields[i]
                                .update(cx, |s, cx| s.set_value(text, window, cx));
                            this.picker().editing = None;
                            let item = this.popups().item_focus(2 + i, ITEMS, cx);
                            window.focus(&item, cx);
                            return;
                        }
                        _ => return,
                    };
                    cx.stop_propagation();
                    let typed: Option<f64> =
                        this.picker().fields[i].read(cx).value().trim().parse().ok();
                    let from = typed.unwrap_or_else(|| values.of(at, i));
                    let to = rounded(from + values.speed() * dir, values.decimals());
                    let next = values.with(at, i, to);
                    let hsv = HsvGamma::from_rgb(next);
                    let next = this.picker().pick(hsv);
                    let text = values.text(values.of(next, i));
                    this.picker().fields[i].update(cx, |s, cx| {
                        s.set_value(text, window, cx);
                        s.select_all(window, cx);
                    });
                    this.picked(next, false, cx);
                },
            );
            return div()
                .min_w(px(look.pt(40.0)))
                .w(px(look.pt(if values == Values::Linear {
                    64.0
                } else {
                    48.0
                })))
                .capture_key_down(step)
                .child(components::text_field_filling(
                    ElementId::Name(format!("colour-picker-value-{prefix}").into()),
                    &field,
                    format!("{prefix} value"),
                    look,
                    window,
                    cx,
                ))
                .into_any_element();
        }
        this.picker().editing = None;
    }
    let label: SharedString = format!("{prefix} {}", values.text(now)).into();
    let view = cx.weak_entity();
    components::button(
        ElementId::Name(format!("colour-picker-{prefix}").into()),
        label.clone(),
        look,
    )
    .accessibility_label(format!("{prefix} value"))
    .aria_value(label)
    .min_w(px(look.pt(40.0)))
    .cursor(gpui_kit::CursorStyle::ResizeLeftRight)
    .track_focus(&focus)
    .on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this: &mut V, e: &MouseDownEvent, _, _| {
            let precise = this.picker().values.of(c, i);
            this.picker().drag = Some(ValueDrag {
                channel: i,
                from: e.position,
                at: e.position,
                dragging: false,
                precise,
            });
        }),
    )
    .child(ValueDragListener { view })
    .into_any_element()
}

/// The text field of value `i`, made with its first edit; what is typed is applied when
/// Enter is pressed or the keyboard leaves it (not with Esc, which closes the popup).
fn field<V: PicksColours>(
    this: &mut V,
    i: usize,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Entity<InputState> {
    while this.picker().fields.len() <= i {
        let state = cx.new(|cx| InputState::new(window, cx));
        let n = this.picker().fields.len();
        cx.subscribe_in(
            &state,
            window,
            move |this: &mut V, state, ev: &InputEvent, _, cx| {
                if !matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                if matches!(ev, InputEvent::Blur) && this.picker().editing != Some(n) {
                    return;
                }
                let text = state.read(cx).value().trim().to_string();
                let Some((c, _)) = this.picker().cache else {
                    return;
                };
                let values = this.picker().values;
                let Ok(typed) = text.parse::<f64>() else {
                    return;
                };
                let next = values.with(c, n, typed);
                if next != c {
                    let hsv = HsvGamma::from_rgb(next);
                    let next = this.picker().pick(hsv);
                    this.picked(next, false, cx);
                }
            },
        )
        .detach();
        this.picker().fields.push(state);
    }
    this.picker().fields[i].clone()
}

/// The window's listeners for a value pressed: moving past egui's click distance drags it
/// (right and up add), the button coming up ends the drag, or, without one, edits it.
struct ValueDragListener<V: 'static> {
    view: WeakEntity<V>,
}

impl<V: PicksColours> IntoElement for ValueDragListener<V> {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl<V: PicksColours> Element for ValueDragListener<V> {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: gpui_kit::Position::Absolute,
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let view = self.view.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || e.pressed_button != Some(MouseButton::Left) {
                return;
            }
            let _ = view.update(cx, |this, cx| {
                let p = this.picker();
                let Some(mut d) = p.drag else { return };
                let moved = e.position - d.from;
                let (dx, dy) = (
                    f32::from(e.position.x - d.at.x),
                    f32::from(e.position.y - d.at.y),
                );
                d.at = e.position;
                if !d.dragging
                    && f32::from(moved.x).hypot(f32::from(moved.y)) < crate::reading::CLICK_SLOP
                {
                    p.drag = Some(d);
                    return;
                }
                d.dragging = true;
                // Right and up add, as egui adds each frame's movement once it is a drag; with
                // Shift held, a tenth as fast.
                let delta = f64::from(dx - dy);
                let values = p.values;
                let speed = if e.modifiers.shift {
                    values.speed() / 10.0
                } else {
                    values.speed()
                };
                d.precise = (d.precise + delta * speed).clamp(0.0, values.max());
                p.drag = Some(d);
                let Some((c, _)) = p.cache else { return };
                let next = values.with(c, d.channel, rounded(d.precise, values.decimals()));
                if next != c {
                    let next = this.picker().pick(HsvGamma::from_rgb(next));
                    this.picked(next, true, cx);
                }
                cx.notify();
            });
        });
        let view = self.view.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                return;
            }
            let _ = view.update(cx, |this, cx| {
                let Some(d) = this.picker().drag.take() else {
                    return;
                };
                if d.dragging {
                    this.picker().dragged = Some(d.channel);
                    this.let_go(cx);
                } else {
                    // A click edits it.
                    let focus = this.popups().item_focus(2 + d.channel, ITEMS, cx);
                    window.focus(&focus, cx);
                }
                cx.notify();
            });
        });
    }
}

// ---------------------------------------------------------------------------------------------
// The square and the strip.

/// The saturation and value square, or the hue strip, of colour `hsv`: its picture, its edge
/// and its marker, and the pointer pressing and dragging on it.
struct Gradient<V: 'static> {
    part: Part,
    hsv: HsvGamma,
    pressed: bool,
    images: Rc<RefCell<Images>>,
    view: WeakEntity<V>,
    look: Look,
}

impl<V: PicksColours> IntoElement for Gradient<V> {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl<V: PicksColours> Element for Gradient<V> {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = gpui_kit::relative(1.).into();
        style.size.height = gpui_kit::relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Option<Hitbox> {
        Some(window.insert_hitbox(bounds, HitboxBehavior::Normal))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Option<Hitbox>,
        window: &mut Window,
        _: &mut App,
    ) {
        let look = &self.look;
        let ch = look.chrome;
        let hovered = hitbox.as_ref().is_some_and(|h| h.is_hovered(window));
        // egui's widget visuals: the edge in the border colour, the hover edge hovered, lapis
        // pressed; the marker's stroke as wide as the widgets' text stroke.
        // High contrast (#224) edges controls at 3:1 in a wider line (egui's `border_width`).
        let edge_width = if ch.high_contrast {
            stroke::MEDIUM
        } else {
            stroke::HAIR
        };
        let (edge, mark_width) = if self.pressed {
            (ch.lapis, stroke::MEDIUM)
        } else if hovered {
            (ch.hover_rule, stroke::HAIR)
        } else {
            (ch.rule, stroke::HAIR)
        };
        let corner = px(look.pt(radius::M));
        let (image, (across, down)) = {
            let mut images = self.images.borrow_mut();
            match self.part {
                Part::SaturationValue => {
                    let key = self.hsv.h.to_bits();
                    if images.square.as_ref().is_none_or(|(k, _)| *k != key) {
                        let made = square_image(self.hsv.h);
                        if let Some((_, old)) = images.square.replace((key, made)) {
                            let _ = window.drop_image(old);
                        }
                    }
                    let square = images.square.as_ref().map(|(_, i)| Arc::clone(i));
                    (square, (TEXELS, TEXELS))
                }
                Part::Hue => {
                    // One row, as wide as the strip in device pixels: made again only when that
                    // changes, so it is as sharp as egui's at the hues' corners.
                    let w = (f32::from(bounds.size.width) * window.scale_factor())
                        .round()
                        .max(1.0) as u32;
                    if images.strip.as_ref().is_none_or(|(k, _)| *k != w) {
                        let made = strip_image(w);
                        if let Some((_, old)) = images.strip.replace((w, made)) {
                            let _ = window.drop_image(old);
                        }
                    }
                    let strip = images.strip.as_ref().map(|(_, i)| Arc::clone(i));
                    (strip, (w, 1))
                }
            }
        };
        if let Some(image) = image {
            // Its edge texels lie just outside the part, so the GPU's filtering at the part's
            // edges takes them and nothing beside the picture in its atlas.
            let (tw, th) = (
                bounds.size.width / across as f32,
                bounds.size.height / down as f32,
            );
            let around = Bounds {
                origin: point(bounds.origin.x - tw, bounds.origin.y - th),
                size: size(bounds.size.width + tw * 2.0, bounds.size.height + th * 2.0),
            };
            let _ = window.paint_image(bounds, around, Corners::all(corner), image, 0, false);
        }
        window.paint_quad(
            fill(bounds, gpui_kit::transparent_black())
                .corner_radii(corner)
                .border_widths(px(edge_width))
                .border_color(hsla(edge)),
        );
        // Where the colour is.
        let picked = match self.part {
            Part::SaturationValue => self.hsv.to_rgb(),
            Part::Hue => HsvGamma {
                h: self.hsv.h,
                s: 1.0,
                v: 1.0,
            }
            .to_rgb(),
        };
        let line = hsla(contrast(picked));
        let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
        let (bw, bh) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        match self.part {
            Part::SaturationValue => {
                let at = point(
                    px(left + bw * self.hsv.s),
                    px(top + bh * (1.0 - self.hsv.v)),
                );
                let r = px(bw / 12.0);
                let dot = Bounds {
                    origin: point(at.x - r, at.y - r),
                    size: size(r * 2.0, r * 2.0),
                };
                window.paint_quad(
                    fill(dot, hsla(picked))
                        .corner_radii(r)
                        .border_widths(px(mark_width))
                        .border_color(line),
                );
            }
            Part::Hue => {
                let x = left + bw * self.hsv.h;
                let r = bh / 4.0;
                let (tip, right, left_) = (
                    point(px(x), px(top + bh / 2.0)),
                    point(px(x + r), px(top + bh)),
                    point(px(x - r), px(top + bh)),
                );
                let mut path = Path::new(tip);
                path.push_triangle(
                    (tip, right, left_),
                    (
                        gpui_kit::Point { x: 0.0, y: 1.0 },
                        gpui_kit::Point { x: 0.0, y: 1.0 },
                        gpui_kit::Point { x: 0.0, y: 1.0 },
                    ),
                );
                window.paint_path(path, hsla(picked));
                let mut outline = PathBuilder::stroke(px(mark_width));
                outline.move_to(tip);
                outline.line_to(right);
                outline.line_to(left_);
                outline.close();
                if let Ok(outline) = outline.build() {
                    window.paint_path(outline, line);
                }
            }
        }
        #[cfg(feature = "test-support")]
        observed::record(self.part, bounds);
        let Some(hitbox) = hitbox.clone() else {
            return;
        };
        let part = self.part;
        let view = self.view.clone();
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble
                || e.button != MouseButton::Left
                || !hitbox.is_hovered(window)
            {
                return;
            }
            let _ = view.update(cx, |this, cx| {
                this.picker().pressed = Some(part);
                pick_at(this, part, bounds, e.position, cx);
            });
            window.refresh();
        });
        let view = self.view.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || e.pressed_button != Some(MouseButton::Left) {
                return;
            }
            let _ = view.update(cx, |this, cx| {
                if this.picker().pressed == Some(part) {
                    pick_at(this, part, bounds, e.position, cx);
                }
            });
        });
        let view = self.view.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                return;
            }
            let _ = view.update(cx, |this, cx| {
                if this.picker().pressed == Some(part) {
                    this.picker().pressed = None;
                    this.let_go(cx);
                    cx.notify();
                }
            });
        });
    }
}

/// The pointer at `at` on `part` drawn at `bounds` picks the colour there (egui's
/// `color_slider_2d` and `color_slider_1d`): saturation rightwards and value upwards, or the
/// hue rightwards, each clamped to the part.
fn pick_at<V: PicksColours>(
    this: &mut V,
    part: Part,
    bounds: Bounds<Pixels>,
    at: gpui_kit::Point<Pixels>,
    cx: &mut Context<V>,
) {
    let Some((c, _)) = this.picker().cache else {
        return;
    };
    let mut hsv = this.picker().reading(c);
    let x = f32::from(at.x - bounds.origin.x) / f32::from(bounds.size.width);
    let y = f32::from(bounds.bottom() - at.y) / f32::from(bounds.size.height);
    match part {
        Part::SaturationValue => {
            hsv.s = x.clamp(0.0, 1.0);
            hsv.v = y.clamp(0.0, 1.0);
        }
        Part::Hue => hsv.h = x.clamp(0.0, 1.0),
    }
    let next = this.picker().pick(hsv);
    this.picked(next, true, cx);
    cx.notify();
}

/// The texels across and down the square's picture: four to each cell of egui's grid, filtered
/// between its points in linear light as egui's GPU does. The GPU stretches them over the
/// square, filtering between these close colours as well (its atlas is not in linear light,
/// but they are too close for that to show), so a hue moved makes a picture of this size
/// whatever the square's size in device pixels.
const TEXELS: u32 = N as u32 * 4;

/// egui's square: a grid of `N + 1` × `N + 1` colours of hue `h` (saturation rightwards, value
/// upwards), its points filtered between in linear light, [`TEXELS`] square.
fn square_image(hue: f32) -> Arc<RenderImage> {
    let grid: Vec<[f32; 3]> = (0..=N)
        .flat_map(|yi| {
            (0..=N).map(move |xi| {
                let c = HsvGamma {
                    h: hue,
                    s: xi as f32 / N as f32,
                    v: 1.0 - yi as f32 / N as f32,
                }
                .to_rgb();
                c.0.map(linear_from_byte)
            })
        })
        .collect();
    image(TEXELS, TEXELS, |u, v| bilinear(&grid, N + 1, u, v))
}

/// egui's hue strip: `N + 1` colours of every hue at full saturation and value, filtered
/// between in linear light, `w` across and one down.
fn strip_image(w: u32) -> Arc<RenderImage> {
    let row: Vec<[f32; 3]> = (0..=N)
        .map(|i| {
            let c = HsvGamma {
                h: i as f32 / N as f32,
                s: 1.0,
                v: 1.0,
            }
            .to_rgb();
            c.0.map(linear_from_byte)
        })
        .collect();
    image(w, 1, |u, _| {
        let t = u * N as f32;
        let (i, f) = (t.floor() as usize, t.fract());
        let (a, b) = (row[i.min(N)], row[(i + 1).min(N)]);
        [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * f)
    })
}

/// The colour of a `side` × `side` grid at `u`, `v` (0–1 across it), between its points.
fn bilinear(grid: &[[f32; 3]], side: usize, u: f32, v: f32) -> [f32; 3] {
    let n = (side - 1) as f32;
    let (tx, ty) = (u * n, v * n);
    let (x0, y0) = (tx.floor() as usize, ty.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(side - 1), (y0 + 1).min(side - 1));
    let (fx, fy) = (tx.fract(), ty.fract());
    let at = |x: usize, y: usize| grid[y.min(side - 1) * side + x.min(side - 1)];
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    [0, 1, 2].map(|k| {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bottom = c[k] + (d[k] - c[k]) * fx;
        top + (bottom - top) * fy
    })
}

/// A `w` × `h` picture of the linear colours `at(u, v)` gives at each texel's middle, inside
/// a texel more all round with the colours of its edges.
fn image(w: u32, h: u32, at: impl Fn(f32, f32) -> [f32; 3]) -> Arc<RenderImage> {
    let mut pixels = image::RgbaImage::new(w + 2, h + 2);
    for (x, y, p) in pixels.enumerate_pixels_mut() {
        let u = ((x as f32 - 0.5) / w as f32).clamp(0.0, 1.0);
        let v = ((y as f32 - 0.5) / h as f32).clamp(0.0, 1.0);
        let [r, g, b] = at(u, v).map(byte_from_linear);
        // GPUI's pictures are BGRA.
        *p = image::Rgba([b, g, r, 255]);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

/// Tests (#504): where the last frame drew the square and the strip, in window points.
#[cfg(feature = "test-support")]
pub mod observed {
    use std::cell::RefCell;

    use gpui_kit::{Bounds, Pixels};

    use super::Part;

    thread_local! {
        static PARTS: RefCell<Vec<(Part, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn record(part: Part, bounds: Bounds<Pixels>) {
        PARTS.with(|p| {
            let mut p = p.borrow_mut();
            p.retain(|(q, _)| *q != part);
            p.push((part, bounds));
        });
    }

    /// Where `part` was last drawn.
    pub fn bounds(part: Part) -> Option<Bounds<Pixels>> {
        PARTS.with(|p| p.borrow().iter().find(|(q, _)| *q == part).map(|(_, b)| *b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_comes_back_from_the_pickers_reading_of_it() {
        for c in [
            Rgb::new(45, 78, 134),
            Rgb::new(255, 255, 253),
            Rgb::new(0, 0, 0),
            Rgb::new(150, 112, 30),
        ] {
            assert_eq!(HsvGamma::from_rgb(c).to_rgb(), c);
        }
    }

    /// #507 review: the square's picture is made at a size of its own, not the part's in
    /// device pixels, so a hue moved makes a small one; its edge texels, outside the part, are
    /// the grid's edge colours (top right: the hue at full saturation and value).
    #[test]
    fn the_squares_picture_is_made_at_a_coarse_size() {
        let square = square_image(0.0);
        let side = TEXELS as usize + 2;
        assert_eq!(
            (square.size(0).width.0, square.size(0).height.0),
            (side as i32, side as i32)
        );
        let bytes = square.as_bytes(0).unwrap();
        let at = |x: usize, y: usize| &bytes[(y * side + x) * 4..(y * side + x) * 4 + 4];
        // BGRA: red.
        assert_eq!(at(side - 1, 0), [0, 0, 255, 255]);
        // Bottom left: black.
        assert_eq!(at(0, side - 1), [0, 0, 0, 255]);
    }

    #[test]
    fn values_step_as_eguis_drag_values_round() {
        // egui rounds a step of half a unit to the nearest even whole number.
        assert_eq!(rounded(45.0 + 0.5, 0), 46.0);
        assert_eq!(rounded(46.0 + 0.5, 0), 46.0);
        assert_eq!(Values::GammaByte.text(45.0), "45");
        assert_eq!(Values::Linear.text(0.25), "0.250");
    }
}
