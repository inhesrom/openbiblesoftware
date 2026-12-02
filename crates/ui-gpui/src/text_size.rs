//! A Resource's own Text size (#292) on GPUI, the egui app's `shell/text_size_controls.rs`:
//! the row in a Tab's ⋯ menu and the Aa button in its header, which opens the same row on its
//! own. Both change the Tab's Text size Resource (`Session::text_size_resource`): a Resource
//! Tab's Resource, or in a Text Comparison or Search Tab the one last clicked into. Every
//! change runs a command at once, so the text is laid out again at the new size while the
//! slider is dragged and the menu stays open.
//!
//! [`slider`] draws `gpui-base`'s slider in the app's look, for this row and Settings' Scroll
//! speed: a rail in muted ink, filled in lapis up to the handle, in every theme.

use gpui_kit::base::TestTextExt as _;
use gpui_kit::base::slider::{
    Slider, SliderEvent, SliderIndicator, SliderState, SliderThumb, SliderTrack,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, FocusHandle, SharedString, WeakEntity, Window,
    div, px, relative,
};
use obs_engine::TabId;
use obs_engine::appearance::{TEXT_SIZE_MAX, TEXT_SIZE_MIN, TEXT_SIZE_STEP};
use serde_json::{Value, json};

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::menus::with_key;
use crate::theme::Look;
use crate::tokens::{alpha, radius, rgba, size, space, text, with_alpha};

/// What the Text size row calls its slider, for screen readers and tests.
pub fn slider_name(resource: &str, size: f32) -> String {
    format!("Text size for {resource}, {size:.0} points")
}

/// The Aa button's accessible name for Resource `name`.
pub fn aa_name(name: &str) -> String {
    format!("Text size for {name}")
}

/// A slider over `state`: the rail, the lapis fill up to the handle and the handle, named
/// `name`, taking the keyboard with `focus` (the arrows step it).
#[allow(clippy::too_many_arguments)]
pub fn slider(
    id: impl Into<ElementId>,
    state: &Entity<SliderState>,
    name: impl Into<SharedString>,
    focus: &FocusHandle,
    width: f32,
    look: &Look,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let ch = look.chrome;
    let at = state.read(cx).percentage().end.clamp(0.0, 1.0);
    let rail = look.pt(space::XS);
    let knob = look.pt(size::ICON);
    let ring = rgba(ch.lapis);
    let ring_width = look.focus_width();
    let focused = focus.is_focused(window);
    div()
        .id(id)
        .w(px(look.pt(width)))
        .h(px(look.pt(size::CONTROL)))
        .flex()
        .items_center()
        .child(
            Slider::new(state)
                .accessibility_label(name)
                .track_focus(focus)
                .w_full()
                .rounded(px(look.pt(radius::S)))
                .border(px(ring_width))
                .border_color(if focused {
                    ring
                } else {
                    gpui_kit::transparent_black().into()
                })
                .child(
                    SliderTrack::new(state)
                        .w_full()
                        .h(px(knob))
                        .flex()
                        .items_center()
                        .relative()
                        .child(
                            SliderIndicator::new(state)
                                .w_full()
                                .h(px(rail))
                                .rounded_full()
                                .bg(with_alpha(ch.muted, alpha::HALF))
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(at))
                                        .rounded_full()
                                        .bg(rgba(ch.lapis)),
                                ),
                        )
                        .child(
                            SliderThumb::new(state)
                                .absolute()
                                .top(px(0.0))
                                .left(relative(at))
                                .ml(px(-knob / 2.0))
                                .size(px(knob))
                                .rounded_full()
                                .border(px(look.pt(2.0)))
                                .border_color(rgba(ch.lapis))
                                .bg(rgba(ch.field)),
                        ),
                ),
        )
        .into_any_element()
}

/// What the Text size row shows, read from the Session before drawing.
pub struct RowState {
    pub resource: String,
    pub name: String,
    pub size: f32,
    /// The Resource has its own size.
    pub own: bool,
    /// The Text size every other Resource follows.
    pub global: f32,
    /// The tooltips, with each command's key.
    tips: [String; 3],
}

impl RowState {
    /// Tab `tab`'s Text size Resource and its size, if it has one.
    pub fn of(shell: &Shell, tab: TabId) -> Option<Self> {
        let s = shell.session();
        let resource = s.text_size_resource(tab)?;
        let name = s.text_size_name(&resource);
        let size = s.text_size_of(&resource);
        let own = s.resource_text_sizes().get(&resource).is_some();
        let tips = [
            with_key(
                s,
                &format!("Smaller text for {name}"),
                "view.resource_text_smaller",
            ),
            with_key(
                s,
                &format!("Larger text for {name}"),
                "view.resource_text_larger",
            ),
            with_key(
                s,
                &format!("{name} follows the Text size again"),
                "view.resource_text_reset",
            ),
        ];
        Some(Self {
            resource,
            name,
            size,
            own,
            global: s.text.size,
            tips,
        })
    }
}

/// Run `id` on Tab `tab`'s Resource, the Tab made the focused one first (the commands act on
/// the focused Tab's Resource when the keys run them).
fn run(shell: &WeakEntity<Shell>, tab: TabId, id: &'static str, params: Value, cx: &mut App) {
    if let Some(shell) = shell.upgrade() {
        shell.update(cx, |s, cx| {
            s.session_mut().workspace.user_focused(tab);
            s.run_in(cx, id, &params);
        });
    }
}

/// Tab `tab`'s Text size slider, made with its first showing: a change runs
/// `view.resource_text_size` at once.
pub fn slider_state<V: 'static>(
    shell: &Entity<Shell>,
    tab: TabId,
    cx: &mut Context<V>,
) -> Entity<SliderState> {
    if let Some(s) = shell.read(cx).settings_ui.text_sliders.get(&tab) {
        return s.clone();
    }
    let state = cx.new(|_| {
        SliderState::new()
            .min(TEXT_SIZE_MIN)
            .max(TEXT_SIZE_MAX)
            .step(TEXT_SIZE_STEP)
    });
    // The Shell hears the slider, not the view that made it: the dock's rebuild makes new
    // Tab views for the same Tabs, and the slider, kept on the Shell, is used again (#396).
    shell.update(cx, |s, cx| {
        cx.subscribe(&state, move |shell, _, ev: &SliderEvent, cx| {
            let SliderEvent::Change(v) = ev else {
                return;
            };
            let value = v.end().round();
            let current =
                (shell.session().text_size_resource(tab)).map(|r| shell.session().text_size_of(&r));
            if current.is_some_and(|c| c != value) {
                #[allow(clippy::cast_possible_truncation)]
                let params = json!({ "tab": tab.0, "value": value as i64 });
                shell.session_mut().workspace.user_focused(tab);
                shell.run_in(cx, "view.resource_text_size", &params);
            }
        })
        .detach();
        s.settings_ui.text_sliders.insert(tab, state.clone());
    });
    state
}

/// The Text size row for Tab `tab`'s Text size Resource: what it is for and whether it has its
/// own size, then A−, the slider, A+, the size and Reset. `focus` are the keyboard stops of
/// A−, the slider, A+ and Reset, in that order (a menu's items).
#[allow(clippy::too_many_arguments)]
pub fn row(
    state: &RowState,
    tab: TabId,
    slider_state: &Entity<SliderState>,
    focus: &[FocusHandle; 4],
    shell: &WeakEntity<Shell>,
    look: &Look,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let ch = look.chrome;
    let RowState {
        name,
        size,
        own,
        global,
        tips,
        ..
    } = state;
    let (name, size, own) = (name.clone(), *size, *own);
    if slider_state.read(cx).value().end() != size {
        slider_state.update(cx, |s, cx| s.set_value(size, window, cx));
    }
    let note = if own { "own size" } else { "follows Text size" };
    let tip = if own {
        format!("{name} has its own Text size; Reset makes it follow the Text size")
    } else {
        format!("{name} follows the Text size ({global:.0} pt); a change here gives it its own")
    };
    let label: SharedString = format!("Text size · {name}").into();
    let size_text: SharedString = format!("{size:.0} pt").into();
    let step = |id: &'static str, glyph: &'static str, enabled: bool, i: usize, tip: &String| {
        let shell = shell.clone();
        components::button(
            ElementId::Name(format!("{id}-{}", tab.0).into()),
            glyph,
            look,
        )
        .accessibility_label(if i == 0 {
            format!("Smaller text for {name}")
        } else {
            format!("Larger text for {name}")
        })
        .track_focus(&focus[if i == 0 { 0 } else { 2 }])
        .disabled(!enabled)
        .with_tip(tip.clone())
        .on_click(move |_, _, cx| run(&shell, tab, id, json!({ "tab": tab.0 }), cx))
    };
    let reset = {
        let shell = shell.clone();
        components::button(
            ElementId::Name(format!("text-size-reset-{}", tab.0).into()),
            "Reset",
            look,
        )
        .accessibility_label(format!("Reset the Text size of {name}"))
        .track_focus(&focus[3])
        .disabled(!own)
        .with_tip(if own {
            tips[2].clone()
        } else {
            format!("{name} follows the Text size")
        })
        .on_click(move |_, _, cx| {
            run(
                &shell,
                tab,
                "view.resource_text_reset",
                json!({ "tab": tab.0 }),
                cx,
            );
        })
    };
    div()
        .id(ElementId::Name(format!("text-size-row-{}", tab.0).into()))
        .flex()
        .flex_col()
        .gap(px(look.pt(space::XS)))
        .p(px(look.pt(space::XS)))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::S)))
                .child(div().child(label.clone()).test_text(label))
                .child(
                    div()
                        .id(ElementId::Name(format!("text-size-note-{}", tab.0).into()))
                        .text_size(px(look.pt(text::SMALL)))
                        .text_color(rgba(if own { ch.lapis } else { ch.muted }))
                        .child(note)
                        .test_text(note)
                        .tooltip(move |_, cx| components::tip_view(tip.clone(), cx)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::XS)))
                .child(step(
                    "view.resource_text_smaller",
                    "A−",
                    size > TEXT_SIZE_MIN,
                    0,
                    &tips[0],
                ))
                .child(slider(
                    ElementId::Name(format!("text-size-slider-{}", tab.0).into()),
                    slider_state,
                    slider_name(&name, size),
                    &focus[1],
                    size::FIELD_NARROW,
                    look,
                    window,
                    cx,
                ))
                .child(step(
                    "view.resource_text_larger",
                    "A+",
                    size < TEXT_SIZE_MAX,
                    1,
                    &tips[1],
                ))
                .child(div().child(size_text.clone()).test_text(size_text))
                .child(reset),
        )
        .into_any_element()
}
