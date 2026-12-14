//! Drive the real GPUI Shell with the same library and inputs as the egui feature bench.

#[path = "feature/text_size.rs"]
pub(super) mod text_size;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::{
    AnyWindowHandle, Bounds, Entity, HeadlessAppContext, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, ScrollDelta, ScrollEvent,
    TouchPhase, point, px, size,
};
use obs_engine::{JobMode, Session, TabId, TabKind};
use obs_model::Resource;
use obs_reading::bench::{BenchConfig, ScenarioReport};
use obs_scripture::{Book, Passage, RefStyle, Standard, format_passage};
use obs_ui_egui::bench::{
    TOPIC_BENCH_TOPICS, atlas_bench_resources, exegetical_bench_resources,
    get_resources_bench_catalog, search_preview_fixture, search_view_bench_resources,
    topic_bench_resources,
};
use obs_ui_gpui::{
    Shell,
    feature_bench::{self, BodyTiming},
};
use serde_json::{Value, json};

use super::{SETTLE_LIMIT, Samples, text_system};

/// A Shell-driven scenario's run: its samples, one per name it reports.
type Measure = fn(&BenchConfig) -> Result<Vec<Samples>, String>;

/// The Shell-driven feature scenarios (#183) driven through the GPUI Shell (#459): the names
/// each run reports, in report order; whether the report has it (held by the gate), or it
/// runs only with `--only` until it meets its budgets (`[gpui] not_yet` in
/// `xtask/bench.toml`); and the run.
const SHELL_SCENARIOS: [(&[&str], bool, Measure); 9] = [
    (&["atlas"], false, |cfg| atlas(cfg).map(|s| vec![s])),
    (&["search-grid", "search-chart"], false, |cfg| {
        search_views(cfg).map(|(grid, chart)| vec![grid, chart])
    }),
    (&["exegetical-guide"], false, |cfg| {
        exegetical(cfg).map(|s| vec![s])
    }),
    (&["topic-guide"], false, |cfg| {
        topic_guide(cfg).map(|s| vec![s])
    }),
    (&["get-resources"], false, |cfg| {
        get_resources(cfg).map(|s| vec![s])
    }),
    (&["text-size"], true, |cfg| {
        text_size::run(cfg).map(|s| vec![s])
    }),
    (&["text-size-tools"], true, |cfg| {
        text_size::run_tools(cfg).map(|s| vec![s])
    }),
    (&["resource-text-size"], true, |cfg| {
        text_size::run_resource(cfg).map(|s| vec![s])
    }),
    (&["search-preview"], true, |cfg| {
        search_preview(cfg).map(|s| vec![s])
    }),
];

/// Run the Shell-driven scenarios the report has, or only the one named `only` (held or not; a
/// run that reports two names runs for either): each measured one's report, and each failed
/// one's error (a failed scenario is not a sample).
pub(super) fn measure(cfg: &BenchConfig, only: Option<&str>) -> (Vec<ScenarioReport>, Vec<String>) {
    let interval_ms = 1000.0 / f64::from(cfg.refresh_hz);
    let (mut reports, mut errors) = (Vec::new(), Vec::new());
    for (names, held, run) in SHELL_SCENARIOS {
        let wanted = match only {
            Some(only) => names.contains(&only),
            None => held,
        };
        if !wanted {
            continue;
        }
        match run(cfg) {
            Ok(samples) => reports
                .extend((names.iter().zip(samples)).map(|(name, s)| s.report(name, interval_ms))),
            Err(error) => errors.push(format!("{}: {error}", names.join(", "))),
        }
    }
    (reports, errors)
}

/// Only remove the temporary fixture directory this process successfully created.
struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Driver<'a> {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    shell: Entity<Shell>,
    config: &'a BenchConfig,
    interval: Duration,
    painted_at: Instant,
    _fixture: Fixture,
}

impl<'a> Driver<'a> {
    fn new(cfg: &'a BenchConfig, name: &str, resources: &[Resource]) -> Result<Self, String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?;
        let path = std::env::temp_dir().join(format!(
            "obs-gpui-bench-{name}-{}-{}",
            std::process::id(),
            stamp.as_nanos()
        ));
        std::fs::create_dir(&path).map_err(|e| e.to_string())?;
        let fixture = Fixture(path);
        let mut session = Session::new(JobMode::default_for_host());
        for r in resources {
            let path = fixture.0.join(format!("{}.obr", r.manifest.resource_id));
            obs_store::write_obr(r, &path).map_err(|e| e.to_string())?;
        }
        if let Some((path, err)) = session.library.scan(&fixture.0).into_iter().next() {
            return Err(format!("{}: {err}", path.display()));
        }
        session.library.set_preferred_order(
            resources
                .iter()
                .map(|r| r.manifest.resource_id.clone())
                .collect(),
        );
        session.appearance.reduce_motion = !cfg.motion;
        let mut cx = HeadlessAppContext::with_platform(
            text_system(),
            Arc::new(obs_ui_gpui::icons::Assets),
            || Ok(None),
        );
        let (window, shell) = cx
            .update(|cx| {
                obs_ui_gpui::install(cx);
                let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(1400.0), px(900.0)));
                let mut options = obs_ui_gpui::main_window_options(Some(bounds), cx);
                options.show = false;
                obs_ui_gpui::open_main_window(session, options, cx)
            })
            .map_err(|e| e.to_string())?;
        let mut driver = Self {
            cx,
            window,
            shell,
            config: cfg,
            interval: Duration::from_secs_f64(1.0 / f64::from(cfg.refresh_hz)),
            painted_at: Instant::now(),
            _fixture: fixture,
        };
        driver.command("layout.reset", &json!({}))?;
        driver.frame(None, None, |_| Ok(()))?;
        Ok(driver)
    }

    fn command(&mut self, id: &str, args: &Value) -> Result<Value, String> {
        self.cx.update(|cx| {
            self.shell.update(cx, |s, cx| {
                let out = s
                    .run(id, args)
                    .ok_or_else(|| format!("{id} failed with {args}"));
                cx.notify();
                out
            })
        })
    }

    fn frame(
        &mut self,
        target: Option<(TabId, Duration)>,
        input: Option<PlatformInput>,
        action: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(Duration, Option<BodyTiming>), String> {
        let start = Instant::now();
        action(self)?;
        let feature = self
            .cx
            .update_window(self.window, |_, window, cx| {
                if let Some((tab, slowdown)) = target {
                    feature_bench::begin_frame(tab, slowdown);
                }
                if let Some(input) = input {
                    window.dispatch_event(input, cx);
                }
                window.refresh();
                window.draw(cx).clear(cx);
                feature_bench::finish_frame()
            })
            .map_err(|e| e.to_string())?;
        self.painted_at = Instant::now();
        let elapsed = self.painted_at.duration_since(start);
        self.cx.advance_clock(self.interval);
        self.cx.run_until_parked();
        if self.config.pace && elapsed < self.interval {
            std::thread::sleep(self.interval - elapsed);
        }
        Ok((elapsed, feature))
    }

    fn sample(
        &mut self,
        tab: TabId,
        samples: &mut Samples,
        input: Option<PlatformInput>,
        action: impl FnOnce(&mut Self) -> Result<(), String>,
        exempt: bool,
    ) -> Result<(), String> {
        let slowdown = self.config.feature_slowdown;
        self.sample_seeded(tab, samples, input, action, exempt, slowdown)
    }

    /// [`Self::sample`] for an action held to the synchronous budget in its own frame (a key
    /// typed, a chip clicked), as egui's `ActionWork::Budgeted`: the frame also carries the
    /// seeded action work (`OBS_BENCH_ACTION_SLOWDOWN_MS`).
    fn sample_action(
        &mut self,
        tab: TabId,
        samples: &mut Samples,
        input: Option<PlatformInput>,
        action: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let slowdown = self.config.feature_slowdown + self.config.action_slowdown;
        self.sample_seeded(tab, samples, input, action, false, slowdown)
    }

    fn sample_seeded(
        &mut self,
        tab: TabId,
        samples: &mut Samples,
        input: Option<PlatformInput>,
        action: impl FnOnce(&mut Self) -> Result<(), String>,
        exempt: bool,
        slowdown: Duration,
    ) -> Result<(), String> {
        let (elapsed, feature) = self.frame(Some((tab, slowdown)), input, action)?;
        let feature = feature.ok_or_else(|| format!("feature Tab {tab:?} did not paint"))?;
        samples.cpu.push(elapsed.as_secs_f64() * 1000.0);
        if !exempt {
            samples.sync.push(feature.total().as_secs_f64() * 1000.0);
        }
        Ok(())
    }

    fn wait_for(
        &mut self,
        what: &str,
        mut ready: impl FnMut(&mut Self) -> bool,
    ) -> Result<(), String> {
        for _ in 0..SETTLE_LIMIT {
            self.frame(None, None, |_| Ok(()))?;
            if ready(self) {
                return Ok(());
            }
        }
        Err(format!("never saw {what}"))
    }

    fn settle_view(
        &mut self,
        tab: TabId,
        samples: &mut Samples,
        action: impl FnOnce(&mut Self) -> Result<(), String>,
        ready: impl Fn() -> bool,
    ) -> Result<(), String> {
        self.sample(tab, samples, None, action, true)?;
        for waited in 0..SETTLE_LIMIT {
            if ready() {
                samples.settle.push(waited);
                return Ok(());
            }
            self.sample(tab, samples, None, |_| Ok(()), true)?;
        }
        Err("the requested feature view did not draw its results".into())
    }

    fn scroll_view(
        &mut self,
        tab: TabId,
        chart: bool,
        samples: &mut Samples,
        n: usize,
    ) -> Result<(), String> {
        let viewport = |d: &mut Self| {
            d.cx.update(|cx| {
                d.shell
                    .read(cx)
                    .search_tool(tab)
                    .map(|tool| tool.read(cx).bench_viewport(chart))
            })
            .ok_or("Search view is unavailable")
        };
        let (bounds, initial) = viewport(self)?;
        let position = bounds.center();
        let modifiers = Modifiers::default();
        self.frame(
            None,
            Some(
                MouseMoveEvent {
                    position,
                    pressed_button: None,
                    modifiers,
                }
                .to_platform_input(),
            ),
            |_| Ok(()),
        )?;
        for dy in [-30.0, 30.0] {
            for _ in 0..n {
                self.sample(
                    tab,
                    samples,
                    Some(
                        ScrollEvent {
                            position,
                            delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
                            modifiers,
                            touch_phase: TouchPhase::Moved,
                            source: Default::default(),
                        }
                        .to_platform_input(),
                    ),
                    |_| Ok(()),
                    false,
                )?;
            }
            if dy < 0.0 && n > 0 && viewport(self)?.1 == initial {
                return Err("the Search view did not scroll".into());
            }
        }
        Ok(())
    }

    /// Whether the Exegetical Guide shows `book` `chapter`: no Guide work pending, the
    /// chapter's first verse and (when given) its Word by word count drawn in their sections,
    /// and some of the page in view. The page keeps its scroll offset from one chapter to the
    /// next, so the verse and the count may be drawn scrolled past, as egui's check reads its
    /// frame's text wherever it is.
    fn guide_ready(&mut self, tab: TabId, book: Book, chapter: u16, words: Option<usize>) -> bool {
        if self
            .cx
            .update(|cx| self.shell.read(cx).session().guides.is_busy())
        {
            return false;
        }
        let verse = format!("{} {chapter}:1 (BHOT)", book.name());
        let word_by_word = format!(
            "section-{}-{}",
            tab.0,
            obs_engine::GuideSection::WordByWord.id()
        );
        let page = gpui_kit::ElementId::NamedInteger("guide-scroll".into(), tab.0);
        self.cx
            .update_window(self.window, |_, window, _| {
                let texts = gpui_base::test_support::texts(window);
                let has_verse = texts.iter().any(|t| t.text() == verse);
                let has_count = words.is_none_or(|words| {
                    let count = words.to_string();
                    texts.iter().any(|t| {
                        t.text() == count && t.path().iter().any(|id| {
                            matches!(id, gpui_kit::ElementId::Name(name) if name.as_ref() == word_by_word)
                        })
                    })
                });
                let in_view = (texts.iter()).any(|t| t.visible() && t.path().contains(&page));
                has_verse && has_count && in_view
            })
            .unwrap_or(false)
    }

    fn scroll_guide(
        &mut self,
        tab: TabId,
        samples: &mut Samples,
        dy: f32,
        frames: usize,
        require_move: bool,
    ) -> Result<(), String> {
        let viewport = |d: &mut Self| {
            d.cx.update(|cx| d.shell.read(cx).bench_guide_viewport(tab))
                .ok_or("Guide page not laid out")
        };
        let (bounds, before) = viewport(self)?;
        let position = bounds.center();
        let modifiers = Modifiers::default();
        self.frame(
            None,
            Some(
                MouseMoveEvent {
                    position,
                    pressed_button: None,
                    modifiers,
                }
                .to_platform_input(),
            ),
            |_| Ok(()),
        )?;
        for _ in 0..frames {
            self.sample(
                tab,
                samples,
                Some(
                    ScrollEvent {
                        position,
                        delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
                        modifiers,
                        touch_phase: TouchPhase::Moved,
                        source: Default::default(),
                    }
                    .to_platform_input(),
                ),
                |_| Ok(()),
                false,
            )?;
        }
        if require_move && frames > 0 && viewport(self)?.1 == before {
            return Err(format!("Guide Tab {tab:?} did not scroll"));
        }
        Ok(())
    }

    fn topic_ready(&mut self, topic: &str, tab: TabId, subtopics: usize) -> bool {
        if self
            .cx
            .update(|cx| self.shell.read(cx).session().guides.is_busy())
        {
            return false;
        }
        let button = format!("Show all {subtopics} subtopics");
        let id = format!(
            "show-all-{}-{}",
            tab.0,
            obs_engine::GuideSection::TopicalEntries.id()
        );
        self.cx
            .update_window(self.window, |_, window, _| {
                gpui_base::test_support::texts(window)
                    .iter()
                    .any(|t| t.visible() && t.text().eq_ignore_ascii_case(topic))
                    && gpui_base::test_support::snapshots(window).iter().any(|e| {
                        e.label() == Some(button.as_str()) && e.path().iter().any(|part| {
                        matches!(part, gpui_kit::ElementId::Name(name) if name.as_ref() == id)
                    })
                    })
            })
            .unwrap_or(false)
    }

    fn button_center(&mut self, label: &str) -> Option<gpui_kit::Point<gpui_kit::Pixels>> {
        self.cx
            .update_window(self.window, |_, window, _| {
                gpui_base::test_support::snapshots(window)
                    .iter()
                    .find_map(|e| {
                        (e.visible() && e.label() == Some(label)).then(|| e.bounds().center())
                    })
            })
            .ok()
            .flatten()
    }

    fn map_view(&mut self, tab: TabId) -> Result<obs_engine::MapView, String> {
        self.cx
            .update(|cx| {
                self.shell
                    .read(cx)
                    .atlas_ui(tab)
                    .and_then(|atlas| atlas.map().view)
            })
            .ok_or_else(|| "the Atlas has no map view".into())
    }

    fn map_ready(&mut self, tab: TabId, chapter: Passage) -> bool {
        self.cx.update(|cx| {
            let shell = self.shell.read(cx);
            shell.session().workspace.tab(tab).is_some_and(|t| {
                t.history
                    .current()
                    .is_some_and(|verse| chapter.start() <= verse && verse <= chapter.end())
            }) && shell
                .atlas_ui(tab)
                .is_some_and(|atlas| !atlas.map().drawn.places.is_empty())
        }) && self
            .cx
            .update_window(self.window, |_, window, _| {
                // The summary is only emitted after the new passage's place data arrived.
                let prefix = format!("{} · ", format_passage(chapter, &Standard, RefStyle::Short));
                gpui_base::test_support::snapshots(window).iter().any(|e| {
                    e.visible()
                        && e.label().is_some_and(|label| label.starts_with(&prefix))
                        && e.path().contains(&gpui_kit::ElementId::NamedInteger(
                            "atlas-status".into(),
                            tab.0,
                        ))
                })
            })
            .unwrap_or(false)
    }
}

pub(super) fn exegetical(cfg: &BenchConfig) -> Result<Samples, String> {
    let (resources, chapters) =
        exegetical_bench_resources().ok_or("building the Exegetical fixture failed")?;
    let mut driver = Driver::new(cfg, "exegetical", &resources)?;
    let bible = driver
        .cx
        .update(|cx| {
            driver
                .shell
                .read(cx)
                .session()
                .workspace
                .tabs()
                .find_map(|t| (t.kind == TabKind::Resource("bench-bible".into())).then_some(t.id))
        })
        .ok_or("no Bible Tab")?;
    driver.command("tab.go", &json!({"tab": bible.0, "text": "Gen 24:1"}))?;
    let tab = driver.command(
        "guide.exegetical_guide",
        &json!({"passage": "Gen 24", "split": true}),
    )?["tab"]
        .as_u64()
        .map(TabId)
        .ok_or("no Exegetical Guide Tab")?;
    driver.wait_for("Genesis 24 word by word", |d| {
        d.guide_ready(tab, Book::Genesis, 24, None)
    })?;
    let mut samples = Samples::default();
    driver.scroll_guide(tab, &mut samples, -60.0, cfg.tool_frames, true)?;
    driver.scroll_guide(tab, &mut samples, 60.0, cfg.tool_frames / 2, true)?;
    for &(book, chapter, words) in chapters.iter().cycle().take(cfg.tool_steps) {
        let passage =
            Passage::chapter(&Standard, book, chapter).ok_or("invalid benchmark chapter")?;
        let text = format_passage(passage, &Standard, RefStyle::Short);
        driver.sample(
            tab,
            &mut samples,
            None,
            |d| {
                d.command("tab.go", &json!({"tab": tab.0, "text": text}))
                    .map(|_| ())
            },
            true,
        )?;
        let mut waited = 0;
        while !driver.guide_ready(tab, book, chapter, Some(words)) {
            if waited == SETTLE_LIMIT {
                return Err(format!(
                    "{text}: Exegetical Guide did not draw {words} words"
                ));
            }
            driver.sample(tab, &mut samples, None, |_| Ok(()), true)?;
            waited += 1;
        }
        samples.settle.push(waited);
        driver.scroll_guide(tab, &mut samples, -60.0, cfg.tool_frames / 4, false)?;
    }
    Ok(samples)
}

pub(super) fn topic_guide(cfg: &BenchConfig) -> Result<Samples, String> {
    let resources = topic_bench_resources().ok_or("building the Topic Guide fixture failed")?;
    let mut driver = Driver::new(cfg, "topic", &resources)?;
    let (first, count, _) = TOPIC_BENCH_TOPICS[0];
    let tab = driver.command("guide.topic_guide", &json!({"topic": first, "split": true}))?["tab"]
        .as_u64()
        .map(TabId)
        .ok_or("no Topic Guide Tab")?;
    driver.wait_for("the Prayer topic and topical entries", |d| {
        d.topic_ready(first, tab, count)
    })?;
    let mut samples = Samples::default();
    let half = cfg.tool_frames / 2;
    driver.scroll_guide(tab, &mut samples, -60.0, half, true)?;
    driver.scroll_guide(tab, &mut samples, 60.0, half, true)?;
    let button = format!("Show all {count} subtopics");
    let mut position = driver.button_center(&button);
    for _ in 0..SETTLE_LIMIT {
        if position.is_some() {
            break;
        }
        driver.scroll_guide(tab, &mut samples, -60.0, 1, true)?;
        position = driver.button_center(&button);
    }
    let position = position.ok_or("Show all subtopics never came into view")?;
    let modifiers = Modifiers::default();
    let inputs = [
        MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        }
        .to_platform_input(),
        MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }
        .to_platform_input(),
        MouseUpEvent {
            position,
            button: MouseButton::Left,
            modifiers,
            click_count: 1,
        }
        .to_platform_input(),
    ];
    for input in inputs {
        driver.sample(tab, &mut samples, Some(input), |_| Ok(()), false)?;
    }
    // The new control is laid out below the expanded list, outside the viewport.
    let expanded = |d: &mut Driver<'_>| {
        d.cx.update_window(d.window, |_, window, _| {
            gpui_base::test_support::snapshots(window)
                .iter()
                .any(|e| e.label() == Some("Show fewer"))
        })
        .unwrap_or(false)
    };
    driver.wait_for("expanded Topic Guide list", expanded)?;
    driver.scroll_guide(tab, &mut samples, 120.0, half, true)?;
    driver.scroll_guide(tab, &mut samples, -60.0, cfg.tool_frames, true)?;
    for &(topic, subtopics, _) in TOPIC_BENCH_TOPICS
        .iter()
        .cycle()
        .skip(1)
        .take(cfg.tool_steps)
    {
        driver.sample(
            tab,
            &mut samples,
            None,
            |d| {
                let opened = d.command("guide.topic_guide", &json!({"topic": topic}))?;
                if opened["tab"].as_u64() != Some(tab.0) {
                    return Err(format!("{topic}: Topic Guide opened in another Tab"));
                }
                Ok(())
            },
            true,
        )?;
        let mut waited = 0;
        while !driver.topic_ready(topic, tab, subtopics) {
            if waited == SETTLE_LIMIT {
                return Err(format!(
                    "Topic Guide did not draw {topic} and its topical entries"
                ));
            }
            driver.sample(tab, &mut samples, None, |_| Ok(()), true)?;
            waited += 1;
        }
        samples.settle.push(waited);
        driver.scroll_guide(tab, &mut samples, -60.0, cfg.tool_frames / 4, true)?;
    }
    Ok(samples)
}

pub(super) fn get_resources(cfg: &BenchConfig) -> Result<Samples, String> {
    use obs_engine::get_bibles::ResourceFilter;
    use obs_ui_gpui::resources::SEARCH_LABEL;

    let bible = obs_reading::bench::synthetic_bible_resource()
        .ok_or("building the benchmark Bible failed")?;
    let mut driver = Driver::new(cfg, "get-resources", &[bible])?;
    let fetched_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let catalog = get_resources_bench_catalog(fetched_at);
    let count = catalog.listings.len();
    // Keep a reference list independent of the search index and the view's row builder.
    let mut expected_rows = catalog.listings.clone();
    driver.cx.update(|cx| {
        expected_rows.extend(
            driver
                .shell
                .read(cx)
                .session()
                .get_bibles
                .open_sources()
                .iter()
                .map(|source| source.listing()),
        );
    });
    let path = driver._fixture.0.join("catalog.json");
    let value = serde_json::to_value(catalog).map_err(|e| e.to_string())?;
    std::fs::write(&path, obs_model::canonical_json(&value).to_string())
        .map_err(|e| e.to_string())?;
    driver.cx.update(|cx| {
        driver
            .shell
            .update(cx, |s, _| s.session_mut().get_bibles.set_cache_path(path))
    });
    let tab = driver.command(
        "library.get_resources",
        &json!({"type": "all", "split": true}),
    )?["tab"]
        .as_u64()
        .map(TabId)
        .ok_or("no Get Resources Tab")?;
    let viewport = |d: &mut Driver<'_>| {
        d.cx.update(|cx| {
            d.shell
                .read(cx)
                .get_resources()
                .map(|v| v.read(cx).bench_viewport())
        })
        .ok_or("no Get Resources viewport")
    };
    driver.wait_for("cached catalog and search field", |d| {
        d.cx.update(|cx| {
            d.shell
                .read(cx)
                .session()
                .get_bibles
                .catalog()
                .is_some_and(|c| c.listings.len() == count)
        }) && d.button_center(SEARCH_LABEL).is_some()
    })?;
    let catalog_titles: std::collections::HashSet<_> =
        expected_rows.iter().map(|row| row.title.as_str()).collect();
    let check_rows =
        |d: &mut Driver<'_>, query: &str, filter: ResourceFilter| -> Result<bool, String> {
            // Featured and Open catalogue sections sit above the All results and are not
            // narrowed by the text query. Use their lengths only to locate the All section.
            let all_heading = d.cx.update(|cx| {
                let gb = &d.shell.read(cx).session().get_bibles;
                gb.sections(filter, gb.licence_filter())
                    .iter()
                    .map(|(_, rows)| 1 + rows.len())
                    .sum::<usize>()
            });
            let titles: Vec<_> = expected_rows
                .iter()
                .filter(|row| {
                    filter.accepts(row)
                        && [&row.title, &row.abbreviation, &row.module]
                            .iter()
                            .any(|field| field.to_lowercase().contains(query))
                })
                .map(|row| row.title.as_str())
                .collect();
            let header_id = format!("get-resources-heading-{all_heading}");
            let count_text = format!(" · {}", titles.len());
            d.cx.update_window(d.window, |_, window, _| {
                let texts = gpui_base::test_support::texts(window);
                let mut saw_results = false;
                for text in texts.iter().filter(|t| t.visible()) {
                    for id in text.path() {
                        let gpui_kit::ElementId::Name(name) = id else {
                            continue;
                        };
                        if name.as_ref() == header_id {
                            if !text.text().ends_with(&count_text) {
                                return Err(format!(
                                    "wrong catalog count {:?} for {filter:?}, {query:?}",
                                    text.text()
                                ));
                            }
                            saw_results = true;
                        }
                        if name
                            .strip_prefix("get-resources-row-")
                            .and_then(|n| n.parse::<usize>().ok())
                            .is_some_and(|n| n > all_heading)
                            && catalog_titles.contains(text.text())
                        {
                            if !titles.contains(&text.text()) {
                                return Err(format!(
                                    "unexpected catalog row {:?} for {filter:?}, {query:?}",
                                    text.text()
                                ));
                            }
                            saw_results = true;
                        }
                    }
                }
                let empty = texts.iter().any(|text| {
                    text.visible() && text.text() == obs_ui_gpui::resources::NOTHING_MATCHES
                });
                if empty != titles.is_empty() {
                    return Err(format!(
                        "wrong catalog empty state for {filter:?}, {query:?}"
                    ));
                }
                Ok(saw_results)
            })
            .map_err(|e| e.to_string())?
        };
    check_rows(&mut driver, "", ResourceFilter::All)?;
    let mut samples = Samples::default();
    let position = driver
        .button_center(SEARCH_LABEL)
        .ok_or("no visible catalog search field")?;
    let modifiers = Modifiers::default();
    for input in [
        MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        }
        .to_platform_input(),
        MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }
        .to_platform_input(),
        MouseUpEvent {
            position,
            button: MouseButton::Left,
            modifiers,
            click_count: 1,
        }
        .to_platform_input(),
    ] {
        driver.frame(None, Some(input), |_| Ok(()))?;
    }
    let query = "rabe";
    for _ in 0..cfg.tool_steps.div_ceil(2) {
        let type_keys = (0..query.len()).map(|n| (&query[n..n + 1], &query[..n + 1]));
        let erase_keys = (0..query.len()).rev().map(|n| ("backspace", &query[..n]));
        for (key, typed) in type_keys.chain(erase_keys) {
            let key = gpui_kit::Keystroke::parse(key).map_err(|e| e.to_string())?;
            driver.sample_action(tab, &mut samples, None, |d| {
                d.cx.update_window(d.window, |_, window, cx| {
                    window.dispatch_keystroke(key, cx);
                })
                .map_err(|e| e.to_string())
            })?;
            let drawn = driver
                .cx
                .update_window(driver.window, |_, window, _| {
                    gpui_base::test_support::snapshots(window).iter().any(|e| {
                        e.visible()
                            && e.label() == Some(SEARCH_LABEL)
                            && e.value().unwrap_or_default() == typed
                    })
                })
                .map_err(|e| e.to_string())?;
            if !drawn {
                return Err(format!(
                    "Get Resources did not draw the search query {typed:?}"
                ));
            }
            check_rows(&mut driver, typed, ResourceFilter::All)?;
            samples.settle.push(0);
        }
    }
    for filter in [
        ResourceFilter::Type(obs_model::ResourceType::Bible),
        ResourceFilter::All,
    ] {
        let label = filter.label();
        let id = format!("get-resources-type-{label}");
        let position = driver.cx.update_window(driver.window, |_, window, _| {
            gpui_base::test_support::snapshots(window).iter().find_map(|e| {
                (e.visible() && e.path().iter().any(|part| matches!(part, gpui_kit::ElementId::Name(name) if name.as_ref() == id)))
                    .then(|| e.bounds().center())
            })
        }).map_err(|e| e.to_string())?.ok_or_else(|| format!("cannot find the {label} chip"))?;
        for input in [
            MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers,
            }
            .to_platform_input(),
            MouseDownEvent {
                position,
                button: MouseButton::Left,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
        ] {
            driver.frame(None, Some(input), |_| Ok(()))?;
        }
        driver.sample_action(
            tab,
            &mut samples,
            Some(
                MouseUpEvent {
                    position,
                    button: MouseButton::Left,
                    modifiers,
                    click_count: 1,
                }
                .to_platform_input(),
            ),
            |_| Ok(()),
        )?;
        let selected = driver.cx.update_window(driver.window, |_, window, _| {
            gpui_base::test_support::snapshots(window).iter().any(|e| {
                e.visible() && e.selected() == Some(true)
                    && e.path().iter().any(|part| matches!(part, gpui_kit::ElementId::Name(name) if name.as_ref() == id))
            })
        }).map_err(|e| e.to_string())?;
        if !selected {
            return Err(format!(
                "Get Resources did not draw the {label} filter as selected"
            ));
        }
        check_rows(&mut driver, "", filter)?;
        samples.settle.push(0);
    }
    let (bounds, _) = viewport(&mut driver)?;
    let position = bounds.center();
    let mut saw_scrolled_results = false;
    driver.frame(
        None,
        Some(
            MouseMoveEvent {
                position,
                modifiers,
                pressed_button: None,
            }
            .to_platform_input(),
        ),
        |_| Ok(()),
    )?;
    for (dy, frames) in [(-50.0, cfg.tool_frames), (50.0, cfg.tool_frames / 2)] {
        let (_, before) = viewport(&mut driver)?;
        for _ in 0..frames {
            driver.sample(
                tab,
                &mut samples,
                Some(
                    ScrollEvent {
                        position,
                        delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
                        modifiers,
                        touch_phase: TouchPhase::Moved,
                        source: Default::default(),
                    }
                    .to_platform_input(),
                ),
                |_| Ok(()),
                false,
            )?;
        }
        if frames > 0 && viewport(&mut driver)?.1 == before {
            return Err("the Get Resources list did not scroll".into());
        }
        saw_scrolled_results |= check_rows(&mut driver, "", ResourceFilter::All)?;
    }
    if !saw_scrolled_results {
        return Err("the benchmark never exposed the All Resources results".into());
    }
    Ok(samples)
}

/// Type the egui queries through the Command box. Check the real dropdown rows, not
/// just the engine result, and time from the final keystroke through the first paint.
pub(super) fn search_preview(cfg: &BenchConfig) -> Result<Samples, String> {
    let (resources, queries) = search_preview_fixture()?;
    let mut driver = Driver::new(cfg, "search-preview", &resources)?;
    let cache = driver._fixture.0.join("search-cache");
    driver.cx.update(|cx| {
        driver.shell.update(cx, |s, _| {
            s.session_mut().set_search_cache_dir(cache);
            s.session_mut().refresh_search_indexes();
        });
    });
    driver.wait_for("Search preview indexes", |d| {
        d.cx.update(|cx| {
            let s = d.shell.read(cx).session();
            !s.search.is_building()
                && resources
                    .iter()
                    .all(|r| s.search.is_ready(&r.manifest.resource_id))
        })
    })?;
    let bible = driver
        .cx
        .update(|cx| {
            driver
                .shell
                .read(cx)
                .session()
                .workspace
                .tabs()
                .find(|t| t.kind.resource_id() == Some("bench-a"))
                .map(|t| t.id)
        })
        .ok_or("no preferred Bible Tab beneath the preview")?;
    let mut samples = Samples::default();
    for query in queries.into_iter().cycle().take(cfg.tool_steps) {
        driver.command("command_box.focus", &json!({}))?;
        for _ in 0..3 {
            driver.sample(bible, &mut samples, None, |_| Ok(()), false)?;
        }
        let mut start = None;
        let mut keys = query.chars().peekable();
        while let Some(c) = keys.next() {
            let last = keys.peek().is_none();
            let type_key = |d: &mut Driver<'_>| {
                let key = gpui_kit::Keystroke {
                    key: if c == ' ' {
                        "space".into()
                    } else {
                        c.to_ascii_lowercase().to_string()
                    },
                    key_char: Some(c.to_string()),
                    ..Default::default()
                };
                d.cx.update_window(d.window, |_, w, cx| {
                    if last {
                        start = Some(Instant::now());
                    }
                    w.dispatch_keystroke(key, cx);
                })
                .map_err(|e| e.to_string())
            };
            // The last key is the action timed to its hits, held to the budget in its own
            // frame as egui's is.
            if last {
                driver.sample_action(bible, &mut samples, None, type_key)?;
            } else {
                driver.sample(bible, &mut samples, None, type_key, false)?;
            }
            if !last {
                for _ in 1..4 {
                    driver.sample(bible, &mut samples, None, |_| Ok(()), false)?;
                }
            }
        }
        let start = start.ok_or("empty Search preview query")?;
        let mut settled = false;
        for waited in 0..SETTLE_LIMIT {
            if preview_painted(&mut driver, query)? {
                let ms = driver.painted_at.duration_since(start).as_secs_f64() * 1000.0;
                samples.action_ms.push(ms);
                samples.settle.push(waited);
                settled = true;
                break;
            }
            driver.sample(bible, &mut samples, None, |_| Ok(()), false)?;
        }
        if !settled {
            return Err(format!("Search preview did not paint hits for {query:?}"));
        }
        driver.sample(
            bible,
            &mut samples,
            None,
            |d| {
                d.cx.update_window(d.window, |_, w, cx| {
                    let key = gpui_kit::Keystroke {
                        key: "escape".into(),
                        ..Default::default()
                    };
                    w.dispatch_keystroke(key, cx);
                })
                .map_err(|e| e.to_string())
            },
            false,
        )?;
        for _ in 1..3 {
            driver.sample(bible, &mut samples, None, |_| Ok(()), false)?;
        }
    }
    Ok(samples)
}

/// Observe milestones at frame boundaries. This cannot measure worker time directly:
/// engine hits become observable only after the UI polls the job queue.
/// Whether the last frame drew every hit of `query` in the Command box's dropdown: each row's
/// reference, and its Verse's text through the text pipeline (laid out by a worker, then its
/// glyphs painted where they show, not the faint bar that stands for it until then), not just
/// the engine's result.
fn preview_painted(driver: &mut Driver<'_>, query: &str) -> Result<bool, String> {
    driver
        .cx
        .update_window(driver.window, |_, window, cx| {
            let shell = driver.shell.read(cx);
            let obs_engine::SearchPreview::Hits(hits) = shell.session().search_preview() else {
                return false;
            };
            if shell.command_box().text(cx) != query
                || hits.query != query
                || hits.hits.is_empty()
                || shell.command_box().verses_drawn != hits.hits.len()
            {
                return false;
            }
            let texts = gpui_base::test_support::texts(window);
            let verses = obs_ui_gpui::reading::observed::snippet_glyphs();
            hits.hits.iter().all(|hit| {
                let id = format!("command-box-hit-{}", hit.open_params(false));
                let reference_shown = texts.iter().any(|text| {
                    let in_row = text.path().iter().any(|part| {
                        matches!(part, gpui_kit::ElementId::Name(name) if name.as_ref() == id)
                    });
                    in_row && text.visible() && text.text() == hit.reference
                });
                let verse_painted = verses
                    .iter()
                    .any(|(text, glyphs)| *text == hit.snippet.text && !glyphs.is_empty());
                reference_shown && verse_painted
            })
        })
        .map_err(|e| e.to_string())
}

pub(super) fn search_views(cfg: &BenchConfig) -> Result<(Samples, Samples), String> {
    use obs_ui_gpui::search_views::observed;

    let resources = search_view_bench_resources()?;
    let ids: Vec<_> = resources
        .iter()
        .map(|r| r.manifest.resource_id.clone())
        .collect();
    let mut driver = Driver::new(cfg, "search-views", &resources)?;
    let cache = driver._fixture.0.join("search-cache");
    driver.cx.update(|cx| {
        driver.shell.update(cx, |s, _| {
            s.session_mut().set_search_cache_dir(cache);
            s.session_mut().refresh_search_indexes();
        })
    });
    driver.wait_for("search indexes", |d| {
        d.cx.update(|cx| {
            let search = &d.shell.read(cx).session().search;
            !search.is_building() && ids.iter().all(|id| search.is_ready(id))
        })
    })?;
    let tab = driver.command(
        "search.run",
        &json!({
            "text": "LORD", "bibles": ids.join(","), "scope": "Whole Bible", "split": true,
        }),
    )?["tab"]
        .as_u64()
        .map(TabId)
        .ok_or("no Search Tab")?;
    driver.wait_for("search results", |d| {
        d.cx.update(|cx| {
            let session = d.shell.read(cx).session();
            !session.bible_search_running()
                && session
                    .search_tab(tab)
                    .and_then(|t| t.all_results())
                    .is_some_and(|r| !r.rows.is_empty())
        })
    })?;

    let mut grid = Samples::default();
    let mut chart = Samples::default();
    let half = cfg.tool_frames / 2;
    for _ in 0..cfg.tool_steps.div_ceil(2) {
        driver.settle_view(
            tab,
            &mut grid,
            |d| {
                d.command("search.view", &json!({"tab": tab.0, "value": "grid"}))
                    .map(|_| ())
            },
            || observed::cells().len() == Book::ALL.len() * ids.len(),
        )?;
        driver.scroll_view(tab, false, &mut grid, half)?;
        driver.command("search.view", &json!({"tab": tab.0, "value": "verses"}))?;
        driver.frame(None, None, |_| Ok(()))?;
    }
    for _ in 0..cfg.tool_steps.div_ceil(2) {
        driver.settle_view(
            tab,
            &mut chart,
            |d| {
                d.command("search.view", &json!({"tab": tab.0, "value": "chart"}))?;
                d.command("search.chart", &json!({"tab": tab.0, "value": "books"}))
                    .map(|_| ())
            },
            || observed::bars().len() == Book::ALL.len(),
        )?;
        driver.scroll_view(tab, true, &mut chart, half / 2)?;
        driver.settle_view(
            tab,
            &mut chart,
            |d| {
                d.command("search.chart", &json!({"tab": tab.0, "value": "Psalms"}))
                    .map(|_| ())
            },
            || {
                observed::bars()
                    .iter()
                    .any(|(label, _)| label == &format!("{} 119", Book::Psalms.abbrev()))
            },
        )?;
        driver.scroll_view(tab, true, &mut chart, half / 2)?;
        driver.command("search.view", &json!({"tab": tab.0, "value": "verses"}))?;
        driver.frame(None, None, |_| Ok(()))?;
    }
    Ok((grid, chart))
}

pub(super) fn atlas(cfg: &BenchConfig) -> Result<Samples, String> {
    let (resources, busy) = atlas_bench_resources().ok_or("building the Atlas fixture failed")?;
    let mut driver = Driver::new(cfg, "atlas", &resources)?;
    let bible = driver
        .cx
        .update(|cx| {
            driver
                .shell
                .read(cx)
                .session()
                .workspace
                .tabs()
                .find_map(|t| (t.kind == TabKind::Resource("bench-bible".into())).then_some(t.id))
        })
        .ok_or("no Bible Tab")?;
    driver.command(
        "tab.go",
        &json!({ "tab": bible.0, "text": format!("Gen {busy}:1") }),
    )?;
    let tab = driver.command("tool.atlas", &json!({"split": true}))?["tab"]
        .as_u64()
        .map(TabId)
        .ok_or("no Atlas Tab")?;
    driver.command("tab.link", &json!({"tab": tab.0, "set": "A"}))?;
    let chapter = |book, number| {
        Passage::chapter(&Standard, book, number).ok_or("invalid Atlas benchmark chapter")
    };
    let initial = chapter(Book::Genesis, busy)?;
    for _ in 0..SETTLE_LIMIT {
        driver.frame(None, None, |_| Ok(()))?;
        if driver.map_ready(tab, initial) {
            break;
        }
    }
    if !driver.map_ready(tab, initial) {
        return Err("the initial Atlas places did not appear".into());
    }
    let bounds = driver
        .cx
        .update(|cx| {
            driver
                .shell
                .read(cx)
                .atlas_ui(tab)
                .and_then(|atlas| atlas.map().drawn.bounds)
        })
        .ok_or("the Atlas map was not drawn")?;
    let center = point(bounds.left() + bounds.size.width * 0.35, bounds.center().y);
    let mut samples = Samples::default();
    let mut at = center;
    let modifiers = Modifiers::default();
    fn noop(_: &mut Driver<'_>) -> Result<(), String> {
        Ok(())
    }
    driver.frame(
        None,
        Some(
            MouseMoveEvent {
                position: center,
                pressed_button: None,
                modifiers,
            }
            .to_platform_input(),
        ),
        noop,
    )?;
    let unpanned = driver.map_view(tab)?.center;
    driver.sample(
        tab,
        &mut samples,
        Some(
            MouseDownEvent {
                button: MouseButton::Left,
                position: center,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
        ),
        noop,
        false,
    )?;
    for frame in 0..cfg.tool_frames {
        let dx = if (frame / 30) % 2 == 0 { 3.0 } else { -3.0 };
        at.x += px(dx);
        at.y += px(dx * 0.5);
        driver.sample(
            tab,
            &mut samples,
            Some(
                MouseMoveEvent {
                    position: at,
                    pressed_button: Some(MouseButton::Left),
                    modifiers,
                }
                .to_platform_input(),
            ),
            noop,
            false,
        )?;
        if frame == cfg.tool_frames.min(30).saturating_sub(1)
            && driver.map_view(tab)?.center == unpanned
        {
            return Err("the Atlas did not pan when dragged".into());
        }
    }
    driver.sample(
        tab,
        &mut samples,
        Some(
            MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
        ),
        noop,
        false,
    )?;
    for dy in [40.0, -40.0] {
        let before = driver.map_view(tab)?.scale;
        for _ in 0..cfg.tool_frames / 4 {
            driver.sample(
                tab,
                &mut samples,
                Some(
                    ScrollEvent {
                        position: center,
                        delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
                        modifiers,
                        touch_phase: TouchPhase::Moved,
                        source: Default::default(),
                    }
                    .to_platform_input(),
                ),
                noop,
                false,
            )?;
        }
        if cfg.tool_frames >= 4 && driver.map_view(tab)?.scale == before {
            return Err(format!("the Atlas did not zoom for wheel delta {dy}"));
        }
    }
    let chapters = [
        (Book::Genesis, 1),
        (Book::Exodus, busy),
        (Book::Leviticus, 3),
        (Book::Numbers, busy),
        (Book::Deuteronomy, 2),
        (Book::Genesis, busy),
    ];
    for &(book, number) in chapters.iter().cycle().take(cfg.tool_steps) {
        let passage = chapter(book, number)?;
        let text = format!("{} {number}:1", book.name());
        driver.sample(
            tab,
            &mut samples,
            None,
            |driver| {
                driver
                    .command("tab.go", &json!({"tab": bible.0, "text": text}))
                    .map(|_| ())
            },
            true,
        )?;
        let mut waited = 0;
        while waited < SETTLE_LIMIT && !driver.map_ready(tab, passage) {
            driver.sample(tab, &mut samples, None, noop, true)?;
            waited += 1;
        }
        samples.settle.push(waited);
    }
    Ok(samples)
}
