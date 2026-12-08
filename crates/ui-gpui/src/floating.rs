//! Floating windows (#152) on GPUI (#388; ADR 0008 as amended by ADR 0025): a Tab floated out
//! of the main window (from its right-click or ⋯ menu, or dragged out of the window) opens in a
//! GPUI window of its own, with its own dock that can hold more Panels and Tabs. Every window
//! is a window of the one app drawing Tabs of the one Workspace and Session, so Link sets,
//! focus, commands and saving work across windows. Closing one docks its Panels back into the
//! main window, as they were; Move to main window docks one Tab.
//!
//! As the egui Shell's `shell/floating.rs`:
//! - each window is a [`FloatingDock`]: its `DockArea`, which dock tab group is which engine
//!   Panel and which dock panel which Tab ([`DockMap`]), and where it is on screen;
//! - the engine's [`obs_engine::Workspace::floating`] is kept up to date with each window's
//!   arrangement and place after every change ([`crate::Shell::record_layout`]), so Layouts
//!   and the Last session save them, and a restored Workspace opens them again;
//! - window places are kept in desktop units ([`DesktopUnits`]), the same units the egui app
//!   saves, and a window restored where no connected display is moves onto the main window's.
//!
//! A dock's `DockArea` and its `TabView`s belong to their window: they are made and changed in
//! that window's own frame ([`FloatingView`]), from the changes the Shell queues for it
//! ([`DockOp`]). A dock panel does not move from one window's `DockArea` to another's (the
//! dock ignores a panel it does not own, #373's question): a Tab floated or docked gets a new
//! `TabView` in its new window, and keeps its reading pane.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::dock::{DockArea, DockEvent, DockLayout, DockPlacement, NodeId, PanelView};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, DispatchPhase, Entity, FocusHandle,
    MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, TitlebarOptions,
    WeakEntity, Window, WindowBounds, WindowOptions, canvas, div, point, px, size,
};
use obs_engine::floating_windows::MIN_WINDOW;
use obs_engine::persist::LayoutNode;
use obs_engine::{PanelId, Placement, ScreenRect, TabId, WindowId, WindowPlacement};

use crate::Shell;
use crate::theme::{self, Look};
use crate::tokens::{self, space};
use crate::workspace::{self, DockMap, TabView, WorkspaceSkin};

/// A new floating window's size when its Tab's Panel size is not known, in egui points.
pub const DEFAULT_SIZE: (f32, f32) = (640.0, 720.0);
/// How far a floating window opened from a menu sits from the main window's corner (and from
/// the one opened before it), in egui points.
pub const CASCADE: f32 = 48.0;
/// How often the connected displays are read again while floating windows are open.
const SCREENS_EVERY: Duration = Duration::from_secs(2);
/// A floating window moved or resized is saved at most this often (as the egui app saves the
/// Last session).
const PLACES_SAVED_EVERY: Duration = Duration::from_secs(1);
/// A floating window's frame has the engine's job events applied when they have not been for
/// this long: the main window, which applies them in each of its frames, draws none while it
/// is hidden. Long enough that a main window that draws, even slowly, is always the one that
/// applies them: the engine cancels a Guide or Word Study job no Tab has asked for since the
/// last time, so a floating window polling between two slow main frames would cancel a main
/// Guide's section. A hidden main window's floating results still update several times a
/// second.
pub const JOBS_POLLED_EVERY: Duration = Duration::from_millis(150);

/// What the operating system measures window places in: the same units across all its
/// displays (egui's `DesktopUnits`, so both apps save the same places). Pixels on Windows and
/// Linux, points on macOS. GPUI measures places in its own pixels, the system's points: a
/// window's are its device pixels over its own scale factor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopUnits {
    Pixels,
    Points,
}

impl DesktopUnits {
    /// This platform's.
    pub const NATIVE: Self = if cfg!(target_os = "macos") {
        Self::Points
    } else {
        Self::Pixels
    };

    /// Desktop units per GPUI pixel in a window at scale factor `scale`.
    pub fn per_pixel(self, scale: f32) -> f32 {
        match self {
            Self::Pixels => scale,
            Self::Points => 1.0,
        }
    }

    /// Desktop units per egui point (a [`ScreenRect`]'s `scale`) in a window at scale factor
    /// `scale` with Interface size `zoom`: egui's points are the Interface size larger.
    pub fn per_point(self, scale: f32, zoom: f32) -> f32 {
        self.per_pixel(scale) * zoom
    }

    /// A display as GPUI lists it (its bounds in GPUI pixels), at scale factor `scale` and
    /// Interface size `zoom`, in desktop units.
    pub fn screen(self, bounds: Bounds<Pixels>, scale: f32, zoom: f32) -> ScreenRect {
        let k = self.per_pixel(scale);
        ScreenRect {
            x: f32::from(bounds.origin.x) * k,
            y: f32::from(bounds.origin.y) * k,
            width: f32::from(bounds.size.width) * k,
            height: f32::from(bounds.size.height) * k,
            scale: self.per_point(scale, zoom),
        }
    }
}

/// Where GPUI measures a window's corner from (#388 review B2).
///
/// - macOS: from the corner of the window's own display. A display's bounds are at 0,0
///   (`MacDisplay::bounds`), a window's bounds are from its screen's corner, and a window
///   opens at a corner from the corner of the display it is given (`display_id`, else the
///   primary display, at the desktop's corner). Where each display is on the desktop is read
///   with `CGDisplayBounds` ([`DisplayPlace`]).
/// - Windows: from the desktop's corner; each place in GPUI pixels at its display's scale
///   (a window's at its own, a display's at its own, a window opened at the one it is given).
/// - Linux: X11 from the desktop's corner (one X screen spans every monitor, at one scale);
///   on Wayland a window cannot place itself (the compositor puts it, and GPUI reports no
///   place for it), so there are no places to keep.
/// - GPUI's TestPlatform: from the desktop's corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowOrigins {
    Global,
    PerDisplay,
}

impl WindowOrigins {
    /// This platform's.
    pub const NATIVE: Self = if cfg!(target_os = "macos") {
        Self::PerDisplay
    } else {
        Self::Global
    };

    /// A window's corner as GPUI reports it, the window on display `on` (GPUI's id), from the
    /// desktop's corner (GPUI pixels).
    pub fn to_desktop(
        self,
        corner: Point<Pixels>,
        on: Option<u64>,
        displays: &[DisplayPlace],
    ) -> Point<Pixels> {
        match self {
            Self::Global => corner,
            Self::PerDisplay => {
                let display = on.and_then(|id| displays.iter().find(|d| d.id == id));
                display.map_or(corner, |d| corner + d.bounds.origin)
            }
        }
    }

    /// Where a window whose corner is at `corner` on the desktop (GPUI pixels) opens: on the
    /// display holding it (none: the system's choice), at the corner GPUI takes there.
    pub fn to_open(
        self,
        corner: Point<Pixels>,
        displays: &[DisplayPlace],
    ) -> (Option<u64>, Point<Pixels>) {
        let Some(d) = displays.iter().find(|d| d.bounds.contains(&corner)) else {
            return (None, corner);
        };
        match self {
            Self::Global => (Some(d.id), corner),
            Self::PerDisplay => (Some(d.id), corner - d.bounds.origin),
        }
    }
}

/// A connected display: GPUI's id for it, and its bounds on the desktop in GPUI pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayPlace {
    pub id: u64,
    pub bounds: Bounds<Pixels>,
}

impl DisplayPlace {
    /// Display `id` as GPUI lists it (`bounds`), its corner at `global` on the desktop when
    /// the platform tells it apart (macOS, where GPUI's bounds are at 0,0).
    pub fn new(id: u64, bounds: Bounds<Pixels>, global: Option<Point<Pixels>>) -> Self {
        Self {
            id,
            bounds: Bounds {
                origin: global.unwrap_or(bounds.origin),
                size: bounds.size,
            },
        }
    }
}

/// The displays as screens in desktop units, in order, one for each display (two of one size
/// are two), at scale factor `scale` and Interface size `zoom`.
pub fn screens_of(
    displays: &[DisplayPlace],
    units: DesktopUnits,
    scale: f32,
    zoom: f32,
) -> Vec<ScreenRect> {
    displays
        .iter()
        .map(|d| units.screen(d.bounds, scale, zoom))
        .collect()
}

/// The connected displays, display `first` first, where each is on the desktop.
fn read_displays(cx: &App, first: Option<u64>, origins: WindowOrigins) -> Vec<DisplayPlace> {
    let mut out: Vec<DisplayPlace> = Vec::new();
    for d in cx.displays() {
        let id = u64::from(d.id());
        if out.iter().any(|p| p.id == id) {
            continue;
        }
        let global = match origins {
            WindowOrigins::PerDisplay => display_origin(id),
            WindowOrigins::Global => None,
        };
        out.push(DisplayPlace::new(id, d.bounds(), global));
    }
    if let Some(i) = first.and_then(|f| out.iter().position(|d| d.id == f)) {
        let d = out.remove(i);
        out.insert(0, d);
    }
    out
}

/// Display `id`'s corner on the desktop: `CGDisplayBounds`, in points from the primary
/// display's corner (GPUI's display ids on macOS are `CGDirectDisplayID`s).
#[cfg(target_os = "macos")]
fn display_origin(id: u64) -> Option<Point<Pixels>> {
    let id = u32::try_from(id).ok()?;
    let b = core_graphics::display::CGDisplay::new(id).bounds();
    Some(point(px(b.origin.x as f32), px(b.origin.y as f32)))
}

#[cfg(not(target_os = "macos"))]
fn display_origin(_: u64) -> Option<Point<Pixels>> {
    None
}

#[cfg(feature = "test-support")]
thread_local! {
    static DISPLAY_LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The display window `window` is on (GPUI's id). Not free: GPUI lists every display to find
/// it (`CGGetActiveDisplayList` on macOS, a monitor enumeration on Windows).
fn display_of(window: &Window, cx: &App) -> Option<u64> {
    #[cfg(feature = "test-support")]
    DISPLAY_LOOKUPS.with(|c| c.set(c.get() + 1));
    window.display(cx).map(|d| u64::from(d.id()))
}

/// Tests: how many times this thread has looked up the display a window is on.
#[cfg(feature = "test-support")]
pub fn display_lookups() -> usize {
    DISPLAY_LOOKUPS.with(|c| c.get())
}

/// A window's place in GPUI's pixels for `p` (desktop units, its inside in egui points) at
/// Interface size `zoom`. `fallback` is desktop units per GPUI pixel where `p`'s display is
/// not known (the main window's).
pub fn bounds_of(p: &WindowPlacement, zoom: f32, fallback: f32) -> Bounds<Pixels> {
    let k = p
        .screen
        .map_or(fallback, |s| s.units_per_point() / zoom.max(0.01));
    let k = if k > 0.0 { k } else { 1.0 };
    Bounds {
        origin: point(px(p.x / k), px(p.y / k)),
        size: size(px(p.width * zoom), px(p.height * zoom)),
    }
}

/// A window's place in desktop units, read from its GPUI place (`origin`, its outer corner,
/// and `inner`, its inside) at scale factor `scale` and Interface size `zoom`, on the
/// display of `screens` its middle is on.
pub fn placement_of(
    origin: Point<Pixels>,
    inner: gpui_kit::Size<Pixels>,
    scale: f32,
    zoom: f32,
    units: DesktopUnits,
    screens: &[ScreenRect],
) -> WindowPlacement {
    let k = units.per_pixel(scale);
    let zoom = zoom.max(0.01);
    let (x, y) = (f32::from(origin.x) * k, f32::from(origin.y) * k);
    let (w, h) = (f32::from(inner.width), f32::from(inner.height));
    let (cx, cy) = (x + w * k / 2.0, y + h * k / 2.0);
    WindowPlacement {
        x,
        y,
        width: w / zoom,
        height: h / zoom,
        screen: screens.iter().copied().find(|s| s.contains(cx, cy)),
    }
}

/// The displays connected, and the main window's place.
pub(crate) struct Screens {
    list: Vec<ScreenRect>,
    /// Told by the app or a test ([`Shell::set_screens`]) rather than read from GPUI.
    told: bool,
    read_at: Option<Instant>,
    /// The displays as GPUI has them, where each is on the desktop: window places are turned
    /// into desktop places, and back, with them.
    displays: Vec<DisplayPlace>,
    /// The main window's outer corner as GPUI reports it, the display it is on, and its
    /// desktop units per GPUI pixel.
    main: Option<(Point<Pixels>, Option<u64>, f32)>,
    pub(crate) units: DesktopUnits,
    origins: WindowOrigins,
}

impl Default for Screens {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            told: false,
            read_at: None,
            displays: Vec::new(),
            main: None,
            units: DesktopUnits::NATIVE,
            origins: WindowOrigins::NATIVE,
        }
    }
}

impl Screens {
    fn at(&self, x: f32, y: f32) -> Option<ScreenRect> {
        self.list.iter().copied().find(|s| s.contains(x, y))
    }

    /// Desktop units per GPUI pixel in the main window.
    fn main_per_pixel(&self) -> f32 {
        self.main.map_or(1.0, |(_, _, k)| k)
    }

    /// The main window's outer corner in desktop units, and its desktop units per GPUI pixel.
    fn main_corner(&self) -> Option<(f32, f32, f32)> {
        let (corner, on, k) = self.main?;
        let c = self.origins.to_desktop(corner, on, &self.displays);
        Some((f32::from(c.x) * k, f32::from(c.y) * k, k))
    }

    /// Window `window`'s outer corner from the desktop's corner, in GPUI pixels.
    fn corner_of(&self, window: &Window, cx: &App) -> Point<Pixels> {
        let on = display_of(window, cx);
        self.origins
            .to_desktop(window.bounds().origin, on, &self.displays)
    }

    /// Read the connected displays again, the main window's first.
    fn read_displays(&mut self, cx: &App) {
        let first = self.main.and_then(|(_, on, _)| on);
        self.displays = read_displays(cx, first, self.origins);
    }
}

/// A change to a floating window's dock, made in that window's next frame.
pub(crate) enum DockOp {
    /// Put Tab `tab` where the engine placed it.
    Insert(TabId, Placement),
    /// Take a Tab's view out of the dock.
    Remove(Entity<TabView>),
    /// Show a Tab in its Panel.
    Show(TabId),
    /// Put the keyboard on a Tab's tab (Ctrl+1…9, F6), the window brought to the front.
    KeyboardTo(TabId),
    /// Give the keyboard back to a control of one of its Tabs: a pane after its selection
    /// toolbar or right-click menu acted (`Shell::focus_after_in`).
    Focus(FocusHandle),
}

/// One floating window: its dock, and where it is on screen.
pub struct FloatingDock {
    pub id: WindowId,
    /// Which opening this is: a window asked for and then dropped (a Layout restored at once)
    /// does not open late over its replacement.
    serial: u64,
    handle: Option<AnyWindowHandle>,
    dock: Option<Entity<DockArea>>,
    /// Which dock tab group is which engine Panel, and which dock panel which Tab.
    pub map: DockMap,
    /// Where the window opens: where it was made or restored, put on a connected display.
    open_at: Option<WindowPlacement>,
    /// Where it is now, as its window last reported (or where it opens).
    pub placement: Option<WindowPlacement>,
    /// Its dock was built from the engine's arrangement.
    built: bool,
    ops: Vec<DockOp>,
    /// The user closed the window (its Panels are docked back; the window is gone).
    closed: bool,
    /// The title its window was last given.
    title: String,
}

impl FloatingDock {
    /// Its dock shows nothing the engine must be told yet: it is still to be built, or has
    /// changes waiting for its window's next frame.
    fn pending(&self) -> bool {
        !self.built || !self.ops.is_empty()
    }
}

/// A Tab dragged in a window's tab bar: where the pointer last was on the desktop, for a
/// pointer that leaves the window while dragging it.
struct TabDrag {
    tab: TabId,
    from: Option<WindowId>,
    /// The pointer, in desktop units, and the desktop units per egui point there.
    at: Option<(f32, f32, f32)>,
    /// The Tab's Panel's size, in egui points.
    size: Option<(f32, f32)>,
}

/// The Shell's floating windows (#152, #388).
#[derive(Default)]
pub struct Windows {
    pub(crate) docks: Vec<FloatingDock>,
    pub(crate) screens: Screens,
    /// The Tab last focused in each window (none: the main one).
    last_focused: BTreeMap<Option<WindowId>, TabId>,
    drag: Option<TabDrag>,
    next_serial: u64,
    /// The Tab in a floating window that was focused when the main window was brought to the
    /// front for its Command box or a Launcher: they act on it, so it stays focused.
    main_raised_keeping: Option<TabId>,
    /// [`Shell::settle_soon`] has asked for its turn.
    settle_queued: bool,
    /// When a window's new place was last saved, on the executor's clock.
    places_saved_at: Option<Instant>,
    /// A save of the windows' places waits for its second to be up.
    places_save_queued: bool,
    /// [`Shell::poll_soon`] has asked for its turn (a main window frame cancels it).
    pub(crate) poll_queued: bool,
}

impl Shell {
    /// The app tells the displays connected now, the main window's first, in desktop units
    /// ([`DesktopUnits::screen`]); from then on they are not read from GPUI. A floating window
    /// restored onto a display that is gone is moved onto the first of these.
    pub fn set_screens(&mut self, screens: Vec<ScreenRect>) {
        self.windows.screens.list = screens;
        self.windows.screens.told = true;
    }

    /// What window places are measured in (tests: the other platforms').
    pub fn set_desktop_units(&mut self, units: DesktopUnits) {
        self.windows.screens.units = units;
    }

    /// Where GPUI measures window places from (tests: the TestPlatform's, from the desktop's
    /// corner on every platform).
    pub fn set_window_origins(&mut self, origins: WindowOrigins) {
        self.windows.screens.origins = origins;
    }

    /// The floating windows, oldest first.
    pub fn floating_windows(&self) -> Vec<WindowId> {
        self.windows.docks.iter().map(|d| d.id).collect()
    }

    /// Floating window `id`'s GPUI window, once it is open.
    pub fn floating_window(&self, id: WindowId) -> Option<AnyWindowHandle> {
        self.floating_dock_of(id).and_then(|d| d.handle)
    }

    /// Floating window `id`'s dock, once its window is open.
    pub fn floating_dock(&self, id: WindowId) -> Option<&Entity<DockArea>> {
        self.floating_dock_of(id).and_then(|d| d.dock.as_ref())
    }

    /// Which of floating window `id`'s dock groups is which engine Panel, and which dock
    /// panel which Tab.
    pub fn floating_dock_map(&self, id: WindowId) -> Option<&DockMap> {
        self.floating_dock_of(id).map(|d| &d.map)
    }

    /// Where floating window `id` is (desktop units, its inside in egui points).
    pub fn floating_placement(&self, id: WindowId) -> Option<WindowPlacement> {
        self.floating_dock_of(id).and_then(|d| d.placement)
    }

    fn floating_dock_of(&self, id: WindowId) -> Option<&FloatingDock> {
        self.windows.docks.iter().find(|d| d.id == id)
    }

    /// A floating window's title: its Panels' active Tabs, then the app's name.
    pub fn floating_title(&self, id: WindowId) -> String {
        let ws = &self.session.workspace;
        let titles: Vec<String> = self
            .floating_dock_of(id)
            .into_iter()
            .flat_map(|d| d.map.groups.values())
            .filter_map(|p| ws.active_in(*p))
            .filter_map(|t| ws.tab(t).map(|t| t.title.clone()))
            .collect();
        if titles.is_empty() {
            crate::APP_TITLE.to_string()
        } else {
            format!("{} — {}", titles.join(" · "), crate::APP_TITLE)
        }
    }

    /// The floating window showing `tab` (none: the main window): the window whose keys reach
    /// it.
    pub fn window_showing(&self, tab: TabId) -> Option<WindowId> {
        self.windows
            .docks
            .iter()
            .find(|d| {
                d.map.views.contains_key(&tab)
                    || d.ops
                        .iter()
                        .any(|op| matches!(op, DockOp::Insert(t, _) if *t == tab))
            })
            .map(|d| d.id)
    }

    /// Whether Tab `tab` is on its way into a floating window's dock: that window's frame
    /// puts it there (#388).
    pub(crate) fn floating_insert_pending(&self, tab: TabId) -> bool {
        self.windows.docks.iter().any(|d| {
            d.ops
                .iter()
                .any(|op| matches!(op, DockOp::Insert(t, _) if *t == tab))
        })
    }

    /// Tab `tab`'s view, in whichever window shows it.
    pub(crate) fn tab_view(&self, tab: TabId) -> Option<&Entity<TabView>> {
        self.map.views.get(&tab).or_else(|| {
            self.windows
                .docks
                .iter()
                .find_map(|d| d.map.views.get(&tab))
        })
    }

    /// Every Tab's view, in every window.
    pub(crate) fn tab_views(&self) -> impl Iterator<Item = (&TabId, &Entity<TabView>)> {
        self.map
            .views
            .iter()
            .chain(self.windows.docks.iter().flat_map(|d| d.map.views.iter()))
    }

    /// The Tab keys typed in `window` (none: the main one) act on: the focused Tab when it is
    /// in that window, else the Tab last focused there, else (when a Tab in another window is
    /// focused) the active Tab of one of its Panels.
    pub fn focus_in(&self, window: Option<WindowId>) -> Option<TabId> {
        let ws = &self.session.workspace;
        let here = |t: &TabId| ws.tab(*t).is_some() && self.window_showing(*t) == window;
        let focused = ws.focused();
        if let Some(t) = focused.filter(here) {
            return Some(t);
        }
        if let Some(t) = self.windows.last_focused.get(&window).copied().filter(here) {
            return Some(t);
        }
        // Nothing focused anywhere: nothing here either.
        focused?;
        let groups = match window {
            None => &self.map.groups,
            Some(w) => &self.floating_dock_of(w)?.map.groups,
        };
        groups.values().filter_map(|p| ws.active_in(*p)).find(here)
    }

    /// The Panel dock group `node` of window `in_window` (none: the main one) is.
    pub(crate) fn panel_of_group(
        &self,
        in_window: Option<WindowId>,
        node: NodeId,
    ) -> Option<PanelId> {
        let groups = match in_window {
            None => &self.map.groups,
            Some(w) => &self.floating_dock_of(w)?.map.groups,
        };
        groups.get(&node).copied()
    }

    /// Window `in_window` (none: the main one) gained the keyboard (a click, Alt-Tab,
    /// Cmd-Tab): its Tab (the one with the keyboard there, else [`Self::focus_in`]) is the
    /// focused one.
    pub(crate) fn window_gained_keyboard(
        &mut self,
        in_window: Option<WindowId>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        // F6 run from a menu next goes round this window's areas.
        self.areas.keys_in = in_window;
        let ws = &self.session.workspace;
        // Brought to the front for the Command box or a Launcher: they act on the Tab focused
        // when they were asked for, in the floating window they were asked from.
        let kept = self.windows.main_raised_keeping.take();
        if in_window.is_none() && kept.is_some() && kept == ws.focused() {
            return;
        }
        if let Some(t) = self
            .keyboard_tab(window, cx)
            .or_else(|| self.focus_in(in_window))
            && ws.focused() != Some(t)
        {
            self.session.workspace.user_focused(t);
            cx.notify();
        }
    }

    /// The Command box or a Launcher was asked for: with floating windows open, the main
    /// window comes to the front (the egui Shell's `raise_main_window`, #256).
    pub(crate) fn raise_main_window(&mut self, window: &Window) {
        if self.windows.docks.is_empty() {
            return;
        }
        let ws = &self.session.workspace;
        self.windows.main_raised_keeping =
            ws.focused().filter(|t| self.window_showing(*t).is_some());
        window.activate_window();
    }

    /// Each frame of the main window: where it is, its display and the displays (while
    /// floating windows are open), the Tab last focused in each window, and a wake-up for each
    /// floating window with changes to make. With none open its display is not looked up
    /// (GPUI lists every display to find it): [`Self::read_screens`] does, before a Tab floats.
    pub(crate) fn floating_main_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let screens = &mut self.windows.screens;
        let k = screens.units.per_pixel(window.scale_factor());
        let on = if self.windows.docks.is_empty() {
            screens.main.and_then(|(_, on, _)| on)
        } else {
            display_of(window, cx)
        };
        screens.main = Some((window.bounds().origin, on, k));
        if !self.windows.docks.is_empty()
            && screens.read_at.is_none_or(|t| t.elapsed() >= SCREENS_EVERY)
        {
            self.read_screens(window, cx);
        }
        self.note_last_focused();
        self.wake_floating_windows(cx);
    }

    /// The focused Tab is the one last focused in its window.
    fn note_last_focused(&mut self) {
        if let Some(f) = self.session.workspace.focused() {
            let w = self.window_showing(f);
            self.windows.last_focused.insert(w, f);
        }
    }

    /// The Shell changed while floating windows are open: what the main window's frame does
    /// with that (the panes' moves, the engine's Effects, the changes queued for each floating
    /// window) is done soon through the main window's handle, outside its frames. macOS draws
    /// no frames in a hidden window (covered, minimized, on another Space), so the main window
    /// may draw none while the user works in a floating one (#388 review B1; eframe keeps
    /// running its root window's update while it is hidden).
    pub(crate) fn settle_soon(&mut self, cx: &mut Context<Self>) {
        if self.windows.settle_queued || self.windows.docks.is_empty() {
            return;
        }
        let Some(main) = self.main_window else {
            return;
        };
        self.windows.settle_queued = true;
        let shell = cx.weak_entity();
        cx.defer(move |cx| {
            let Some(shell) = shell.upgrade() else {
                return;
            };
            shell.update(cx, |s, _| s.windows.settle_queued = false);
            let _ = main.update(cx, |_, window, cx| {
                shell.update(cx, |s, cx| s.settle_outside_frame(window, cx));
            });
        });
    }

    /// Floating window `window` draws a frame (#388 rebase review B1): while jobs run, it asks
    /// for the frames that pick up their results, as the main window does, and the job events
    /// are applied soon ([`Self::poll_soon`]), so a search run in it finishes and draws while
    /// the main window draws nothing.
    pub(crate) fn floating_jobs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.jobs_busy() && !self.jobs_slow() {
            return;
        }
        self.ask_job_frames(window, cx);
        self.poll_soon(cx);
    }

    /// Apply the engine's job events soon, through the main window's handle, outside its
    /// frames, unless they were applied less than [`JOBS_POLLED_EVERY`] ago, or a main window
    /// frame applies them first: the main window may draw no frames (hidden), and the events
    /// are applied once a tick.
    fn poll_soon(&mut self, cx: &mut Context<Self>) {
        if self.windows.poll_queued || self.catalogue.is_some() {
            return;
        }
        let Some(main) = self.main_window else {
            return;
        };
        let now = cx.background_executor().now();
        if self
            .jobs_polled_at
            .is_some_and(|at| now.saturating_duration_since(at) < JOBS_POLLED_EVERY)
        {
            return;
        }
        self.windows.poll_queued = true;
        let shell = cx.weak_entity();
        cx.defer(move |cx| {
            let Some(shell) = shell.upgrade() else {
                return;
            };
            let polled = main.update(cx, |_, window, cx| {
                shell.update(cx, |s, cx| s.poll_outside_frame(window, cx));
            });
            if polled.is_err() {
                shell.update(cx, |s, _| s.windows.poll_queued = false);
            }
        });
    }

    /// [`Self::poll_soon`]'s turn, in the main window: the job events applied (unless a main
    /// window frame has since), the Search Tabs' tools made, and every window drawn again.
    fn poll_outside_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.windows.poll_queued) {
            return;
        }
        let _other_jobs = self.poll_jobs_now(cx);
        self.sync_search_tools(None, window, cx);
        self.sync_settings_pages(None, window, cx);
        cx.notify();
    }

    /// What a frame of the main window does for the Workspace, in the main window but outside
    /// its frames: the panes' moves (a Link set led from a floating window) and the engine's
    /// Effects applied, and each floating window's queued changes made in that window.
    fn settle_outside_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.catalogue.is_some() || self.dock.is_none() {
            return;
        }
        let look = self.look(window, cx);
        self.apply_effects(window, cx);
        self.sync_panes(&look, cx);
        self.apply_effects(window, cx);
        self.sync_comparisons(&look, cx);
        self.note_last_focused();
        self.wake_floating_windows(cx);
    }

    /// Read the connected displays from GPUI, the main window's (`window`'s) first, and list
    /// them as screens (unless the app or a test told them). The main window's display is
    /// noted too, for its corner on the desktop.
    fn read_screens(&mut self, window: &Window, cx: &App) {
        let screens = &mut self.windows.screens;
        screens.read_at = Some(Instant::now());
        let on = display_of(window, cx);
        let k = screens.units.per_pixel(window.scale_factor());
        screens.main = Some((window.bounds().origin, on, k));
        screens.displays = read_displays(cx, on, screens.origins);
        if screens.told {
            return;
        }
        let zoom = theme::look(cx).zoom;
        screens.list = screens_of(
            &screens.displays,
            screens.units,
            window.scale_factor(),
            zoom,
        );
    }

    /// Floating windows with changes to make (a dock to build, changes queued) make them soon,
    /// in their own window but outside its frames (not inside the main window's frame): a
    /// hidden window draws no frames (#388 review B1). Then it draws, if it is shown.
    fn wake_floating_windows(&mut self, cx: &mut Context<Self>) {
        let shell = cx.weak_entity();
        for d in &self.windows.docks {
            let (Some(handle), Some(dock)) = (d.handle, d.dock.clone()) else {
                continue;
            };
            if !d.pending() {
                continue;
            }
            let (shell, id) = (shell.clone(), d.id);
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = shell.update(cx, |s, cx| s.floating_frame(id, &dock, window, cx));
                    window.refresh();
                });
            });
        }
    }

    /// Where a new floating window opens when no place is given: cascaded from the main
    /// window's corner, at the size its Tab's Panel had.
    fn new_window_place(&self, size: Option<(f32, f32)>, zoom: f32) -> WindowPlacement {
        let (w, h) = size.unwrap_or(DEFAULT_SIZE);
        let screens = &self.windows.screens;
        let (x, y, k) = screens.main_corner().unwrap_or((0.0, 0.0, 1.0));
        let step = CASCADE * (1 + self.windows.docks.len()) as f32 * k * zoom;
        let (x, y) = (x + step, y + step);
        WindowPlacement {
            x,
            y,
            width: w.max(MIN_WINDOW.0),
            height: h.max(MIN_WINDOW.1),
            screen: screens.at(x, y),
        }
    }

    /// The size, in egui points, of the Panel showing `tab` in the main window.
    fn panel_size(&self, tab: TabId, zoom: f32) -> Option<(f32, f32)> {
        let panel = self.session.workspace.panel_of(tab)?;
        let bounds = *self.panel_motion.drawn.borrow().get(&panel)?;
        let zoom = zoom.max(0.01);
        Some((
            f32::from(bounds.size.width) / zoom,
            f32::from(bounds.size.height) / zoom,
        ))
    }

    /// A new floating window `id`, to be opened at `placement` (put on a connected display),
    /// its dock built from the engine's arrangement in its first frame.
    fn add_floating(
        &mut self,
        id: WindowId,
        placement: Option<WindowPlacement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.read_screens(window, cx);
        let zoom = theme::look(cx).zoom;
        let place = placement.unwrap_or_else(|| self.new_window_place(None, zoom));
        let open_at = place.on_screen(&self.windows.screens.list);
        self.windows.next_serial += 1;
        let serial = self.windows.next_serial;
        self.windows.docks.push(FloatingDock {
            id,
            serial,
            handle: None,
            dock: None,
            map: DockMap::default(),
            open_at: Some(open_at),
            placement: Some(open_at),
            built: false,
            ops: Vec::new(),
            closed: false,
            title: String::new(),
        });
        let shell = cx.weak_entity();
        // Not inside this frame: a window draws its first frame as it opens.
        cx.defer(move |cx| open_floating_window(shell, id, serial, cx));
    }

    /// [`obs_engine::Effect::Float`]: Tab `tab` leaves the window it is in for new floating
    /// window `id`, as the one Tab of Panel `panel` there, at `placement` (else cascaded from
    /// the main window, at its Panel's size).
    pub(crate) fn float_tab(
        &mut self,
        tab: TabId,
        id: WindowId,
        placement: Option<WindowPlacement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let zoom = theme::look(cx).zoom;
        // Where the displays are now, for the main window's corner.
        self.read_screens(window, cx);
        let place = placement.unwrap_or_else(|| {
            let size = self.panel_size(tab, zoom);
            self.new_window_place(size, zoom)
        });
        // The window first, so the Tab is never shown nowhere when the Workspace is recorded.
        self.add_floating(id, Some(place), window, cx);
        self.remove_tab_view(tab, window, cx);
    }

    /// [`obs_engine::Effect::Dock`]: Tab `tab` leaves its floating window for a new Panel
    /// `panel` at the right of the main window.
    pub(crate) fn dock_tab(
        &mut self,
        tab: TabId,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_floating_view(tab);
        self.insert_tab(tab, Placement::right_of(panel, None), window, cx);
    }

    /// [`obs_engine::Effect::DockWindow`]: floating window `id` closes, its Panels moving, as
    /// they were, to the right of the main window (the engine has put them there).
    pub(crate) fn dock_floating(
        &mut self,
        id: WindowId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(i) = self.windows.docks.iter().position(|d| d.id == id) else {
            return;
        };
        let d = self.windows.docks.remove(i);
        self.dialog_keyboard.window_closed(d.id);
        close_window(&d, cx);
        // Its Panels get views in the main window; the main window's Tabs keep theirs.
        self.build_main_dock(true, window, cx);
    }

    /// The user closed floating window `id`: its Panels dock back into the main window.
    fn floating_closed_by_user(&mut self, id: WindowId, cx: &mut Context<Self>) {
        if let Some(d) = self.windows.docks.iter_mut().find(|d| d.id == id) {
            d.closed = true;
        }
        self.session.workspace.dock_window(id);
        cx.notify();
        self.settle_soon(cx);
    }

    /// Close every floating window (a Workspace rebuilt or reset replaces them).
    pub(crate) fn close_floating_windows(&mut self, cx: &mut Context<Self>) {
        for d in std::mem::take(&mut self.windows.docks) {
            self.dialog_keyboard.window_closed(d.id);
            close_window(&d, cx);
        }
    }

    /// The engine's floating windows (a restored Layout or Last session) open where they were.
    pub(crate) fn open_floating_from_engine(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let windows: Vec<(WindowId, Option<WindowPlacement>)> = self
            .session
            .workspace
            .floating
            .iter()
            .filter(|w| w.arrangement.is_some())
            .map(|w| (w.id, w.placement))
            .collect();
        for (id, placement) in windows {
            self.add_floating(id, placement, window, cx);
        }
    }

    /// The engine's Panels shown in floating windows: in their docks, or in the engine's
    /// arrangement of a window still to be built.
    pub(crate) fn floating_panels(&self) -> Vec<PanelId> {
        let ws = &self.session.workspace;
        let mut out: Vec<PanelId> = self
            .windows
            .docks
            .iter()
            .flat_map(|d| d.map.groups.values().copied())
            .collect();
        for w in &ws.floating {
            if let Some(a) = &w.arrangement {
                out.extend(a.panels().into_iter().map(|(p, _, _)| PanelId(p)));
            }
        }
        for d in &self.windows.docks {
            for op in &d.ops {
                if let DockOp::Insert(_, Placement::NewPanel { panel, .. }) = op {
                    out.push(*panel);
                }
            }
        }
        out
    }

    /// Whether some floating window shows what the engine must not be told yet: its dock is
    /// still to be built, or has changes queued for it.
    pub fn floating_pending(&self) -> bool {
        self.windows.docks.iter().any(FloatingDock::pending)
    }

    /// The floating window `placement` puts a new Tab in: the one holding the Panel it goes
    /// into or beside.
    fn window_for(&self, placement: &Placement) -> Option<usize> {
        let near = match placement {
            Placement::Panel(p) => Some(*p),
            Placement::NewPanel { beside, .. } => *beside,
        }?;
        let ws = &self.session.workspace;
        self.windows.docks.iter().position(|d| {
            d.map.groups.values().any(|p| *p == near)
                || ws.floating.iter().any(|w| {
                    w.id == d.id
                        && w.arrangement
                            .as_ref()
                            .is_some_and(|a| a.panels().iter().any(|(p, _, _)| *p == near.0))
                })
        })
    }

    /// [`obs_engine::Effect::Opened`] into a Panel of a floating window (or beside one): its
    /// window puts it there. False when the Tab goes into the main window.
    pub(crate) fn insert_floating(&mut self, tab: TabId, placement: Placement) -> bool {
        let Some(i) = self.window_for(&placement) else {
            return false;
        };
        self.windows.docks[i]
            .ops
            .push(DockOp::Insert(tab, placement));
        true
    }

    /// Show Tab `tab` in its floating window's Panel (`keyboard`: with the keyboard on its
    /// tab). False when it is in the main window.
    pub(crate) fn floating_show(&mut self, tab: TabId, keyboard: bool) -> bool {
        let Some(id) = self.window_showing(tab) else {
            return false;
        };
        if let Some(d) = self.windows.docks.iter_mut().find(|d| d.id == id) {
            d.ops.push(if keyboard {
                DockOp::KeyboardTo(tab)
            } else {
                DockOp::Show(tab)
            });
        }
        true
    }

    /// Give the keyboard to `focus`, a control of Tab `tab`, in the window showing the Tab:
    /// the main window's next frame, or the floating window's queued changes (as
    /// `Effect::Focus` shows a Tab there), so a pane in a floating window gets it back there.
    /// Queued once when asked twice in a row (a menu's Highlight asks, then its `annotate`).
    pub(crate) fn focus_after_in(&mut self, tab: TabId, focus: FocusHandle) {
        if let Some(id) = self.window_showing(tab)
            && let Some(d) = self.windows.docks.iter_mut().find(|d| d.id == id)
        {
            if !matches!(d.ops.last(), Some(DockOp::Focus(f)) if *f == focus) {
                d.ops.push(DockOp::Focus(focus));
            }
            return;
        }
        self.focus_after = Some(focus);
    }

    /// Take Tab `tab`'s view out of the floating window showing it. False when no floating
    /// window shows it.
    pub(crate) fn take_floating_view(&mut self, tab: TabId) -> bool {
        for d in &mut self.windows.docks {
            let before = d.ops.len();
            d.ops
                .retain(|op| !matches!(op, DockOp::Insert(t, _) if *t == tab));
            let queued = d.ops.len() != before;
            if let Some(view) = d.map.views.remove(&tab) {
                d.map.tabs.retain(|_, t| *t != tab);
                d.ops.push(DockOp::Remove(view));
                return true;
            }
            if queued {
                return true;
            }
        }
        false
    }

    /// What every floating window shows, for [`Shell::record_layout`]: each Panel's Tabs
    /// (added to `shown`).
    pub(crate) fn floating_shown(&mut self, shown: &mut Vec<(PanelId, Vec<TabId>)>, cx: &App) {
        let ws = &mut self.session.workspace;
        for d in &mut self.windows.docks {
            let Some(dock) = d.dock.clone() else {
                continue;
            };
            let dock = dock.read(cx);
            if let Some(tree) = dock.layout(DockPlacement::Center) {
                workspace::shown_groups(tree.root(), &mut d.map, ws, shown);
            }
        }
    }

    /// The engine's floating windows from the docks (their arrangements and places), for
    /// Layouts and the Last session. A window left with no Tabs closes.
    pub(crate) fn record_floating(&mut self, cx: &mut Context<Self>) {
        let live: Vec<TabId> = self.session.workspace.tabs().map(|t| t.id).collect();
        let mut kept = Vec::new();
        let mut windows = Vec::new();
        for mut d in std::mem::take(&mut self.windows.docks) {
            d.map.views.retain(|t, _| live.contains(t));
            d.map.tabs.retain(|_, t| live.contains(t));
            let arrangement = d.dock.as_ref().and_then(|dock| {
                let dock = dock.read(cx);
                let tree = dock.layout(DockPlacement::Center)?;
                d.map.remember_split_shares(tree.root());
                workspace::layout_node(tree.root(), &d.map)
            });
            match arrangement {
                Some(a) => {
                    windows.push(obs_engine::FloatingWindow {
                        id: d.id,
                        arrangement: Some(a),
                        placement: d.placement,
                    });
                    kept.push(d);
                }
                None => {
                    self.dialog_keyboard.window_closed(d.id);
                    close_window(&d, cx);
                }
            }
        }
        self.windows.docks = kept;
        self.session.workspace.floating = windows;
    }

    /// A Tab's drag started in the tab bar of window `from` (none: the main one).
    pub(crate) fn tab_drag_started(&mut self, tab: TabId, from: Option<WindowId>, cx: &App) {
        let zoom = theme::look(cx).zoom;
        let size = if from.is_none() {
            self.panel_size(tab, zoom)
        } else {
            None
        };
        // Where the displays are now, for where the pointer is on the desktop.
        self.windows.screens.read_displays(cx);
        self.windows.drag = Some(TabDrag {
            tab,
            from,
            at: None,
            size,
        });
    }

    /// Where the pointer is while a Tab is dragged in window `from`, or that the drag ended
    /// outside the window (`out`): the Tab floats where the pointer left. The only Tab of a
    /// floating window is not torn out again (it would make the same window again).
    fn tab_drag_moved(
        &mut self,
        from: Option<WindowId>,
        at: Point<Pixels>,
        out: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let units = self.windows.screens.units;
        let zoom = theme::look(cx).zoom;
        let k = units.per_pixel(window.scale_factor());
        let corner = self.windows.screens.corner_of(window, cx);
        let desktop = (
            (f32::from(corner.x) + f32::from(at.x)) * k,
            (f32::from(corner.y) + f32::from(at.y)) * k,
            k * zoom,
        );
        let Some(drag) = self.windows.drag.as_mut().filter(|d| d.from == from) else {
            return;
        };
        drag.at = Some(desktop);
        if !out {
            return;
        }
        let Some(drag) = self.windows.drag.take() else {
            return;
        };
        if let Some(w) = from
            && self.session.workspace.window_tabs(w).len() <= 1
        {
            return;
        }
        cx.stop_active_drag(window);
        let (w, h) = drag.size.unwrap_or(DEFAULT_SIZE);
        let place = drag.at.map(|(x, y, k_here)| {
            let screen = self.windows.screens.at(x, y);
            let k = screen.map_or(k_here, |s| s.units_per_point());
            WindowPlacement {
                // The pointer lands on the new window's title bar.
                x: x - w.min(160.0) / 2.0 * k,
                y: y - 12.0 * k,
                width: w.max(MIN_WINDOW.0),
                height: h.max(MIN_WINDOW.1),
                screen,
            }
        });
        self.session.workspace.float(drag.tab, place);
        cx.notify();
    }

    /// Watches the pointer while a Tab is dragged in window `from` (none: the main one): a
    /// drag released outside the window, or a pointer that leaves it while dragging, floats
    /// the Tab where the pointer left.
    pub(crate) fn drag_out_watcher(this: WeakEntity<Shell>, from: Option<WindowId>) -> AnyElement {
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let shell = this.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || !cx.has_active_drag() {
                        return;
                    }
                    let at = ev.position;
                    let _ = shell.update(cx, |s, cx| s.tab_drag_moved(from, at, false, window, cx));
                });
                let shell = this.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let inside = Bounds {
                        origin: Point::default(),
                        size: window.viewport_size(),
                    }
                    .contains(&ev.position);
                    let dragging = cx.has_active_drag();
                    let at = ev.position;
                    let _ = shell.update(cx, |s, cx| {
                        if dragging && !inside {
                            s.tab_drag_moved(from, at, true, window, cx);
                        }
                        s.windows.drag = None;
                    });
                });
                let shell = this.clone();
                window.on_mouse_event(move |ev: &MouseExitEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || !cx.has_active_drag() {
                        return;
                    }
                    let at = ev.position;
                    let _ = shell.update(cx, |s, cx| s.tab_drag_moved(from, at, true, window, cx));
                });
            },
        )
        .absolute()
        .size(px(0.0))
        .into_any_element()
    }

    /// Floating window `id`'s frame, in that window: its dock built or changed, where it is
    /// now, and its title.
    fn floating_frame(
        &mut self,
        id: WindowId,
        dock: &Entity<DockArea>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(i) = self.windows.docks.iter().position(|d| d.id == id) else {
            return;
        };
        let d = &mut self.windows.docks[i];
        d.handle = Some(window.window_handle());
        if d.dock.is_none() {
            d.dock = Some(dock.clone());
        }
        let mut changed = false;
        if !d.built {
            self.build_floating_dock(i, dock, window, cx);
            changed = true;
        }
        let ops = std::mem::take(&mut self.windows.docks[i].ops);
        changed |= !ops.is_empty();
        let shell = cx.weak_entity();
        for op in ops {
            let d = &mut self.windows.docks[i];
            match op {
                DockOp::Insert(tab, placement) => {
                    if d.map.views.contains_key(&tab) {
                        show_in(dock, &d.map, tab, window, cx);
                        continue;
                    }
                    let view = cx.new(|cx| TabView::new(shell.clone(), tab, window, cx));
                    workspace::insert_view(dock, &mut d.map, tab, view, placement, window, cx);
                }
                DockOp::Remove(view) => {
                    dock.update(cx, |dock, cx| dock.remove_panel(view, window, cx));
                }
                DockOp::Show(tab) => show_in(dock, &d.map, tab, window, cx),
                DockOp::KeyboardTo(tab) => {
                    show_in(dock, &d.map, tab, window, cx);
                    if let Some(view) = d.map.views.get(&tab) {
                        let button = view.read(cx).tab_button.clone();
                        window.focus(&button, cx);
                    }
                    window.activate_window();
                }
                DockOp::Focus(focus) => window.focus(&focus, cx),
            }
        }
        // Where it is now, in desktop units (the engine's copy too, for a Layout saved now).
        let before = self.windows.docks[i].placement;
        let zoom = theme::look(cx).zoom;
        let screens = &self.windows.screens;
        let placement = placement_of(
            screens.corner_of(window, cx),
            window.viewport_size(),
            window.scale_factor(),
            zoom,
            screens.units,
            &screens.list,
        );
        self.windows.docks[i].placement = Some(placement);
        if let Some(w) = self
            .session
            .workspace
            .floating
            .iter_mut()
            .find(|w| w.id == id)
        {
            w.placement = Some(placement);
        }
        // Its Search Tabs' Tools and Settings pages, made with this window (#388 rebase review
        // B2).
        self.sync_search_tools(Some(id), window, cx);
        self.sync_settings_pages(Some(id), window, cx);
        let title = self.floating_title(id);
        let d = &mut self.windows.docks[i];
        if d.title != title {
            window.set_window_title(&title);
            d.title = title;
        }
        if changed {
            self.record_layout(cx);
            cx.notify();
        } else if before != Some(placement) {
            // Moved or resized: saved too (#388 review B3).
            self.save_places_soon(cx);
        }
    }

    /// A floating window moved or resized: the Last session is written now, or, when a place
    /// was saved less than a second ago, when the second is up (the egui Shell saves at most
    /// once a second).
    fn save_places_soon(&mut self, cx: &mut Context<Self>) {
        if !self.save_session || self.windows.places_save_queued {
            return;
        }
        let now = cx.background_executor().now();
        let wait = self.windows.places_saved_at.map_or(Duration::ZERO, |at| {
            PLACES_SAVED_EVERY.saturating_sub(now.saturating_duration_since(at))
        });
        if wait.is_zero() {
            self.windows.places_saved_at = Some(now);
            self.save_last_session(cx);
            return;
        }
        self.windows.places_save_queued = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |s, cx| {
                s.windows.places_save_queued = false;
                s.windows.places_saved_at = Some(cx.background_executor().now());
                s.save_last_session(cx);
            });
        })
        .detach();
    }

    /// Build floating window `i`'s dock from the engine's arrangement of it, with a view for
    /// each of its Tabs made in its window.
    fn build_floating_dock(
        &mut self,
        i: usize,
        dock: &Entity<DockArea>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.windows.docks[i].id;
        let arrangement: Option<LayoutNode> = self
            .session
            .workspace
            .floating
            .iter()
            .find(|w| w.id == id)
            .and_then(|w| w.arrangement.clone());
        let ws = &self.session.workspace;
        // Every Tab of its Panels, as the engine has them (a Tab opened there since).
        let mine: Vec<u64> = arrangement
            .as_ref()
            .map(|a| a.panels().into_iter().map(|(p, _, _)| p).collect())
            .unwrap_or_default();
        let panels: Vec<(PanelId, Vec<TabId>, Option<TabId>)> = ws
            .panels()
            .filter(|(p, _)| mine.contains(&p.0))
            .map(|(p, tabs)| (p, tabs.to_vec(), ws.active_in(p)))
            .collect();
        let arrangement = workspace::with_every_tab(arrangement, &panels);
        let tabs: Vec<TabId> = arrangement
            .as_ref()
            .map(|a| {
                a.panels()
                    .into_iter()
                    .flat_map(|(_, t, _)| t)
                    .map(TabId)
                    .filter(|t| ws.tab(*t).is_some())
                    .collect()
            })
            .unwrap_or_default();
        let shell = cx.weak_entity();
        let mut map = DockMap::default();
        for t in tabs {
            if !self.panes.contains_key(&t) {
                self.load_pane(t, cx);
            }
            let view = cx.new(|cx| TabView::new(shell.clone(), t, window, cx));
            map.tabs
                .insert(gpui_kit::base::dock::PanelId::from(view.entity_id()), t);
            map.views.insert(t, view);
        }
        let viewport = window.viewport_size();
        let extent = (f32::from(viewport.width), f32::from(viewport.height));
        let mut placed = std::collections::HashSet::new();
        let views = &map.views;
        let layout = arrangement.and_then(|a| {
            workspace::dock_layout(
                &a,
                &mut |t| {
                    if !placed.insert(t) {
                        return None;
                    }
                    views
                        .get(&t)
                        .map(|v| std::sync::Arc::new(v.clone()) as std::sync::Arc<dyn PanelView>)
                },
                extent,
                cx,
            )
        });
        let (layout, shape) = layout.unzip();
        dock.update(cx, |d, cx| {
            d.set_center(layout.unwrap_or_else(DockLayout::h_split), window, cx);
        });
        if let Some(shape) = shape
            && let Some(tree) = dock.read(cx).layout(DockPlacement::Center)
        {
            map.restore_split_shares(tree.root(), &shape);
        }
        let groups = dock
            .read(cx)
            .layout(DockPlacement::Center)
            .map(|t| workspace::groups_below(t.root()))
            .unwrap_or_default();
        for (node, panels, _) in groups {
            let engine = panels
                .first()
                .and_then(|p| map.tabs.get(p))
                .and_then(|t| self.session.workspace.panel_of(*t));
            if let Some(p) = engine {
                map.groups.insert(node, p);
            }
        }
        if let Some(f) = self.session.workspace.focused()
            && map.views.contains_key(&f)
        {
            show_in(dock, &map, f, window, cx);
        }
        let d = &mut self.windows.docks[i];
        d.map = map;
        d.built = true;
    }

    /// The overlays floating window `id` draws over its dock: the mark over the Drop target
    /// of a drag across its Panels (#216), its + menu, the Tab switcher opened in it, and the
    /// right-click menu, reference preview, Footnote popover, selection toolbar and Note
    /// preview of one of its Tabs. `root` is the window's own focus.
    fn floating_overlays(
        &mut self,
        id: WindowId,
        root: &FocusHandle,
        look: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        // Where what is dragged across this window's Panels would land (#216).
        out.extend(self.workspace_drop_mark(Some(id), look, cx));
        let here = |s: &Self, tab: TabId| s.window_showing(tab) == Some(id);
        if (self.footnotes.shown()).is_some_and(|(tab, _)| here(self, tab)) {
            out.extend(self.footnote_popover(look, window, cx));
        }
        if self
            .reference_preview
            .as_ref()
            .is_some_and(|p| here(self, p.tab))
        {
            out.extend(self.reference_preview_popover(look, window, cx));
        }
        if self
            .context_menu
            .as_ref()
            .is_some_and(|m| here(self, m.tab))
        {
            out.extend(self.context_menu_overlay(look, window, cx));
        }
        // The Tab switcher opened here, over its Panel (#215, #481).
        out.extend(self.tab_switcher_overlay(Some(id), look, window, cx));
        // The selection toolbar and the Note preview of its Tabs (#382).
        out.extend(self.annotation_overlays(Some(id), look, cx));
        // Its Tabs' popup Note editor and Move Note box (#395).
        out.extend(self.note_overlays(Some(id), look, window, cx));
        // A dialog that closed here gives the keyboard back (#432), to where it was when that
        // is still drawn in this window (else to the window), as the main window's
        // `give_keyboard_back`.
        for back in (self.dialog_keyboard).closed(Some(id), Some(root), window, cx) {
            match back {
                Some(b) if root.contains(&b, window) => b.focus(window, cx),
                _ => window.blur(cx),
            }
        }
        out
    }
}

/// Show Tab `tab` in `dock` (its group's active tab).
fn show_in(dock: &Entity<DockArea>, map: &DockMap, tab: TabId, window: &mut Window, cx: &mut App) {
    if let Some(id) = map.dock_panel(tab) {
        dock.update(cx, |d, cx| d.select_panel(id, window, cx));
    }
}

/// Close floating window `d`'s GPUI window (after this frame), unless the user closed it.
fn close_window(d: &FloatingDock, cx: &mut App) {
    if d.closed {
        return;
    }
    if let Some(handle) = d.handle {
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        });
    }
}

/// Open floating window `id`'s GPUI window (the `serial`th asked for), where its dock says.
/// If it cannot open, its Panels dock back into the main window.
fn open_floating_window(shell: WeakEntity<Shell>, id: WindowId, serial: u64, cx: &mut App) {
    let Some(entity) = shell.upgrade() else {
        return;
    };
    let (bounds, display_id, title) = {
        let s = entity.read(cx);
        let Some(d) = s
            .windows
            .docks
            .iter()
            .find(|d| d.id == id && d.serial == serial && d.handle.is_none())
        else {
            return;
        };
        let zoom = theme::look(cx).zoom;
        let screens = &s.windows.screens;
        let fallback = screens.main_per_pixel();
        // On the display holding its corner, at the corner GPUI takes there (#388 review B2).
        let mut display_id = None;
        let bounds = d.open_at.map(|p| {
            let mut b = bounds_of(&p, zoom, fallback);
            let (display, corner) = screens.origins.to_open(b.origin, &screens.displays);
            b.origin = corner;
            display_id = display.map(gpui_kit::DisplayId::from);
            b
        });
        (bounds, display_id, s.floating_title(id))
    };
    let options = floating_window_options(
        bounds,
        display_id,
        title,
        crate::menu_bar::UNIFIED_TITLE_BAR,
    );
    // In gpui-base's Root, as the main window: its Tab order, popovers and copy.
    let opened = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| FloatingView::new(shell.clone(), id, serial, window, cx))
    });
    // Its dock is built now, whether or not the window draws (#388 review B1).
    entity.update(cx, |s, cx| s.wake_floating_windows(cx));
    if let Err(e) = opened {
        log::warn!("floating window {}: {e}", id.0);
        entity.update(cx, |s, cx| {
            if let Some(d) = s.windows.docks.iter_mut().find(|d| d.id == id) {
                d.closed = true;
            }
            s.session.workspace.dock_window(id);
            cx.notify();
        });
    }
}

/// A floating window's options: at `bounds` on display `display_id` (the system's choice when
/// `None`), titled `title`. With `unified` (macOS, #297) its top tab bars are its title bar, as
/// the main window's menu bar is: the system draws only the traffic lights, at the left of the
/// window's top row and centred on the system's title bar height, over the window's content;
/// the title is kept (for the Window menu, Mission Control and VoiceOver) but not shown. The
/// app moves the window itself, from the room its top tab bar leaves the traffic lights
/// (`Shell::title_bar_room`), so AppKit drags nothing else there: a Tab's tab in that row is
/// dragged as a Tab (#432).
pub fn floating_window_options(
    bounds: Option<Bounds<Pixels>>,
    display_id: Option<gpui_kit::DisplayId>,
    title: String,
    unified: bool,
) -> WindowOptions {
    WindowOptions {
        window_bounds: bounds.map(WindowBounds::Windowed),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: unified,
            traffic_light_position: unified
                .then(|| crate::menu_bar::traffic_light_position(tokens::size::TITLE_BAR)),
        }),
        app_owns_titlebar_drag: unified,
        display_id,
        window_min_size: Some(size(px(MIN_WINDOW.0), px(MIN_WINDOW.1))),
        ..Default::default()
    }
}

impl Shell {
    /// macOS (#297): the room a floating window's top tab bar of dock group `node` leaves the
    /// traffic lights at its start, as the window's title bar (egui's `tab_bar_left_ui`): from
    /// where the bar starts to past the lights, when the bar, as laid out in the last frame,
    /// starts left of their right edge and reaches into the system's title bar height. None
    /// in the main window, in full screen (no traffic lights there) and where the system draws
    /// its own title bar.
    pub(crate) fn title_bar_room(
        &self,
        in_window: Option<WindowId>,
        node: NodeId,
        window: &Window,
        look: &Look,
    ) -> Option<f32> {
        in_window?;
        if !self.unified_title_bar || window.is_fullscreen() {
            return None;
        }
        // The Panel's slot holds its frame's margin and border, then the tab bar.
        let slot = self.separators.slot(in_window, node)?;
        let inset = look.pt(space::XXS) + tokens::stroke::HAIR;
        let (left, top) = (slot.left().as_f32() + inset, slot.top().as_f32() + inset);
        let lights = tokens::size::TRAFFIC_LIGHTS;
        (left < lights && top < tokens::size::TITLE_BAR).then_some(lights - left)
    }

    /// macOS (#297): the room above a floating window's dock that centres its top tab bars on
    /// the traffic lights, as near as they fit (egui's floating window margin); elsewhere and
    /// in full screen, the window's usual margin.
    pub(crate) fn floating_top_margin(&self, window: &Window, look: &Look) -> f32 {
        if !self.unified_title_bar || window.is_fullscreen() {
            return look.pt(space::XS);
        }
        // The tab bar's middle under the frame's margin and border.
        let middle = look.pt(space::XXS) + tokens::stroke::HAIR + look.pt(tokens::size::ROW) / 2.0;
        (tokens::size::TITLE_BAR / 2.0 - middle).max(0.0).round()
    }
}

/// A floating window's root view: its dock, drawn by the one Shell's code for its Tabs.
pub struct FloatingView {
    shell: WeakEntity<Shell>,
    id: WindowId,
    dock: Entity<DockArea>,
    /// The window's own keyboard focus, held when no control has it, so shortcuts typed in it
    /// still run.
    focus: FocusHandle,
    /// What had the keyboard and was drawn in the frame before the last (the Shell's
    /// `drop_stale_focus`, #398).
    focus_drawn: Option<FocusHandle>,
}

impl FloatingView {
    fn new(
        shell: WeakEntity<Shell>,
        id: WindowId,
        serial: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let skin = WorkspaceSkin {
            shell: shell.clone(),
            window: Some(id),
        };
        let dock = cx.new(|cx| {
            DockArea::new(format!("floating-{}", id.0), None, window, cx)
                .with_renderer(Rc::new(skin))
        });
        let s = shell.clone();
        cx.subscribe(&dock, move |_, _, event, cx| {
            if let DockEvent::LayoutChanged = event {
                let _ = s.update(cx, |s, cx| {
                    s.record_layout(cx);
                    cx.notify();
                });
            }
        })
        .detach();
        // It moves or resizes: where it is is noted in its next frame.
        cx.observe_window_bounds(window, |_, _, cx| cx.notify())
            .detach();
        let s = shell.clone();
        cx.observe_window_activation(window, move |_, window, cx| {
            if window.is_window_active() {
                let _ = s.update(cx, |s, cx| s.window_gained_keyboard(Some(id), window, cx));
            } else {
                // The Tab switcher opened here closes as the window loses the keyboard (#215).
                let _ = s.update(cx, |s, cx| s.tab_switcher_window_left(Some(id), cx));
            }
        })
        .detach();
        let s = shell.clone();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = s.update(cx, |s, cx| s.floating_closed_by_user(id, cx));
            true
        });
        // What the Shell changes, this window shows; and what it asks of the windows is done
        // even while the main window draws nothing (#388 review B1).
        if let Some(e) = shell.upgrade() {
            cx.observe(&e, |_, shell, cx| {
                cx.notify();
                shell.update(cx, |s, cx| s.settle_soon(cx));
            })
            .detach();
            // The window and its dock, known to the Shell before its first frame.
            let handle = window.window_handle();
            e.update(cx, |s, _| {
                if let Some(d) = s
                    .windows
                    .docks
                    .iter_mut()
                    .find(|d| d.id == id && d.serial == serial)
                {
                    d.handle = Some(handle);
                    d.dock = Some(dock.clone());
                }
            });
        }
        Self {
            shell,
            id,
            dock,
            focus: cx.focus_handle(),
            focus_drawn: None,
        }
    }
}

impl Render for FloatingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        // The keyboard in a control the last frame no longer drew goes to the window, as in
        // the main window (`Shell::drop_stale_focus`, #398).
        if let Some(f) = window.focused(cx)
            && self.focus_drawn.as_ref() == Some(&f)
            && !self.focus.contains_focused(window, cx)
        {
            window.blur(cx);
        }
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        self.focus_drawn = window
            .focused(cx)
            .filter(|_| self.focus.contains_focused(window, cx));
        let look = theme::look(cx);
        let ch = look.chrome;
        let id = self.id;
        let dock = self.dock.clone();
        let root = self.focus.clone();
        let (separators, overlays, top) = shell.update(cx, |s, cx| {
            s.floating_frame(id, &dock, window, cx);
            s.keys_frame(window);
            s.footnotes_frame(Some(id), window, cx);
            s.contents_frame(Some(id), window, cx);
            s.notes_frame(Some(id), cx);
            s.release_hidden_card_editor(window, cx);
            s.library_frame(Some(id), &look, window, cx);
            s.floating_jobs(window, cx);
            // The Panel separators from the keyboard (#398).
            let separators = s.separators.elements(Some(id), &dock, &look, cx);
            (
                separators,
                s.floating_overlays(id, &root, &look, window, cx),
                s.floating_top_margin(window, &look),
            )
        });
        let watcher = Shell::drag_out_watcher(self.shell.clone(), Some(id));
        let (capture, keys, modifiers) =
            (self.shell.clone(), self.shell.clone(), self.shell.clone());
        div()
            .id(("floating-window", id.0))
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .capture_key_down(move |ev, window, cx| {
                let _ = capture.update(cx, |s, cx| s.capture_key_down(Some(id), ev, window, cx));
            })
            .on_key_down(move |ev, window, cx| {
                let _ = keys.update(cx, |s, cx| s.key_down_in(Some(id), ev, window, cx));
            })
            .on_modifiers_changed(move |ev, _, cx| {
                let _ = modifiers.update(cx, |s, cx| s.modifiers_changed(ev, cx));
            })
            .flex()
            .flex_col()
            .bg(tokens::rgba(ch.shell))
            .font_family(look.interface_family.clone())
            .font_weight(look.interface_weight)
            .text_size(px(look.pt(tokens::text::BODY)))
            .text_color(tokens::rgba(ch.ink))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .p(px(look.pt(space::XS)))
                    .pt(px(top))
                    .child(dock),
            )
            .children(separators)
            .children(overlays)
            .child(watcher)
            .into_any_element()
    }
}
