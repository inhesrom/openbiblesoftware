//! Drop-down menus in the appearance windows (#396): a control that opens a menu under it,
//! the Search Tool's `with_popup` made shareable. The menu takes the keyboard on its first
//! item when it opens; Up and Down move in it; Esc or a press outside closes it, with the
//! keyboard back on its opener; a second press on the opener closes it.
//!
//! A view that has drop-downs holds a [`Popups`] and implements [`HasPopups`].

use std::collections::HashMap;
use std::hash::Hash;

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnchoredPositionMode, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton,
    MouseDownEvent, SharedString, Stateful, Window, anchored, deferred, div, point, px,
};

use crate::components;
use crate::theme::Look;
use crate::tokens::{rgba, space};

/// Which drop-down is open, and the focus handles of its opener and items.
pub struct Popups<P> {
    open: Option<P>,
    /// The press went down on the open drop-down's opener: that click closes it.
    pressed: Option<P>,
    openers: HashMap<P, FocusHandle>,
    items: Vec<FocusHandle>,
    len: usize,
}

impl<P> Default for Popups<P> {
    fn default() -> Self {
        Self {
            open: None,
            pressed: None,
            openers: HashMap::new(),
            items: Vec::new(),
            len: 0,
        }
    }
}

impl<P: Clone + PartialEq + Eq + Hash> Popups<P> {
    /// The drop-down that is open.
    pub fn open(&self) -> Option<&P> {
        self.open.as_ref()
    }

    /// Whether the keyboard is in the open drop-down.
    pub fn has_keyboard(&self, window: &Window) -> bool {
        self.items.iter().any(|f| f.is_focused(window))
    }

    /// The focus of the open drop-down's item `i`; the drop-down has `len` items.
    pub fn item_focus(&mut self, i: usize, len: usize, cx: &gpui_kit::App) -> FocusHandle {
        self.len = len;
        while self.items.len() <= i {
            self.items.push(cx.focus_handle());
        }
        self.items[i].clone()
    }

    fn opener(&mut self, p: &P, cx: &gpui_kit::App) -> FocusHandle {
        self.openers
            .entry(p.clone())
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }
}

/// A view with drop-downs.
pub trait HasPopups: Sized + 'static {
    type Popup: Clone + PartialEq + Eq + Hash + 'static;
    fn popups(&mut self) -> &mut Popups<Self::Popup>;
}

/// Open drop-down `p` (or close it when it is open), the keyboard on its first item.
pub fn toggle<V: HasPopups>(this: &mut V, p: V::Popup, window: &mut Window, cx: &mut Context<V>) {
    let popups = this.popups();
    let pressed = popups.pressed.take();
    if popups.open.as_ref() == Some(&p) || pressed.as_ref() == Some(&p) {
        close(this, window, cx);
        return;
    }
    popups.open = Some(p);
    let first = popups.item_focus(0, popups.len.max(1), cx);
    window.focus(&first, cx);
    cx.notify();
}

/// Close the open drop-down; the keyboard goes back to its opener if it was in it.
pub fn close<V: HasPopups>(this: &mut V, window: &mut Window, cx: &mut Context<V>) {
    let popups = this.popups();
    let inside = popups.has_keyboard(window);
    let opener = popups
        .open
        .take()
        .and_then(|p| popups.openers.get(&p).cloned());
    if inside && let Some(opener) = opener {
        window.focus(&opener, cx);
    }
    cx.notify();
}

/// A key in the open drop-down: Esc closes it, Up and Down move between its items.
fn key_down<V: HasPopups>(
    this: &mut V,
    ev: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    let popups = this.popups();
    let n = popups.len.min(popups.items.len());
    let at = popups.items[..n].iter().position(|f| f.is_focused(window));
    let next = match (ev.keystroke.key.as_str(), at) {
        ("escape", _) => {
            close(this, window, cx);
            cx.stop_propagation();
            return;
        }
        _ if n == 0 => return,
        ("down", Some(i)) => (i + 1) % n,
        ("down", None) => 0,
        ("up", Some(i)) => (i + n - 1) % n,
        ("up", None) => n - 1,
        _ => return,
    };
    let item = popups.items[next].clone();
    window.focus(&item, cx);
    cx.stop_propagation();
}

/// The control `opener` that opens drop-down `p`, with `menu` under it while it is open.
pub fn with_popup<V: HasPopups>(
    this: &mut V,
    p: V::Popup,
    opener: Button,
    menu: impl FnOnce(&mut V, &Look, &mut Window, &mut Context<V>) -> Stateful<Div>,
    look: &Look,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Div {
    let focus = this.popups().opener(&p, cx);
    let open = this.popups().open.as_ref() == Some(&p);
    let (p1, p2) = (p.clone(), p.clone());
    let opener = opener
        .track_focus(&focus)
        .aria_expanded(open)
        .on_click(cx.listener(move |this, _, window, cx| toggle(this, p1.clone(), window, cx)));
    let below = look.pt(space::XXS);
    let menu = open.then(|| {
        let m = menu(this, look, window, cx)
            .occlude()
            .on_key_down(cx.listener(key_down))
            .on_mouse_down_out(cx.listener(|this: &mut V, _, window, cx| {
                if this.popups().pressed.is_none() {
                    close(this, window, cx);
                }
            }));
        deferred(
            anchored()
                .position_mode(AnchoredPositionMode::Local)
                .position(point(px(0.0), px(below)))
                .snap_to_window()
                .child(m),
        )
        .with_priority(2)
    });
    // A press on the opener of the open drop-down is seen in the capture phase, before the
    // drop-down's press-outside listener closes it: the click then toggles it shut.
    div()
        .relative()
        .flex_none()
        .capture_any_mouse_down(cx.listener(move |this: &mut V, ev: &MouseDownEvent, _, _| {
            if ev.button == MouseButton::Left && this.popups().open.as_ref() == Some(&p2) {
                this.popups().pressed = Some(p2.clone());
            }
        }))
        .child(opener)
        .children(menu)
}

/// Item `i` of `len` in the open drop-down: a menu item that takes the keyboard.
#[allow(clippy::too_many_arguments)]
pub fn item<V: HasPopups>(
    this: &mut V,
    i: usize,
    len: usize,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    look: &Look,
    cx: &Context<V>,
) -> Button {
    let focus = this.popups().item_focus(i, len, cx);
    components::menu_item(id, label, None, look)
        .track_focus(&focus)
        .aria_selected(selected)
        .when(selected, |b| b.bg(rgba(look.chrome.selection)))
}
