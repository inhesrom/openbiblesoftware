//! The Factbook, Atlas and Timeline tests' driver (#392): a window over a Library of the egui
//! tests' People & places fixtures, commands, frames with the jobs stepped, and what the last
//! frame showed (its texts, its controls, and what a map drew).

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta, TestAppContext,
    point, px, size,
};
use obs_engine::{JobMode, Library, TabId, TabKind};
use obs_model::Key;
use obs_scripture::Verse;
use obs_ui_gpui::Shell;
use serde_json::json;

use super::Driver as _;

pub struct Open {
    pub handle: AnyWindowHandle,
    pub shell: Entity<Shell>,
    pub lab: super::Lab,
}

/// A window `width` points wide over `session`, its Library in `lab`, with an empty
/// Workspace; motion reduced.
pub fn open_session_sized(
    cx: &mut TestAppContext,
    mut session: obs_engine::Session,
    lab: super::Lab,
    width: f32,
) -> Open {
    session.appearance.reduce_motion = true;
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(obs_ui_gpui::tokens::WINDOW_HEIGHT)),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    let o = Open { handle, shell, lab };
    frames(cx, &o, 2);
    o
}

/// [`open_session_sized`] at the default width.
pub fn open_session(
    cx: &mut TestAppContext,
    session: obs_engine::Session,
    lab: super::Lab,
) -> Open {
    open_session_sized(cx, session, lab, obs_ui_gpui::tokens::WINDOW_WIDTH)
}

/// `session` with only `resources` in its Library, in the order a Library adds them (the egui
/// `write_library` and `scan`).
pub fn only(
    session: &mut obs_engine::Session,
    lab: &super::Lab,
    resources: &[obs_model::Resource],
) {
    only_in(session, lab, "only", resources);
}

/// [`only`], the Library in `lab`'s folder `folder` (a second Library in one test).
pub fn only_in(
    session: &mut obs_engine::Session,
    lab: &super::Lab,
    folder: &str,
    resources: &[obs_model::Resource],
) {
    let dir = lab.root.join(folder);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    session.library = Library::new();
    session.library.set_directory(dir.clone());
    for r in resources {
        let path = dir.join(format!("{}.obr", r.manifest.resource_id));
        obs_store::write_obr(r, &path).unwrap();
        session.library.add_file(&path).unwrap();
    }
}

/// A window over a Library of only `resources`, jobs as `mode` says, in the default layout
/// (the egui harnesses' `reset_layout`).
pub fn setup_with(
    cx: &mut TestAppContext,
    name: &str,
    resources: &[obs_model::Resource],
    mode: JobMode,
) -> Open {
    let (mut session, lab) = super::session_with(name, mode);
    only(&mut session, &lab, resources);
    let o = open_session(cx, session, lab);
    run(cx, &o, "layout.reset", json!({}));
    o
}

pub fn close(cx: &mut TestAppContext, o: Open) {
    let Open { handle, shell, lab } = o;
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(lab);
}

pub fn frames(cx: &mut TestAppContext, o: &Open, k: usize) {
    for _ in 0..k {
        cx.run_until_parked();
        cx.update_window(o.handle, |_, window, cx| window.frame(cx))
            .unwrap();
    }
}

/// Run command `id`; its result (it must not fail).
pub fn run(
    cx: &mut TestAppContext,
    o: &Open,
    id: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    let out = o.shell.update(cx, |s, cx| {
        let out = s.run(id, &params);
        cx.notify();
        out
    });
    frames(cx, o, 2);
    out.unwrap_or_else(|| panic!("{id} {params}"))
}

/// Run command `id` that opens a Tab; the Tab.
pub fn open_tab(cx: &mut TestAppContext, o: &Open, id: &str, params: serde_json::Value) -> TabId {
    TabId(run(cx, o, id, params)["tab"].as_u64().unwrap())
}

/// One step of the jobs (inline unless threaded) and a frame, with time for the workers.
pub fn step(cx: &mut TestAppContext, o: &Open) {
    o.shell.read_with(cx, |s, _| s.session().jobs().pump(16));
    cx.executor().advance_clock(Duration::from_millis(16));
    frames(cx, o, 1);
    std::thread::sleep(Duration::from_millis(2));
}

/// Steps until `done` (the egui `until`).
pub fn until(
    cx: &mut TestAppContext,
    o: &Open,
    what: &str,
    done: impl Fn(&mut TestAppContext, &Open) -> bool,
) {
    for _ in 0..600 {
        if done(cx, o) {
            return;
        }
        step(cx, o);
    }
    panic!("never saw {what}: {:?}", texts(cx, o));
}

/// Steps until the jobs and the workers have nothing left (the egui `settle`).
pub fn settle(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..60 {
        step(cx, o);
    }
}

/// A text the last frame showed in view, and where.
#[derive(Debug, Clone)]
pub struct Shown {
    pub text: String,
    pub bounds: Bounds<Pixels>,
    /// The ids of the elements it is in, as debug text.
    pub path: String,
}

impl Shown {
    /// Whether it is in Tab `tab`'s view.
    pub fn in_tab(&self, tab: TabId) -> bool {
        self.path.contains(&format!("\"tab-view\", {})", tab.0))
    }
}

pub fn shown(cx: &mut TestAppContext, o: &Open) -> Vec<Shown> {
    cx.run_until_parked();
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        gpui_base::test_support::texts(window)
            .into_iter()
            .filter(|t| t.visible())
            .map(|t| Shown {
                text: t.text().to_string(),
                bounds: t.bounds(),
                path: format!("{:?}", t.path()),
            })
            .collect()
    })
    .unwrap()
}

/// The texts drawn in Tab `tab`'s view past `edge`, the right of what fills the Panel (the
/// egui narrow Panels' `spills`).
pub fn spills(cx: &mut TestAppContext, o: &Open, tab: TabId, edge: Pixels) -> Vec<String> {
    shown(cx, o)
        .into_iter()
        .filter(|s| s.in_tab(tab) && s.bounds.right() > edge + px(0.5))
        .map(|s| format!("{:?} by {:.0}", s.text, (s.bounds.right() - edge).as_f32()))
        .collect()
}

pub fn texts(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    shown(cx, o).into_iter().map(|s| s.text).collect()
}

pub fn has_text(cx: &mut TestAppContext, o: &Open, text: &str) -> bool {
    texts(cx, o).iter().any(|t| t == text)
}

/// Every place `text` shows inside Tab `tab`'s view, top to bottom.
pub fn all_in(cx: &mut TestAppContext, o: &Open, tab: TabId, text: &str) -> Vec<Bounds<Pixels>> {
    let mut found: Vec<Bounds<Pixels>> = shown(cx, o)
        .into_iter()
        .filter(|s| s.text == text && s.in_tab(tab))
        .map(|s| s.bounds)
        .collect();
    found.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
    found
}

pub fn find_in(
    cx: &mut TestAppContext,
    o: &Open,
    tab: TabId,
    text: &str,
) -> Option<Bounds<Pixels>> {
    all_in(cx, o, tab, text).into_iter().next()
}

/// The controls the last frame showed (inside the window and their clips): each one's label,
/// where, and its path.
pub fn controls(cx: &mut TestAppContext, o: &Open) -> Vec<(String, Bounds<Pixels>, String)> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .filter(|e| e.visible())
            .filter_map(|e| {
                Some((
                    e.label()?.to_string(),
                    e.bounds(),
                    format!("{:?}", e.path()),
                ))
            })
            .collect()
    })
    .unwrap()
}

/// Where control `label` is drawn in Tab `tab`'s view.
pub fn control_in(
    cx: &mut TestAppContext,
    o: &Open,
    tab: TabId,
    label: &str,
) -> Option<Bounds<Pixels>> {
    let mine = format!("\"tab-view\", {})", tab.0);
    controls(cx, o)
        .into_iter()
        .find(|(l, _, path)| l == label && path.contains(&mine))
        .map(|(_, b, _)| b)
}

pub fn has_label(cx: &mut TestAppContext, o: &Open, label: &str) -> bool {
    controls(cx, o).iter().any(|(l, ..)| l == label)
}

/// The label of the control that has the keyboard.
pub fn focused_label(cx: &mut TestAppContext, o: &Open) -> Option<(String, Bounds<Pixels>)> {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .filter(|e| e.focused() == Some(true))
            .find_map(|e| Some((e.label()?.to_string(), e.bounds())))
    })
    .unwrap()
}

pub fn click_at(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>, modifiers: Modifiers) {
    cx.update_window(o.handle, |_, window, cx| {
        for e in [
            MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers,
            }
            .to_platform_input(),
            MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
        ] {
            window.dispatch_event(e, cx);
            window.frame(cx);
        }
    })
    .unwrap();
    frames(cx, o, 2);
}

pub fn click_label(cx: &mut TestAppContext, o: &Open, label: &str) {
    cx.update_window(o.handle, |_, window, cx| window.click_label(label, cx))
        .unwrap();
    frames(cx, o, 2);
}

pub fn press(cx: &mut TestAppContext, o: &Open, key: &str) {
    cx.update_window(o.handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    frames(cx, o, 3);
}

pub fn type_text(cx: &mut TestAppContext, o: &Open, text: &str) {
    cx.update_window(o.handle, |_, window, cx| window.type_text(text, cx))
        .unwrap();
    frames(cx, o, 2);
}

/// A wheel or trackpad scroll of `delta` at `at` (positive y: up, a zoom in).
pub fn wheel(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>, delta: ScrollDelta) {
    cx.update_window(o.handle, |_, window, cx| {
        window.dispatch_event(
            MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers: Modifiers::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            gpui_kit::ScrollEvent {
                position: at,
                delta,
                modifiers: Modifiers::default(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: Default::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    frames(cx, o, 2);
}

/// A wheel step of `dy` points down the content at `at`.
pub fn wheel_down(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>, dy: f32) {
    wheel(cx, o, at, ScrollDelta::Pixels(point(px(0.0), px(-dy))));
}

/// Drag from `from` to `to`, in steps, the button held.
pub fn drag(cx: &mut TestAppContext, o: &Open, from: Point<Pixels>, to: Point<Pixels>) {
    let steps: Vec<Point<Pixels>> = (1..=8)
        .map(|k| {
            let t = k as f32 / 8.0;
            point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t)
        })
        .collect();
    drag_through(cx, o, from, &steps);
}

/// Press at `from`, move through each of `steps` (a frame after each), the button held, and
/// release at the last.
pub fn drag_through(
    cx: &mut TestAppContext,
    o: &Open,
    from: Point<Pixels>,
    steps: &[Point<Pixels>],
) {
    let to = steps.last().copied().unwrap_or(from);
    cx.update_window(o.handle, |_, window, cx| {
        window.pointer_move(from, cx);
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: from,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
        for &p in steps {
            window.dispatch_event(
                MouseMoveEvent {
                    position: p,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::default(),
                }
                .to_platform_input(),
                cx,
            );
            window.frame(cx);
        }
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: to,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    frames(cx, o, 2);
}

pub fn focused(cx: &mut TestAppContext, o: &Open) -> Option<TabId> {
    o.shell
        .read_with(cx, |s, _| s.session().workspace.focused())
}

pub fn kind_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<TabKind> {
    o.shell.read_with(cx, |s, _| {
        s.session().workspace.tab(tab).map(|t| t.kind.clone())
    })
}

pub fn focused_kind(cx: &mut TestAppContext, o: &Open) -> Option<TabKind> {
    let tab = focused(cx, o)?;
    kind_of(cx, o, tab)
}

pub fn key_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<Key> {
    o.shell.read_with(cx, |s, _| {
        (s.session().workspace.tab(tab)).and_then(|t| t.entry_history.current())
    })
}

pub fn verse_of(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<Verse> {
    o.shell.read_with(cx, |s, _| {
        (s.session().workspace.tab(tab)).and_then(|t| t.history.current())
    })
}

pub fn tab_of(cx: &mut TestAppContext, o: &Open, kind: &TabKind) -> Option<TabId> {
    o.shell.read_with(cx, |s, _| {
        (s.session().workspace.tabs())
            .filter(|t| &t.kind == kind)
            .map(|t| t.id)
            .max()
    })
}

pub fn count_of(cx: &mut TestAppContext, o: &Open, kind: &TabKind) -> usize {
    o.shell.read_with(cx, |s, _| {
        (s.session().workspace.tabs())
            .filter(|t| &t.kind == kind)
            .count()
    })
}

/// Press Tab until the element labelled `label` has the keyboard.
pub fn tab_to(cx: &mut TestAppContext, o: &Open, label: &str) {
    let mut seen = Vec::new();
    for _ in 0..400 {
        let now = focused_label(cx, o);
        if now.as_ref().is_some_and(|(l, _)| l == label) {
            return;
        }
        seen.push(now.map(|(l, _)| l).unwrap_or_default());
        cx.update_window(o.handle, |_, window, cx| window.press("tab", cx))
            .unwrap();
        cx.run_until_parked();
    }
    panic!("Tab never reached {label:?}; it went through {seen:?}");
}

/// Ctrl+L (Cmd+L), `text`, Enter: the Command box runs its best suggestion.
pub fn command(cx: &mut TestAppContext, o: &Open, text: &str) {
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window.press("secondary-l", cx);
        window.type_text(text, cx);
        window.press("enter", cx);
    })
    .unwrap();
    settle(cx, o);
}

/// Ctrl+W (Cmd+W) closes the focused Tab, of `kind`.
pub fn close_tab(cx: &mut TestAppContext, o: &Open, kind: &TabKind) {
    assert_eq!(focused_kind(cx, o).as_ref(), Some(kind));
    let before = count_of(cx, o, kind);
    press(cx, o, "secondary-w");
    settle(cx, o);
    assert_eq!(
        count_of(cx, o, kind),
        before - 1,
        "Ctrl+W left {kind:?} open"
    );
}

/// Only the frames GPUI itself schedules (no forced redraw): those the window asked for with
/// `request_animation_frame`, one at a time, until it asks for none. How many there were, or
/// `None` if it kept asking.
pub fn scheduled_frames(cx: &mut TestAppContext, o: &Open) -> Option<usize> {
    for n in 0..600 {
        cx.run_until_parked();
        let asked = cx
            .update_window(o.handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        if asked == 0 {
            return Some(n);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    None
}

/// What Atlas Tab `tab`'s map drew in the last frame.
pub fn atlas_drawn(cx: &mut TestAppContext, o: &Open, tab: TabId) -> obs_ui_gpui::map::MapDrawn {
    frames(cx, o, 1);
    o.shell.read_with(cx, |s, _| {
        s.atlas_ui(tab)
            .map(|ui| ui.map().drawn.clone())
            .unwrap_or_default()
    })
}

/// What Factbook Tab `tab`'s Map drew in the last frame.
pub fn factbook_drawn(cx: &mut TestAppContext, o: &Open, tab: TabId) -> obs_ui_gpui::map::MapDrawn {
    frames(cx, o, 1);
    o.shell
        .read_with(cx, |s, _| s.factbook_map(tab).unwrap_or_default())
}
