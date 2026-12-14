//! The GPUI headless bench (#384): the reading scenarios of `cargo xtask bench` (#19) drawn
//! through GPUI, as egui draws them in `obs_reading::bench`.
//!
//! Four bare [`ReadingPane`]s, 480 points wide and 900 high, side by side in one window, over
//! the bench's synthetic Torah (`obs_reading::bench::synthetic_bible`), frame by frame at
//! the display refresh rate and paced in real time, so the layout workers get the time a frame
//! leaves them. A frame is GPUI's `Window::draw`: layout, prepaint (the panes lay out within
//! one 2 ms budget a frame, shared as the egui bench shares it: `reading::bench_budget`) and
//! paint, our glyphs through `Window::paint_glyph` (ADR 0004's #372
//! amendment) with the platform's own text system rasterizing them into GPUI's sprite atlas.
//! GPU work is not included: GPUI's `HeadlessAppContext` runs on its test platform with no
//! renderer, as egui's bench stops before the GPU.
//!
//! Scenarios, as egui's: `steady`, `fling`, `jumps` (Link-set routing through the engine's
//! `Workspace`), then `interlinear`, `reading-layout`, `find`, `filters` and `resize`. Then the
//! Shell-driven feature scenarios (#459, `headless/feature.rs`): the real GPUI Shell over egui's
//! fixtures and inputs, its feature Tab's own build, layout, prepaint and paint timed for the
//! synchronous budget (`obs_ui_gpui::feature_bench`, as egui's `TimedTab`). Those not held yet
//! are in `[gpui] not_yet` in `xtask/bench.toml`.
//!
//! `cargo bench -p obs-ui-gpui --bench headless -- [--hz N] [--quick] [--reduce-motion]
//! [--json OUT] [--only SCENARIO]`; `cargo xtask bench --ui gpui` runs it and holds it to
//! `xtask/bench.toml`. `OBS_BENCH_SLOWDOWN_MS` adds that much to every reading layout,
//! `OBS_BENCH_FEATURE_SLOWDOWN_MS` to every frame of a feature Tab and
//! `OBS_BENCH_ACTION_SLOWDOWN_MS` to an action's own frame (the gate must fail on each).

use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, HeadlessAppContext, IntoElement,
    ParentElement as _, Render, Styled as _, Window, div, px, size,
};
use obs_layout::TextSettings;
use obs_reading::bench::{BenchConfig, BenchReport, ScenarioReport};
use obs_reading::{InterlinearSource, ReadingDoc};
use obs_ui_gpui::filters::{FilterSource, OriginalBible};
use obs_ui_gpui::reading::ReadingPane;

#[path = "headless/feature.rs"]
mod feature;

/// Most frames an action may take to show its result before the bench gives up on it.
const SETTLE_LIMIT: usize = 600;

/// A word the synthetic Bible has a few dozen times, far apart: each Find step jumps.
const FIND_SPARSE: &str = "moses";

fn main() -> ExitCode {
    let mut cfg = BenchConfig::default();
    let mut json: Option<String> = None;
    // `--only NAME`: one Shell-driven feature scenario, for diagnostics, instead of the report.
    let mut only = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--hz" => cfg.refresh_hz = it.next().and_then(|v| v.parse().ok()).unwrap_or(60.0),
            "--json" => json = it.next(),
            "--only" => only = it.next(),
            "--quick" => {
                cfg.steady_frames = 120;
                cfg.flings = 1;
                cfg.jumps = 4;
                cfg.tool_frames = 30;
                cfg.tool_steps = 2;
            }
            "--reduce-motion" => cfg.motion = false,
            // `cargo bench` passes `--bench`; nothing else is read.
            _ => {}
        }
    }
    // What the tests read of each painted block is not the app's work.
    obs_ui_gpui::reading::observed::record_paragraphs(false);
    if let Some(ms) = std::env::var("OBS_BENCH_SLOWDOWN_MS")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
    {
        obs_reading::set_layout_slowdown(Duration::from_secs_f64(ms / 1000.0));
        eprintln!("bench (gpui): seeded slowdown of {ms} ms per layout");
    }
    // The Shell-driven scenarios' seeds, as egui's bench reads them (`apps/openbible`).
    for (var, seed) in [
        ("OBS_BENCH_FEATURE_SLOWDOWN_MS", &mut cfg.feature_slowdown),
        ("OBS_BENCH_ACTION_SLOWDOWN_MS", &mut cfg.action_slowdown),
    ] {
        if let Some(ms) = std::env::var(var)
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|ms| ms.is_finite() && (0.0..=1000.0).contains(ms))
        {
            *seed = Duration::from_secs_f64(ms / 1000.0);
            eprintln!("bench (gpui): seeded {var} of {ms} ms");
        }
    }
    let text = match only {
        Some(name) => {
            let (scenarios, errors) = feature::measure(&cfg, Some(&name));
            if let Some(error) = errors.first() {
                eprintln!("bench (gpui): {error}");
                return ExitCode::FAILURE;
            }
            if scenarios.is_empty() {
                eprintln!("bench (gpui): --only {name}: no such Shell-driven scenario");
                return ExitCode::FAILURE;
            }
            serde_json::to_string_pretty(&scenarios)
        }
        None => {
            let mut report = run(obs_reading::bench::synthetic_bible(), &cfg);
            let (scenarios, errors) = feature::measure(&cfg, None);
            report.scenarios.extend(scenarios);
            report.feature_errors.extend(errors);
            serde_json::to_string_pretty(&report)
        }
    }
    .unwrap_or_default();
    match json {
        Some(path) => {
            if let Err(e) = std::fs::write(&path, &text) {
                eprintln!("bench (gpui): {path}: {e}");
                return ExitCode::FAILURE;
            }
        }
        None => println!("{text}"),
    }
    ExitCode::SUCCESS
}

/// The text system the panes are shaped and rasterized with: the platform's own (Core Text on
/// macOS, DirectWrite on Windows); on Linux GPUI's cosmic-text system over the bundled fonts
/// only, as the rendering tests draw (the reading fonts are bundled either way).
#[cfg(target_os = "linux")]
fn text_system() -> Arc<dyn gpui_kit::PlatformTextSystem> {
    Arc::new(gpui_wgpu::CosmicTextSystem::new_without_system_fonts(
        obs_ui_gpui::theme::DEFAULT_INTERFACE_FAMILY,
    ))
}

#[cfg(not(target_os = "linux"))]
fn text_system() -> Arc<dyn gpui_kit::PlatformTextSystem> {
    gpui_kit::platform::current_platform(true).text_system()
}

/// The window's view: the panes side by side, each as wide as its entry in `widths`.
struct Root {
    panes: Vec<Entity<ReadingPane>>,
    widths: Vec<f32>,
}

impl Render for Root {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .size_full()
            .children(self.panes.iter().zip(&self.widths).map(|(pane, w)| {
                div()
                    .flex_none()
                    .w(px(*w))
                    .h_full()
                    .overflow_hidden()
                    .child(pane.clone())
            }))
    }
}

/// Frame samples of one scenario (the egui bench's `Samples`).
#[derive(Default)]
struct Samples {
    cpu: Vec<f64>,
    sync: Vec<f64>,
    placeholder_frames: usize,
    settle: Vec<usize>,
    action_ms: Vec<f64>,
}

fn percentile(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let i = ((s.len() as f64 - 1.0) * p).round() as usize;
    s[i.min(s.len() - 1)]
}

impl Samples {
    fn report(&self, name: &str, interval_ms: f64) -> ScenarioReport {
        let missed = self.cpu.iter().filter(|&&c| c > interval_ms).count();
        ScenarioReport {
            name: name.into(),
            frames: self.cpu.len(),
            missed_frames: missed,
            missed_pct: 100.0 * missed as f64 / self.cpu.len().max(1) as f64,
            placeholder_frames: self.placeholder_frames,
            cpu_p50_ms: percentile(&self.cpu, 0.5),
            cpu_p99_ms: percentile(&self.cpu, 0.99),
            sync_layout_p50_ms: percentile(&self.sync, 0.5),
            sync_layout_p99_ms: percentile(&self.sync, 0.99),
            sync_layout_max_ms: self.sync.iter().copied().fold(0.0, f64::max),
            settle_frames_max: self.settle.iter().copied().max(),
            action_ms_max: self.action_ms.iter().copied().reduce(f64::max),
        }
    }
}

struct Bench {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    root: Entity<Root>,
    panes: Vec<Entity<ReadingPane>>,
    cfg: BenchConfig,
    interval: Duration,
}

impl Bench {
    /// One frame of every pane, `extra` (a scroll, a jump) done first and counted in its time.
    /// Returns each pane's placeholder count; a pane whose Visual filters have blocks in view
    /// still unmatched counts one (#211).
    fn frame(
        &mut self,
        samples: &mut Samples,
        extra: impl FnOnce(&[Entity<ReadingPane>], &mut App),
    ) -> Vec<usize> {
        let panes = self.panes.clone();
        let start = Instant::now();
        // One UI budget per frame, shared by every pane (#19: ≤ 2 ms a frame), as egui's; the
        // Shell-driven scenarios after these give each pane its own, as the app does.
        let drawn = obs_ui_gpui::reading::bench_budget::shared(obs_reading::SYNC_BUDGET, || {
            self.cx.update(|cx| extra(&panes, cx));
            self.cx.update_window(self.window, |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
        });
        let elapsed = start.elapsed();
        if let Err(e) = drawn {
            eprintln!("bench (gpui): the window did not draw: {e}");
            std::process::exit(1);
        }
        let (sync, placeholders) = self.cx.update(|cx| {
            let mut sync = Duration::ZERO;
            let placeholders: Vec<usize> = panes
                .iter()
                .map(|p| {
                    let p = p.read(cx);
                    let stats = p.last_frame().copied().unwrap_or_default();
                    sync += stats.sync_layout;
                    stats.placeholders + usize::from(p.filters().missing() > 0)
                })
                .collect();
            (sync, placeholders)
        });
        samples.cpu.push(elapsed.as_secs_f64() * 1000.0);
        samples.sync.push(sync.as_secs_f64() * 1000.0);
        if placeholders.iter().any(|&p| p > 0) {
            samples.placeholder_frames += 1;
        }
        // The executor's clock (glides' and flashes' timers) moves a frame; its tasks run
        // between frames, as the platform's run loop runs them.
        self.cx.advance_clock(self.interval);
        self.cx.run_until_parked();
        if self.cfg.pace && elapsed < self.interval {
            std::thread::sleep(self.interval - elapsed);
        }
        placeholders
    }

    /// Untimed frames until every pane's layouts, follows and filter matches are done.
    fn settle(&mut self) {
        let mut scratch = Samples::default();
        for _ in 0..SETTLE_LIMIT {
            self.frame(&mut scratch, |_, _| {});
            let busy = self.cx.update(|cx| {
                self.panes.iter().any(|p| {
                    let p = p.read(cx);
                    p.view().has_pending()
                        || p.view().is_following()
                        || p.filters().is_pending()
                        || p.find().is_some_and(|f| f.is_finding())
                })
            });
            if !busy {
                return;
            }
        }
    }

    fn scroll_frames(&mut self, samples: &mut Samples, frames: usize) {
        let dy = self.cfg.steady_px;
        for _ in 0..frames {
            self.frame(samples, |panes, cx| scroll_all(panes, dy, cx));
        }
    }

    fn update_panes(&mut self, f: impl Fn(usize, &mut ReadingPane)) {
        let panes = self.panes.clone();
        self.cx.update(|cx| {
            for (k, p) in panes.iter().enumerate() {
                p.update(cx, |p, _| f(k, p));
            }
        });
    }
}

fn scroll_all(panes: &[Entity<ReadingPane>], dy: f32, cx: &mut App) {
    for p in panes {
        p.update(cx, |p, _| p.view_mut().scroll_by(dy));
    }
}

/// Run the scenarios on `doc`.
fn run(doc: Arc<ReadingDoc>, cfg: &BenchConfig) -> BenchReport {
    let interval = Duration::from_secs_f64(1.0 / f64::from(cfg.refresh_hz));
    let interval_ms = interval.as_secs_f64() * 1000.0;
    let n = cfg.panes.max(1);
    let mut cx = HeadlessAppContext::with_platform(text_system(), Arc::new(()), || Ok(None));
    cx.update(obs_ui_gpui::install);
    let kind = obs_engine::InterlinearKind::Reverse;
    let interlinear =
        InterlinearSource::new(kind, kind.default_lines().to_vec(), vec![], vec![]).map(Arc::new);
    let panes: Vec<Entity<ReadingPane>> = cx.update(|cx| {
        (0..n)
            .map(|k| {
                cx.new(|cx| {
                    let mut p =
                        ReadingPane::with_doc(Arc::clone(&doc), TextSettings::default(), cx);
                    // Motion as the bench is set (#225): jumps ease into place.
                    p.set_motion(1.0, !cfg.motion);
                    if k + cfg.interlinear_panes >= n {
                        p.view_mut().set_interlinear(interlinear.clone());
                    }
                    p
                })
            })
            .collect()
    });
    let widths = vec![cfg.viewport.0; n];
    let root = cx.update(|cx| {
        cx.new(|_| Root {
            panes: panes.clone(),
            widths,
        })
    });
    let window_size = size(px(cfg.viewport.0 * n as f32), px(cfg.viewport.1));
    let opened = {
        let root = root.clone();
        cx.open_window(window_size, move |_, _| root)
    };
    let window: AnyWindowHandle = match opened {
        Ok(w) => w.into(),
        Err(e) => {
            eprintln!("bench (gpui): the window did not open: {e}");
            std::process::exit(1);
        }
    };
    let mut bench = Bench {
        cx,
        window,
        root,
        panes,
        cfg: cfg.clone(),
        interval,
    };
    // Spread the panes through the document, as the egui bench does.
    let verses: Vec<obs_scripture::Verse> = doc.verses.iter().map(|v| v.verse).collect();
    bench.update_panes(|k, p| {
        if let Some(v) = verses.get(verses.len() * k / (n + 1)) {
            p.view_mut().jump_to(*v);
        }
    });
    bench.settle();

    let mut steady = Samples::default();
    bench.scroll_frames(&mut steady, cfg.steady_frames);

    let mut fling = Samples::default();
    for f in 0..cfg.flings {
        let mut velocity = if f % 2 == 0 { 140.0f32 } else { -140.0 };
        while velocity.abs() > 1.0 {
            let dy = velocity;
            bench.frame(&mut fling, |panes, cx| scroll_all(panes, dy, cx));
            velocity *= 0.94;
        }
    }

    let (jumps, origin_max, all_max) = jumps_scenario(&mut bench, &doc, &verses);

    let mut scenarios = vec![
        steady.report("steady", interval_ms),
        fling.report("fling", interval_ms),
        jumps.report("jumps", interval_ms),
    ];
    let mut all_sync: Vec<f64> = [&steady, &fling, &jumps]
        .iter()
        .flat_map(|s| s.sync.iter().copied())
        .collect();
    let lines = interlinear_scenario(&mut bench, interlinear.as_ref());
    let reading = reading_layout_scenario(&mut bench);
    let find = find_scenario(&mut bench);
    let filters = filters_scenario(&mut bench);
    all_sync.extend(
        (lines.sync.iter())
            .chain(&reading.sync)
            .chain(&find.sync)
            .chain(&filters.sync)
            .copied(),
    );
    scenarios.push(lines.report("interlinear", interval_ms));
    scenarios.push(reading.report("reading-layout", interval_ms));
    scenarios.push(find.report("find", interval_ms));
    scenarios.push(filters.report("filters", interval_ms));
    scenarios.push(resize_scenario(&mut bench).report("resize", interval_ms));
    let window = bench.window;
    let _ = bench
        .cx
        .update_window(window, |_, window, _| window.remove_window());
    bench.cx.run_until_parked();
    BenchReport {
        refresh_hz: cfg.refresh_hz,
        panes: n,
        blocks: doc.blocks.len(),
        scenarios,
        sync_layout_p99_ms: percentile(&all_sync, 0.99),
        jump_origin_settle_frames_max: origin_max,
        jump_all_settle_frames_max: all_max,
        // GPUI's sprite atlas is GPUI's own: the headless test platform does not tell its size.
        text_gpu_mib: f64::NAN,
        shape_cache_hit_rate: obs_fonts::ShapeCache::shared().stats().hit_rate(),
        find_matches: 0,
        find_ms: 0.0,
        feature_errors: Vec::new(),
    }
}

/// Link-set jumps: the panes are Tabs of one Link set in the engine's Workspace; a jump in
/// the first goes through its routing (#36), the origin jumps at once (its block laid out now)
/// and the followers follow off the UI thread (#19). Returns the samples and the most frames
/// the origin, and every pane, took to show no placeholders.
fn jumps_scenario(
    bench: &mut Bench,
    doc: &Arc<ReadingDoc>,
    verses: &[obs_scripture::Verse],
) -> (Samples, usize, usize) {
    let n = bench.panes.len();
    let mut ws = obs_engine::Workspace::new();
    let tabs: Vec<obs_engine::TabId> = (0..n)
        .map(|k| {
            let kind = obs_engine::TabKind::Resource(doc.manifest.resource_id.clone());
            let req = obs_engine::OpenRequest {
                panel: None,
                split: k > 0,
            };
            let t = ws.open(kind, format!("pane {k}"), req);
            if let Some(tab) = ws.tab_mut(t) {
                tab.versification = Some(Arc::new(doc.versification.clone()));
                tab.verse_map = doc.verse_map.clone();
            }
            ws.set_link(t, Some('A'));
            t
        })
        .collect();
    let _ = ws.take_effects();
    let mut jumps = Samples::default();
    let (mut origin_max, mut all_max) = (0usize, 0usize);
    for j in 0..bench.cfg.jumps {
        bench.settle();
        let Some(&target) = verses.get((j * 7919 + 31) % verses.len().max(1)) else {
            break;
        };
        let mut placeholders = bench.frame(&mut jumps, |panes, cx| {
            ws.navigate(tabs[0], target);
            for e in ws.take_effects() {
                let (tab, verse, follow) = match e {
                    obs_engine::Effect::Navigate { tab, verse } => (tab, verse, false),
                    obs_engine::Effect::Follow { tab, verse, .. } => (tab, verse, true),
                    _ => continue,
                };
                let Some(pane) = tabs.iter().position(|t| *t == tab).map(|i| &panes[i]) else {
                    continue;
                };
                pane.update(cx, |p, _| {
                    if follow {
                        p.follow(verse);
                    } else {
                        p.jump_to(verse);
                    }
                });
            }
        });
        let (mut origin, mut all) = (None, None);
        for frame in 0..60usize {
            if origin.is_none() && placeholders[0] == 0 {
                origin = Some(frame);
            }
            if placeholders.iter().all(|&p| p == 0) {
                all = Some(frame);
                break;
            }
            placeholders = bench.frame(&mut jumps, |_, _| {});
        }
        origin_max = origin_max.max(origin.unwrap_or(60));
        all_max = all_max.max(all.unwrap_or(60));
    }
    (jumps, origin_max, all_max)
}

/// Interlinear lines (#143) under every pane's Tagged words, scrolling as `steady`.
fn interlinear_scenario(
    bench: &mut Bench,
    interlinear: Option<&Arc<InterlinearSource>>,
) -> Samples {
    bench.update_panes(|_, p| p.view_mut().set_interlinear(interlinear.cloned()));
    bench.settle();
    let mut s = Samples::default();
    bench.scroll_frames(&mut s, bench.cfg.steady_frames / 2);
    bench.update_panes(|_, p| p.view_mut().set_interlinear(None));
    s
}

/// Every Reading layout option on (#209) in every pane, scrolling as `steady`; the pane
/// narrows its column itself, as it draws.
fn reading_layout_scenario(bench: &mut Bench) -> Samples {
    let everything = TextSettings {
        layout: obs_layout::ReadingLayout {
            flow: obs_layout::TextFlow::VersePerLine,
            large_chapter_numbers: true,
            section_headings: false,
            column: obs_layout::ColumnWidth::Narrow,
            justified: true,
        },
        ..TextSettings::default()
    };
    bench.update_panes(|_, p| p.view_mut().set_settings(everything));
    bench.settle();
    let mut s = Samples::default();
    bench.scroll_frames(&mut s, bench.cfg.steady_frames / 2);
    bench.update_panes(|_, p| p.view_mut().set_settings(TextSettings::default()));
    s
}

/// Find in Resource (#175) in the first pane: the word typed, then Find next through matches
/// far apart. A step's settle frames count until the pane has no placeholders (≤ 1 frame, as
/// a jump's origin).
fn find_scenario(bench: &mut Bench) -> Samples {
    let mut s = Samples::default();
    let first = bench.panes[0].clone();
    bench.cx.update(|cx| {
        first.update(cx, |p, _| p.open_find(Some(FIND_SPARSE.into())));
    });
    bench.settle();
    let found = |bench: &mut Bench| {
        bench
            .cx
            .update(|cx| first.read(cx).find().is_some_and(|f| f.current.is_some()))
    };
    // Typing: the whole document is found on a worker, then the pane goes to the first match.
    for _ in 0..SETTLE_LIMIT {
        let placeholders = bench.frame(&mut s, |_, _| {});
        if found(bench) && placeholders[0] == 0 {
            break;
        }
    }
    if !found(bench) {
        s.settle.push(SETTLE_LIMIT);
        return s;
    }
    for _ in 0..bench.cfg.tool_steps.max(bench.cfg.jumps) {
        bench.settle();
        let pane = first.clone();
        let mut placeholders = bench.frame(&mut s, move |_, cx| {
            pane.update(cx, |p, _| p.step_find(true));
        });
        let mut frames = 0;
        while placeholders[0] > 0 && frames < SETTLE_LIMIT {
            frames += 1;
            placeholders = bench.frame(&mut s, |_, _| {});
        }
        s.settle.push(frames);
    }
    bench
        .cx
        .update(|cx| first.update(cx, |p, _| p.close_find()));
    s
}

/// Three Visual filters (#211) on every pane, scrolling as `steady`: Divine names,
/// Imperatives (aligned through Strong's numbers with the synthetic Hebrew Bible) and a phrase
/// in Background. A frame drawing a block in view without its matches is a placeholder frame.
fn filters_scenario(bench: &mut Bench) -> Samples {
    let mut filters = obs_engine::built_in_filters();
    filters.retain(|f| f.id != "words-of-christ");
    filters.push(obs_engine::VisualFilter {
        id: "said-unto".into(),
        name: "Said unto".into(),
        query: "\"said unto\"".into(),
        marked: None,
        scope: String::new(),
        look: obs_engine::HighlightLook::Background,
        color: obs_engine::Rgb::new(255, 236, 140),
        all_tabs: true,
    });
    let hebrew = obs_reading::bench::synthetic_hebrew_bible();
    bench.update_panes(|k, p| {
        let original = OriginalBible::new(
            obs_scripture::StrongsLanguage::Hebrew,
            None,
            Some(Arc::clone(&hebrew)),
        );
        let source = FilterSource::new(filters.clone(), vec![], vec![original]);
        p.set_filters(Some((k as u64, source)));
    });
    bench.settle();
    let mut s = Samples::default();
    bench.scroll_frames(&mut s, bench.cfg.steady_frames / 2);
    bench.update_panes(|_, p| p.set_filters(None));
    s
}

/// A Panel's edge dragged (#255): every pane a point narrower or wider each frame, to and
/// fro; the pane takes its new width as it draws.
fn resize_scenario(bench: &mut Bench) -> Samples {
    bench.settle();
    let mut s = Samples::default();
    let full = bench.cfg.viewport.0;
    let root = bench.root.clone();
    for f in 0..bench.cfg.tool_frames {
        // 0, 1, …, 29, 30, 29, …: a point a frame.
        let step = (f % 60).min(60 - f % 60) as f32;
        let root = root.clone();
        bench.frame(&mut s, move |_, cx| {
            root.update(cx, |r, _| {
                r.widths.iter_mut().for_each(|w| *w = full - step)
            });
        });
    }
    root.update(&mut bench.cx, |r, _| {
        r.widths.iter_mut().for_each(|w| *w = full)
    });
    s
}
