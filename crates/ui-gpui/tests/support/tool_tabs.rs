//! The driver of the Tabs #397 brings (Favorites, History, Reading plans, the User guide,
//! Back up & restore, Report a problem): a window over a library and a User database in a
//! scratch folder, launched as the app launches (the Last session restored), quit and
//! launched again, with clicks, keys and what each frame shows (the egui harness's
//! `launch_full`, `click_text`, `texts`, `open_menu`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_base::test_support::{ElementSnapshot, texts};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollDelta, ScrollEvent,
    TestAppContext, TouchPhase, point, px, size,
};
use obs_engine::{JobMode, Library, Session, TabId, TabKind};
use obs_ui_gpui::Shell;

use super::Driver;

/// The window and its Shell over a scratch folder's library and User database.
pub struct T {
    pub handle: AnyWindowHandle,
    pub shell: Entity<Shell>,
    pub root: PathBuf,
}

/// A scratch folder for one test, emptied first.
pub fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "obs-ui-gpui-tools-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("library")).unwrap();
    root
}

/// A Session over `root`'s `library/` folder (in the `preferred` order) and its `user.db`.
pub fn session_at(root: &Path, preferred: &[&str]) -> Session {
    obs_store::clock::fix(Some(super::NOW_MS));
    let mut s = Session::new(JobMode::Inline);
    let (store, _) = obs_store::UserStore::open(&root.join("user.db")).unwrap();
    s.attach_user(Box::new(store));
    s.library = Library::new();
    assert!(s.library.scan(&root.join("library")).is_empty());
    if !preferred.is_empty() {
        s.library
            .set_preferred_order(preferred.iter().map(|p| p.to_string()).collect());
    }
    s.remember_resource_names();
    s.appearance.reduce_motion = true;
    s
}

/// Open the main window over `session`, the Workspace as it was (the Last session).
pub fn open(cx: &mut TestAppContext, session: Session, root: &Path) -> T {
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(
                px(obs_ui_gpui::tokens::WINDOW_WIDTH),
                px(obs_ui_gpui::tokens::WINDOW_HEIGHT),
            ),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
    });
    let t = T {
        handle,
        shell,
        root: root.to_path_buf(),
    };
    // As the egui harness launches: no First-run tour, and no Home over the Tabs.
    cx.update(|cx| {
        t.shell.update(cx, |s, _| {
            s.restore_at_launch();
            if s.session().tour().is_running() {
                s.run("tour.skip", &serde_json::json!({}));
            }
            let homes: Vec<TabId> = (s.session().workspace.tabs())
                .filter(|tab| tab.kind == TabKind::Home)
                .map(|tab| tab.id)
                .collect();
            for home in homes {
                s.run("tab.close", &serde_json::json!({ "tab": home.0 }));
            }
        })
    });
    settle(cx, &t);
    t
}

/// Launch on `root` (its library in the `preferred` order).
pub fn launch(cx: &mut TestAppContext, root: &Path, preferred: &[&str]) -> T {
    let s = session_at(root, preferred);
    open(cx, s, root)
}

/// Quit: the Last session saved, the window closed. The folder stays, for the next launch.
pub fn quit(cx: &mut TestAppContext, t: T) -> PathBuf {
    cx.update(|cx| {
        t.shell
            .update(cx, |s, _| s.session_mut().save_last_session().unwrap())
    });
    close_window(cx, &t);
    t.root
}

fn close_window(cx: &mut TestAppContext, t: &T) {
    cx.update_window(t.handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
}

/// Close the window and remove the folder.
pub fn close(cx: &mut TestAppContext, t: T) {
    close_window(cx, &t);
    let _ = std::fs::remove_dir_all(&t.root);
}

pub fn frame(cx: &mut TestAppContext, t: &T) {
    cx.update_window(t.handle, |_, window, cx| window.frame(cx))
        .unwrap();
    cx.run_until_parked();
}

pub fn frames(cx: &mut TestAppContext, t: &T, n: usize) {
    for _ in 0..n {
        frame(cx, t);
    }
}

/// Only the frames GPUI itself schedules (no forced redraw, unlike [`frames`]): what an event
/// or a notify made dirty is drawn as effects flush, and the frames views asked for
/// (`request_animation_frame`) are delivered one at a time until none is asked for.
pub fn scheduled_frames(cx: &mut TestAppContext, t: &T) {
    for _ in 0..400 {
        cx.run_until_parked();
        let asked = cx
            .update_window(t.handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        cx.run_until_parked();
        if asked == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the window kept asking for frames");
}

/// Run queued engine jobs and draw until no pane has a layout pending.
pub fn settle(cx: &mut TestAppContext, t: &T) {
    for _ in 0..400 {
        cx.update(|cx| t.shell.update(cx, |s, _| s.session().jobs().pump(16)));
        frame(cx, t);
        // A pane not shown lays nothing out: a follow waits there until it is.
        let busy = cx.update(|cx| {
            let s = t.shell.read(cx);
            let ws = &s.session().workspace;
            ws.tabs().any(|tab| {
                let shown = ws.panel_of(tab.id).and_then(|p| ws.active_in(p)) == Some(tab.id);
                shown
                    && s.pane(tab.id).is_some_and(|p| {
                        p.read(cx).view().has_pending() || p.read(cx).view().is_following()
                    })
            })
        });
        if !busy {
            frames(cx, t, 2);
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let busy: Vec<String> = cx.update(|cx| {
        let s = t.shell.read(cx);
        (s.session().workspace.tabs())
            .filter_map(|tab| {
                let p = s.pane(tab.id)?.read(cx);
                let (pending, following) = (p.view().has_pending(), p.view().is_following());
                (pending || following)
                    .then(|| format!("{} pending {pending} following {following}", tab.title))
            })
            .collect()
    });
    panic!("never settled: {busy:?}");
}

/// Run command `id`; its result (`None` when it failed).
pub fn run(
    cx: &mut TestAppContext,
    t: &T,
    id: &str,
    params: serde_json::Value,
) -> Option<serde_json::Value> {
    let out = cx.update(|cx| {
        t.shell.update(cx, |s, cx| {
            cx.notify();
            s.run(id, &params)
        })
    });
    settle(cx, t);
    out
}

/// Run command `id`, which must succeed.
pub fn run_ok(
    cx: &mut TestAppContext,
    t: &T,
    id: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    run(cx, t, id, params.clone()).unwrap_or_else(|| panic!("{id} {params} failed"))
}

/// The first Tab of kind `kind`.
pub fn tab_of(cx: &mut TestAppContext, t: &T, kind: &TabKind) -> Option<TabId> {
    cx.update(|cx| {
        (t.shell.read(cx).session().workspace.tabs())
            .find(|tab| &tab.kind == kind)
            .map(|tab| tab.id)
    })
}

pub fn elements(cx: &mut TestAppContext, t: &T) -> Vec<ElementSnapshot> {
    cx.update_window(t.handle, |_, window, _| window.elements())
        .unwrap()
}

/// Every accessible label in the last frame (for failure messages).
pub fn labels(cx: &mut TestAppContext, t: &T) -> Vec<String> {
    elements(cx, t)
        .iter()
        .filter(|e| e.visible())
        .filter_map(|e| e.label().map(str::to_string))
        .collect()
}

/// The visible texts the last frame drew (the egui harness's `texts`), top to bottom.
pub fn shown_texts(cx: &mut TestAppContext, t: &T) -> Vec<String> {
    cx.update_window(t.handle, |_, window, _| {
        let mut shown: Vec<_> = texts(window).into_iter().filter(|t| t.visible()).collect();
        shown.sort_by(|a, b| {
            (
                f32::from(a.bounds().origin.y),
                f32::from(a.bounds().origin.x),
            )
                .partial_cmp(&(
                    f32::from(b.bounds().origin.y),
                    f32::from(b.bounds().origin.x),
                ))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        shown.into_iter().map(|t| t.text().to_string()).collect()
    })
    .unwrap()
}

/// Whether a visible text drawn or an accessible label is `text`.
pub fn shows(cx: &mut TestAppContext, t: &T, text: &str) -> bool {
    shown_texts(cx, t).iter().any(|s| s == text) || labels(cx, t).iter().any(|s| s == text)
}

pub fn assert_shows(cx: &mut TestAppContext, t: &T, text: &str) {
    assert!(
        shows(cx, t, text),
        "{text:?} not shown: {:?} / {:?}",
        shown_texts(cx, t),
        labels(cx, t)
    );
}

/// The visible elements labelled `label`.
pub fn all(cx: &mut TestAppContext, t: &T, label: &str) -> Vec<ElementSnapshot> {
    elements(cx, t)
        .into_iter()
        .filter(|e| e.label() == Some(label) && e.visible())
        .collect()
}

/// The lowest visible element labelled `label` (below the menu bar and tab bars).
pub fn lowest(cx: &mut TestAppContext, t: &T, label: &str) -> ElementSnapshot {
    all(cx, t, label)
        .into_iter()
        .max_by(|a, b| f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y)))
        .unwrap_or_else(|| panic!("{label:?} not on screen: {:?}", labels(cx, t)))
}

/// Where the visible text `text` is drawn (the lowest, when it is drawn more than once).
pub fn text_at(cx: &mut TestAppContext, t: &T, text: &str) -> Point<Pixels> {
    cx.update_window(t.handle, |_, window, _| {
        texts(window)
            .into_iter()
            .filter(|s| s.visible() && s.text() == text)
            .max_by(|a, b| {
                f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y))
            })
            .map(|s| s.bounds().center())
    })
    .unwrap()
    .unwrap_or_else(|| panic!("{text:?} not drawn: {:?}", shown_texts(cx, t)))
}

/// A click at `at` with `modifiers` held, `button` pressed.
pub fn click_with(
    cx: &mut TestAppContext,
    t: &T,
    at: Point<Pixels>,
    button: MouseButton,
    modifiers: Modifiers,
) {
    cx.update_window(t.handle, |_, window, cx| {
        window.dispatch_event(
            MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
        window.dispatch_event(
            MouseDownEvent {
                button,
                position: at,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
        window.dispatch_event(
            MouseUpEvent {
                button,
                position: at,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    settle(cx, t);
}

pub fn click_at(cx: &mut TestAppContext, t: &T, at: Point<Pixels>) {
    click_with(cx, t, at, MouseButton::Left, Modifiers::default());
}

/// Click the lowest element labelled `label`.
pub fn click(cx: &mut TestAppContext, t: &T, label: &str) {
    frame(cx, t);
    let at = lowest(cx, t, label).bounds().center();
    click_at(cx, t, at);
}

pub fn right_click(cx: &mut TestAppContext, t: &T, label: &str) {
    frame(cx, t);
    let at = lowest(cx, t, label).bounds().center();
    click_with(cx, t, at, MouseButton::Right, Modifiers::default());
}

pub fn press(cx: &mut TestAppContext, t: &T, key: &str) {
    cx.update_window(t.handle, |_, w, cx| w.press(key, cx))
        .unwrap();
    settle(cx, t);
}

pub fn type_text(cx: &mut TestAppContext, t: &T, text: &str) {
    cx.update_window(t.handle, |_, w, cx| w.type_text(text, cx))
        .unwrap();
    settle(cx, t);
}

/// The focused element's label.
pub fn focused(cx: &mut TestAppContext, t: &T) -> Option<String> {
    frame(cx, t);
    elements(cx, t)
        .into_iter()
        .filter(|e| e.focused() == Some(true))
        .find_map(|e| e.label().map(str::to_string))
}

/// Open the menu bar's `title` menu and click its item `item` (the egui harness's
/// `open_menu` and `click_text`).
pub fn menu_command(cx: &mut TestAppContext, t: &T, title: &str, item: &str) {
    frame(cx, t);
    let trigger = elements(cx, t)
        .into_iter()
        .find(|e| {
            e.label() == Some(title) && format!("{:?}", e.path()).contains(&format!("menu-{title}"))
        })
        .unwrap_or_else(|| panic!("no {title} menu: {:?}", labels(cx, t)));
    click_at(cx, t, trigger.bounds().center());
    let at = elements(cx, t)
        .into_iter()
        .find(|e| {
            e.visible()
                && e.label() == Some(item)
                && matches!(e.role(), Some(Role::MenuItem | Role::MenuItemCheckBox))
        })
        .unwrap_or_else(|| panic!("no {item:?} in {title}: {:?}", labels(cx, t)))
        .bounds()
        .center();
    click_at(cx, t, at);
}

/// Turn the mouse wheel `dy` points at `at`, then draw a frame.
pub fn wheel(cx: &mut TestAppContext, t: &T, at: Point<Pixels>, dy: f32) {
    cx.update_window(t.handle, |_, window, cx| {
        window.pointer_move(at, cx);
        window.dispatch_event(
            ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
                modifiers: Modifiers::default(),
                touch_phase: TouchPhase::Moved,
                source: Default::default(),
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// Ctrl+L (Cmd+L), `text`, Enter: the Command box runs its best suggestion (the egui
/// a11y audit's `command`).
pub fn command(cx: &mut TestAppContext, t: &T, text: &str) {
    press(cx, t, "secondary-l");
    type_text(cx, t, text);
    press(cx, t, "enter");
}

/// Press Tab until the element labelled `label` has the keyboard (the egui a11y audit's
/// `tab_to`).
pub fn tab_to(cx: &mut TestAppContext, t: &T, label: &str) {
    let mut seen = Vec::new();
    for _ in 0..300 {
        frame(cx, t);
        // The element with the keyboard, and those holding it, all say they are focused.
        let focused: Vec<String> = (elements(cx, t).into_iter())
            .filter(|e| e.focused() == Some(true))
            .filter_map(|e| e.label().map(str::to_string))
            .collect();
        if focused.iter().any(|f| f == label) {
            return;
        }
        seen.push(focused.join(" > "));
        cx.update_window(t.handle, |_, w, cx| w.press("tab", cx))
            .unwrap();
        cx.run_until_parked();
    }
    panic!("Tab never reached {label:?}; it went through {seen:?}");
}

/// The kind of the focused Tab.
pub fn focused_kind(cx: &mut TestAppContext, t: &T) -> Option<TabKind> {
    cx.update(|cx| {
        let ws = &t.shell.read(cx).session().workspace;
        ws.tab(ws.focused()?).map(|t| t.kind.clone())
    })
}
