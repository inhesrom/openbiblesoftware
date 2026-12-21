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

mod scale_guide;
pub(crate) use scale_guide::GuidePaint;
pub use scale_guide::GuideReport;
use scale_guide::GuideRun;
mod scale_library;
pub use scale_library::LibraryReport;
use scale_library::{LibraryRun, ListTarget};
mod scale_search;
pub use scale_search::LibrarySearchReport;
use scale_search::LibrarySearchRun;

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
    /// When this Tab first painted reading glyphs; placeholders and chrome do not count.
    pub fn first_text_paint(&self, tab: TabId) -> Option<Instant> {
        first_text_paint(self.shell.read(self.cx), tab, self.cx)
    }

    /// Start-of-frame observation for the first Bible in this script.
    pub fn leader_first_text_paint(&self) -> Option<Instant> {
        self.first_text_paint(*self.tabs.first()?)
    }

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

/// The restored preferred Bible's Tab, whose Panel the scale run's Search and Guide split.
fn preferred_bible_tab(session: &obs_engine::Session) -> Result<TabId, String> {
    let preferred = session
        .library
        .preferred(obs_model::ResourceType::Bible)
        .ok_or("the scale library has no preferred Bible")?;
    session
        .workspace
        .tabs()
        .find(|tab| tab.kind.resource_id() == Some(preferred.manifest.resource_id.as_str()))
        .map(|tab| tab.id)
        .ok_or_else(|| "the restored Workspace has no preferred Bible Tab".into())
}

/// The first reading paint of a given Tab, for benchmarks that open a saved Workspace.
pub fn first_text_paint(shell: &Shell, tab: TabId, cx: &App) -> Option<Instant> {
    shell.pane(tab)?.read(cx).first_text_paint.get()
}

/// What the saved-workspace scale startup probe saw.
pub struct ScaleStartup {
    pub resources: usize,
    pub launch: Duration,
    pub first_text: Duration,
    /// Visible panels at the end of the optional RSS probe.
    pub panels: Option<usize>,
    /// Filter key latency and bidirectional wheel workload in the Library, when requested.
    pub library: Option<LibraryReport>,
    pub get_resources: Option<LibraryReport>,
    pub library_search: Option<LibrarySearchReport>,
    pub passage_guide: Option<GuideReport>,
}

/// Optional workloads measured in order before sampling the visible Panels.
#[derive(Default)]
pub struct ScaleWorkloads {
    pub library_filter: Option<String>,
    pub get_resources: Option<String>,
    pub library_search: Option<String>,
    pub passage_guide: bool,
    pub rss_panels: Option<usize>,
}

/// Run the real GPUI launch, ending at the preferred Bible's first reading paint. The
/// preparation process first resets the Workspace and saves it for the measurement process.
/// Callers must already have checked that the process uses the isolated scale directories.
/// Delivers the report before requesting quit: the desktop event loop may terminate the
/// process without returning.
pub fn scale_startup(
    launch: obs_engine::launch::Launch,
    started: Instant,
    prepare: bool,
    workloads: ScaleWorkloads,
    stage_finished: impl Fn(&'static str) + 'static,
    report: impl FnOnce(Result<ScaleStartup, String>) + 'static,
) {
    use obs_engine::TabKind;
    use obs_model::ResourceType;

    let ScaleWorkloads {
        library_filter,
        get_resources,
        library_search,
        passage_guide,
        rss_panels,
    } = workloads;
    let resources = launch
        .session
        .library
        .entries()
        .iter()
        .filter(|entry| entry.manifest.resource_type != ResourceType::PeopleAndPlaces)
        .count();
    let launch_time = started.elapsed();
    let report = Rc::new(RefCell::new(Some(report)));
    let out = report.clone();
    let outcome = crate::run_observing(
        launch,
        crate::Options::default(),
        crate::SystemServices::default(),
        started,
        move |shell, restored, cx| {
            if !prepare && !restored {
                if let Some(report) = out.take() {
                    report(Err(
                        "the measurement launch did not restore the prepared Last session".into(),
                    ));
                }
                cx.quit();
                return;
            }
            let preferred = shell.update(cx, |s, cx| {
                s.set_save_session(false);
                if prepare {
                    s.run("tour.skip", &json!({}));
                    s.run("layout.reset", &json!({}));
                    cx.notify();
                }
                s.session()
                    .library
                    .preferred(ResourceType::Bible)
                    .map(|entry| entry.manifest.resource_id.clone())
            });
            let Some(preferred) = preferred else {
                if let Some(report) = out.take() {
                    report(Err("the scale library has no preferred Bible".into()));
                }
                cx.quit();
                return;
            };
            let until = Instant::now() + crate::SMOKE_TIMEOUT;
            let delivered_frames = Rc::new(std::cell::Cell::new(0usize));
            if (rss_panels.is_some()
                || library_filter.is_some()
                || library_search.is_some()
                || get_resources.is_some()
                || passage_guide)
                && !prepare
            {
                let continuous = shell
                    .read(cx)
                    .main_window
                    .ok_or_else(|| "the scale main window is missing".to_string())
                    .and_then(|handle| {
                        handle
                            .update(cx, |_, window, _| {
                                window.activate_window();
                                drive_scale_frames(window, until, Rc::clone(&delivered_frames));
                            })
                            .map_err(|error| error.to_string())
                    });
                if let Err(error) = continuous {
                    if let Some(report) = out.take() {
                        report(Err(error));
                    }
                    cx.quit();
                    return;
                }
            }
            let shell = shell.downgrade();
            cx.spawn(async move |cx| {
                let mut startup_observed = false;
                let mut memory = None;
                let mut library = None;
                let mut library_report = None;
                let mut catalog = None;
                let mut catalog_report = None;
                let mut catalog_opened = false;
                let mut search = None;
                let mut search_report = None;
                let mut guide = None;
                let mut guide_report = None;
                let result = loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                    let done = cx.update(|cx| {
                        let Some(shell) = shell.upgrade() else {
                            return Some(Err(
                                "the scale window closed before the Bible painted".into()
                            ));
                        };
                        // Reset Layout is a queued Shell effect. Resolve the Tab in the
                        // current Workspace, not the one that existed before the reset.
                        let view = shell.read(cx);
                        let first = view.session().workspace.tabs()
                            .filter(|tab| matches!(&tab.kind, TabKind::Resource(id) if id == &preferred))
                            .filter_map(|tab| first_text_paint(view, tab.id, cx))
                            .min()?;
                        if prepare
                            && let Err(e) =
                                shell.update(cx, |s, _| s.session_mut().save_last_session())
                        {
                            return Some(Err(e));
                        }
                        if !prepare && !std::mem::replace(&mut startup_observed, true) {
                            stage_finished("startup");
                        }
                        let mut result = ScaleStartup {
                            resources,
                            launch: launch_time,
                            first_text: first.duration_since(started),
                            panels: None,
                            library: None,
                            get_resources: None,
                            library_search: None,
                            passage_guide: None,
                        };
                        if let Some(query) = library_filter.as_ref().filter(|_| !prepare && library_report.is_none()) {
                            let Some(handle) = shell.read(cx).main_window else {
                                return Some(Err("the scale main window is missing".into()));
                            };
                            let step = handle.update(cx, |_, window, cx| {
                                if let Some(run) = &mut library {
                                    LibraryRun::step(run, &shell, window, cx)
                                } else {
                                    library = Some(LibraryRun::start(&shell, query.clone(), ListTarget::Library, window, cx)?);
                                    Ok(None)
                                }
                            }).map_err(|e| e.to_string()).and_then(|result| result);
                            match step {
                                Ok(Some(measured)) => {
                                    library_report = Some(measured);
                                    stage_finished("library");
                                }
                                Ok(None) => return None,
                                Err(error) => return Some(Err(error)),
                            }
                        }
                        result.library = library_report;
                        if let Some(query) = get_resources.as_ref().filter(|_| !prepare && catalog_report.is_none()) {
                            let Some(handle) = shell.read(cx).main_window else {
                                return Some(Err("the scale main window is missing".into()));
                            };
                            let step = handle.update(cx, |_, window, cx| {
                                if let Some(run) = &mut catalog {
                                    return LibraryRun::step(run, &shell, window, cx);
                                }
                                if !catalog_opened {
                                    shell.update(cx, |s, cx| {
                                        let gb = &s.session().get_bibles;
                                        let now = std::time::SystemTime::now()
                                            .duration_since(std::time::UNIX_EPOCH)
                                            .map_err(|_| "system clock predates the fixture catalog epoch")?
                                            .as_secs();
                                        if gb.catalog().is_none() || gb.is_refreshing()
                                            || gb.needs_refresh(now)
                                        {
                                            return Err("scale Get Resources needs a fresh cached fixture catalog; use a new scale folder");
                                        }
                                        s.run("library.get_resources", &json!({"type": "all", "split": true}))
                                            .ok_or("could not open scale Get Resources")?;
                                        s.apply_effects(window, cx);
                                        Ok(())
                                    })?;
                                    catalog_opened = true;
                                } else if shell.read(cx).get_resources().is_some() {
                                    catalog = Some(LibraryRun::start(&shell, query.clone(), ListTarget::GetResources, window, cx)?);
                                }
                                Ok(None)
                            }).map_err(|e| e.to_string()).and_then(|result| result);
                            match step {
                                Ok(Some(measured)) => {
                                    catalog_report = Some(measured);
                                    stage_finished("get-resources");
                                }
                                Ok(None) => return None,
                                Err(error) => return Some(Err(error)),
                            }
                        }
                        result.get_resources = catalog_report;
                        if let Some(query) = library_search.as_ref().filter(|_| !prepare && search_report.is_none()) {
                            let step = if let Some(run) = &mut search {
                                LibrarySearchRun::result(run, shell.read(cx), cx)
                            } else {
                                let Some(handle) = shell.read(cx).main_window else {
                                    return Some(Err("the scale main window is missing".into()));
                                };
                                handle.update(cx, |_, window, cx| {
                                    search = Some(LibrarySearchRun::start(&shell, query, window, cx)?);
                                    Ok(None)
                                }).map_err(|e| e.to_string()).and_then(|result| result)
                            };
                            match step {
                                Ok(Some(measured)) => {
                                    search_report = Some(measured);
                                    stage_finished("library-search");
                                }
                                Ok(None) => return None,
                                Err(error) => return Some(Err(error)),
                            }
                        }
                        if passage_guide && !prepare && guide_report.is_none() {
                            let Some(handle) = shell.read(cx).main_window else {
                                return Some(Err("the scale main window is missing".into()));
                            };
                            let step = handle.update(cx, |_, window, cx| {
                                if let Some(run) = &mut guide {
                                    GuideRun::step(run, &shell, window, cx)
                                } else {
                                    guide = Some(GuideRun::start(&shell, window, cx)?);
                                    Ok(None)
                                }
                            }).map_err(|e| e.to_string()).and_then(|result| result);
                            match step {
                                Ok(Some(measured)) => {
                                    guide_report = Some(measured);
                                    stage_finished("passage-guide");
                                }
                                Ok(None) => return None,
                                Err(error) => return Some(Err(error)),
                            }
                        }
                        result.passage_guide = guide_report;
                        if let Some(target) = rss_panels.filter(|_| !prepare) {
                            let (tabs, ready_since) = memory.get_or_insert_with(|| (Vec::new(), None));
                            let view = shell.read(cx);
                            let shown = view.dock_shown_tabs(cx)?;
                            let ready = tabs.iter().all(|&tab| {
                                shown.contains(&tab) && first_text_paint(view, tab, cx).is_some()
                            });
                            // Open one Bible at a time, as the egui scale script does. The
                            // next split should build on a panel that has actually drawn.
                            if ready && shown.len() < target {
                                let Some(handle) = view.main_window else {
                                    return Some(Err("the scale main window is missing".into()));
                                };
                                let opened = handle.update(cx, |_, window, cx| {
                                    shell.update(cx, |s, cx| {
                                        let tab = open_scale_panel(s, cx)?;
                                        s.apply_effects(window, cx);
                                        Ok(tab)
                                    })
                                }).map_err(|e| e.to_string()).and_then(|result| result);
                                match opened {
                                    Ok(tab) => tabs.push(tab),
                                    Err(error) => return Some(Err(error)),
                                }
                                return None;
                            }
                            if shown.len() > target {
                                return Some(Err(format!("scale RSS wanted {target} panels but {} are visible", shown.len())));
                            }
                            if !ready {
                                *ready_since = None;
                                return None;
                            }
                            if ready_since.get_or_insert_with(Instant::now).elapsed() < Duration::from_secs(2) {
                                return None;
                            }
                            result.panels = Some(target);
                            stage_finished("panels");
                        }
                        result.library_search = search_report.take();
                        Some(Ok(result))
                    });
                    if let Some(result) = done {
                        break result;
                    }
                    if Instant::now() >= until {
                        break Err(if let Some((tabs, _)) = &memory {
                            cx.update(|cx| {
                                let Some(shell) = shell.upgrade() else {
                                    return "the scale window closed before the RSS panels settled".into();
                                };
                                scale_panel_timeout(shell.read(cx), tabs, delivered_frames.get(), cx)
                            })
                        } else if let Some(run) = guide.as_ref().filter(|_| guide_report.is_none()) {
                            cx.update(|cx| {
                                let Some(shell) = shell.upgrade() else {
                                    return "the scale window closed during Passage Guide measurement".into();
                                };
                                format!("{} ({} native callbacks)", run.timeout(shell.read(cx), cx), delivered_frames.get())
                            })
                        } else if let Some(run) = search.as_ref().filter(|_| search_report.is_none()) {
                            cx.update(|cx| {
                                let Some(shell) = shell.upgrade() else {
                                    return "the scale window closed during Library search".into();
                                };
                                format!("{} ({} native callbacks)", run.timeout(shell.read(cx), cx), delivered_frames.get())
                            })
                        } else if catalog_opened && catalog_report.is_none() {
                            format!("the scale Get Resources workload did not finish before timeout ({} native callbacks)", delivered_frames.get())
                        } else if library.is_some() && library_report.is_none() {
                            format!("the scale Library workload did not finish before timeout ({} native callbacks)", delivered_frames.get())
                        } else {
                            "the preferred Bible did not paint reading text before timeout".into()
                        });
                    }
                };
                if let Some(report) = out.take() {
                    report(result);
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        },
    );
    if let Some(report) = report.take() {
        let error = match outcome {
            crate::Outcome::WindowNotOpened(error) => format!("the window did not open: {error}"),
            crate::Outcome::SmokeFailed(error) => error,
            _ => "the scale window closed before startup was measured".into(),
        };
        report(Err(error));
    }
}

/// Keep native frame demand alive from launch through the panel sequence, as the
/// windowed benchmark does. Do not substitute a synthetic draw if the display stops.
fn drive_scale_frames(window: &Window, until: Instant, delivered: Rc<std::cell::Cell<usize>>) {
    window.on_next_frame(move |window, _| {
        delivered.set(delivered.get() + 1);
        if Instant::now() < until {
            window.refresh();
            drive_scale_frames(window, until, delivered);
        }
    });
}

fn scale_panel_timeout(shell: &Shell, tabs: &[TabId], delivered: usize, cx: &App) -> String {
    let mut shown: Vec<_> = shell
        .dock_shown_tabs(cx)
        .into_iter()
        .flatten()
        .map(|id| id.0)
        .collect();
    shown.sort_unstable();
    let details: Vec<_> = tabs
        .iter()
        .map(|&id| {
            let title = shell
                .session()
                .workspace
                .tab(id)
                .map(|tab| tab.title.as_str())
                .unwrap_or("(closed)");
            let pane = shell.pane(id).map(|pane| {
                let pane = pane.read(cx);
                (
                    pane.bounds().size,
                    pane.last_frame().map(|frame| frame.placeholders),
                    pane.first_text_paint.get().is_some(),
                )
            });
            format!("{} {title:?}: {pane:?}", id.0)
        })
        .collect();
    let last_paint = shell.last_painted.get().map(|at| at.elapsed());
    format!(
        "the scale RSS panels did not settle before timeout; {delivered} frame callbacks delivered; last Shell paint {last_paint:?} ago; shown Tabs {shown:?}; added Bible Tabs (size, placeholders, text painted): {}",
        details.join("; ")
    )
}

/// Open another Bible in a new panel without switching away from the existing Bibles.
fn open_scale_panel(shell: &mut Shell, cx: &mut gpui_kit::Context<Shell>) -> Result<TabId, String> {
    let session = shell.session();
    let open: std::collections::HashSet<_> = session
        .workspace
        .tabs()
        .filter_map(|tab| tab.kind.resource_id())
        .collect();
    let id = session
        .library
        .of_type(obs_model::ResourceType::Bible)
        .map(|entry| &entry.manifest.resource_id)
        .find(|id| !open.contains(id.as_str()))
        .cloned()
        .ok_or("not enough Bibles to fill the scale panels")?;
    let tab = shell
        .run("resource.open", &json!({"id": id, "split": true}))
        .and_then(|out| out["tab"].as_u64())
        .map(TabId)
        .ok_or_else(|| format!("could not open {id} in a scale panel"))?;
    cx.notify();
    Ok(tab)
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
