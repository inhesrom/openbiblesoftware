//! The separators between Panels from the keyboard (#398; the egui `shell/tile_handles.rs`,
//! #182): each divider of a split is a Tab stop named [`SEPARATOR`], a splitter lying as the
//! divider does, and ← and → (↑ and ↓ between Panels above one another) move it [`STEP`]
//! points, as a drag would. The dock draws and drags the dividers itself; these sit over them,
//! in the main window and in each floating window, drawn where the dock laid each Panel and
//! split out in the last frame.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::base::dock::{DockArea, DockPlacement, NodeId, PaneRef};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Axis, Bounds, CursorStyle, ElementId, Entity, FocusHandle, KeyDownEvent,
    Orientation, Pixels, Role, Window, div, px,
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

/// Where the dock laid out each Panel's slot (its frame with the frame's margin and border) and
/// each split in the last frame, by window (none: the main window) and dock node. The slots of
/// a split's children tile it, so their sizes are the sizes the dock lays them out at.
type Drawn = Rc<RefCell<HashMap<(Option<WindowId>, NodeId), Bounds<Pixels>>>>;

/// The sizes an arrow key last gave each split, by window and split, with the split's children:
/// the next key moves on from them until a frame lays one of the children out anew (see
/// [`Split::extents`]).
type Asked = Rc<RefCell<HashMap<(Option<WindowId>, NodeId), (Vec<NodeId>, Vec<f32>)>>>;

/// Where each dock node was laid out ([`Drawn`]), the sizes the arrow keys gave ([`Asked`]),
/// and each separator's keyboard focus.
#[derive(Default)]
pub struct Separators {
    drawn: Drawn,
    asked: Asked,
    focus: HashMap<(Option<WindowId>, NodeId, usize), FocusHandle>,
}

/// One split of a dock: its node, its axis and its children, in order.
#[derive(Clone)]
struct Split {
    window: Option<WindowId>,
    node: NodeId,
    axis: Axis,
    children: Vec<NodeId>,
}

impl Split {
    /// A slot's start and size along the split's axis.
    fn along(&self, b: &Bounds<Pixels>) -> (f32, f32) {
        match self.axis {
            Axis::Horizontal => (f32::from(b.origin.x), f32::from(b.size.width)),
            Axis::Vertical => (f32::from(b.origin.y), f32::from(b.size.height)),
        }
    }

    /// Where each child was laid out in the last frame; `None` while one has not been.
    fn slots(&self, drawn: &Drawn) -> Option<Vec<Bounds<Pixels>>> {
        let drawn = drawn.borrow();
        (self.children.iter())
            .map(|c| drawn.get(&(self.window, *c)).copied())
            .collect()
    }

    /// Each child's size along the axis now: the sizes the last arrow key gave while no frame
    /// has laid a child out anew since (a second key can come before the frame that lays out
    /// the first), else where the last frame laid them out (the key's sizes, or a drag, a
    /// window resized, a Panel opened or a Layout restored since).
    fn extents(&self, drawn: &Drawn, asked: &Asked) -> Option<Vec<f32>> {
        let laid: Vec<f32> = (self.slots(drawn)?.iter())
            .map(|b| self.along(b).1)
            .collect();
        let asked = asked.borrow();
        Some(match asked.get(&(self.window, self.node)) {
            Some((_, sizes)) if sizes.len() == laid.len() => sizes.clone(),
            _ => laid,
        })
    }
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
        let (drawn, asked) = (Rc::clone(&self.drawn), Rc::clone(&self.asked));
        gpui_kit::canvas(
            move |bounds, w, cx| {
                // The separators were drawn from the last frame's layout, before this one's:
                // when it moved them, ask for the frame that draws them where they now are
                // (after this draw: GPUI ignores a refresh during one; gpui-base's
                // `resizable/panel.rs` defers its notify for the same reason).
                if lay(&drawn, &asked, window, node, bounds.dilate(px(margin))) {
                    w.defer(cx, |w, _| w.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
        .into_any_element()
    }

    /// Where dock node `node` of window `window` (none: the main one) was laid out in the last
    /// frame: a Panel's slot, its frame with the frame's margin and border.
    pub(crate) fn slot(&self, window: Option<WindowId>, node: NodeId) -> Option<Bounds<Pixels>> {
        self.drawn.borrow().get(&(window, node)).copied()
    }

    /// Forget window `window`'s dock nodes that are gone: `nodes`, each node its dock has now,
    /// and `splits`, each split (a separator past its last child is gone too).
    fn prune(&mut self, window: Option<WindowId>, nodes: &[NodeId], splits: &[Split]) {
        let gaps = |node: &NodeId| {
            (splits.iter())
                .find(|s| s.node == *node)
                .map_or(0, |s| s.children.len().saturating_sub(1))
        };
        (self.drawn.borrow_mut()).retain(|(w, n), _| *w != window || nodes.contains(n));
        (self.asked.borrow_mut()).retain(|(w, n), _| *w != window || gaps(n) > 0);
        (self.focus).retain(|(w, n, i), _| *w != window || *i < gaps(n));
    }

    /// Forget the floating windows not in `open` (closed, or docked back).
    pub(crate) fn keep_windows(&mut self, open: &[WindowId]) {
        let kept = |w: &Option<WindowId>| w.is_none_or(|w| open.contains(&w));
        (self.drawn.borrow_mut()).retain(|(w, _), _| kept(w));
        (self.asked.borrow_mut()).retain(|(w, _), _| kept(w));
        (self.focus).retain(|(w, _, _), _| kept(w));
    }

    /// The separators of `dock`'s centre in window `window`, each over its divider.
    pub(crate) fn elements(
        &mut self,
        window: Option<WindowId>,
        dock: &Entity<DockArea>,
        look: &Look,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let (mut nodes, mut splits) = (Vec::new(), Vec::new());
        if let Some(tree) = dock.read(cx).layout(DockPlacement::Center) {
            tree.root().walk(&mut |n| {
                nodes.push(n.id());
                if let PaneRef::Split { axis, children, .. } = n.kind() {
                    splits.push(Split {
                        window,
                        node: n.id(),
                        axis,
                        children: children.iter().map(|c| c.id()).collect(),
                    });
                }
            });
        }
        self.prune(window, &nodes, &splits);
        let mut out = Vec::new();
        for split in splits {
            let Some(slots) = split.slots(&self.drawn) else {
                continue;
            };
            for i in 0..slots.len().saturating_sub(1) {
                let focus = self
                    .focus
                    .entry((window, split.node, i))
                    .or_insert_with(|| cx.focus_handle().tab_stop(true))
                    .clone();
                let next = slots[i + 1];
                let at = split.along(&next).0 - THICKNESS / 2.0;
                let (left, top, width, height) = match split.axis {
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
                out.push(
                    self.separator(
                        split.clone(),
                        i,
                        Bounds::new(
                            gpui_kit::point(px(left), px(top)),
                            gpui_kit::size(px(width), px(height)),
                        ),
                        &focus,
                        dock.downgrade(),
                        look,
                    )
                    .into_any_element(),
                );
            }
        }
        out
    }

    /// Separator `i` of `split`, between its children `i` and `i + 1`, drawn at `bounds`.
    fn separator(
        &self,
        split: Split,
        i: usize,
        bounds: Bounds<Pixels>,
        focus: &FocusHandle,
        dock: gpui_kit::WeakEntity<DockArea>,
        look: &Look,
    ) -> gpui_kit::base::ObservedElement<gpui_kit::Stateful<gpui_kit::Div>> {
        let ch = look.chrome;
        let ring = tokens::rgba(ch.lapis);
        let (drawn, asked) = (Rc::clone(&self.drawn), Rc::clone(&self.asked));
        let (back, forward) = match split.axis {
            Axis::Horizontal => ("left", "right"),
            Axis::Vertical => ("up", "down"),
        };
        div()
            .id(ElementId::Name(
                format!("panel-separator-{}-{i}", split.node.as_u64()).into(),
            ))
            .role(Role::Splitter)
            .aria_label(SEPARATOR)
            // Which way the separator lies (the egui `tile_handles`): upright between Panels
            // side by side.
            .aria_orientation(match split.axis {
                Axis::Horizontal => Orientation::Vertical,
                Axis::Vertical => Orientation::Horizontal,
            })
            .track_focus(focus)
            .absolute()
            .left(bounds.origin.x)
            .top(bounds.origin.y)
            .w(bounds.size.width)
            .h(bounds.size.height)
            .cursor(match split.axis {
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
                // Read when the key comes, not when the separator was drawn: a second key
                // may come before the frame that lays out the first.
                let Some(extents) = split.extents(&drawn, &asked) else {
                    return;
                };
                let Some(sizes) = moved(&extents, i, step) else {
                    return;
                };
                (asked.borrow_mut()).insert(
                    (split.window, split.node),
                    (split.children.clone(), sizes.clone()),
                );
                let _ = dock.update(cx, |d, cx| {
                    d.set_split_sizes(split.node, sizes.into_iter().map(px).collect(), window, cx);
                });
            })
            .test_support()
            .track_focus(focus)
    }
}

/// Record that dock node `node` of window `window` is laid out at `bounds`; whether that is
/// anew. A node laid out anew has what an arrow key gave the split it is in laid out (or undone
/// by a drag or a Layout restored), so that is forgotten and the next key moves on from the
/// layout (#398 review NB3).
fn lay(
    drawn: &Drawn,
    asked: &Asked,
    window: Option<WindowId>,
    node: NodeId,
    bounds: Bounds<Pixels>,
) -> bool {
    let anew = drawn.borrow_mut().insert((window, node), bounds) != Some(bounds);
    if anew {
        (asked.borrow_mut())
            .retain(|(w, _), (children, _)| *w != window || !children.contains(&node));
    }
    anew
}

/// `extents` with the boundary after slot `i` moved by `step`, neither slot left narrower than
/// [`MIN_PANEL`] (the egui `tile_handles::resize`); `None` when it does not move.
fn moved(extents: &[f32], i: usize, step: f32) -> Option<Vec<f32>> {
    let (a, b) = (*extents.get(i)?, *extents.get(i + 1)?);
    let total = a + b;
    if total <= 2.0 * MIN_PANEL {
        return None;
    }
    let new_a = (a + step).clamp(MIN_PANEL, total - MIN_PANEL);
    if new_a == a {
        return None;
    }
    let mut out = extents.to_vec();
    out[i] = new_a;
    out[i + 1] = total - new_a;
    Some(out)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui_kit::base::dock::{PaneTree, RootKind};
    use gpui_kit::{
        Context, IntoElement, Render, TestAppContext, WeakEntity, Window, accesskit, div, px,
    };

    use super::*;

    /// A node's frame, `width` wide, with its recorder; counts its renders.
    struct Frame {
        separators: Separators,
        node: NodeId,
        width: Rc<Cell<f32>>,
        renders: Rc<Cell<usize>>,
    }

    impl Render for Frame {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            div()
                .relative()
                .w(px(self.width.get()))
                .h(px(40.0))
                .child(self.separators.recorder(None, self.node, 0.0))
        }
    }

    /// The separators are drawn from the last frame's layout, so a frame that lays a node out
    /// anew asks for one more, which draws them where the node now is (#398 review B1).
    #[gpui_kit::test]
    fn a_node_laid_out_anew_asks_for_the_frame_that_draws_its_separators(cx: &mut TestAppContext) {
        let node = PaneTree::new(RootKind::Any).root().id();
        let width = Rc::new(Cell::new(200.0));
        let renders = Rc::new(Cell::new(0));
        let (frame, cx) = cx.add_window_view(|_, _| Frame {
            separators: Separators::default(),
            node,
            width: Rc::clone(&width),
            renders: Rc::clone(&renders),
        });
        cx.run_until_parked();
        let drawn = cx.update(|_, cx| Rc::clone(&frame.read(cx).separators.drawn));
        let laid = |drawn: &Drawn| {
            drawn
                .borrow()
                .get(&(None, node))
                .map(|b| f32::from(b.size.width))
        };
        assert_eq!(laid(&drawn), Some(200.0));

        // The same layout again asks for nothing more.
        let before = renders.get();
        cx.update(|_, cx| frame.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
        assert_eq!(
            renders.get(),
            before + 1,
            "an unchanged layout asked for a frame"
        );

        // A new layout asks for the frame after it.
        width.set(224.0);
        let before = renders.get();
        cx.update(|_, cx| frame.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
        assert_eq!(laid(&drawn), Some(224.0));
        assert_eq!(
            renders.get(),
            before + 2,
            "the new layout asked for no frame"
        );
    }

    /// A separator is a splitter that tells a screen reader which way it lies, as the egui
    /// `tile_handles` says: upright between Panels side by side, level between Panels above
    /// one another (#398 review B2). Read from the AccessKit node GPUI writes for it.
    #[gpui_kit::test]
    fn a_separator_tells_a_screen_reader_which_way_it_lies(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let separators = Separators::default();
            let focus = cx.focus_handle();
            for (axis, lies) in [
                (Axis::Horizontal, Orientation::Vertical),
                (Axis::Vertical, Orientation::Horizontal),
            ] {
                let split = Split {
                    window: None,
                    node: PaneTree::new(RootKind::Any).root().id(),
                    axis,
                    children: Vec::new(),
                };
                let el = separators.separator(
                    split,
                    0,
                    Bounds::default(),
                    &focus,
                    WeakEntity::new_invalid(),
                    &Look::default(),
                );
                let mut node = accesskit::Node::new(Role::Splitter);
                el.write_a11y_info(&mut node);
                assert_eq!(node.label(), Some(SEPARATOR));
                assert_eq!(node.orientation(), Some(lies), "{axis:?}");
            }
        });
    }

    /// An arrow key moves a boundary as egui's `tile_handles::resize` does: the slot before it
    /// ends up between [`MIN_PANEL`] and the pair's size less [`MIN_PANEL`], so a Panel already
    /// narrower than that widens to it; a pair too narrow for two does not move (#398 review
    /// N11).
    #[test]
    fn an_arrow_key_moves_a_boundary_as_egui_does() {
        assert_eq!(moved(&[300.0, 500.0], 0, STEP), Some(vec![324.0, 476.0]));
        assert_eq!(moved(&[300.0, 500.0], 0, -STEP), Some(vec![276.0, 524.0]));
        assert_eq!(moved(&[130.0, 500.0], 0, -STEP), Some(vec![120.0, 510.0]));
        assert_eq!(moved(&[500.0, 130.0], 0, STEP), Some(vec![510.0, 120.0]));
        // Already narrower than the least: either key leaves it at least that wide.
        assert_eq!(moved(&[100.0, 500.0], 0, -STEP), Some(vec![120.0, 480.0]));
        assert_eq!(moved(&[100.0, 500.0], 0, STEP), Some(vec![124.0, 476.0]));
        assert_eq!(moved(&[500.0, 100.0], 0, STEP), Some(vec![480.0, 120.0]));
        // At the least, or a pair too narrow for two: nothing moves.
        assert_eq!(moved(&[120.0, 500.0], 0, -STEP), None);
        assert_eq!(moved(&[100.0, 140.0], 0, STEP), None);
        // The other slots keep their size.
        assert_eq!(
            moved(&[200.0, 300.0, 400.0], 1, STEP),
            Some(vec![200.0, 324.0, 376.0])
        );
    }

    /// An arrow key moves on from the sizes the last key gave until a frame lays the split's
    /// Panels out anew, and then from where they are laid out, even when that is where they
    /// were before the keys (a Layout restored; #398 review NB3).
    #[test]
    fn an_arrow_key_moves_on_from_the_last_key_until_a_frame_lays_the_panels_out() {
        let id = || PaneTree::new(RootKind::Any).root().id();
        let (node, a, b) = (id(), id(), id());
        let split = Split {
            window: None,
            node,
            axis: Axis::Horizontal,
            children: vec![a, b],
        };
        let s = Separators::default();
        let laid_out = |widths: [f32; 2]| {
            let at = |x: f32, w: f32| {
                Bounds::new(
                    gpui_kit::point(px(x), px(0.0)),
                    gpui_kit::size(px(w), px(10.0)),
                )
            };
            lay(&s.drawn, &s.asked, None, a, at(0.0, widths[0]));
            lay(&s.drawn, &s.asked, None, b, at(widths[0], widths[1]));
        };
        let key = || {
            let sizes = moved(&split.extents(&s.drawn, &s.asked).unwrap(), 0, STEP).unwrap();
            (s.asked.borrow_mut()).insert((None, node), (split.children.clone(), sizes.clone()));
            sizes
        };
        laid_out([300.0, 500.0]);
        assert_eq!(key(), vec![324.0, 476.0]);
        // A second key before a frame lays out the first, and a frame that lays out nothing new.
        assert_eq!(key(), vec![348.0, 452.0]);
        laid_out([300.0, 500.0]);
        assert_eq!(key(), vec![372.0, 428.0]);
        // The frame lays them out; a Layout restored puts back the Panels as they were.
        laid_out([372.0, 428.0]);
        laid_out([300.0, 500.0]);
        assert_eq!(
            key(),
            vec![324.0, 476.0],
            "moved on from sizes not laid out"
        );
    }

    /// What the separators keep for a dock node goes with the node, and with its floating window
    /// (#398 review N11): a session of splits opened and closed does not grow them.
    #[gpui_kit::test]
    fn what_separators_keep_for_a_node_goes_with_it(cx: &mut TestAppContext) {
        let id = || PaneTree::new(RootKind::Any).root().id();
        let (split, a, b, gone) = (id(), id(), id(), id());
        let floating = Some(WindowId(7));
        let mut separators = Separators::default();
        cx.update(|cx| {
            for window in [None, floating] {
                for node in [split, a, b, gone] {
                    (separators.drawn.borrow_mut()).insert((window, node), Bounds::default());
                }
                for i in 0..2 {
                    separators
                        .focus
                        .insert((window, split, i), cx.focus_handle());
                    separators
                        .focus
                        .insert((window, gone, i), cx.focus_handle());
                }
                for node in [split, gone] {
                    (separators.asked.borrow_mut()).insert((window, node), (vec![], vec![]));
                }
            }
        });
        let kept = |s: &Separators, window: Option<WindowId>| {
            let mut drawn: Vec<NodeId> = (s.drawn.borrow().keys())
                .filter(|(w, _)| *w == window)
                .map(|(_, n)| *n)
                .collect();
            drawn.sort();
            let mut focus: Vec<(NodeId, usize)> = (s.focus.keys())
                .filter(|(w, _, _)| *w == window)
                .map(|(_, n, i)| (*n, *i))
                .collect();
            focus.sort();
            let asked: Vec<NodeId> = (s.asked.borrow().keys())
                .filter(|(w, _)| *w == window)
                .map(|(_, n)| *n)
                .collect();
            (drawn, focus, asked)
        };

        // The main window's split now has two Panels, and node `gone` is gone.
        let now = Split {
            window: None,
            node: split,
            axis: Axis::Horizontal,
            children: vec![a, b],
        };
        separators.prune(None, &[split, a, b], &[now]);
        let mut nodes = vec![split, a, b];
        nodes.sort();
        assert_eq!(
            kept(&separators, None),
            (nodes, vec![(split, 0)], vec![split])
        );
        let floating_kept = kept(&separators, floating);
        assert_eq!(floating_kept.0.len(), 4, "another window's nodes went");

        // The floating window closes.
        separators.keep_windows(&[]);
        assert_eq!(kept(&separators, floating), (vec![], vec![], vec![]));
        assert_eq!(
            kept(&separators, None).0.len(),
            3,
            "the main window's nodes went"
        );
    }
}
