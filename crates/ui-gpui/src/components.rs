//! The shared components every GPUI surface is built from (ADR 0015): the GPUI versions of the
//! egui app's `components.rs`. A surface uses one of these instead of styling a control
//! itself, so Tabs, panes, menus and dialogs look like one app.
//!
//! Each component takes the current [`Look`] and draws with its chrome. Controls are built on
//! `gpui-base`'s primitives, which give them their behaviour (activation by pointer and
//! keyboard, focus, IME and undo in text fields) and their AccessKit role. Every control has an
//! accessible name and a visible keyboard focus ring.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::base::input::{
    InputAccessibility, InputBaseState, InputEditorStyle, InputModeKind, InputState,
};
use gpui_kit::base::{Button, InputBase, Radio, Switch, TestSupportExt, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, ClickEvent, Context, Div, ElementId, Entity, Focusable,
    FontWeight, Hsla, Path, PathBuilder, Point, Render, Role, SharedString, Stateful, Window,
    canvas, div, point, px,
};

use crate::icons::Icon;
use crate::theme::{DISPLAY_FAMILY, Look};
use crate::tokens::{self, inset, radius, rgba, size, space, stroke, text, with_alpha};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

fn hsla(c: obs_engine::Rgb) -> Hsla {
    rgba(c).into()
}

/// A plain element with an accessible role and name. AccessKit nodes need an element id: it is
/// taken from the role and the name, so give elements of one role distinct names in a scope.
/// Call `.test_support()` (gpui-base's `TestSupportExt`) on the finished element so headless
/// tests can find it by its name; the controls built on gpui-base primitives are found without.
fn semantic(d: Div, role: Role, name: &SharedString) -> Stateful<Div> {
    d.id(ElementId::Name(format!("{role:?}:{name}").into()))
        .role(role)
        .aria_label(name.clone())
}

/// A control's frame: the chrome's field and rule, rounded, with the hover and keyboard focus
/// states. The focus ring is the lapis role, heavy in High contrast (#224).
fn control_frame<E: Styled + InteractiveElement>(e: E, look: &Look) -> E {
    let ch = look.chrome;
    let ring = hsla(ch.lapis);
    let ring_width = look.focus_width();
    e.h(px(look.pt(size::CONTROL)))
        .px(px(look.pt(space::M)))
        .rounded(px(look.pt(radius::M)))
        .border(px(stroke::HAIR))
        .border_color(hsla(ch.rule))
        .bg(hsla(ch.field))
        .text_color(hsla(ch.ink))
        .text_size(px(look.pt(text::BODY)))
        .hover(move |s| s.bg(hsla(ch.hover)).border_color(hsla(ch.hover_rule)))
        .focus_visible(move |s| s.border(px(ring_width)).border_color(ring))
}

/// A button's frame, for a button with more than a text label (an icon and a label, #390).
pub fn button_frame<E: Styled + InteractiveElement>(b: E, look: &Look) -> E {
    control_frame(b, look)
}

/// The square egui's ComboBox draws its icon in: egui's `Spacing::icon_width`, which the app
/// leaves at egui's default.
const COMBO_ICON: f32 = 14.0;

/// The texture coordinates of a solid triangle in a GPUI path.
const SOLID: (Point<f32>, Point<f32>, Point<f32>) = (
    Point { x: 0.0, y: 1.0 },
    Point { x: 0.0, y: 1.0 },
    Point { x: 0.0, y: 1.0 },
);

/// A drop-down's button as egui's `ComboBox` draws it (#475): `shown` whole (egui's
/// `ComboBox::width` is a least width, which the caller sets with `min_w`: the button widens
/// to its text), then egui's icon at the right (`paint_default_icon`: a filled triangle pointing down, 0.7 ×
/// 0.45 of [`COMBO_ICON`]) in the ink; while its list is `open`, egui's open widget
/// (`widgets.open`): the selection fill, a lapis edge, and the text and triangle lapis. Named a
/// combo box, expanded while open.
pub fn combo_box(
    id: impl Into<ElementId>,
    shown: impl Into<SharedString>,
    open: bool,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let ink = if open { ch.lapis } else { ch.ink };
    let (selection, lapis) = (hsla(ch.selection), hsla(ch.lapis));
    control_frame(Button::new(id), look)
        .role(Role::ComboBox)
        .aria_expanded(open)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(look.pt(space::XS)))
        .text_color(hsla(ink))
        .when(open, |b| {
            b.bg(selection)
                .border_color(lapis)
                .hover(move |s| s.bg(selection).border_color(lapis))
        })
        // Its own width, growing to fill a wider button so the triangle stays at the right
        // (egui's icon atom grows and sits right).
        .child(
            div()
                .flex_grow(1.0)
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(shown.into()),
        )
        .child(combo_triangle(ink, look))
}

/// egui's ComboBox icon (`paint_default_icon`) in `color`: a triangle pointing down, filled.
fn combo_triangle(color: obs_engine::Rgb, look: &Look) -> Div {
    let fill = hsla(color);
    div().flex_none().size(px(look.pt(COMBO_ICON))).child(
        canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let (w, h) = (b.size.width * 0.7, b.size.height * 0.45);
                let c = b.center();
                let (left, right) = (c.x - w / 2.0, c.x + w / 2.0);
                let (top, bottom) = (c.y - h / 2.0, c.y + h / 2.0);
                let mut path = Path::new(point(left, top));
                path.push_triangle(
                    (point(left, top), point(right, top), point(c.x, bottom)),
                    SOLID,
                );
                window.paint_path(path, fill);
            },
        )
        .size_full(),
    )
}

/// egui's submenu arrow (`SubMenuButton::arrow_atom`, #479): in a square of egui's
/// `icon_width` ([`COMBO_ICON`]), a filled triangle pointing right, 0.35 of it wide and 0.55
/// tall (egui's `arrow_shape`, 0.55 × 0.35 turned a quarter), in `color`.
pub fn submenu_arrow(color: obs_engine::Rgb, look: &Look) -> Div {
    let fill = hsla(color);
    div().flex_none().size(px(look.pt(COMBO_ICON))).child(
        canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let (w, h) = (b.size.width * 0.35, b.size.height * 0.55);
                let c = b.center();
                let (left, right) = (c.x - w / 2.0, c.x + w / 2.0);
                let (top, bottom) = (c.y - h / 2.0, c.y + h / 2.0);
                let mut path = Path::new(point(left, top));
                path.push_triangle(
                    (point(left, top), point(left, bottom), point(right, c.y)),
                    SOLID,
                );
                window.paint_path(path, fill);
            },
        )
        .size_full(),
    )
}

/// A button with a text label.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, look: &Look) -> Button {
    let label = label.into();
    let b = Button::new(id).accessibility_label(label.clone());
    control_frame(b, look).child(label)
}

/// A [`button`] as a [`LightButton`], taking the keyboard with `focus`: for a list of hundreds.
pub fn light_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    focus: &gpui_kit::FocusHandle,
    look: &Look,
) -> LightButton {
    let label = label.into();
    let b = LightButton::new(id)
        .accessibility_label(label.clone())
        .track_focus(focus);
    control_frame(b, look).child(label)
}

/// The focus handles of the [`LightButton`]s of a page or a list, by element id. A handle is
/// kept while its control is drawn and through the one frame after the last that draws it
/// ([`Self::get`] still finds it there), then let go; a [`Button`]'s keyed state lets its own
/// go with the first frame that does not draw it (#502). Call [`Self::begin`] as each frame
/// begins.
#[derive(Clone, Default)]
pub struct FocusKeeper(Rc<RefCell<(FocusById, FocusById)>>);

type FocusById = HashMap<SharedString, gpui_kit::FocusHandle>;

impl FocusKeeper {
    /// Start a frame: the controls not drawn in it let their focus handles go.
    pub fn begin(&self) {
        let mut kept = self.0.borrow_mut();
        let (now, last) = &mut *kept;
        *last = std::mem::take(now);
    }

    /// The focus handle of control `id`, drawn this frame or the last.
    pub fn get(&self, id: &str) -> Option<gpui_kit::FocusHandle> {
        let kept = self.0.borrow();
        let (now, last) = &*kept;
        now.get(id).or_else(|| last.get(id)).cloned()
    }

    /// The focus handle of control `id`, drawn this frame (made on first use).
    pub fn handle_for(&self, id: &SharedString, cx: &mut App) -> gpui_kit::FocusHandle {
        let mut kept = self.0.borrow_mut();
        let (now, last) = &mut *kept;
        match now.get(id) {
            Some(f) => f.clone(),
            None => {
                let f = last.remove(id).unwrap_or_else(|| cx.focus_handle());
                now.insert(id.clone(), f.clone());
                f
            }
        }
    }
}

/// A [`button`] whose label UI tests read as the text it draws: for a label that changes with
/// what it counts (the Filters button's number, #382), where the accessible name stays put.
pub fn counting_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    look: &Look,
) -> Button {
    let label = label.into();
    let b = Button::new(id).accessibility_label(label.clone());
    control_frame(b, look).child(label.clone().test_text(label))
}

/// The colour drawn on the lapis fill: a primary button's label and its inner focus ring.
pub fn on_lapis(look: &Look) -> obs_engine::Rgb {
    let ch = look.chrome;
    if ch.dark { ch.shell } else { ch.field }
}

/// A primary button: the lapis fill, for the one action a dialog or page is for. Its keyboard
/// focus ring is two rings, as a lapis ring on the lapis fill would not show: the label's
/// colour inside the edge and lapis around it.
pub fn primary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let inner = hsla(on_lapis(look));
    let outer = hsla(ch.lapis);
    let ring_width = look.focus_width();
    button(id, label, look)
        .bg(hsla(ch.lapis))
        .border_color(hsla(ch.lapis))
        .text_color(inner)
        .focus_visible(move |s| {
            s.border(px(ring_width))
                .border_color(inner)
                .shadow(vec![BoxShadow {
                    color: outer,
                    offset: point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(ring_width),
                    inset: false,
                }])
        })
}

/// A link's text underlined at rest in High contrast, so it shows as a link without its colour,
/// as egui's `components::link` underlines every link (#224, #504). Elsewhere a link is
/// underlined only while the pointer is on it.
pub fn link_underline<E: Styled>(e: E, look: &Look) -> E {
    if look.chrome.high_contrast {
        e.underline()
    } else {
        e
    }
}

/// A Link set's colour (the egui `theme::link_color`): A lapis, B verdigris, C violet, D gilt;
/// a Tab in no Link set the unlinked grey.
pub fn link_colour(link: Option<char>, look: &Look) -> obs_engine::Rgb {
    let ch = look.chrome;
    match link {
        Some('A') => ch.lapis,
        Some('B') => ch.verdigris,
        Some('C') => ch.violet,
        Some(_) => ch.gilt,
        None => ch.unlinked,
    }
}

/// A Tab header's link chip (the egui `link_chip`, #399): the Link set's letter ("–" when not
/// linked), small and strong, on a pill of the Link set's colour. Its keyboard focus ring is two
/// rings, as a primary button's: the label's colour inside the edge and lapis around it.
pub fn link_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    link: Option<char>,
    look: &Look,
) -> Button {
    let fill = hsla(link_colour(link, look));
    let inner = hsla(crate::theme::text_on(link_colour(link, look), look));
    let outer = hsla(look.chrome.lapis);
    let ring_width = look.focus_width();
    button(id, label, look)
        .h(px(look.pt(size::CONTROL_COMPACT)))
        .min_w(px(look.pt(size::ROW_COMPACT)))
        .px(px(look.pt(space::XS)))
        .justify_center()
        .rounded(px(look.pt(radius::PILL)))
        .bg(fill)
        .border_color(fill)
        .text_color(inner)
        .text_size(px(look.pt(text::SMALL)))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(move |s| s.bg(fill).border_color(fill))
        .focus_visible(move |s| {
            s.border(px(ring_width))
                .border_color(inner)
                .shadow(vec![BoxShadow {
                    color: outer,
                    offset: point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(ring_width),
                    inset: false,
                }])
        })
}

/// A tooltip shown while the pointer rests on a control: [`tooltip`] in the current Look, or
/// [`tooltip_lines`].
enum Tip {
    Text(SharedString),
    Lines(Vec<(TipLine, SharedString)>),
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = crate::theme::look(cx);
        // Observed, so headless tests find it by its name as they find the controls.
        match self {
            Tip::Text(t) => tooltip(t.clone(), &look).test_support(),
            Tip::Lines(lines) => tooltip_lines(lines, &look).test_support(),
        }
    }
}

/// How a line of a tooltip of several is drawn, as egui's labels in an `on_hover_ui`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipLine {
    /// `RichText::strong()`: lapis (#452), in egui's Body size.
    Strong,
    /// A plain label, in the ink, in egui's Body size.
    Plain,
    /// `components::hint_text`: muted and small.
    Hint,
}

/// A button showing an icon only; `name` is what a screen reader says and the tooltip shows.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: Icon,
    name: impl Into<SharedString>,
    look: &Look,
) -> Button {
    let name: SharedString = name.into();
    icon_button_with_tip(id, icon, name.clone(), name, look)
}

/// [`icon_button`] whose tooltip says more than its name (its key: "Next match (Enter)").
pub fn icon_button_with_tip(
    id: impl Into<ElementId>,
    icon: Icon,
    name: impl Into<SharedString>,
    tip: impl Into<SharedString>,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let b = Button::new(id).accessibility_label(name.into());
    control_frame(b, look)
        .w(px(look.pt(size::CONTROL)))
        .px(px(0.0))
        .bg(hsla(ch.surface))
        .border_color(hsla(ch.surface))
        .child(icon.element(look.pt(size::ICON), hsla(ch.ink)))
        .with_tip(tip)
}

/// [`icon_button`] as egui's frameless button (`frame(false)`, a Tab header's ← →): egui 0.37
/// draws it with `Frame::new()`, so no fill and no edge, hovered or not, and no padding: it is
/// `size::CONTROL_COMPACT` wide. The keyboard's focus ring is kept.
pub fn frameless_icon_button(
    id: impl Into<ElementId>,
    icon: Icon,
    name: impl Into<SharedString>,
    look: &Look,
) -> Button {
    let none = gpui_kit::transparent_black();
    icon_button(id, icon, name, look)
        .w(px(look.pt(size::CONTROL_COMPACT)))
        .bg(none)
        .border_color(none)
        .hover(move |s| s.bg(none).border_color(none))
}

/// A button as gpui-base's [`Button`] renders an enabled, unselected one: the same
/// `Stateful<Div>` with its centring and line height, the accessible role (a button unless
/// `.role` says otherwise) and name, a focus handle in the Tab order (index 0), activation by
/// pointer, Enter and Space, and the hover and focus styles given. A [`Button`] keeps three
/// style refinements inline (6 KB, moved by each builder call) and renders through a component
/// each frame: a page of hundreds of links or cells spent most of its frame moving them (#499).
/// This one is boxed and built straight on its element. It has no focus handle of its own:
/// its owner keeps one for it ([`Self::track_focus`], as `guide::PageScroll` does). A second
/// `.hover` replaces the first, as a Button's does (a Div's asserts it is set once, #502).
pub struct LightButton {
    base: Box<gpui_kit::base::ObservedElement<Stateful<Div>>>,
    /// The hover style, given to the element as it is built ([`IntoElement::into_element`]).
    hover: Option<Box<gpui_kit::StyleRefinement>>,
}

impl LightButton {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            base: Box::new(div().id(id).test_support()),
            hover: None,
        }
        .flex()
        .items_center()
        .justify_center()
        .line_height(gpui_kit::relative(1.))
        .role(Role::Button)
    }

    /// The accessible name (a [`Button`]'s `accessibility_label`).
    pub fn accessibility_label(self, label: impl Into<SharedString>) -> Self {
        self.aria_label(label)
    }

    /// Takes the keyboard with `focus`, a Tab stop at index 0, as a Button does with its own.
    pub fn track_focus(self, focus: &gpui_kit::FocusHandle) -> Self {
        let focus = focus.clone().tab_index(0).tab_stop(true);
        Self {
            base: Box::new((*self.base).track_focus(&focus)),
            ..self
        }
    }
}

impl Styled for LightButton {
    fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for LightButton {
    fn interactivity(&mut self) -> &mut gpui_kit::Interactivity {
        self.base.interactivity()
    }

    fn hover(
        mut self,
        f: impl FnOnce(gpui_kit::StyleRefinement) -> gpui_kit::StyleRefinement,
    ) -> Self {
        self.hover = Some(Box::new(f(gpui_kit::StyleRefinement::default())));
        self
    }
}

impl StatefulInteractiveElement for LightButton {}

impl ParentElement for LightButton {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.base.extend(elements);
    }
}

impl IntoElement for LightButton {
    type Element = gpui_kit::base::ObservedElement<Stateful<Div>>;

    fn into_element(self) -> Self::Element {
        match self.hover {
            Some(style) => (*self.base).hover(move |_| *style),
            None => *self.base,
        }
    }
}

/// A tooltip on a control, shown while the pointer rests on it.
pub trait WithTip {
    fn with_tip(self, tip: impl Into<SharedString>) -> Self;
    /// A tooltip of several lines, each drawn as its [`TipLine`] says.
    fn with_tip_lines(self, lines: Vec<(TipLine, SharedString)>) -> Self;
}

impl WithTip for Button {
    fn with_tip(self, tip: impl Into<SharedString>) -> Self {
        let tip: SharedString = tip.into();
        self.tooltip(move |_, cx| cx.new(|_| Tip::Text(tip.clone())).into())
    }

    fn with_tip_lines(self, lines: Vec<(TipLine, SharedString)>) -> Self {
        self.tooltip(move |_, cx| cx.new(|_| Tip::Lines(lines.clone())).into())
    }
}

impl WithTip for LightButton {
    fn with_tip(self, tip: impl Into<SharedString>) -> Self {
        let tip: SharedString = tip.into();
        self.tooltip(move |_, cx| cx.new(|_| Tip::Text(tip.clone())).into())
    }

    fn with_tip_lines(self, lines: Vec<(TipLine, SharedString)>) -> Self {
        self.tooltip(move |_, cx| cx.new(|_| Tip::Lines(lines.clone())).into())
    }
}

impl WithTip for Stateful<Div> {
    fn with_tip(self, tip: impl Into<SharedString>) -> Self {
        let tip: SharedString = tip.into();
        self.tooltip(move |_, cx| cx.new(|_| Tip::Text(tip.clone())).into())
    }

    fn with_tip_lines(self, lines: Vec<(TipLine, SharedString)>) -> Self {
        self.tooltip(move |_, cx| cx.new(|_| Tip::Lines(lines.clone())).into())
    }
}

/// Project the Look onto a text field's editing engine (one line or several): its colours and
/// accessible name.
pub fn style_text_state<M: InputModeKind>(
    state: &Entity<InputBaseState<M>>,
    label: impl Into<SharedString>,
    look: &Look,
    cx: &mut App,
) {
    style_text_state_as(state, Role::TextInput, label, look, cx);
}

/// [`style_text_state`] with the accessible role `role` (a multi-line field's).
pub fn style_text_state_as<M: InputModeKind>(
    state: &Entity<InputBaseState<M>>,
    role: Role,
    label: impl Into<SharedString>,
    look: &Look,
    cx: &mut App,
) {
    let ch = look.chrome;
    let label = label.into();
    state.update(cx, |s, _| {
        s.set_editor_style(InputEditorStyle {
            foreground: hsla(ch.ink),
            muted_foreground: hsla(ch.muted),
            background: hsla(ch.field),
            border: hsla(ch.rule),
            selection: hsla(ch.selection),
            caret: hsla(ch.ink),
            ..InputEditorStyle::default()
        });
        s.set_accessibility(
            InputAccessibility::new(Some(role))
                .with_label(Some(label))
                .with_value_exposed(true),
        );
    });
}

/// A single-line text field over `state` (IME, selection, undo, clipboard: `gpui-base`'s
/// editing engine). `label` is its accessible name.
pub fn text_field(
    id: impl Into<ElementId>,
    state: &Entity<InputState>,
    label: impl Into<SharedString>,
    look: &Look,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    style_text_state(state, label, look, cx);
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let ch = look.chrome;
    let frame = InputBase::new(id)
        .semantic_owner(state.entity_id())
        .focused(focused)
        .role(gpui_kit::base::RoleOverride::Presentational);
    control_frame(frame, look)
        .w(px(look.pt(size::FIELD)))
        .flex()
        .items_center()
        .when(focused, |f| {
            f.border(px(look.focus_width()))
                .border_color(hsla(ch.lapis))
        })
        .child(state.clone())
        .into_any_element()
}

/// [`text_field`] taking the width of what holds it (a query box that fills its row).
pub fn text_field_filling(
    id: impl Into<ElementId>,
    state: &Entity<InputState>,
    label: impl Into<SharedString>,
    look: &Look,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    style_text_state(state, label, look, cx);
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let ch = look.chrome;
    let frame = InputBase::new(id)
        .semantic_owner(state.entity_id())
        .focused(focused)
        .role(gpui_kit::base::RoleOverride::Presentational);
    control_frame(frame, look)
        .w_full()
        .flex()
        .items_center()
        .when(focused, |f| {
            f.border(px(look.focus_width()))
                .border_color(hsla(ch.lapis))
        })
        .child(state.clone())
        .into_any_element()
}

/// A tooltip view for any element's `.tooltip(…)`: [`tooltip`] in the current Look.
pub fn tip_view(text_: impl Into<SharedString>, cx: &mut App) -> gpui_kit::AnyView {
    let t = text_.into();
    cx.new(|_| Tip::Text(t)).into()
}

/// A search field: a text field with the search icon before it.
pub fn search_field(
    id: impl Into<ElementId>,
    state: &Entity<InputState>,
    label: impl Into<SharedString>,
    look: &Look,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let ch = look.chrome;
    div()
        .flex()
        .items_center()
        .gap(px(look.pt(space::XS)))
        .child(Icon::Search.element(look.pt(size::ICON), hsla(ch.muted)))
        .child(text_field(id, state, label, look, window, cx))
        .into_any_element()
}

/// A switch with its label after it (the egui app's toggle).
pub fn toggle(
    id: impl Into<ElementId>,
    on: bool,
    label: impl Into<SharedString>,
    look: &Look,
    on_change: impl Fn(bool, &ClickEvent, &mut Window, &mut App) + 'static,
) -> Switch {
    let ch = look.chrome;
    let label = label.into();
    let ring = hsla(ch.lapis);
    let ring_width = look.focus_width();
    let track = look.pt(size::CHIP);
    Switch::new(id)
        .checked(on)
        .accessibility_label(label.clone())
        .on_change(on_change)
        .flex()
        .items_center()
        .justify_start()
        .gap(px(look.pt(space::S)))
        .rounded(px(look.pt(radius::S)))
        .text_color(hsla(ch.ink))
        .text_size(px(look.pt(text::BODY)))
        // The ring's room is kept when unfocused, so focus does not move the control.
        .border(px(ring_width))
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |s| s.border_color(ring))
        .child(
            div()
                // The track keeps its size in a switch whose label wraps.
                .flex_none()
                .w(px(track * 1.8))
                .h(px(track * 0.9))
                .rounded_full()
                .border(px(stroke::HAIR))
                .border_color(hsla(if on { ch.lapis } else { ch.rule }))
                .bg(hsla(if on { ch.lapis } else { ch.field }))
                .flex()
                .items_center()
                .when(on, |t| t.justify_end())
                .px(px(2.0))
                .child(
                    div()
                        .size(px(track * 0.9 - 6.0))
                        .rounded_full()
                        .bg(hsla(if on { ch.field } else { ch.muted })),
                ),
        )
        // The label wraps when the switch is given less room than it (Customize toolbar's
        // Auto-hide, as egui's).
        .child(div().min_w(px(0.0)).child(label))
}

/// A radio button with its label after it.
pub fn radio(
    id: impl Into<ElementId>,
    selected: bool,
    label: impl Into<SharedString>,
    look: &Look,
    on_change: impl Fn(bool, &ClickEvent, &mut Window, &mut App) + 'static,
) -> Radio {
    let ch = look.chrome;
    let label = label.into();
    let ring = hsla(ch.lapis);
    let ring_width = look.focus_width();
    let dot = look.pt(size::ICON);
    Radio::new(id)
        .checked(selected)
        .accessibility_label(label.clone())
        .on_change(on_change)
        .flex()
        .items_center()
        .justify_start()
        .gap(px(look.pt(space::S)))
        .text_color(hsla(ch.ink))
        .text_size(px(look.pt(text::BODY)))
        // The ring's room is kept when unfocused, so focus does not move the control.
        .border(px(ring_width))
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |s| s.border_color(ring))
        .child(
            div()
                .size(px(dot))
                .rounded_full()
                .border(px(stroke::MEDIUM))
                .border_color(hsla(if selected { ch.lapis } else { ch.rule }))
                .bg(hsla(ch.field))
                .flex()
                .items_center()
                .justify_center()
                .when(selected, |d| {
                    d.child(div().size(px(dot / 2.0)).rounded_full().bg(hsla(ch.lapis)))
                }),
        )
        .child(label.clone().test_text(label))
}

/// A chip: a short label in a pill (a Bible in a list, a filter). With `on_close`, it has a
/// Close button, named "Remove <label>".
pub fn chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    look: &Look,
    on_close: Option<ClickHandler>,
) -> Stateful<Div> {
    let ch = look.chrome;
    let label: SharedString = label.into();
    let id: ElementId = id.into();
    let ring = hsla(ch.lapis);
    let ring_width = look.focus_width();
    let close = on_close.map(|handler| {
        Button::new(ElementId::Name(format!("close-{label}").into()))
            .accessibility_label(format!("Remove {label}"))
            .size(px(look.pt(size::ICON)))
            .rounded_full()
            // The ring's room is kept when unfocused, so focus does not move the icon.
            .border(px(ring_width))
            .border_color(gpui_kit::transparent_black())
            .hover(move |s| s.bg(hsla(ch.hover)))
            .focus_visible(move |s| s.border_color(ring))
            .on_click(move |e, w, cx| handler(e, w, cx))
            .child(Icon::Close.element(look.pt(size::ICON_SMALL), hsla(ch.muted)))
    });
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(label.clone())
        .flex()
        .items_center()
        .gap(px(look.pt(space::XXS)))
        .h(px(look.pt(size::CHIP)))
        .px(px(look.pt(inset::CHIP.0)))
        .rounded(px(look.pt(radius::PILL)))
        .border(px(stroke::HAIR))
        .border_color(hsla(ch.rule))
        .bg(hsla(ch.field))
        .text_color(hsla(ch.ink))
        .text_size(px(look.pt(text::LABEL)))
        .child(label)
        .children(close)
}

/// A section's heading on a page or in a Guide.
pub fn section_header(title: impl Into<SharedString>, look: &Look) -> Stateful<Div> {
    let ch = look.chrome;
    let title = title.into();
    semantic(div(), Role::Heading, &title)
        .pb(px(look.pt(space::XS)))
        .mb(px(look.pt(space::S)))
        .border_b(px(stroke::HAIR))
        .border_color(hsla(ch.rule))
        .text_color(hsla(ch.ink))
        .text_size(px(look.pt(text::SUBTITLE)))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

/// A Tab's heading in the display face.
pub fn title(text_: impl Into<SharedString>, look: &Look) -> Stateful<Div> {
    let t = text_.into();
    semantic(div(), Role::Heading, &t)
        .font_family(DISPLAY_FAMILY)
        .font_weight(FontWeight::BOLD)
        .text_size(px(look.pt(text::TITLE)))
        .text_color(hsla(look.chrome.ink))
        .child(t)
}

/// Secondary text: a hint or a caption.
pub fn hint(text_: impl Into<SharedString>, look: &Look) -> Div {
    div()
        .text_color(hsla(look.chrome.muted))
        .text_size(px(look.pt(text::SMALL)))
        .child(text_.into())
}

/// A Tab's page: the surface, inset from the Panel's edges.
pub fn page(look: &Look) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(look.pt(space::L)))
        .px(px(look.pt(inset::PAGE.0)))
        .py(px(look.pt(inset::PAGE.1)))
        .bg(hsla(look.chrome.surface))
        .text_color(hsla(look.chrome.ink))
        .text_size(px(look.pt(text::BODY)))
}

/// A card: a group on a page.
pub fn card(look: &Look) -> Div {
    let ch = look.chrome;
    div()
        .flex()
        .flex_col()
        .gap(px(look.pt(space::M)))
        .p(px(look.pt(inset::CARD.0)))
        .rounded(px(look.pt(radius::M)))
        .border(px(stroke::HAIR))
        .border_color(hsla(ch.rule))
        .bg(hsla(ch.field))
}

/// A notice: a one-line band washed in a colour role (an update, offline, a warning).
pub fn notice(
    message: impl Into<SharedString>,
    role_color: obs_engine::Rgb,
    look: &Look,
) -> Stateful<Div> {
    let m = message.into();
    semantic(div(), Role::Status, &m)
        .px(px(look.pt(inset::NOTICE.0)))
        .py(px(look.pt(inset::NOTICE.1)))
        .rounded(px(look.pt(radius::M)))
        .bg(with_alpha(role_color, tokens::alpha::WASH))
        .border_l(px(stroke::THICK))
        .border_color(hsla(role_color))
        .text_color(hsla(look.chrome.ink))
        .child(m)
}

/// A floating frame: a popover, a menu, a tooltip or a toast, with the popup elevation.
pub(crate) fn floating(look: &Look) -> Div {
    let ch = look.chrome;
    div()
        .flex()
        .flex_col()
        .p(px(look.pt(inset::POPOVER.0)))
        .rounded(px(look.pt(radius::L)))
        .border(px(stroke::HAIR))
        .border_color(hsla(ch.rule))
        .bg(hsla(ch.surface))
        .text_color(hsla(ch.ink))
        .shadow(tokens::shadow(tokens::elevation::POPUP, ch.dark))
}

/// A popover's frame, named for a screen reader.
pub fn popover_frame(name: impl Into<SharedString>, look: &Look) -> Stateful<Div> {
    semantic(floating(look), Role::Dialog, &name.into())
        .max_w(px(look.pt(size::POPOVER)))
        .gap(px(look.pt(space::S)))
}

/// A menu: a column of items, as egui's (`Frame::menu`, #479): on the window fill (the field
/// colour) inside egui's menu margin (`inset::POPOVER`), its items egui's item spacing
/// (`space::S`) apart.
pub fn menu(name: impl Into<SharedString>, look: &Look) -> Stateful<Div> {
    semantic(floating(look), Role::Menu, &name.into())
        .min_w(px(look.pt(size::MENU_COLUMN)))
        .bg(hsla(look.chrome.field))
        .gap(px(look.pt(space::S)))
}

/// A menu's separator as egui's (`ui.separator()` in a menu, #479): a row of egui's item
/// spacing (`space::S`) with the rule across its middle; the menu's own spacing is on either
/// side of it.
pub fn menu_separator(look: &Look) -> Div {
    div()
        .flex_none()
        .h(px(look.pt(space::S)))
        .flex()
        .flex_col()
        .justify_center()
        .child(div().h(px(stroke::HAIR)).bg(hsla(look.chrome.rule)))
}

/// The padding across a menu row inside its focus ring's room: egui's menu buttons are padded
/// `space::XXS` across (`menu_style`, #479).
pub fn menu_row_padding(look: &Look) -> f32 {
    (look.pt(space::XXS) - look.focus_width()).max(0.0)
}

/// One item of a menu, with its keyboard shortcut after it.
pub fn menu_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    shortcut: Option<&str>,
    look: &Look,
) -> Button {
    menu_item_with_icon(id, label, shortcut, None, look)
}

/// [`menu_item`] with `icon` before its label, as egui's `icons::with_icon` (#479): in the
/// muted colour at `size::ICON`, the label `space::XS` (egui's `icon_spacing`) after it.
pub fn menu_item_with_icon(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    shortcut: Option<&str>,
    icon: Option<Icon>,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let label = label.into();
    let ring = hsla(ch.lapis);
    let ring_width = look.focus_width();
    Button::new(id)
        .role(Role::MenuItem)
        .accessibility_label(label.clone())
        .justify_between()
        // egui's button: its atoms `space::XS` apart, a grow between the label and the
        // shortcut (#479).
        .gap(px(look.pt(space::M)))
        // A control tall, however long the menu (a menu taller than its room scrolls).
        .h(px(look.pt(size::ROW)))
        .flex_none()
        .px(px(menu_row_padding(look)))
        .rounded(px(look.pt(radius::S)))
        .text_size(px(look.pt(text::BODY)))
        .text_color(hsla(ch.ink))
        // The ring's room is kept when unfocused, so focus does not move the label.
        .border(px(ring_width))
        .border_color(gpui_kit::transparent_black())
        .hover(move |s| s.bg(hsla(ch.hover)))
        .focus_visible(move |s| s.bg(hsla(ch.selection)).border_color(ring))
        .child(match icon {
            Some(icon) => div()
                .flex()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .child(icon.element(look.pt(size::ICON), hsla(ch.muted)))
                .child(label)
                .into_any_element(),
            None => label.into_any_element(),
        })
        // egui's `shortcut_text`: the label's size, weak (muted).
        .children(shortcut.map(|s| {
            div()
                .text_color(hsla(ch.muted))
                .child(SharedString::from(s.to_string()))
        }))
}

/// A tooltip's frame.
pub fn tooltip(text_: impl Into<SharedString>, look: &Look) -> Stateful<Div> {
    let t = text_.into();
    semantic(floating(look), Role::Tooltip, &t)
        .px(px(look.pt(space::S)))
        .py(px(look.pt(space::XS)))
        .rounded(px(look.pt(radius::S)))
        .text_size(px(look.pt(text::SMALL)))
        .child(t)
}

/// [`tooltip`] of several lines, as egui's labels in an `on_hover_ui`: each in its
/// [`TipLine`]'s colour and size, egui's item spacing (`space::S`) between them; named by them
/// all, a line each.
pub fn tooltip_lines(lines: &[(TipLine, SharedString)], look: &Look) -> Stateful<Div> {
    let ch = look.chrome;
    let name: SharedString = (lines.iter())
        .map(|(_, t)| t.as_ref())
        .collect::<Vec<_>>()
        .join("\n")
        .into();
    semantic(floating(look), Role::Tooltip, &name)
        .px(px(look.pt(space::S)))
        .py(px(look.pt(space::XS)))
        .rounded(px(look.pt(radius::S)))
        .gap(px(look.pt(space::S)))
        .children(lines.iter().map(|(line, t)| {
            let (colour, size) = match line {
                TipLine::Strong => (ch.lapis, text::BODY),
                TipLine::Plain => (ch.ink, text::BODY),
                TipLine::Hint => (ch.muted, text::SMALL),
            };
            div()
                .text_color(hsla(colour))
                .text_size(px(look.pt(size)))
                .child(t.clone())
        }))
}

/// A toast: a short message floating near the window's bottom, in lapis (the egui toast's
/// label).
pub fn toast(message: impl Into<SharedString>, look: &Look) -> Stateful<Div> {
    let m = message.into();
    semantic(floating(look), Role::Status, &m)
        .px(px(look.pt(space::L)))
        .text_color(hsla(look.chrome.lapis))
        .child(m)
}

/// The heading face's row in ems: Gentium Plus's ascent less its descent over its units per
/// em, (2250 + 750) / 2048, as egui lays out a line of `TextStyle::Heading`.
const DISPLAY_ROW_EMS: f32 = 3000.0 / 2048.0;

/// The height of egui's window title row: a line of its heading face (`text::TITLE`).
pub fn window_title_row(look: &Look) -> f32 {
    look.pt(text::TITLE * DISPLAY_ROW_EMS)
}

/// A dialog's window as egui's `Window` draws one (#477): its title band, then its content and
/// its buttons, `space::L` apart, inside egui's window margin, on the window fill (the field
/// colour) with the window elevation. See [`dialog_with_close`] for a window with Close.
pub fn dialog(title_: impl Into<SharedString>, look: &Look) -> Stateful<Div> {
    window_dialog(title_.into(), None, look)
}

/// [`dialog`] with egui's Close at the right of its title band (`Window::open`): `close` is
/// [`window_close_button`], given what it does.
pub fn dialog_with_close(
    title_: impl Into<SharedString>,
    close: Button,
    look: &Look,
) -> Stateful<Div> {
    window_dialog(title_.into(), Some(close), look)
}

/// egui's window chrome: the title bar (`title_ui`) is the window's frame round the title row,
/// with egui's margin (`inset::WINDOW`) all round, on the open widget's fill (the selection
/// colour, as egui fills it while the window is on top), its bottom edge the rule under it;
/// the title in the heading face (the display face, bold, at `text::TITLE`, in the ink, cut
/// short with "…") centred between the margin and Close (or the margin), which sits in a
/// square of the title row at the right, `space::M` (egui's item spacing) after it.
fn window_dialog(t: SharedString, close: Option<Button>, look: &Look) -> Stateful<Div> {
    let ch = look.chrome;
    let margin = look.pt(inset::WINDOW.0);
    let row = window_title_row(look);
    let band = div()
        .flex()
        .flex_row()
        .flex_none()
        .items_center()
        // Across the window, over its side margins.
        .mx(px(-margin))
        .p(px(margin))
        .gap(px(look.pt(space::M)))
        .rounded_t(px(look.pt(radius::XL) - stroke::HAIR))
        .bg(hsla(ch.selection))
        .border_b(px(stroke::HAIR))
        .border_color(hsla(ch.rule))
        .child(div().flex_1())
        .child(
            div()
                .min_w(px(0.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_family(DISPLAY_FAMILY)
                .font_weight(FontWeight::BOLD)
                .text_size(px(look.pt(text::TITLE)))
                .line_height(px(row))
                .text_color(hsla(ch.ink))
                .child(t.clone())
                .test_text(t.clone()),
        )
        .child(div().flex_1())
        .children(close.map(|c| {
            div()
                .flex_none()
                .size(px(row))
                .flex()
                .items_center()
                .justify_center()
                .child(c)
        }));
    semantic(div(), Role::Dialog, &t)
        .flex()
        .flex_col()
        .gap(px(look.pt(space::L)))
        .w(px(look.pt(size::DIALOG_WIDTH)))
        .px(px(margin))
        .pb(px(look.pt(inset::WINDOW.1)))
        .rounded(px(look.pt(radius::XL)))
        .border(px(stroke::HAIR))
        .border_color(hsla(ch.rule))
        .bg(hsla(ch.field))
        .text_color(hsla(ch.ink))
        .shadow(tokens::shadow(tokens::elevation::WINDOW, ch.dark))
        .child(band)
}

/// egui's window Close (`close_button`): a square of egui's `icon_width` ([`COMBO_ICON`])
/// with no fill, an × drawn across it less `space::XXS` each side in the widget's foreground
/// stroke: a hairline in the ink resting or hovered, egui's active one (`stroke::MEDIUM` in
/// lapis) pressed or with the keyboard (egui's `has_focus` is active too), named `label`; the
/// keyboard's focus ring still goes round it. The state reaches the × as the button's text
/// colour.
pub fn window_close_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    look: &Look,
) -> Button {
    let ch = look.chrome;
    let ring = hsla(ch.lapis);
    let side = look.pt(COMBO_ICON);
    let hair = look.pt(stroke::HAIR);
    let medium = look.pt(stroke::MEDIUM);
    let inset = look.pt(space::XXS);
    let ink = hsla(ch.ink);
    let cross = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let active = window.text_style().color == ring;
            let (colour, width) = if active { (ring, medium) } else { (ink, hair) };
            let b = Bounds {
                origin: point(b.origin.x + px(inset), b.origin.y + px(inset)),
                size: gpui_kit::size(
                    b.size.width - px(2.0 * inset),
                    b.size.height - px(2.0 * inset),
                ),
            };
            for (from, to) in [
                (b.origin, b.bottom_right()),
                (b.top_right(), b.bottom_left()),
            ] {
                let mut path = PathBuilder::stroke(px(width));
                path.move_to(from);
                path.line_to(to);
                if let Ok(path) = path.build() {
                    window.paint_path(path, colour);
                }
            }
        },
    )
    .absolute()
    .size_full();
    Button::new(id)
        .accessibility_label(label.into())
        .relative()
        .size(px(side))
        .flex_none()
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .text_color(ink)
        .active(move |s| s.text_color(ring))
        .focus_visible(move |s| s.border_color(ring).text_color(ring))
        .child(cross)
}

/// The room between an empty state's text and its Button: egui's item spacing (`space::S`)
/// and the `space::XS` its `components::empty_state` adds.
pub const EMPTY_STATE_GAP: f32 = space::S + space::XS;

/// The empty state (#223): what is not here yet, and the action that fills it, at the top left
/// of where it is put, the Button under the text at its left, as egui's
/// `components::empty_state` lays them out ([`EMPTY_STATE_GAP`] between them).
pub fn empty_state(message: impl Into<SharedString>, action: Button, look: &Look) -> Div {
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(look.pt(EMPTY_STATE_GAP)))
        .text_color(hsla(look.chrome.muted))
        .child(empty_state_message(message.into()))
        .child(action)
}

/// The room between an [`empty_state_row`]'s text and its Button: egui's item spacing across
/// (`space::M`) and the `space::XS` its `components::empty_state` adds.
pub const EMPTY_STATE_ROW_GAP: f32 = space::M + space::XS;

/// The empty state on one row: the text, then its Button to the right of it, centred on the
/// text's lines, as egui's callers that put `components::empty_state` in a `ui.horizontal`
/// lay it out (Get Resources' "catalog has not been loaded" and "Nothing matches",
/// [`EMPTY_STATE_ROW_GAP`] between them). The text wraps to leave the Button its width.
pub fn empty_state_row(message: impl Into<SharedString>, action: Button, look: &Look) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(look.pt(EMPTY_STATE_ROW_GAP)))
        .text_color(hsla(look.chrome.muted))
        .child(
            div()
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .child(empty_state_message(message.into())),
        )
        .child(div().flex_none().child(action))
}

/// An empty state's text, named by itself.
fn empty_state_message(m: SharedString) -> impl IntoElement {
    semantic(div(), Role::Label, &m)
        .child(m.clone())
        .test_support()
}

/// The loading state (#223): what is being loaded, with a progress bar when the fraction is
/// known.
pub fn loading_state(
    what: impl Into<SharedString>,
    fraction: Option<f32>,
    look: &Look,
) -> Stateful<Div> {
    let ch = look.chrome;
    let w = what.into();
    semantic(div(), Role::ProgressIndicator, &w)
        .flex()
        .flex_col()
        .gap(px(look.pt(space::S)))
        .text_color(hsla(ch.muted))
        .child(w)
        .children(fraction.map(|f| {
            div()
                .w(px(look.pt(size::FIELD_WIDE)))
                .h(px(look.pt(space::XS)))
                .rounded_full()
                .bg(hsla(ch.rule))
                .child(
                    div()
                        .h_full()
                        .w(px(look.pt(size::FIELD_WIDE) * f.clamp(0.0, 1.0)))
                        .rounded_full()
                        .bg(hsla(ch.lapis)),
                )
        }))
}

/// The skeleton under a [`loading_state`] (the egui `loading_state`'s): one faint bar per
/// `share::SKELETON` share of the room (at most `size::PROSE`), each across the x-height of a
/// label line (the egui `text_placeholder`), each bar `loading-skeleton` by its index.
pub fn loading_skeleton(look: &Look) -> Div {
    let line = look.pt(text::LABEL_LINE);
    let color = rgba(look.chrome.rule);
    let mut bars = div()
        .w_full()
        .max_w(px(look.pt(size::PROSE)))
        .flex()
        .flex_col()
        .gap(px(look.pt(space::S)));
    for (i, share) in tokens::share::SKELETON.into_iter().enumerate() {
        bars = bars.child(
            div().w_full().h(px(line)).child(
                div()
                    .id(("loading-skeleton", i))
                    .mt(px(line * tokens::scale::PLACEHOLDER_TOP))
                    .w(gpui_kit::relative(share))
                    .h(px(line * tokens::scale::PLACEHOLDER_HEIGHT))
                    .rounded(px(look.pt(radius::XS)))
                    .bg(color)
                    .test_support(),
            ),
        );
    }
    bars
}

/// The error state (#223): what went wrong in plain words, with the details after it.
pub fn error_state(
    message: impl Into<SharedString>,
    details: impl Into<SharedString>,
    look: &Look,
) -> Stateful<Div> {
    let ch = look.chrome;
    let m = message.into();
    semantic(div(), Role::Alert, &m)
        .flex()
        .flex_col()
        .gap(px(look.pt(space::XS)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(look.pt(space::S)))
                .text_color(hsla(ch.warn))
                .child(Icon::Warning.element(look.pt(size::ICON), hsla(ch.warn)))
                .child(m),
        )
        .child(hint(details, look))
}

/// A scroll bar's thumb beside custom-drawn content: `top` and `height` are fractions of the
/// track (the egui app's `scroll_thumb`).
pub fn scroll_bar(
    name: impl Into<SharedString>,
    top: f32,
    height: f32,
    look: &Look,
) -> Stateful<Div> {
    let ch = look.chrome;
    let track = look.pt(size::SCROLLBAR);
    semantic(div(), Role::ScrollBar, &name.into())
        .relative()
        .w(px(track))
        .h_full()
        .child(
            div()
                .absolute()
                .left(px(2.0))
                .w(px(track - 4.0))
                .top(gpui_kit::relative(top.clamp(0.0, 1.0)))
                .h(gpui_kit::relative(height.clamp(0.0, 1.0)))
                .min_h(px(look.pt(size::THUMB_MIN)))
                .rounded_full()
                .bg(hsla(ch.rule))
                .hover(move |s| s.bg(hsla(ch.muted))),
        )
}
