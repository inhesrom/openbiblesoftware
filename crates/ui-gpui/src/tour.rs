//! The First-run tour's Coach marks (#218): one card at a time beside the part of the window
//! it explains, which is ringed (the egui app's `shell/tour_ui.rs`). The engine says which
//! Coach mark shows ([`obs_engine::Tour`]); the parts of the window a Coach mark can point at
//! note where they were laid out ([`TourUi::mark`]). A target not on screen (the toolbar
//! Auto-hidden, no Bible open) puts its Coach mark in the middle of the window. Next (Done on
//! the last), Back and Skip tour step through it; Esc skips it, unless something else open
//! takes Esc first. The card does not block the window: everything it points at can be tried
//! while it shows.
//!
//! GPUI lays a frame out after it is built, so a Coach mark is placed by where its target was
//! laid out in the frame before; when the target has moved since, another frame is asked for.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::base::{Button, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, Context, FontWeight, KeyDownEvent, Pixels, Point, SharedString, Window,
    canvas, div, point, px,
};
use obs_engine::{Launcher, TOUR_STEPS, TourTarget};
use serde_json::json;

use crate::Shell;
use crate::components;
use crate::theme::Look;
use crate::tokens::{alpha, inset, radius, rgba, size, space, stroke, text, with_alpha};

/// The Coach mark's Skip tour link.
pub const SKIP_LABEL: &str = "Skip tour";

/// A part of the window that notes where it was laid out, for the Coach marks to point at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spot {
    /// A target noted as itself; `preferred`: the best of several (the focused Tab's), so it
    /// replaces one noted before it.
    Target(TourTarget, bool),
    /// A Launcher's button on the toolbar.
    Launcher(Launcher),
    /// The toolbar's own band or column (at the Bottom, Left or Right, or shown by Auto-hide).
    ToolbarBar,
}

/// Where the parts of the window were laid out in one frame.
#[derive(Debug, Default, Clone, PartialEq)]
struct Noted {
    targets: HashMap<TourTarget, Bounds<Pixels>>,
    launchers: HashMap<Launcher, Bounds<Pixels>>,
    bar: Option<Bounds<Pixels>>,
}

impl Noted {
    fn note(&mut self, spot: Spot, at: Bounds<Pixels>) {
        match spot {
            Spot::Target(target, preferred) => {
                if preferred || !self.targets.contains_key(&target) {
                    self.targets.insert(target, at);
                }
            }
            Spot::Launcher(which) => {
                self.launchers.insert(which, at);
            }
            Spot::ToolbarBar => self.bar = Some(at),
        }
    }

    /// Where `target` was laid out (the egui Shell's `target_rect`): the Launchers' buttons as
    /// the toolbar noted them, the toolbar as the menu bar and the toolbar's band, the rest as
    /// they noted themselves.
    fn rect(&self, target: TourTarget) -> Option<Bounds<Pixels>> {
        let noted = self.targets.get(&target).copied();
        match target {
            TourTarget::Library => self.launchers.get(&Launcher::Library).copied(),
            TourTarget::PassageGuide => self.launchers.get(&Launcher::Guides).copied(),
            TourTarget::Toolbar => match (noted, self.bar) {
                (Some(a), Some(b)) => Some(a.union(&b)),
                (a, b) => a.or(b),
            },
            _ => noted,
        }
    }
}

/// The tour's state between frames: where the targets were laid out, and the Coach mark
/// drawn.
#[derive(Default)]
pub struct TourUi {
    /// The tour is running in this frame: the targets note where they are laid out.
    running: bool,
    /// It was running in the frame before, so `last` holds where its targets were.
    was_running: bool,
    /// Where the targets are laid out in this frame, noted as it is laid out.
    noted: Rc<RefCell<Noted>>,
    /// Where they were laid out in the frame before, which places this frame's Coach mark.
    last: Noted,
    /// What the Coach mark drawn points at (none: the middle of the window).
    pointed: Option<Option<TourTarget>>,
    /// Where the Coach mark's card was laid out.
    card_at: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl TourUi {
    /// A new frame: the targets note where they are laid out again, while the tour runs.
    pub(crate) fn begin_frame(&mut self, running: bool) {
        self.was_running = self.running;
        self.running = running;
        self.last = self.noted.take();
        if !running {
            self.pointed = None;
            self.card_at.set(None);
        }
    }

    /// The tour runs in this frame: its targets are noted.
    pub(crate) fn running(&self) -> bool {
        self.running
    }

    /// An element that notes where its parent is laid out as `spot`, while the tour runs.
    /// It takes no room: give it to the part of the window as a child.
    pub(crate) fn mark(&self, spot: Spot) -> Option<AnyElement> {
        if !self.running {
            return None;
        }
        let noted = Rc::clone(&self.noted);
        Some(
            canvas(
                move |bounds, _, _| noted.borrow_mut().note(spot, bounds),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }
}

/// Where a Coach mark's card goes, and how it hangs from that point.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Placement {
    /// Its top centre at the point: under the target.
    Below(Point<Pixels>),
    /// Its bottom centre at the point: above the target.
    Above(Point<Pixels>),
    /// Its left middle at the point: to the target's right.
    Beside(Point<Pixels>),
    /// Its centre at the point: the middle of the window.
    Middle(Point<Pixels>),
}

/// Where a Coach mark's card, `width` wide and (as last laid out) `height` tall, goes beside
/// `target` in `screen` (the egui `place`): under it when there is room, else above it, else to
/// its right, else in the middle of the window. Wherever it goes, the whole card stays inside
/// the window (egui's `constrain`).
fn place(
    target: Bounds<Pixels>,
    screen: Bounds<Pixels>,
    width: f32,
    height: f32,
    look: &Look,
) -> Placement {
    let room = 2.0 * look.pt(size::POPOVER_ROOM);
    let gap = look.pt(space::L);
    let x = target
        .center()
        .x
        .as_f32()
        .max(screen.left().as_f32() + width / 2.0)
        .min(screen.right().as_f32() - width / 2.0);
    let (top, bottom) = (screen.top().as_f32(), screen.bottom().as_f32());
    // A point the card hangs from, `above` and `below` it, kept so the card is inside.
    let fit = |y: f32, above: f32, below: f32| y.min(bottom - below).max(top + above);
    if (screen.bottom() - target.bottom()).as_f32() >= room {
        let y = fit((target.bottom() + px(gap)).as_f32(), 0.0, height);
        Placement::Below(point(px(x), px(y)))
    } else if (target.top() - screen.top()).as_f32() >= room {
        let y = fit((target.top() - px(gap)).as_f32(), height, 0.0);
        Placement::Above(point(px(x), px(y)))
    } else if (screen.right() - target.right()).as_f32() >= width + gap {
        let y = fit(target.center().y.as_f32(), height / 2.0, height / 2.0);
        Placement::Beside(point(target.right() + px(gap), px(y)))
    } else {
        Placement::Middle(screen.center())
    }
}

/// The Skip tour link: lapis, underlined while the pointer is on it and at rest in High
/// contrast, as the egui `components::link`.
fn link(id: &'static str, label: &'static str, look: &Look) -> Button {
    let ch = look.chrome;
    let ring = rgba(ch.lapis);
    Button::new(id)
        .accessibility_label(label)
        .px(px(look.pt(space::XXS)))
        .rounded(px(look.pt(radius::S)))
        .text_color(rgba(ch.lapis))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |s| s.border_color(ring))
        .hover(|s| s.underline())
        .child(
            crate::components::link_underline(div(), look)
                .child(label)
                .test_text(label),
        )
}

impl Shell {
    /// Where the tour's `target` was laid out in the last frame, while the tour runs (the
    /// egui Shell's `target_rect`).
    pub fn tour_target(&self, target: TourTarget) -> Option<Bounds<Pixels>> {
        self.tour_ui.noted.borrow().rect(target)
    }

    /// The Coach mark drawn in the last frame: what it points at (none: the middle of the
    /// window) and where its card was laid out.
    pub fn coach_mark_drawn(&self) -> Option<(Option<TourTarget>, Bounds<Pixels>)> {
        Some((self.tour_ui.pointed?, self.tour_ui.card_at.get()?))
    }

    /// Esc skips the tour, before any control's or command's Esc (Unpin Word Info say), unless
    /// something else is open that Esc closes or leaves first (the egui `tour_keys`). Called
    /// from the root's capture listener; whether it took the key.
    pub(crate) fn tour_escape(
        &mut self,
        ev: &KeyDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &ev.keystroke;
        if k.key != "escape"
            || k.modifiers.modified()
            || !self.session.tour().is_running()
            || self.escape_is_for_another(window, cx)
            // An appearance window takes Esc first, as egui's tour leaves it to such windows.
            || self.front_appearance_window().is_some()
            // So does a Note being written (#395), as egui's tour leaves it to the editors.
            || self.note_editor.is_some()
            || self.notes.editing.is_some()
        {
            return false;
        }
        self.run_in(cx, "tour.skip", &json!({}));
        true
    }

    /// Whether something other than the tour takes Esc (see [`Self::tour_escape`]): a menu or
    /// pop-up (the menu bar's, the toolbar's, a Tab header's, the + menu, the right-click
    /// menu), a Launcher's pane, a text field with the keyboard (the Command box's too), the
    /// Customize toolbar window or the Layout-name prompt, or the Tab switcher.
    pub(crate) fn escape_is_for_another(&self, window: &Window, cx: &Context<Self>) -> bool {
        gpui_kit::base::GlobalState::is_in_deferred_context(cx)
            || self.menu_bar_open.is_some()
            || self.context_menu.is_some()
            || self.toolbar.open.is_some()
            || (self.map.views.values()).any(|v| v.read(cx).open_menu().is_some())
            || crate::keyboard::typing(window)
            || self.toolbar.customizing.is_some()
            || self.layout_prompt.is_some()
            || self.switcher.is_some()
    }

    /// The Coach mark showing, if the tour is running: its target ringed and its card beside
    /// it; then a watcher, laid out after every target, that asks for another frame when the
    /// target has moved since the frame that placed it.
    pub(crate) fn coach_mark(
        &mut self,
        look: &Look,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some((i, step)) = self.session.tour().step() else {
            self.tour_ui.pointed = None;
            return Vec::new();
        };
        // The tour has just started: no target has been laid out yet, so the card would show
        // in the middle for a frame before going to its target. Draw it from the next frame,
        // which this asks for.
        if !self.tour_ui.was_running {
            self.tour_ui.pointed = None;
            return vec![
                canvas(
                    |_, window, _| window.request_animation_frame(),
                    |_, _, _, _| {},
                )
                .absolute()
                .size(px(0.0))
                .into_any_element(),
            ];
        }
        let ch = look.chrome;
        let screen = Bounds {
            origin: point(px(0.0), px(0.0)),
            size: window.viewport_size(),
        };
        let was = self.tour_ui.last.rect(step.target);
        let target = was
            .filter(|r| r.size.width > px(0.0) && r.size.height > px(0.0) && screen.intersects(r));
        self.tour_ui.pointed = Some(target.map(|_| step.target));
        let mut out = Vec::new();
        if let Some(t) = target {
            let ring = t.dilate(px(look.pt(space::XS + stroke::HEAVY)));
            out.push(
                div()
                    .absolute()
                    .left(ring.origin.x)
                    .top(ring.origin.y)
                    .w(ring.size.width)
                    .h(ring.size.height)
                    .border(px(look.pt(stroke::HEAVY)))
                    .border_color(rgba(ch.lapis))
                    .rounded(px(look.pt(radius::M + stroke::HEAVY)))
                    .into_any_element(),
            );
        }
        let last = i + 1 == TOUR_STEPS.len();
        let caption: SharedString = format!("Tour · {} of {}", i + 1, TOUR_STEPS.len()).into();
        let card_at = Rc::clone(&self.tour_ui.card_at);
        let mut buttons = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(look.pt(space::S)))
            .child(
                link("tour-skip", SKIP_LABEL, look).on_click(cx.listener(|s, _, _, cx| {
                    s.run_in(cx, "tour.skip", &json!({}));
                })),
            )
            .child(div().flex_1());
        if i > 0 {
            buttons = buttons.child(components::button("tour-back", "Back", look).on_click(
                cx.listener(|s, _, _, cx| {
                    s.run_in(cx, "tour.back", &json!({}));
                }),
            ));
        }
        buttons = buttons.child(
            components::button("tour-next", if last { "Done" } else { "Next" }, look)
                .bg(with_alpha(ch.lapis, alpha::TINT))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.run_in(cx, "tour.next", &json!({}));
                })),
        );
        // The egui card: at most a popover wide inside its frame.
        let width = look.pt(size::POPOVER + 2.0 * inset::POPOVER.0) + 2.0 * look.focus_width();
        let card = components::popover_frame(step.title, look)
            .flex_none()
            .w(px(width))
            .max_w(px(width))
            .bg(rgba(ch.field))
            .border(px(look.focus_width()))
            .border_color(rgba(ch.lapis))
            .occlude()
            .child(
                div()
                    .text_size(px(look.pt(text::CAPTION)))
                    .child(caption.clone())
                    .test_text(caption),
            )
            .child(
                div()
                    .text_size(px(look.pt(text::SUBTITLE)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(step.title)
                    .test_text(step.title),
            )
            .child(div().child(step.text).test_text(step.text))
            .child(buttons)
            .child(
                canvas(
                    move |bounds, _, _| card_at.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .test_support();
        let placement = match target {
            Some(t) => {
                let height = self
                    .tour_ui
                    .card_at
                    .get()
                    .map_or(0.0, |b| b.size.height.as_f32());
                place(t, screen, width, height, look)
            }
            None => Placement::Middle(screen.center()),
        };
        // A point the card hangs from: a box of no size there, the card aligned in it.
        let (Placement::Below(at)
        | Placement::Above(at)
        | Placement::Beside(at)
        | Placement::Middle(at)) = placement;
        let hang = div()
            .absolute()
            .left(at.x)
            .top(at.y)
            .w(px(0.0))
            .h(px(0.0))
            .flex();
        let hang = match placement {
            Placement::Below(_) => hang.flex_col().items_center().justify_start(),
            Placement::Above(_) => hang.flex_col().items_center().justify_end(),
            Placement::Beside(_) => hang.flex_row().items_center().justify_start(),
            Placement::Middle(_) => hang.flex_col().items_center().justify_center(),
        };
        out.push(hang.child(card).into_any_element());
        let noted = Rc::clone(&self.tour_ui.noted);
        let target = step.target;
        out.push(
            canvas(
                move |_, window, _| {
                    if noted.borrow().rect(target) != was {
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size(px(0.0))
            .into_any_element(),
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    /// The card's bounds for `placement`, `width` by `height`, as `coach_mark` hangs it.
    fn card(placement: Placement, width: f32, height: f32) -> Bounds<Pixels> {
        let (x, y) = match placement {
            Placement::Below(at) => (at.x.as_f32() - width / 2.0, at.y.as_f32()),
            Placement::Above(at) => (at.x.as_f32() - width / 2.0, at.y.as_f32() - height),
            Placement::Beside(at) => (at.x.as_f32(), at.y.as_f32() - height / 2.0),
            Placement::Middle(at) => (at.x.as_f32() - width / 2.0, at.y.as_f32() - height / 2.0),
        };
        Bounds {
            origin: point(px(x), px(y)),
            size: size(px(width), px(height)),
        }
    }

    fn inside(card: Bounds<Pixels>, screen: Bounds<Pixels>) -> bool {
        card.left() >= screen.left()
            && card.top() >= screen.top()
            && card.right() <= screen.right()
            && card.bottom() <= screen.bottom()
    }

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(x), px(y)),
            size: size(px(w), px(h)),
        }
    }

    /// To the target's right only when the whole card fits there (egui's `constrain`): a gap
    /// as wide as a popover but narrower than the card puts it in the middle.
    #[test]
    fn beside_its_target_only_when_the_whole_card_fits() {
        let look = Look::default();
        let screen = bounds(0.0, 0.0, 1000.0, 500.0);
        let (width, height) = (400.0, 200.0);
        let target = bounds(0.0, 50.0, 600.0, 430.0);
        let placement = place(target, screen, width, height, &look);
        assert!(
            inside(card(placement, width, height), screen),
            "{placement:?}"
        );
    }

    /// Beside a target near the window's top, the card is moved down to stay inside it.
    #[test]
    fn beside_its_target_the_card_stays_inside_the_window_vertically() {
        let look = Look::default();
        let screen = bounds(0.0, 0.0, 1200.0, 400.0);
        let (width, height) = (380.0, 300.0);
        let target = bounds(0.0, 50.0, 500.0, 120.0);
        let placement = place(target, screen, width, height, &look);
        assert!(matches!(placement, Placement::Beside(_)), "{placement:?}");
        assert!(
            inside(card(placement, width, height), screen),
            "{placement:?}"
        );
    }
}
