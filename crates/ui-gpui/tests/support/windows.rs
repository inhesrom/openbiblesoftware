//! The windows a test drives (#396): the main window over a Session, frames, keys, clicks, and
//! what the last frame shows (text and accessible names), for the Settings, Keyboard shortcuts
//! and appearance windows' tests.

use gpui_base::test_support::texts;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Modifiers, Pixels, Point, Role, ScrollDelta,
    ScrollEvent, TestAppContext, TouchPhase, Window, point, px, size,
};
use obs_engine::TabId;
use obs_ui_gpui::Shell;

use super::Driver;

pub fn open_session(
    cx: &mut TestAppContext,
    session: obs_engine::Session,
    width: f32,
) -> (AnyWindowHandle, Entity<Shell>) {
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(obs_ui_gpui::tokens::WINDOW_HEIGHT)),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    settle(cx, handle);
    (handle, shell)
}

pub fn open(cx: &mut TestAppContext, name: &str) -> (AnyWindowHandle, Entity<Shell>, super::Lab) {
    let (session, lab) = super::session(name);
    let (handle, shell) = open_session(cx, session, obs_ui_gpui::tokens::WINDOW_WIDTH);
    (handle, shell, lab)
}

/// The app opened again over `lab` (a restart).
pub fn reopen(cx: &mut TestAppContext, lab: &super::Lab) -> (AnyWindowHandle, Entity<Shell>) {
    open_session(cx, super::reopen(lab), obs_ui_gpui::tokens::WINDOW_WIDTH)
}

pub fn close_window(cx: &mut TestAppContext, handle: AnyWindowHandle, shell: Entity<Shell>) {
    drop(shell);
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

pub fn close(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    lab: super::Lab,
) {
    close_window(cx, handle, shell);
    drop(lab);
}

pub fn settle(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    for _ in 0..3 {
        cx.update_window(handle, |_, window, cx| window.frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

pub fn run(cx: &mut TestAppContext, shell: &Entity<Shell>, id: &str, params: serde_json::Value) {
    cx.update(|cx| {
        shell.update(cx, |s, cx| {
            if let Err(e) = s.session_mut().run(id, &params) {
                panic!("{id} failed: {e}");
            }
            cx.notify();
        })
    });
}

pub fn with_window<R>(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    f: impl FnOnce(&mut Window, &mut gpui_kit::App) -> R,
) -> R {
    let out = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            f(window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    out
}

pub fn press(cx: &mut TestAppContext, handle: AnyWindowHandle, key: &str) {
    with_window(cx, handle, |w, cx| w.press(key, cx));
    settle(cx, handle);
}

pub fn type_text(cx: &mut TestAppContext, handle: AnyWindowHandle, text: &str) {
    with_window(cx, handle, |w, cx| w.type_text(text, cx));
    settle(cx, handle);
}

/// The visible text and the visible elements' names of the last frame.
pub fn shown(window: &Window) -> Vec<String> {
    texts(window)
        .into_iter()
        .filter(|t| t.visible())
        .map(|t| t.text().to_string())
        .chain(
            window
                .elements()
                .into_iter()
                .filter(|e| e.visible())
                .filter_map(|e| e.label().map(str::to_string)),
        )
        .collect()
}

pub fn shows(cx: &mut TestAppContext, handle: AnyWindowHandle, text: &str) -> bool {
    with_window(cx, handle, |w, _| shown(w).iter().any(|t| t == text))
}

pub fn all_shown(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Vec<String> {
    with_window(cx, handle, |w, _| shown(w))
}

pub fn click_at(cx: &mut TestAppContext, handle: AnyWindowHandle, at: Point<Pixels>) {
    with_window(cx, handle, |window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    });
    settle(cx, handle);
}

pub fn click_label(cx: &mut TestAppContext, handle: AnyWindowHandle, label: &str) {
    let at = with_window(cx, handle, |w, _| {
        let found = w.find_by_label(label);
        assert!(found.visible(), "{label:?} is not visible");
        found.bounds().center()
    });
    click_at(cx, handle, at);
}

pub fn focused_label(cx: &mut TestAppContext, handle: AnyWindowHandle) -> Option<String> {
    // The innermost: a window or row that holds the keyboard reports it too.
    with_window(cx, handle, |w, _| {
        w.elements()
            .into_iter()
            .filter(|e| e.focused() == Some(true) && e.label().is_some())
            .min_by(|a, b| {
                let area = |e: &gpui_base::test_support::ElementSnapshot| {
                    let b = e.bounds();
                    f32::from(b.size.width) * f32::from(b.size.height)
                };
                area(a).total_cmp(&area(b))
            })
            .and_then(|e| e.label().map(str::to_string))
    })
}

pub fn tab_titled(cx: &mut TestAppContext, shell: &Entity<Shell>, title: &str) -> TabId {
    cx.update(|cx| {
        let ws = &shell.read(cx).session().workspace;
        ws.tabs()
            .find(|t| t.title == title)
            .map(|t| t.id)
            .unwrap_or_else(|| panic!("no Tab {title:?}"))
    })
}

pub fn wheel(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    at: Point<Pixels>,
    delta: ScrollDelta,
) {
    with_window(cx, handle, |window, cx| {
        window.pointer_move(at, cx);
        window.dispatch_event(
            gpui_kit::InputEvent::to_platform_input(ScrollEvent {
                position: at,
                delta,
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: Default::default(),
            }),
            cx,
        );
    });
    settle(cx, handle);
}

/// Where the visible element named `label` is.
pub fn label_at(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    label: &str,
) -> Option<Bounds<Pixels>> {
    with_window(cx, handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| e.visible() && e.label() == Some(label))
            .map(|e| e.bounds())
    })
}

/// The bounds of the visible element whose name starts with `name`, its role and name.
pub fn node(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    name: &str,
) -> Option<(Bounds<Pixels>, Option<Role>, String)> {
    with_window(cx, handle, |w, _| {
        w.elements().into_iter().find_map(|e| {
            let label = e.label()?;
            (e.visible() && label.starts_with(name))
                .then(|| (e.bounds(), e.role(), label.to_string()))
        })
    })
}
