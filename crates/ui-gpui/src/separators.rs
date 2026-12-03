//! The separators between Panels from the keyboard (#398; the egui `shell/tile_handles.rs`,
//! #182): each divider of a split is a Tab stop named [`SEPARATOR`], a splitter, and ← and →
//! (↑ and ↓ between Panels above one another) move it [`STEP`] points, as a drag would. The
//! dock draws and drags the dividers itself; these sit over them, in the main window and in
//! each floating window, drawn where the dock laid each Panel and split out in the last frame.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::base::dock::{DockArea, DockPlacement, NodeId, PaneRef};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Axis, Bounds, CursorStyle, ElementId, Entity, FocusHandle, KeyDownEvent,
    Pixels, Role, Window, div, px,
};
use obs_engine::WindowId;

use crate::theme::Look;
use crate::tokens::{self, radius};

/// A separator's accessible name (the egui `tile_handles::SEPARATOR`).
pub const SEPARATOR: &str = "Resize Panels";

/// How far an arrow key moves a focused separator, in points (egui's).
pub const STEP: f32 = 24.0;

/// The narrowest an arrow key makes a Panel, in points (the egui `tile_handles`' `MIN_PANEL`).
const MIN_PANEL: f32 = 120.0;

/// How thick a separator's Tab stop is, in points: the gap between two Panels.
const THICKNESS: f32 = 6.0;

/// Where the dock laid out each Panel (with its margin) and each split in the last frame, by
/// window (none: the main window) and dock node.
type Drawn = Rc<RefCell<HashMap<(Option<WindowId>, NodeId), Bounds<Pixels>>>>;

/// Where each dock node was laid out ([`Drawn`]), and each separator's keyboard focus.
#[derive(Default)]
pub struct Separators {
    drawn: Drawn,
    focus: HashMap<(Option<WindowId>, NodeId, usize), FocusHandle>,
}

impl Separators {
    /// A recorder of where dock node `node` of window `window` is laid out, for the dock's
    /// skin to put in the node's frame.
    pub(crate) fn recorder(
        &self,
        window: Option<WindowId>,
        node: NodeId,
        margin: f32,
    ) -> AnyElement {
        let drawn = Rc::clone(&self.drawn);
        gpui_kit::canvas(
            move |bounds, _, _| {
                drawn
                    .borrow_mut()
                    .insert((window, node), bounds.dilate(px(margin)));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
        .into_any_element()
    }

    /// The separators of `dock`'s centre in window `window`, each over its divider.
    pub(crate) fn elements(
        &mut self,
        window: Option<WindowId>,
        dock: &Entity<DockArea>,
        look: &Look,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let mut splits = Vec::new();
        if let Some(tree) = dock.read(cx).layout(DockPlacement::Center) {
            tree.root().walk(&mut |n| {
                if let PaneRef::Split { axis, children, .. } = n.kind() {
                    splits.push((n.id(), axis, children.iter().map(|c| c.id()).collect()));
                }
            });
        }
        let drawn = self.drawn.borrow().clone();
        let mut out = Vec::new();
        for (node, axis, children) in splits {
            let children: Vec<NodeId> = children;
            let Some(slots) = (children.iter())
                .map(|c| drawn.get(&(window, *c)).copied())
                .collect::<Option<Vec<Bounds<Pixels>>>>()
            else {
                continue;
            };
            let along = |b: &Bounds<Pixels>| match axis {
                Axis::Horizontal => (f32::from(b.origin.x), f32::from(b.size.width)),
                Axis::Vertical => (f32::from(b.origin.y), f32::from(b.size.height)),
            };
            let extents: Vec<f32> = slots.iter().map(|b| along(b).1).collect();
            for i in 0..slots.len().saturating_sub(1) {
                let focus = self
                    .focus
                    .entry((window, node, i))
                    .or_insert_with(|| cx.focus_handle().tab_stop(true))
                    .clone();
                let next = slots[i + 1];
                let at = along(&next).0 - THICKNESS / 2.0;
                let (left, top, width, height) = match axis {
                    Axis::Horizontal => (
                        at,
                        f32::from(next.origin.y),
                        THICKNESS,
                        f32::from(next.size.height),
                    ),
                    Axis::Vertical => (
                        f32::from(next.origin.x),
                        at,
                        f32::from(next.size.width),
                        THICKNESS,
                    ),
                };
                out.push(separator(
                    (node, i),
                    axis,
                    &extents,
                    Bounds::new(
                        gpui_kit::point(px(left), px(top)),
                        gpui_kit::size(px(width), px(height)),
                    ),
                    &focus,
                    dock.downgrade(),
                    look,
                ));
            }
        }
        out
    }
}

/// Separator `i` of split `node`, between slots `i` and `i + 1` of `extents` (each slot's size
/// along `axis`), drawn at `bounds`.
fn separator(
    (node, i): (NodeId, usize),
    axis: Axis,
    extents: &[f32],
    bounds: Bounds<Pixels>,
    focus: &FocusHandle,
    dock: gpui_kit::WeakEntity<DockArea>,
    look: &Look,
) -> AnyElement {
    let ch = look.chrome;
    let ring = tokens::rgba(ch.lapis);
    let extents = extents.to_vec();
    let (back, forward) = match axis {
        Axis::Horizontal => ("left", "right"),
        Axis::Vertical => ("up", "down"),
    };
    div()
        .id(ElementId::Name(
            format!("panel-separator-{}-{i}", node.as_u64()).into(),
        ))
        .role(Role::Splitter)
        .aria_label(SEPARATOR)
        .track_focus(focus)
        .absolute()
        .left(bounds.origin.x)
        .top(bounds.origin.y)
        .w(bounds.size.width)
        .h(bounds.size.height)
        .cursor(match axis {
            Axis::Horizontal => CursorStyle::ResizeLeftRight,
            Axis::Vertical => CursorStyle::ResizeUpDown,
        })
        .rounded(px(look.pt(radius::S)))
        .border(px(look.focus_width()))
        .border_color(gpui_kit::transparent_black())
        .focus_visible(move |s| s.border_color(ring))
        .on_key_down(move |e: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            let k = &e.keystroke;
            if k.modifiers.modified() {
                return;
            }
            let step = if k.key == back {
                -STEP
            } else if k.key == forward {
                STEP
            } else {
                return;
            };
            cx.stop_propagation();
            let Some(sizes) = moved(&extents, i, step) else {
                return;
            };
            let _ = dock.update(cx, |d, cx| {
                d.set_split_sizes(node, sizes.into_iter().map(px).collect(), window, cx);
            });
        })
        .test_support()
        .track_focus(focus)
        .into_any_element()
}

/// `extents` with the boundary after slot `i` moved by `step`, neither slot made narrower than
/// [`MIN_PANEL`]; `None` when it cannot move.
fn moved(extents: &[f32], i: usize, step: f32) -> Option<Vec<f32>> {
    let (a, b) = (*extents.get(i)?, *extents.get(i + 1)?);
    let step = step.clamp(-(a - MIN_PANEL).max(0.0), (b - MIN_PANEL).max(0.0));
    if step == 0.0 {
        return None;
    }
    let mut out = extents.to_vec();
    out[i] = a + step;
    out[i + 1] = b - step;
    Some(out)
}
