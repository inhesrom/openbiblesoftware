//! The toolbar (#140, #141, #291): the Launchers (Library, Guides, Tools, Layouts), each a
//! button that drops down what it launches, on the window edge the Toolbar position says
//! (the egui app's `shell/toolbar_bar.rs` and `shell/toolbar.rs`).
//!
//! - **Top** (the default): in the menu bar, after the menus. **Bottom**: a band under the
//!   Workspace. **Left** and **Right**: a column beside it, icons only, the labels in the
//!   tooltips, unless Expanded.
//! - **Expanded (#291):** at the Left and Right, the pop-out control at the column's end flips
//!   it between Collapsed (icons only) and Expanded (each Launcher's icon, label and detail
//!   line: its shortcut and the Library's updates), `view.toolbar_expanded`.
//! - **The grip** ("Move the toolbar"): dragging it marks the window edge nearest the pointer,
//!   and letting go moves the toolbar there (`view.toolbar_position`). From the keyboard,
//!   Enter or Space on it opens the toolbar's menu under it.
//! - **Right-click** on the toolbar (a Launcher, the grip, the pop-out control or between
//!   them): the toolbar's menu at the pointer: Position ▸, Expanded and Collapsed (Left and
//!   Right), Auto-hide, Customize….
//! - **Overflow:** Launchers the window has no room for go into a » button's menu.
//! - **Customize toolbar…** (`view.toolbar_customize`): shows or hides each Launcher, orders
//!   them, and picks icons and labels, icons only or labels only.
//!
//! - **Auto-hide:** the toolbar leaves its edge (and the menu bar) and the Workspace takes its
//!   room; it shows over the Workspace at its edge while the pointer is at that edge (and
//!   stays while the pointer is on it), while Alt is held, and while one of its panes or menus
//!   is open.
//!
//! A Launcher's `toolbar.*` command (its shortcut, the Command box) opens its pane, from its
//! button, or from the » button or the toolbar's start when it is not on the toolbar.

use gpui_kit::base::{Button, Popover, TestSupportExt as _, TestTextExt as _};
use gpui_kit::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    Anchor, AnyElement, App, Bounds, ClickEvent, Context, ElementId, FocusHandle, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, WeakEntity, Window,
    anchored, canvas, div, px,
};
use obs_engine::{Launcher, LauncherLabels, ToolbarPosition, ToolbarSettings};
use serde_json::json;

use crate::Shell;
use crate::components::{self, WithTip as _};
use crate::icons::Icon;
use crate::menus::{self, Entry, Host, Item};
use crate::theme::Look;
use crate::tokens::{radius, rgba, size, space, stroke, text};
use crate::tour::Spot;

/// The grip's accessible name.
pub const GRIP_LABEL: &str = "Move the toolbar";
/// The » button's accessible name.
pub const MORE_LABEL: &str = "More launchers";
/// Customize toolbar: a radio button's circle centre to its label, in points (egui's).
const RADIO_LABEL: f32 = 10.5;
/// The Customize toolbar window's title.
pub const CUSTOMIZE_TITLE: &str = "Customize toolbar";
/// The pop-out control's label while Expanded.
pub const POP_OUT_COLLAPSE: &str = "Collapse";
/// Customize toolbar's Auto-hide switch.
pub const AUTO_HIDE_LABEL: &str =
    "Auto-hide: show the toolbar when the pointer reaches its edge or Alt is held";
/// How wide Customize toolbar's content is: egui's window, not resizable, at the default
/// width of egui's `Resize` (320 points).
const CUSTOMIZE_WIDTH: f32 = 320.0;

/// How near the window's edge the pointer shows an Auto-hide toolbar, in points (the egui
/// toolbar's `REVEAL`).
pub const REVEAL: f32 = 6.0;
/// How far past a shown Auto-hide toolbar the pointer may go before it hides again (the egui
/// toolbar's `KEEP`).
const KEEP: f32 = 12.0;
/// How far the pointer moves, pressed on the grip, before it drags the toolbar, in points
/// (egui's `max_click_dist`, past which its grip's press is a drag).
const GRIP_DRAG: f32 = 6.0;

/// Where the toolbar's menu is open from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MenuAt {
    /// Under the grip (Enter or Space on it).
    Grip,
    /// At the pointer, in window points (a right-click on the toolbar).
    Pointer(Point<Pixels>),
}

/// A press on the grip, maybe dragging the toolbar to an edge.
#[derive(Debug, Clone, Copy)]
pub struct GripDrag {
    /// Where the press went down, in window points.
    from: Point<Pixels>,
    /// The edge the toolbar goes to when it is let go: the one nearest the pointer, once it
    /// has moved [`GRIP_DRAG`] (the egui `grip_target`).
    pub target: Option<ToolbarPosition>,
}

/// The pop-out control's accessible name: what it does, and the state the toolbar is in.
pub fn pop_out_name(expanded: bool) -> &'static str {
    if expanded {
        "Collapse toolbar (now expanded)"
    } else {
        "Expand toolbar (now collapsed)"
    }
}

/// What a Launcher offers (its tooltip).
pub fn hint(which: Launcher) -> &'static str {
    match which {
        Launcher::Library => "Find and open a Resource",
        Launcher::Guides => "Passage Guide, Word Study, Factbook, Topic Guide",
        Launcher::Tools => "Search, Text Comparison, Notes and more",
        Launcher::Layouts => "Saved and built-in Layouts",
    }
}

fn icon(which: Launcher) -> Icon {
    match which {
        Launcher::Library => Icon::Library,
        Launcher::Guides => Icon::Guides,
        Launcher::Tools => Icon::Tools,
        Launcher::Layouts => Icon::Layouts,
    }
}

/// The toolbar's state between frames.
#[derive(Default)]
pub struct Toolbar {
    /// The Launcher whose pane is open.
    pub open: Option<Launcher>,
    /// The Customize toolbar window is open, holding the keyboard; where it came from.
    pub customizing: Option<FocusHandle>,
    /// What the Launchers' panes keep between frames (#478).
    pub panes: crate::launcher_panes::Panes,
    /// The » menu is open.
    menu_open: bool,
    /// The toolbar's own menu is open, and from where.
    pub menu_at: Option<MenuAt>,
    /// The grip is pressed (and maybe dragged).
    pub grip: Option<GripDrag>,
    /// The pointer is on the grip.
    grip_hovered: bool,
    /// An Auto-hide toolbar is shown because the pointer is at its edge or on it.
    pointed_at: bool,
    /// Where the Auto-hide toolbar was last drawn, for keeping it while the pointer is on it.
    shown_at: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Toolbar {
    /// Whether an Auto-hide toolbar is shown this frame: Alt held, a pane or menu of it open,
    /// or the pointer at its edge or still on it.
    pub fn revealed(&self) -> bool {
        self.open.is_some()
            || self.menu_open
            || self.menu_at.is_some()
            || self.grip.is_some()
            || self.pointed_at
    }

    /// A Launcher's command: its pane opens, or closes when it is the one open (the egui
    /// toolbar's `toggle`).
    pub(crate) fn toggle(&mut self, which: Launcher) {
        if self.open == Some(which) {
            self.close();
        } else {
            self.show(which);
        }
    }

    /// Open `which`'s pane afresh: its field empty, its first row picked.
    pub(crate) fn show(&mut self, which: Launcher) {
        self.open = Some(which);
        self.panes.opened();
    }

    pub(crate) fn close(&mut self) {
        self.open = None;
        self.panes.closed();
    }
}

/// The strip along the window's `edge`, `size` big, where the pointer shows an Auto-hide
/// toolbar.
fn reveal_zone(size: gpui_kit::Size<Pixels>, edge: ToolbarPosition) -> Bounds<Pixels> {
    let (w, h, r) = (size.width, size.height, px(REVEAL));
    let (origin, size) = match edge {
        ToolbarPosition::Top => (gpui_kit::point(px(0.0), px(0.0)), gpui_kit::size(w, r)),
        ToolbarPosition::Bottom => (gpui_kit::point(px(0.0), h - r), gpui_kit::size(w, r)),
        ToolbarPosition::Left => (gpui_kit::point(px(0.0), px(0.0)), gpui_kit::size(r, h)),
        ToolbarPosition::Right => (gpui_kit::point(w - r, px(0.0)), gpui_kit::size(r, h)),
    };
    Bounds { origin, size }
}

/// Whether the pointer at `at` keeps an Auto-hide toolbar at `edge` shown: at the edge, or
/// (while it is shown) on it or near it.
fn pointed_at(
    at: Point<Pixels>,
    size: gpui_kit::Size<Pixels>,
    edge: ToolbarPosition,
    shown: Option<Bounds<Pixels>>,
) -> bool {
    let zone = reveal_zone(size, edge);
    zone.contains(&at) || shown.is_some_and(|b| b.dilate(px(KEEP)).contains(&at))
}

/// A Launcher's count badge (the Library's updates, egui's `launcher_button`): the count on a
/// Gilt pill `size::BADGE` tall, its text `space::XS` in from each end.
fn badge(count: usize, look: &Look) -> gpui_kit::Div {
    let fill = look.chrome.gilt;
    let count: SharedString = count.to_string().into();
    div()
        .flex_none()
        .h(px(look.pt(size::BADGE)))
        .px(px(look.pt(space::XS)))
        .flex()
        .items_center()
        .rounded(px(look.pt(size::BADGE / 2.0)))
        .bg(rgba(fill))
        .text_size(px(look.pt(text::SMALL)))
        .text_color(rgba(crate::theme::text_on(fill, look)))
        .child(div().child(count.clone()).test_text(count))
}

/// The edge of `work` (the window under the menu bar) nearest `p` (the egui `nearest_edge`).
pub fn nearest_edge(work: Bounds<Pixels>, p: Point<Pixels>) -> ToolbarPosition {
    let distances = [
        (ToolbarPosition::Top, p.y - work.top()),
        (ToolbarPosition::Bottom, work.bottom() - p.y),
        (ToolbarPosition::Left, p.x - work.left()),
        (ToolbarPosition::Right, work.right() - p.x),
    ];
    distances
        .into_iter()
        .min_by(|a, b| a.1.as_f32().total_cmp(&b.1.as_f32()))
        .map_or(ToolbarPosition::Top, |d| d.0)
}

/// Where a toolbar `t` thick at `edge` of `work` sits, for the drop preview (the egui
/// `edge_rect`).
fn edge_bounds(work: Bounds<Pixels>, edge: ToolbarPosition, t: Pixels) -> Bounds<Pixels> {
    let (origin, size) = match edge {
        ToolbarPosition::Top => (work.origin, gpui_kit::size(work.size.width, t)),
        ToolbarPosition::Bottom => (
            gpui_kit::point(work.left(), work.bottom() - t),
            gpui_kit::size(work.size.width, t),
        ),
        ToolbarPosition::Left => (work.origin, gpui_kit::size(t, work.size.height)),
        ToolbarPosition::Right => (
            gpui_kit::point(work.right() - t, work.top()),
            gpui_kit::size(t, work.size.height),
        ),
    };
    Bounds { origin, size }
}

/// How long a Launcher button is along the toolbar, in points before the Interface size: its
/// padding, focus ring, icon and label as the Interface font lays the label out, and the
/// Library's count of updates after its label (`badge`: the count, 0 for none).
fn launcher_length(
    which: Launcher,
    settings: &ToolbarSettings,
    vertical: bool,
    badge: usize,
    window: &Window,
    look: &Look,
) -> f32 {
    if vertical {
        return size::LAUNCHER;
    }
    // Its label as laid out (egui's `launcher_size` measures the button, #480).
    let label = if settings.shows_labels() {
        crate::library::text_width(window, look, which.title(), text::BODY)
            + if badge > 0 {
                let count = badge.to_string();
                crate::library::text_width(window, look, &count, text::SMALL) + 3.0 * space::XS
            } else {
                0.0
            }
    } else {
        0.0
    };
    let icon = if settings.shows_icons() {
        size::ICON_LARGE
    } else {
        0.0
    };
    let gap = if label > 0.0 && icon > 0.0 {
        space::S
    } else {
        0.0
    };
    // Its padding and the focus ring's room on each side.
    2.0 * (space::M + stroke::THICK) + icon + gap + label
}

/// How many of `lengths` fit in `room` after `fixed`, leaving room for the » button when not
/// all do (the egui toolbar's `fit`).
pub fn fit(lengths: &[f32], fixed: f32, overflow: f32, room: f32) -> usize {
    let gap = space::XS;
    let all: f32 = fixed + lengths.iter().map(|l| l + gap).sum::<f32>();
    if all <= room {
        return lengths.len();
    }
    let mut used = fixed + overflow + gap;
    let mut n = 0;
    for l in lengths {
        if used + l + gap > room {
            break;
        }
        used += l + gap;
        n += 1;
    }
    n
}

/// The count a Launcher's button carries: the Library's, the Resources with an update
/// (egui's `badge`); none on the others.
fn launcher_badge(which: Launcher, updates: usize) -> usize {
    if which == Launcher::Library {
        updates
    } else {
        0
    }
}

/// A Launcher's Expanded detail line (#291): its shortcut and the Library's updates.
pub fn launcher_detail(session: &obs_engine::Session, which: Launcher) -> String {
    let mut parts = Vec::new();
    if let Some(key) = menus::shortcut_label(session, which.command()) {
        parts.push(key);
    }
    let updates = session.resource_updates().updates.len();
    if which == Launcher::Library && updates > 0 {
        parts.push(match updates {
            1 => "1 update".to_string(),
            n => format!("{n} updates"),
        });
    }
    parts.join(" · ")
}

/// The toolbar's menu (a right-click's on it): Position ▸, Expanded and Collapsed at the Left
/// and Right, Auto-hide, Customize….
pub fn toolbar_menu(settings: &ToolbarSettings) -> Vec<Entry> {
    let item = |key: &str, label: &str, checked: Option<bool>, command, params| {
        Entry::Item(Item {
            key: key.to_string(),
            label: label.to_string(),
            shortcut: None,
            enabled: true,
            checked,
            note: None,
            command,
            params,
        })
    };
    let mut out = vec![Entry::Submenu {
        title: "Position".into(),
        entries: ToolbarPosition::ALL
            .iter()
            .map(|(p, id, label)| {
                item(
                    &format!("position-{id}"),
                    label,
                    Some(settings.position == *p),
                    "view.toolbar_position",
                    json!({ "value": id }),
                )
            })
            .collect(),
        enabled: true,
        note: None,
    }];
    if settings.position.is_vertical() {
        for (on, label) in [(true, "Expanded"), (false, "Collapsed")] {
            out.push(item(
                label,
                label,
                Some(settings.expanded == on),
                "view.toolbar_expanded",
                json!({ "on": on }),
            ));
        }
    }
    out.push(item(
        "auto-hide",
        "Auto-hide",
        Some(settings.auto_hide),
        "view.toolbar_auto_hide",
        json!({}),
    ));
    out.push(item(
        "customize",
        "Customize…",
        None,
        "view.toolbar_customize",
        json!({}),
    ));
    out
}

/// What the toolbar's menu drops from: a button that takes no keyboard and that a screen
/// reader is not shown, the grip's size or no size at the pointer.
fn menu_anchor() -> Button {
    Button::new("toolbar-menu-anchor")
        .role(gpui_kit::base::RoleOverride::Presentational)
        .focusable(false)
}

impl Shell {
    fn host(&self, cx: &Context<Self>) -> Host {
        Host {
            shell: cx.weak_entity(),
            open: Vec::new(),
        }
    }

    /// Whether the toolbar is drawn at `edge`: Auto-hide keeps it out of the way.
    pub(crate) fn toolbar_at(&self, edge: ToolbarPosition) -> bool {
        let t = &self.session.toolbar;
        t.position == edge && !t.auto_hide
    }

    /// With Auto-hide on, whether the toolbar shows this frame (the egui toolbar's
    /// `revealed`), from where the pointer is and which keys are held.
    fn reveal_toolbar(&mut self, window: &Window) -> bool {
        let settings = &self.session.toolbar;
        if !settings.auto_hide {
            self.toolbar.pointed_at = false;
            self.toolbar.shown_at.set(None);
            return false;
        }
        let shown = self.toolbar.pointed_at || self.toolbar.revealed();
        let last = shown.then(|| self.toolbar.shown_at.get()).flatten();
        self.toolbar.pointed_at = pointed_at(
            window.mouse_position(),
            window.viewport_size(),
            settings.position,
            last,
        );
        let revealed = window.modifiers().alt || self.toolbar.revealed();
        if !revealed {
            self.toolbar.shown_at.set(None);
        }
        revealed
    }

    /// The Auto-hide toolbar, over the Workspace at its edge while it is shown; and, while
    /// Auto-hide is on, the listeners that redraw when the pointer or Alt would show or hide
    /// it.
    pub(crate) fn auto_hidden_toolbar(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let settings = self.session.toolbar.clone();
        let revealed = self.reveal_toolbar(window);
        if !settings.auto_hide {
            return None;
        }
        let edge = settings.position;
        let view = cx.entity_id();
        let shown_at = self.toolbar.shown_at.clone();
        let pointed = self.toolbar.pointed_at;
        let alt = window.modifiers().alt;
        let watch = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.on_mouse_event(move |e: &MouseMoveEvent, _, window, cx| {
                    let now = pointed_at(e.position, window.viewport_size(), edge, shown_at.get());
                    if now != pointed {
                        cx.notify(view);
                    }
                });
                window.on_modifiers_changed(move |e, _, cx| {
                    if e.modifiers.alt != alt {
                        cx.notify(view);
                    }
                });
            },
        )
        .absolute()
        .size(px(0.0));
        if !revealed {
            return Some(watch.into_any_element());
        }
        let vertical = edge.is_vertical();
        let size = window.viewport_size();
        let below = crate::menu_bar::menu_bar_height(look);
        let room = if vertical {
            size.height.as_f32() - below
        } else {
            size.width.as_f32()
        };
        let frame = self.toolbar_frame(edge, room, look, window, cx);
        let shown_at = self.toolbar.shown_at.clone();
        let record = canvas(
            move |bounds, _, _| shown_at.set(Some(bounds)),
            |_, _, _, _| (),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        Some(
            div()
                .id("toolbar-auto-hide")
                .absolute()
                .occlude()
                .map(|d| match edge {
                    ToolbarPosition::Top => d.top(px(below)).left_0(),
                    ToolbarPosition::Bottom => d.bottom_0().left_0(),
                    ToolbarPosition::Left => d.top(px(below)).bottom_0().left_0(),
                    ToolbarPosition::Right => d.top(px(below)).bottom_0().right_0(),
                })
                .flex()
                .child(frame)
                .child(record)
                .child(watch)
                .into_any_element(),
        )
    }

    /// Note whether the » menu is open: an Auto-hide toolbar stays shown while it is.
    fn note_menu_open(shell: &WeakEntity<Shell>, open: bool, cx: &mut App) {
        if let Some(shell) = shell.upgrade() {
            shell.update(cx, |s, cx| {
                s.toolbar.menu_open = open;
                cx.notify();
            });
        }
    }

    /// The toolbar's grip, Launchers, » button and (at the side) pop-out control, taking at
    /// most `room` points along it.
    pub(crate) fn toolbar_strip(
        &mut self,
        room: f32,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let settings = self.session.toolbar.clone();
        let position = settings.position;
        let vertical = position.is_vertical();
        let shown = settings.shown();
        let updates = self.session.resource_updates().updates.len();
        let lengths: Vec<f32> = shown
            .iter()
            .map(|w| {
                let badge = launcher_badge(*w, updates);
                look.pt(launcher_length(
                    *w, &settings, vertical, badge, window, look,
                ))
            })
            .collect();
        let pop_out = if vertical {
            look.pt(space::XS + size::LAUNCHER)
        } else {
            0.0
        };
        // Along a top or bottom toolbar, the » button as laid out (its padding, focus ring
        // and icon), so the strip stays in its room.
        let overflow = if vertical {
            look.pt(size::LAUNCHER)
        } else {
            look.pt(2.0 * space::M + size::ICON) + 2.0 * look.focus_width()
        };
        let fitting = fit(&lengths, look.pt(size::CONTROL) + pop_out, overflow, room);
        // Panes open beside a side toolbar, above a bottom one, under a top one.
        let anchor = match position {
            ToolbarPosition::Top => Anchor::TopLeft,
            ToolbarPosition::Bottom => Anchor::BottomLeft,
            ToolbarPosition::Left => Anchor::LeftCenter,
            ToolbarPosition::Right => Anchor::RightCenter,
        };
        let host = self.host(cx);
        // F6's Toolbar stop (#504): the first Launcher, else the » button when every Launcher
        // overflows, else (at a side) the pop-out control.
        let f6 = self.areas.toolbar(cx);
        let stop_on_launcher = fitting > 0;
        let stop_on_more = !stop_on_launcher && fitting < shown.len();
        let stop_on_pop_out = !stop_on_launcher && !stop_on_more && vertical;
        self.areas.toolbar_drawn |= stop_on_launcher || stop_on_more || stop_on_pop_out;
        let mut strip = div()
            .id("toolbar")
            .key_context(crate::keyboard::TOOLBAR_CONTEXT)
            .role(gpui_kit::Role::Toolbar)
            .aria_label(SharedString::from("Toolbar"))
            .relative()
            .flex()
            // At a side it fills the column, so the pop-out control sits at its end.
            .when(vertical, |d| d.flex_col().items_stretch().flex_1())
            .when(!vertical, |d| d.flex_row().items_center())
            .gap(px(look.pt(space::XS)));
        // A right-click anywhere on it opens its menu at the pointer (egui's `context_menu` on
        // the toolbar's background, grip, Launchers and pop-out control).
        strip = strip.on_mouse_down(
            MouseButton::Right,
            cx.listener(|s, e: &MouseDownEvent, _, cx| {
                s.toolbar.menu_at = Some(MenuAt::Pointer(e.position));
                cx.stop_propagation();
                cx.notify();
            }),
        );
        strip = strip.child(self.grip(&settings, anchor, &host, look, window, cx));
        if let Some(MenuAt::Pointer(at)) = self.toolbar.menu_at {
            // Under the pointer, or over it on a bottom toolbar.
            let anchor = if position == ToolbarPosition::Bottom {
                Anchor::BottomLeft
            } else {
                Anchor::TopLeft
            };
            let menu = self.toolbar_menu_popover(menu_anchor(), anchor, &settings, &host, look, cx);
            strip = strip.child(anchored().position(at).child(menu));
        }
        for (i, which) in shown[..fitting].iter().enumerate() {
            let f6 = (i == 0).then_some(&f6);
            strip = strip.child(self.launcher(*which, anchor, &settings, f6, look, window, cx));
        }
        let rest: Vec<Launcher> = shown[fitting..].to_vec();
        // A Launcher overflowed or hidden opens its pane from the » button or the toolbar's
        // start (egui's `pane_anchor`).
        let away = self.toolbar.open.filter(|w| !shown[..fitting].contains(w));
        if !rest.is_empty() {
            let rest_closed: Vec<Launcher> = (rest.iter().copied())
                .filter(|w| self.toolbar.open != Some(*w))
                .collect();
            let more = menus::trigger("toolbar-more", MORE_LABEL, look)
                .when(stop_on_more, |b| b.track_focus(&f6))
                // egui's » has no right-click menu.
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .relative()
                .child(Icon::Overflow.element(look.pt(size::ICON), rgba(look.chrome.ink)))
                // The pane of one open drops from the edge laid over it (below).
                .child(crate::launcher_panes::anchor_probe(
                    self.toolbar.panes.anchors.clone(),
                    &rest_closed,
                    false,
                    cx.entity_id(),
                ));
            let entries = rest
                .iter()
                .map(|w| {
                    Entry::Item(Item {
                        key: format!("more-{}", w.id()),
                        label: w.title().to_string(),
                        shortcut: menus::shortcut_label(&self.session, w.command()),
                        enabled: true,
                        checked: None,
                        note: None,
                        command: w.command(),
                        params: json!({}),
                    })
                })
                .collect();
            let menu_shell = cx.weak_entity();
            let menu = menus::popover(
                "toolbar-more-menu",
                MORE_LABEL,
                more,
                entries,
                anchor,
                host.clone(),
                look,
            )
            .on_open_change(move |open, _, cx| Self::note_menu_open(&menu_shell, *open, cx));
            // An overflowed Launcher's pane drops from the » button (egui keeps »'s rect for
            // each overflowed Launcher).
            let pane = away
                .filter(|w| rest.contains(w))
                .map(|open| self.away_pane(open, position, anchor, look, window, cx));
            strip = strip.child(
                div()
                    .relative()
                    .flex()
                    .when(vertical, |d| d.flex_col())
                    .child(menu)
                    .children(pane),
            );
        }
        // A Launcher hidden in Customize toolbar opens its pane from the toolbar's start.
        if let Some(open) = away.filter(|w| !rest.contains(w)) {
            let pane = self.away_pane(open, position, anchor, look, window, cx);
            strip = strip.child(pane);
        }
        if vertical {
            strip = strip.child(div().flex_1()).child(
                self.pop_out_control(&settings, look, cx)
                    .when(stop_on_pop_out, |b| b.track_focus(&f6)),
            );
        }
        strip.test_support().into_any_element()
    }

    /// The grip at the toolbar's start: pressed and dragged, it marks the edge nearest the
    /// pointer and moves the toolbar there when let go (the egui grip's `dragged` and
    /// `drag_stopped`); Enter or Space opens the toolbar's menu under it.
    fn grip(
        &mut self,
        settings: &ToolbarSettings,
        anchor: Anchor,
        host: &Host,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dragging = self.toolbar.grip.and_then(|g| g.target);
        // egui's dots (`toolbar_look::grip`): the accent while hovered or dragged, else muted.
        let dots = if self.toolbar.grip_hovered || dragging.is_some() {
            look.chrome.lapis
        } else {
            look.chrome.muted
        };
        #[cfg(feature = "test-support")]
        observed::note_grip_dots(rgba(dots));
        let grip = menus::trigger("toolbar-grip", GRIP_LABEL, look)
            .w(px(look.pt(size::CONTROL)))
            .px(px(0.0))
            .aria_expanded(self.toolbar.menu_at == Some(MenuAt::Grip))
            .with_tip(
                "Drag to another edge of the window to move the toolbar; right-click for more",
            )
            .child(Icon::Grip.element(look.pt(size::ICON), rgba(dots)))
            .on_hover(cx.listener(|s, hovered: &bool, _, cx| {
                if s.toolbar.grip_hovered != *hovered {
                    s.toolbar.grip_hovered = *hovered;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    s.toolbar.grip = Some(GripDrag {
                        from: e.position,
                        target: None,
                    });
                    cx.notify();
                }),
            )
            .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                if matches!(e, ClickEvent::Keyboard(_)) {
                    s.toolbar.menu_at = Some(MenuAt::Grip);
                    cx.notify();
                }
            }));
        let menu = (self.toolbar.menu_at == Some(MenuAt::Grip)).then(|| {
            self.toolbar_menu_popover(menu_anchor().size_full(), anchor, settings, host, look, cx)
                .absolute()
                .inset_0()
        });
        div()
            .relative()
            .flex()
            .child(grip)
            .children(menu)
            .children(self.grip_drag(look, window, cx))
            .into_any_element()
    }

    /// While the grip is pressed: the pointer's listeners that mark the edge nearest it once it
    /// has moved, and move the toolbar there when the button comes up; and the marked edge, as
    /// thick as the toolbar will be there (egui's `drop_edge`).
    fn grip_drag(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let grip = self.toolbar.grip?;
        let size = window.viewport_size();
        let below = px(crate::menu_bar::menu_bar_height(look));
        let work = Bounds {
            origin: gpui_kit::point(px(0.0), below),
            size: gpui_kit::size(size.width, size.height - below),
        };
        let threshold = look.pt(GRIP_DRAG);
        let shell = cx.weak_entity();
        let watch = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let moved = shell.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, _, _, cx| {
                    let Some(shell) = moved.upgrade() else {
                        return;
                    };
                    shell.update(cx, |s, cx| {
                        let Some(g) = &mut s.toolbar.grip else {
                            return;
                        };
                        if e.pressed_button != Some(MouseButton::Left) {
                            // The button came up where this window did not see it.
                            s.toolbar.grip = None;
                            cx.notify();
                            return;
                        }
                        let far = (e.position.x - g.from.x)
                            .as_f32()
                            .hypot((e.position.y - g.from.y).as_f32())
                            > threshold;
                        if g.target.is_none() && !far {
                            return;
                        }
                        let target = Some(nearest_edge(work, e.position));
                        if g.target != target {
                            g.target = target;
                            cx.notify();
                        }
                    });
                });
                let up = shell.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, _, _, cx| {
                    if e.button != MouseButton::Left {
                        return;
                    }
                    let Some(shell) = up.upgrade() else {
                        return;
                    };
                    shell.update(cx, |s, cx| {
                        if let Some(edge) = s.toolbar.grip.take().and_then(|g| g.target) {
                            s.run_in(cx, "view.toolbar_position", &json!({ "value": edge.id() }));
                        }
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .size(px(0.0));
        let preview = grip.target.map(|edge| {
            // At the Left or Right, as wide as the toolbar will be there.
            let settings = &self.session.toolbar;
            let thickness = if settings.expanded && edge.is_vertical() {
                look.pt(size::FIELD)
            } else {
                look.pt(size::LAUNCHER + 2.0 * space::XS) + stroke::HAIR
            };
            let b = edge_bounds(work, edge, px(thickness));
            gpui_kit::deferred(
                anchored().position(b.origin).child(
                    div()
                        .id("toolbar-drop-edge")
                        .w(b.size.width)
                        .h(b.size.height)
                        .rounded(px(look.pt(radius::S)))
                        .bg(crate::tokens::with_alpha(
                            look.chrome.lapis,
                            crate::tokens::alpha::TINT,
                        ))
                        .border(px(look.pt(stroke::THICK)))
                        .border_color(rgba(look.chrome.lapis))
                        .test_support(),
                ),
            )
        });
        Some(
            div()
                .absolute()
                .size(px(0.0))
                .child(watch)
                .children(preview)
                .into_any_element(),
        )
    }

    /// The toolbar's menu, open, dropped from `trigger`; closed (an item run, Escape, a press
    /// outside), it is forgotten.
    fn toolbar_menu_popover(
        &self,
        trigger: Button,
        anchor: Anchor,
        settings: &ToolbarSettings,
        host: &Host,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Popover {
        let shell = cx.weak_entity();
        menus::popover(
            "toolbar-menu",
            "Toolbar",
            trigger,
            toolbar_menu(settings),
            anchor,
            host.clone(),
            look,
        )
        .open(true)
        .on_open_change(move |open, _, cx| {
            if !*open && let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    s.toolbar.menu_at = None;
                    cx.notify();
                });
            }
        })
    }

    /// The pane of Launcher `which`, overflowed into » or hidden, dropped from the edge of what
    /// it is laid over (the » button, or the toolbar) that faces the Workspace: a line of no
    /// width (or height) across it, so it takes no press and a screen reader is not shown it
    /// (#398).
    fn away_pane(
        &mut self,
        which: Launcher,
        position: ToolbarPosition,
        anchor: Anchor,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Popover {
        let edge = Button::new("toolbar-hidden-anchor")
            .role(gpui_kit::base::RoleOverride::Presentational)
            .focusable(false)
            .size_full()
            .relative()
            .child(crate::launcher_panes::anchor_probe(
                self.toolbar.panes.anchors.clone(),
                &[which],
                true,
                cx.entity_id(),
            ));
        let pane = self.launcher_pane_from(which, edge, anchor, look, window, cx);
        let line = px(0.0);
        match position {
            ToolbarPosition::Top | ToolbarPosition::Bottom => {
                pane.absolute().top_0().bottom_0().left_0().w(line)
            }
            // Beside a side toolbar, one Launcher tall from its top (egui's `overflow_size`).
            ToolbarPosition::Left => pane
                .absolute()
                .top_0()
                .right_0()
                .w(line)
                .h(px(look.pt(size::LAUNCHER))),
            ToolbarPosition::Right => pane
                .absolute()
                .top_0()
                .left_0()
                .w(line)
                .h(px(look.pt(size::LAUNCHER))),
        }
    }

    /// A Launcher's button and its pane; `f6`, the focus handle of F6's Toolbar stop for the
    /// first.
    #[allow(clippy::too_many_arguments)]
    fn launcher(
        &mut self,
        which: Launcher,
        anchor: Anchor,
        settings: &ToolbarSettings,
        f6: Option<&FocusHandle>,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Popover {
        let ch = look.chrome;
        let vertical = settings.position.is_vertical();
        let expanded = settings.is_expanded();
        let shows_label = settings.shows_labels() && !vertical;
        let shows_icon = settings.shows_icons() || vertical;
        let tip = menus::with_key(
            &self.session,
            &if shows_label || expanded {
                hint(which).to_string()
            } else {
                format!("{}: {}", which.title(), hint(which))
            },
            which.command(),
        );
        let mut b = menus::trigger(
            ElementId::Name(format!("launcher-{}", which.id()).into()),
            which.title(),
            look,
        )
        .when_some(f6, |b, f| b.track_focus(f))
        .h(px(look.pt(size::LAUNCHER)))
        .gap(px(look.pt(space::S)))
        .with_tip(tip)
        .when_some(
            menus::shortcut_label(&self.session, which.command()),
            |b, k| b.aria_keyshortcuts(k),
        );
        if expanded {
            let detail: SharedString = launcher_detail(&self.session, which).into();
            let title: SharedString = which.title().into();
            b = b
                .justify_start()
                .child(icon(which).element(look.pt(size::ICON_LARGE), rgba(ch.ink)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(div().child(title.clone()).test_text(title))
                        .when(!detail.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(px(look.pt(text::SMALL)))
                                    .text_color(rgba(ch.muted))
                                    .child(detail.clone())
                                    .test_text(detail),
                            )
                        }),
                );
        } else {
            let count = launcher_badge(which, self.session.resource_updates().updates.len());
            if shows_icon {
                b = b.child(icon(which).element(look.pt(size::ICON_LARGE), rgba(ch.ink)));
            }
            if shows_label {
                let title: SharedString = which.title().into();
                // The count after the label, `space::XS` from it.
                b = b.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(look.pt(space::XS)))
                        .child(div().child(title.clone()).test_text(title))
                        .when(count > 0, |d| d.child(badge(count, look))),
                );
            } else if count > 0 {
                // Icons only, the count sits on the button's top right corner.
                b = b.child(badge(count, look).absolute().top_0().right_0());
            }
        }
        // The tour's Library and Passage Guide Coach marks ring their Launchers (#218).
        let b = b
            .relative()
            .children(self.tour_ui.mark(Spot::Launcher(which)))
            .child(crate::launcher_panes::anchor_probe(
                self.toolbar.panes.anchors.clone(),
                &[which],
                self.toolbar.open == Some(which),
                cx.entity_id(),
            ));
        self.launcher_pane_from(which, b, anchor, look, window, cx)
    }

    /// Launcher `which`'s pane, dropped from `trigger` `space::S` away (egui's gap): open
    /// while the Shell says so, so its command (Alt+L …) opens it too; the keyboard goes into
    /// its field as it opens.
    fn launcher_pane_from(
        &mut self,
        which: Launcher,
        trigger: Button,
        anchor: Anchor,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Popover {
        let shell: WeakEntity<Shell> = cx.weak_entity();
        let open = self.toolbar.open == Some(which);
        if open {
            self.note_pane_opener(window, cx);
        }
        // A closed pane's popover tracks the pane's frame: opened by its button, the pane
        // puts the keyboard in its field as it draws (`focus_field`), so nothing is made for
        // it while it is closed.
        let focus = if open {
            self.pane_focus(which, window, cx)
        } else {
            self.toolbar.panes.frame_focus(cx)
        };
        let content = open.then(|| self.launcher_pane(which, look, window, cx));
        menus::pane_popover(
            ElementId::Name(format!("launcher-pane-{}", which.id()).into()),
            trigger,
            anchor,
            px(look.pt(space::S)),
            &focus,
            content,
        )
        .open(open)
        .on_open_change(move |open, _, cx| {
            let open = *open;
            if let Some(shell) = shell.upgrade() {
                shell.update(cx, |s, cx| {
                    if open {
                        if s.toolbar.open != Some(which) {
                            s.toolbar.show(which);
                            s.toolbar.panes.focus_field = true;
                        }
                    } else if s.toolbar.open == Some(which) {
                        s.toolbar.close();
                    }
                    cx.notify();
                });
            }
        })
    }

    /// Forget the Layouts' cards once their pane has closed, so it shows them as they are when
    /// it opens again.
    pub(crate) fn forget_closed_panes(&mut self) {
        if self.toolbar.open != Some(Launcher::Layouts) {
            self.toolbar.panes.forget_cards();
        }
    }

    /// The pop-out control at a side toolbar's end (#291): named for what it does and the state
    /// it is in.
    fn pop_out_control(
        &self,
        settings: &ToolbarSettings,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Button {
        let ch = look.chrome;
        let expanded = settings.is_expanded();
        let left = settings.position == ToolbarPosition::Left;
        // The chevrons point the way the toolbar's inner edge moves.
        let chevrons = if left != expanded {
            Icon::PopOutRight
        } else {
            Icon::PopOutLeft
        };
        let tip = menus::with_key(
            &self.session,
            if expanded {
                "Collapse the toolbar to icons only"
            } else {
                "Expand the toolbar: each Launcher's label, shortcut and status"
            },
            "view.toolbar_expanded",
        );
        menus::trigger("toolbar-pop-out", pop_out_name(expanded), look)
            .h(px(look.pt(size::LAUNCHER)))
            .gap(px(look.pt(space::S)))
            .when(expanded, |b| b.justify_start())
            .aria_toggled(if expanded {
                gpui_kit::Toggled::True
            } else {
                gpui_kit::Toggled::False
            })
            .with_tip(tip)
            .child(chevrons.element(look.pt(size::ICON), rgba(ch.ink)))
            .when(expanded, |b| {
                b.child(div().child(POP_OUT_COLLAPSE).test_text(POP_OUT_COLLAPSE))
            })
            .on_click(cx.listener(move |s, _, _, cx| {
                s.run_in(cx, "view.toolbar_expanded", &json!({ "on": !expanded }));
            }))
    }

    /// A docked toolbar (Bottom, Left or Right): its band or column.
    pub(crate) fn docked_toolbar(
        &mut self,
        edge: ToolbarPosition,
        room: f32,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.toolbar_at(edge) || edge == ToolbarPosition::Top {
            return None;
        }
        Some(self.toolbar_frame(edge, room, look, window, cx))
    }

    /// The toolbar's band or column at `edge`, with its strip.
    fn toolbar_frame(
        &mut self,
        edge: ToolbarPosition,
        room: f32,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ch = look.chrome;
        let vertical = edge.is_vertical();
        let expanded = self.session.toolbar.is_expanded();
        let strip = self.toolbar_strip(room, look, window, cx);
        div()
            .flex_none()
            .flex()
            .p(px(look.pt(space::XS)))
            .bg(rgba(ch.surface))
            .border_color(rgba(ch.rule))
            .map(|d| match edge {
                ToolbarPosition::Top => d.border_b(px(stroke::HAIR)).flex_row(),
                ToolbarPosition::Bottom => d.border_t(px(stroke::HAIR)).flex_row(),
                ToolbarPosition::Left => d.border_r(px(stroke::HAIR)).flex_col(),
                ToolbarPosition::Right => d.border_l(px(stroke::HAIR)).flex_col(),
            })
            .when(vertical && expanded, |d| d.w(px(look.pt(size::FIELD))))
            .when(vertical, |d| d.h_full())
            .child(strip)
            .children(self.tour_ui.mark(Spot::ToolbarBar))
            .into_any_element()
    }

    /// Customize toolbar… (#141), egui's sections (#478): Launchers (each shown or hidden, Move
    /// up, Move down), Buttons show, At the left or right (Collapsed or Expanded), Position,
    /// Auto-hide, then Reset and Done. Escape, Done or its × closes it and the keyboard goes
    /// back.
    pub(crate) fn customize_window(
        &mut self,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.toolbar.customizing.as_ref()?;
        let ch = look.chrome;
        let settings = self.session.toolbar.clone();
        let launchers: Vec<(Launcher, bool)> = settings.launchers().to_vec();
        let last = launchers.len().saturating_sub(1);
        let gap = px(look.pt(space::S));
        // egui's `.strong()` label: the lapis, regular (#452).
        let strong = |t: &'static str| {
            div()
                .text_size(px(look.pt(text::BODY)))
                .text_color(rgba(ch.lapis))
                .child(t)
                .test_text(t)
        };
        // egui's small muted note, wrapped in the window.
        let note = |t: &'static str| {
            div()
                .text_size(px(look.pt(text::SMALL)))
                .text_color(rgba(ch.muted))
                .child(t)
                .test_text(t)
        };
        // A row of radio buttons, egui's item spacing (`space::M`) from one to the next: each
        // keeps its focus ring's room at its sides.
        let row = || {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(look.pt(space::M) - 2.0 * look.focus_width()))
        };
        // A radio's circle centre to its label, as egui's (`icon_width` / 2 + `icon_spacing`).
        let radio_gap = px(look.pt(RADIO_LABEL - size::ICON / 2.0));
        let run = |id: &'static str, params: serde_json::Value, cx: &mut Context<Self>| {
            let shell = cx.weak_entity();
            move |_: bool, _: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                run_weak(&shell, id, params.clone(), cx)
            }
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap(gap)
            .w(px(look.pt(CUSTOMIZE_WIDTH)))
            .child(strong("Launchers"));
        for (i, (which, shown)) in launchers.into_iter().enumerate() {
            let id = which.id();
            let title = which.title();
            let shell = cx.weak_entity();
            let toggle = components::toggle(
                ElementId::Name(format!("show-{id}").into()),
                shown,
                title,
                look,
                move |on, _, _, cx| {
                    run_weak(
                        &shell,
                        "toolbar.show_launcher",
                        json!({ "launcher": id, "shown": on }),
                        cx,
                    )
                },
            );
            // egui's labels "Move up" and "Move down"; the names say which Launcher.
            let up =
                components::button(ElementId::Name(format!("up-{id}").into()), "Move up", look)
                    .accessibility_label(format!("Move {title} up"))
                    .with_tip(format!("Move {title} earlier"))
                    // egui greys a button it cannot run.
                    .styles(move |st| st.disabled(move |st| st.text_color(rgba(ch.muted))))
                    .disabled(i == 0)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.run_in(
                            cx,
                            "toolbar.move_launcher",
                            &json!({ "launcher": id, "to": i.saturating_sub(1) }),
                        );
                    }));
            let down = components::button(
                ElementId::Name(format!("down-{id}").into()),
                "Move down",
                look,
            )
            .accessibility_label(format!("Move {title} down"))
            .with_tip(format!("Move {title} later"))
            .styles(move |st| st.disabled(move |st| st.text_color(rgba(ch.muted))))
            .disabled(i == last)
            .on_click(cx.listener(move |s, _, _, cx| {
                s.run_in(
                    cx,
                    "toolbar.move_launcher",
                    &json!({ "launcher": id, "to": i + 1 }),
                );
            }));
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(look.pt(space::M)))
                    .child(toggle.flex_1())
                    .child(up)
                    .child(down),
            );
        }
        body = body
            .child(note(
                "A hidden Launcher still opens from its shortcut and the Command box.",
            ))
            .child(strong("Buttons show").mt(gap));
        let mut shows = row();
        for (labels, id, label) in LauncherLabels::ALL {
            shows = shows.child(
                components::radio(
                    ElementId::Name(format!("labels-{id}").into()),
                    settings.labels == labels,
                    label,
                    look,
                    run("toolbar.labels", json!({ "value": id }), cx),
                )
                .gap(radio_gap),
            );
        }
        let mut sides = row();
        for (on, label) in [(false, "Collapsed"), (true, "Expanded")] {
            sides = sides.child(
                components::radio(
                    ElementId::Name(format!("side-{label}").into()),
                    settings.expanded == on,
                    label,
                    look,
                    run("view.toolbar_expanded", json!({ "on": on }), cx),
                )
                .gap(radio_gap),
            );
        }
        let mut positions = row();
        for (position, id, label) in ToolbarPosition::ALL {
            positions = positions.child(
                components::radio(
                    ElementId::Name(format!("position-{id}").into()),
                    settings.position == position,
                    label,
                    look,
                    run("view.toolbar_position", json!({ "value": id }), cx),
                )
                .gap(radio_gap),
            );
        }
        let auto_hide = components::toggle(
            "toolbar-auto-hide",
            settings.auto_hide,
            AUTO_HIDE_LABEL,
            look,
            run("view.toolbar_auto_hide", json!({}), cx),
        )
        // Its label wraps in the window, as egui's.
        .w_full();
        body =
            body.child(shows)
                .child(strong("At the left or right").mt(gap))
                .child(sides)
                .child(note(
                    "Collapsed shows icons only, with the labels in the tooltips; Expanded shows \
                 each Launcher's label, shortcut and status.",
                ))
                .child(strong("Position").mt(gap))
                .child(positions)
                .child(auto_hide)
                .child(
                    div()
                        .mt(px(look.pt(space::M)))
                        .flex()
                        .flex_row()
                        .gap(px(look.pt(space::M)))
                        .child(components::button("toolbar-reset", "Reset", look).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.run_in(cx, "toolbar.reset", &json!({}));
                            }),
                        ))
                        .child(components::button("toolbar-done", "Done", look).on_click(
                            cx.listener(|s, _, window, cx| s.close_customize(window, cx)),
                        )),
                );
        let focus = self.customize_focus(cx);
        // egui's window has Close in its title band (`Window::open`).
        let close = components::window_close_button(
            "toolbar-customize-close",
            format!("Close {CUSTOMIZE_TITLE}"),
            look,
        )
        .on_click(cx.listener(|s, _, window, cx| s.close_customize(window, cx)));
        let dialog = components::dialog_with_close(CUSTOMIZE_TITLE, close, look)
            // As wide as egui's window: its default content width and the window margin.
            .w(px(
                look.pt(CUSTOMIZE_WIDTH + 2.0 * crate::tokens::inset::WINDOW.0),
            ))
            .track_focus(&focus)
            .on_key_down(cx.listener(|s, e: &gpui_kit::KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    s.close_customize(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(body);
        let _ = window;
        Some(
            div()
                .id("customize-toolbar")
                .absolute()
                .size_full()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(crate::tokens::with_alpha(
                    ch.ink,
                    crate::tokens::alpha::WASH,
                ))
                // Its focus observed too, so headless tests read which control has the
                // keyboard (#398).
                .child(
                    dialog
                        .rounded(px(look.pt(radius::XL)))
                        .test_support()
                        .track_focus(&focus),
                )
                .into_any_element(),
        )
    }

    fn customize_focus(&mut self, cx: &mut Context<Self>) -> FocusHandle {
        self.customize_handle
            .get_or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// `CustomizeToolbar`: open the window, the keyboard in it.
    pub(crate) fn open_customize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let came_from = window.focused(cx);
        let handle = self.customize_focus(cx);
        handle.focus(window, cx);
        self.toolbar.customizing = Some(came_from.unwrap_or(handle));
    }

    /// Close the window: the keyboard goes back where it was when that is still drawn (not a
    /// Launcher pane Customize closed), else to the window, as in egui.
    fn close_customize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.toolbar.customizing.take() {
            let back = (Some(&back) != self.customize_handle.as_ref()).then_some(back);
            self.give_keyboard_back(back, window, cx);
        }
        cx.notify();
    }
}

fn run_weak(shell: &WeakEntity<Shell>, id: &'static str, params: serde_json::Value, cx: &mut App) {
    if let Some(shell) = shell.upgrade() {
        shell.update(cx, |s, cx| {
            s.run_in(cx, id, &params);
        });
    }
}

/// Tests: the colour the last frame drew the grip's dots in.
#[cfg(feature = "test-support")]
pub mod observed {
    use std::cell::Cell;

    use gpui_kit::Rgba;

    thread_local! {
        static GRIP_DOTS: Cell<Option<Rgba>> = const { Cell::new(None) };
    }

    pub(super) fn note_grip_dots(color: Rgba) {
        GRIP_DOTS.with(|c| c.set(Some(color)));
    }

    /// The grip's dots as the last frame drew them (none: no grip drawn yet).
    pub fn grip_dots() -> Option<Rgba> {
        GRIP_DOTS.with(Cell::get)
    }
}
