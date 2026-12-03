//! The windowed bench's GPUI side (#384): the Shell in a real window, driven frame by frame by
//! a script the app gives (`openbible --bench-windowed --ui gpui`, `cargo xtask bench
//! --windowed`). Only built with the `bench` feature.
//!
//! The Shell opens the given Bibles side by side, each in a Panel of its own, all in Link set
//! A, the first leading. Each frame starts in a next-frame callback, before GPUI draws: the
//! script reads the time, what the last frame painted and whether the Panels have settled,
//! then scrolls the leader (as a trackpad's scroll events, applied in full the frame they
//! arrive) or jumps it (`tab.go`); the followers follow as they do for a user. The window is
//! drawn every frame, as egui draws while asked to, until the script says it is done.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{
    AnyWindowHandle, App, Bounds, Entity, ScrollDelta, ScrollEvent, Window, point, px, size,
};
use obs_engine::{Session, TabId};
use obs_scripture::Verse;
use serde_json::json;

use crate::Shell;

/// What the windowed bench opens.
pub struct WindowedBench {
    /// Over a library of the Bibles; its appearance as the bench wants it (Light, motion
    /// reduced).
    pub session: Session,
    /// The Bibles' Resource ids, the leader first.
    pub bibles: Vec<String>,
    /// The window's size, in points.
    pub size: (f32, f32),
}

/// One frame, as the script sees it at its start, before GPUI draws it.
pub struct BenchFrame<'a> {
    /// When this frame began.
    pub started: Instant,
    /// When the last frame finished painting (the end of the Shell's paint).
    pub last_painted: Option<Instant>,
    /// When the first frame finished painting.
    pub first_painted: Option<Instant>,
    /// The display's refresh interval, as GPUI's platform reports it.
    pub refresh_interval: Option<Duration>,
    /// What the reading panes laid out on the UI thread in the last frame, all together (each
    /// pane within its own budget, as in the app).
    pub last_ui_layout: Duration,
    /// The glyphs the reading panes painted in the last frame, all together.
    pub last_glyphs: usize,
    /// The window's drawn size, in points (a tiling desktop may not give the size asked).
    pub window_size: (f32, f32),
    shell: &'a Entity<Shell>,
    tabs: &'a [TabId],
    cx: &'a mut App,
}

impl BenchFrame<'_> {
    /// Every Bible's Tab is open and was drawn showing text, none of it a placeholder, none
    /// still following.
    pub fn ready(&mut self) -> bool {
        self.tabs.len() > 1 && self.panes_settled(true)
    }

    /// Every follower (each Tab but the leader's) shows its place: not waiting for a layout to
    /// follow to, no placeholder drawn.
    pub fn followers_settled(&mut self) -> bool {
        self.panes_settled(false)
    }

    fn panes_settled(&mut self, leader_too: bool) -> bool {
        let shell = self.shell.read(self.cx);
        let skip = usize::from(!leader_too);
        self.tabs.iter().skip(skip).all(|tab| {
            shell.pane(*tab).is_some_and(|p| {
                let p = p.read(self.cx);
                p.was_drawn()
                    && !p.view().is_following()
                    && p.last_frame().is_some_and(|f| f.placeholders == 0)
            })
        })
    }

    /// Scroll the leader `dy` points down (up when negative), as a trackpad scroll event.
    pub fn scroll(&mut self, dy: f32) {
        let Some(pane) = self.leader_pane() else {
            return;
        };
        let ev = ScrollEvent {
            position: point(px(0.0), px(0.0)),
            delta: ScrollDelta::Pixels(point(px(0.0), px(-dy))),
            ..Default::default()
        };
        pane.update(self.cx, |p, cx| {
            if p.wheel(&ev) {
                cx.notify();
            }
        });
    }

    /// Go to `reference` in the leader (`tab.go`); its Link set follows. Whether it went.
    pub fn jump(&mut self, reference: &str) -> bool {
        let Some(&leader) = self.tabs.first() else {
            return false;
        };
        self.shell.update(self.cx, |s, cx| {
            cx.notify();
            s.run("tab.go", &json!({ "tab": leader.0, "text": reference }))
                .is_some()
        })
    }

    /// Where each Tab's pane is, the leader first.
    pub fn locations(&mut self) -> Vec<Option<Verse>> {
        let panes: Vec<_> = (self.tabs.iter())
            .map(|t| self.shell.read(self.cx).pane(*t).cloned())
            .collect();
        panes
            .into_iter()
            .map(|p| p.and_then(|p| p.update(self.cx, |p, _| p.view_mut().current_location())))
            .collect()
    }

    fn leader_pane(&self) -> Option<Entity<crate::reading::ReadingPane>> {
        let shell = self.shell.read(self.cx);
        shell.pane(*self.tabs.first()?).cloned()
    }
}

/// The script: called at the start of every frame; returns whether to go on.
pub type Script = Box<dyn FnMut(&mut BenchFrame<'_>) -> bool>;

struct Run {
    shell: Entity<Shell>,
    tabs: Vec<TabId>,
    script: Script,
}

/// Open the window and run `script` frame by frame until it says it is done; then the app
/// quits. Returns an error when the window or a Bible's Tab could not be opened.
pub fn run(bench: WindowedBench, script: Script) -> Result<(), String> {
    let failed: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let error = failed.clone();
    let mut start_with = Some((bench, script));
    gpui_kit::application()
        .with_assets(crate::icons::Assets)
        .run(move |cx: &mut App| {
            crate::install(cx);
            let Some((bench, script)) = start_with.take() else {
                return;
            };
            match start(bench, script, cx) {
                Ok(main) => {
                    let main = main.window_id();
                    cx.on_window_closed(move |cx, closed| {
                        if closed == main {
                            cx.quit();
                        }
                    })
                    .detach();
                }
                Err(e) => {
                    *error.borrow_mut() = Some(e);
                    cx.quit();
                }
            }
        });
    failed.take().map_or(Ok(()), Err)
}

/// Open the main window over `bench`, its Bibles' Tabs opened and linked, and ask for the
/// first frame, whose start runs `script` ([`run`] after [`crate::install`]; the tests on
/// GPUI's test platform call it directly). When the script is done the app quits.
pub fn start(
    bench: WindowedBench,
    script: Script,
    cx: &mut App,
) -> Result<AnyWindowHandle, String> {
    let bounds = Bounds::centered(None, size(px(bench.size.0), px(bench.size.1)), cx);
    let options = crate::main_window_options(Some(bounds), cx);
    let (handle, shell) = crate::open_main_window(bench.session, options, cx)
        .map_err(|e| format!("the window did not open: {e}"))?;
    let bibles = bench.bibles;
    let tabs = handle
        .update(cx, |_, window, cx| {
            shell.update(cx, |s, cx| {
                s.set_save_session(false);
                // No first-run tour over the Panels, as in the egui run.
                s.run("tour.skip", &json!({}));
                let mut tabs = Vec::new();
                for (k, id) in bibles.iter().enumerate() {
                    let opened = s.run("resource.open", &json!({ "id": id, "split": k > 0 }));
                    let tab = opened
                        .and_then(|v| v["tab"].as_u64())
                        .map(TabId)
                        .ok_or_else(|| format!("{id} did not open"))?;
                    s.run("tab.link", &json!({ "tab": tab.0, "set": "A" }));
                    tabs.push(tab);
                }
                if let Some(first) = tabs.first() {
                    s.session_mut().workspace.user_focused(*first);
                }
                cx.notify();
                window.refresh();
                Ok::<_, String>(tabs)
            })
        })
        .map_err(|e| format!("the window closed: {e}"))??;
    let run = Rc::new(RefCell::new(Run {
        shell,
        tabs,
        script,
    }));
    handle
        .update(cx, |_, window, _| {
            window.on_next_frame(move |window, cx| tick(run, window, cx));
        })
        .map_err(|e| format!("the window closed: {e}"))?;
    Ok(handle)
}

/// One frame's start: the script, then the next frame asked for (and this one drawn), or the
/// app quit when the script is done.
fn tick(run: Rc<RefCell<Run>>, window: &mut Window, cx: &mut App) {
    let started = Instant::now();
    let refresh_interval = window.refresh_interval(cx);
    let tally = crate::reading::bench_tally::take();
    let viewport = window.viewport_size();
    let go_on = {
        let mut r = run.borrow_mut();
        let Run {
            shell,
            tabs,
            script,
        } = &mut *r;
        let (last_painted, first_painted) = {
            let s = shell.read(cx);
            (s.last_painted.get(), s.painted.get())
        };
        let mut frame = BenchFrame {
            started,
            last_painted,
            first_painted,
            refresh_interval,
            last_ui_layout: tally.sync_layout,
            last_glyphs: tally.glyphs,
            window_size: (f32::from(viewport.width), f32::from(viewport.height)),
            shell,
            tabs,
            cx,
        };
        script(&mut frame)
    };
    if go_on {
        window.refresh();
        window.on_next_frame(move |window, cx| tick(run, window, cx));
    } else {
        cx.quit();
    }
}
