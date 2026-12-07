//! `openbible --bench-windowed`: the windowed bench (#384), one UI's run of the scripted
//! four-Panel scenario in a real window, written as a JSON report for `cargo xtask bench
//! --windowed` (docs/dev/bench.md). Built with the `bench-windowed` feature (both UIs).
//!
//! The scenario is the GPUI prototype's (`prototype/gpui-shell/scenario.json` on the
//! `prototype-gpui-instead-of-egui` branch, less its screenshots): four Bibles side by side in
//! Link set A at Genesis 1:1; the leader still, scrolled 600 frames at 12 points a frame,
//! flung three times (still 20 frames after each, counted idle), jumped to eight places,
//! scrolled back, still. Both UIs run the same script through the same few hooks
//! (`obs_ui_gpui::windowed_bench`, `obs_ui_egui::bench::windowed`), so their reports compare
//! like for like.
//!
//! Each frame's interval is from its start to the next frame's start (what the user sees);
//! its work is from its start to the end of the UI's paint (GPUI: the Shell's paint; egui: its
//! UI pass, with eframe's own CPU time of the frame beside it). A frame missed is one whose
//! interval is over 1.5 refresh intervals (one frame, however many refreshes it took). After
//! each jump, the frames until every follower
//! shows its place (no placeholder, not waiting for a layout) are the Link-set follow time
//! (#386, #19: within 3 frames; 0 is the jump's own frame).
//!
//! `openbible --bench-windowed-prepare DIR` writes the four synthetic Bibles to `DIR`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The window, in points (the prototype's).
const WINDOW: (f32, f32) = (1400.0, 900.0);

/// A frame interval longer than this is not the app's doing: the compositor stopped asking for
/// frames (the window hidden, on another workspace). Counted apart as a stall.
const STALL_MS: f64 = 1000.0;

/// Frames a jump's followers are watched for before the jump counts as never settled.
const FOLLOW_LIMIT: usize = 30;

/// Most frames setup waits for every Panel to show its text before the run gives up.
const SETUP_LIMIT: usize = 3000;

/// How long the run waits for a frame before it gives up: a window the platform asks no
/// frames of (hidden, on a sleeping display, no display at all) never ends otherwise.
const NO_FRAME_LIMIT: Duration = Duration::from_secs(30);

/// One frame's action.
#[derive(Debug, Clone)]
enum Action {
    None,
    Scroll(f32),
    Jump(&'static str),
}

/// The scripted frames: (phase, action), one a frame.
fn scenario(quick: bool) -> Vec<(&'static str, Action)> {
    let mut frames = Vec::new();
    let mut push = |phase: &'static str, a: Action, n: usize| {
        for _ in 0..n {
            frames.push((phase, a.clone()));
        }
    };
    let scale = if quick { 4 } else { 1 };
    push("idle", Action::None, 60 / scale);
    push("scroll", Action::Scroll(12.0), 600 / scale);
    for _ in 0..(if quick { 1 } else { 3 }) {
        let mut v = 150.0f32;
        while v >= 1.0 {
            push("fling", Action::Scroll(v), 1);
            v *= 0.94;
        }
        // Still after the fling: idle, so the fling's missed share is of moving frames only.
        push("idle", Action::None, 20);
    }
    let jumps: &[&'static str] = if quick {
        &["Psalm 119:1", "John 3:16"]
    } else {
        &[
            "Psalm 119:1",
            "John 3:16",
            "Isaiah 53:1",
            "Romans 8:28",
            "Genesis 50:1",
            "Revelation 22:1",
            "Exodus 20:1",
            "Matthew 5:1",
        ]
    };
    for to in jumps {
        push("jump", Action::Jump(to), 1);
        push("jump", Action::None, 29);
    }
    push("scroll", Action::Scroll(-12.0), 300 / scale);
    push("idle", Action::None, 30);
    frames
}

/// What both UIs' frames let the script do.
trait Frame {
    fn started(&self) -> Instant;
    fn last_painted(&self) -> Option<Instant>;
    fn first_painted(&self) -> Option<Instant>;
    /// The UI's own CPU time of the last frame, where it tells it (eframe).
    fn last_frame_cpu(&self) -> Option<Duration>;
    /// The display's refresh rate as the UI's platform tells it (GPUI).
    fn ui_refresh_hz(&self) -> Option<f64>;
    /// What the reading panes laid out on the UI thread in the last frame, all together.
    fn last_ui_layout(&self) -> Option<Duration>;
    /// The glyphs the reading panes painted in the last frame, all together (GPUI).
    fn last_glyphs(&self) -> Option<usize>;
    /// The window's drawn size, in points.
    fn window_size(&self) -> Option<(f32, f32)>;
    fn ready(&mut self) -> bool;
    fn followers_settled(&mut self) -> bool;
    fn scroll(&mut self, dy: f32);
    fn jump(&mut self, reference: &str) -> bool;
}

impl Frame for obs_ui_gpui::windowed_bench::BenchFrame<'_> {
    fn started(&self) -> Instant {
        self.started
    }
    fn last_painted(&self) -> Option<Instant> {
        self.last_painted
    }
    fn first_painted(&self) -> Option<Instant> {
        self.first_painted
    }
    fn last_frame_cpu(&self) -> Option<Duration> {
        None
    }
    fn ui_refresh_hz(&self) -> Option<f64> {
        self.refresh_interval
            .filter(|d| !d.is_zero())
            .map(|d| 1.0 / d.as_secs_f64())
    }
    fn last_ui_layout(&self) -> Option<Duration> {
        Some(self.last_ui_layout)
    }
    fn last_glyphs(&self) -> Option<usize> {
        Some(self.last_glyphs)
    }
    fn window_size(&self) -> Option<(f32, f32)> {
        Some(self.window_size)
    }
    fn ready(&mut self) -> bool {
        obs_ui_gpui::windowed_bench::BenchFrame::ready(self)
    }
    fn followers_settled(&mut self) -> bool {
        obs_ui_gpui::windowed_bench::BenchFrame::followers_settled(self)
    }
    fn scroll(&mut self, dy: f32) {
        obs_ui_gpui::windowed_bench::BenchFrame::scroll(self, dy);
    }
    fn jump(&mut self, reference: &str) -> bool {
        obs_ui_gpui::windowed_bench::BenchFrame::jump(self, reference)
    }
}

impl Frame for obs_ui_egui::bench::windowed::BenchFrame<'_> {
    fn started(&self) -> Instant {
        self.started
    }
    fn last_painted(&self) -> Option<Instant> {
        self.last_painted
    }
    fn first_painted(&self) -> Option<Instant> {
        self.first_painted
    }
    fn last_frame_cpu(&self) -> Option<Duration> {
        self.last_frame_cpu
    }
    fn ui_refresh_hz(&self) -> Option<f64> {
        None
    }
    fn last_ui_layout(&self) -> Option<Duration> {
        self.last_ui_layout
    }
    /// Not counted: egui's pane draws its glyphs as atlas quads with no bench hook, and the
    /// two UIs draw the same text in the same window.
    fn last_glyphs(&self) -> Option<usize> {
        None
    }
    fn window_size(&self) -> Option<(f32, f32)> {
        self.window_size
    }
    fn ready(&mut self) -> bool {
        obs_ui_egui::bench::windowed::BenchFrame::ready(self)
    }
    fn followers_settled(&mut self) -> bool {
        obs_ui_egui::bench::windowed::BenchFrame::followers_settled(self)
    }
    fn scroll(&mut self, dy: f32) {
        obs_ui_egui::bench::windowed::BenchFrame::scroll(self, dy);
    }
    fn jump(&mut self, reference: &str) -> bool {
        obs_ui_egui::bench::windowed::BenchFrame::jump(self, reference)
    }
}

/// What one run is asked.
struct Config {
    ui: String,
    hz: f64,
    library: PathBuf,
    bibles: Vec<String>,
    json: PathBuf,
    quick: bool,
}

/// The run's record, frame by frame, and what it writes.
struct Driver {
    cfg: Config,
    process_started: Instant,
    frames: Vec<(&'static str, Action)>,
    /// The next scripted frame; `None` during setup.
    next: Option<usize>,
    setup_frames: usize,
    starts: Vec<Instant>,
    phases: Vec<&'static str>,
    paint_ends: Vec<Option<Instant>>,
    frame_cpu: Vec<Option<f64>>,
    /// Each frame's UI-thread layout, every reading pane's together, ms.
    ui_layout: Vec<Option<f64>>,
    /// Each frame's glyphs, every reading pane's together.
    glyphs: Vec<Option<f64>>,
    /// The window's drawn size, as of the last scripted frame.
    window_drawn: Option<(f32, f32)>,
    /// The jump being watched: its frame's index, and the frames watched so far.
    following: Option<(usize, usize)>,
    follow_frames: Vec<usize>,
    unsettled_jumps: usize,
    failed_jumps: Vec<String>,
    ready_ms: Option<f64>,
    first_frame_ms: Option<f64>,
    first_paint_ms: Option<f64>,
    ui_refresh_hz: Option<f64>,
    cpu_start: Option<(f64, Instant)>,
    rss: RssSampler,
    errors: Vec<String>,
    watchdog: Arc<Watchdog>,
}

impl Driver {
    fn new(cfg: Config, process_started: Instant) -> Self {
        let frames = scenario(cfg.quick);
        Self {
            cfg,
            process_started,
            frames,
            next: None,
            setup_frames: 0,
            starts: Vec::new(),
            phases: Vec::new(),
            paint_ends: Vec::new(),
            frame_cpu: Vec::new(),
            ui_layout: Vec::new(),
            glyphs: Vec::new(),
            window_drawn: None,
            following: None,
            follow_frames: Vec::new(),
            unsettled_jumps: 0,
            failed_jumps: Vec::new(),
            ready_ms: None,
            first_frame_ms: None,
            first_paint_ms: None,
            ui_refresh_hz: None,
            cpu_start: None,
            rss: RssSampler::start(),
            errors: Vec::new(),
            watchdog: Arc::new(Watchdog::default()),
        }
    }

    fn ms(&self, at: Instant) -> f64 {
        at.duration_since(self.process_started).as_secs_f64() * 1000.0
    }

    /// One frame's start; whether to go on.
    fn step(&mut self, f: &mut impl Frame) -> bool {
        let now = f.started();
        self.watchdog.beat(self.process_started);
        self.first_frame_ms.get_or_insert(self.ms(now));
        if self.first_paint_ms.is_none()
            && let Some(at) = f.first_painted()
        {
            self.first_paint_ms = Some(self.ms(at));
        }
        // The window's display as of the last frame: a tiling desktop may place it on another
        // monitor after it opens.
        if let Some(hz) = f.ui_refresh_hz() {
            self.ui_refresh_hz = Some(hz);
        }
        // What the last scripted frame painted, and its CPU time where the UI tells it.
        if let Some(last) = self.starts.last().copied() {
            let k = self.starts.len() - 1;
            self.paint_ends[k] = f.last_painted().filter(|p| *p >= last);
            self.frame_cpu[k] = f.last_frame_cpu().map(|d| d.as_secs_f64() * 1000.0);
            self.ui_layout[k] = f.last_ui_layout().map(|d| d.as_secs_f64() * 1000.0);
            self.glyphs[k] = f.last_glyphs().map(|n| n as f64);
            self.window_drawn = f.window_size().or(self.window_drawn);
        }
        let Some(next) = self.next else {
            self.setup_frames += 1;
            if f.ready() {
                self.ready_ms = Some(self.ms(now));
                self.next = Some(0);
                self.cpu_start = Some((process_cpu_ms().unwrap_or(f64::NAN), now));
            } else if self.setup_frames > SETUP_LIMIT {
                self.errors.push(format!(
                    "the Panels did not show their text in {SETUP_LIMIT} frames"
                ));
                self.finish(now);
                return false;
            }
            return true;
        };
        // The Link-set follow time of the last jump, read at this frame's start (what the
        // last frame drew).
        if let Some((jump_frame, watched)) = self.following {
            let frames_since = self.starts.len() - 1 - jump_frame;
            if f.followers_settled() {
                self.follow_frames.push(frames_since);
                self.following = None;
            } else if watched + 1 >= FOLLOW_LIMIT {
                self.unsettled_jumps += 1;
                self.following = None;
            } else {
                self.following = Some((jump_frame, watched + 1));
            }
        }
        let Some((phase, action)) = self.frames.get(next).cloned() else {
            self.finish(now);
            return false;
        };
        self.next = Some(next + 1);
        self.starts.push(now);
        self.phases.push(phase);
        self.paint_ends.push(None);
        self.frame_cpu.push(None);
        self.ui_layout.push(None);
        self.glyphs.push(None);
        match action {
            Action::None => {}
            Action::Scroll(dy) => f.scroll(dy),
            Action::Jump(to) => {
                if f.jump(to) {
                    self.following = Some((self.starts.len() - 1, 0));
                } else {
                    self.failed_jumps.push(to.into());
                }
            }
        }
        true
    }

    fn finish(&mut self, now: Instant) {
        self.watchdog.done.store(true, Ordering::Relaxed);
        let cpu = match (self.cpu_start, process_cpu_ms()) {
            (Some((c0, t0)), Some(c1)) if c0.is_finite() => {
                let frames = self.starts.len().max(1) as f64;
                json!({
                    "scenario_wall_ms": now.duration_since(t0).as_secs_f64() * 1000.0,
                    "process_cpu_ms": c1 - c0,
                    "process_cpu_ms_per_frame": (c1 - c0) / frames,
                })
            }
            _ => Value::Null,
        };
        let report = self.report(cpu);
        let text = serde_json::to_string_pretty(&report).unwrap_or_default();
        if let Err(e) = std::fs::write(&self.cfg.json, text) {
            eprintln!(
                "openbible --bench-windowed: {}: {e}",
                self.cfg.json.display()
            );
        }
    }

    fn report(&self, cpu: Value) -> Value {
        let hz = self.cfg.hz;
        let mut by: std::collections::BTreeMap<&str, PhaseSamples> = Default::default();
        let mut raw_interval = Vec::new();
        let mut raw_work = Vec::new();
        for k in 0..self.starts.len() {
            let interval = (self.starts.get(k + 1))
                .map(|n| n.duration_since(self.starts[k]).as_secs_f64() * 1000.0);
            let work =
                self.paint_ends[k].map(|e| e.duration_since(self.starts[k]).as_secs_f64() * 1000.0);
            raw_interval.push(interval);
            raw_work.push(work);
            for key in [self.phases[k], "all"] {
                let e = by.entry(key).or_default();
                e.0.extend(interval);
                e.1.extend(work);
                e.2.extend(self.frame_cpu[k]);
                e.3.extend(self.ui_layout[k]);
                e.4.extend(self.glyphs[k]);
            }
        }
        let mut phases = serde_json::Map::new();
        for (name, (mut i, mut w, mut c, mut l, mut g)) in by {
            phases.insert(
                name.into(),
                json!({
                    "interval": stats(&mut i, hz),
                    "work": stats(&mut w, hz),
                    "frame_cpu": if c.is_empty() { Value::Null } else { stats(&mut c, hz) },
                    "ui_layout": layout_stats(&mut l),
                    "glyphs": glyph_stats(&mut g),
                }),
            );
        }
        let (_, peak_rss) = obs_ui_egui::bench::scale::rss_mib();
        json!({
            "ui": self.cfg.ui,
            "display_hz": hz,
            "ui_refresh_hz": self.ui_refresh_hz,
            "window": [WINDOW.0, WINDOW.1],
            "window_drawn": self.window_drawn.map(|(w, h)| [w, h]),
            "bibles": self.cfg.bibles,
            "library": self.cfg.library,
            "frames": self.starts.len(),
            "phases": phases,
            "follow": {
                "jumps": self.follow_frames.len() + self.unsettled_jumps,
                "settle_frames": self.follow_frames,
                "settle_frames_max": self.follow_frames.iter().copied().max(),
                "unsettled_jumps": self.unsettled_jumps,
                "failed_jumps": self.failed_jumps,
                "lexicon": "not measured: an entry-keyed Lexicon follower settles off the UI thread only once #433 lands",
            },
            "cpu": cpu,
            "peak_rss_mib": peak_rss.max(self.rss.peak()),
            "startup": {
                "first_frame_ms": self.first_frame_ms,
                "first_paint_ms": self.first_paint_ms,
                "ready_ms": self.ready_ms,
            },
            "errors": self.errors,
            "raw": { "phase": self.phases, "interval_ms": raw_interval, "work_ms": raw_work },
        })
    }
}

/// One phase's frame intervals, frame work, (egui) eframe frame CPU and UI-thread layout, ms,
/// and (GPUI) glyphs painted.
type PhaseSamples = (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>);

/// The frames' glyphs painted, every reading pane's together: the text load (#372 asks for
/// about 2,800 a frame).
fn glyph_stats(v: &mut [f64]) -> Value {
    if v.is_empty() {
        return Value::Null;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    json!({
        "count": v.len(),
        "min": v[0],
        "p50": v[(v.len() - 1) / 2],
        "max": v[v.len() - 1],
    })
}

/// The frames' UI-thread layout, every reading pane's together (ms): count, mean, percentiles
/// and the frames over #19's 2 ms (`SYNC_BUDGET`, which each pane has to itself).
fn layout_stats(v: &mut [f64]) -> Value {
    if v.is_empty() {
        return Value::Null;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let q = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
    let budget = obs_ui_egui::SYNC_BUDGET.as_secs_f64() * 1000.0;
    json!({
        "count": v.len(),
        "mean_ms": v.iter().sum::<f64>() / v.len() as f64,
        "p50_ms": q(0.50),
        "p99_ms": q(0.99),
        "max_ms": v[v.len() - 1],
        "frames_over_budget": v.iter().filter(|x| **x > budget).count(),
    })
}

/// Count, mean, percentiles and missed frames (over 1.5 refresh intervals) of `v`, frames
/// over [`STALL_MS`] counted apart.
fn stats(v: &mut Vec<f64>, hz: f64) -> Value {
    let stalls = v.iter().filter(|x| **x > STALL_MS).count();
    v.retain(|x| *x <= STALL_MS);
    if v.is_empty() {
        return json!({ "count": 0, "stalls_over_1s": stalls });
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let q = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
    let budget = 1000.0 / hz;
    let missed = v.iter().filter(|x| **x > budget * 1.5).count();
    json!({
        "count": v.len(),
        "mean_ms": v.iter().sum::<f64>() / v.len() as f64,
        "p50_ms": q(0.50),
        "p95_ms": q(0.95),
        "p99_ms": q(0.99),
        "max_ms": v[v.len() - 1],
        "missed_frames": missed,
        "missed_pct": 100.0 * missed as f64 / v.len() as f64,
        "stalls_over_1s": stalls,
    })
}

/// CPU time of the whole process so far (every thread: UI, workers, the GPU driver's), ms:
/// Linux's `/proc`, `ps` elsewhere on Unix; `None` where neither tells it (Windows).
fn process_cpu_ms() -> Option<f64> {
    if let Ok(s) = std::fs::read_to_string("/proc/self/stat") {
        // Fields after the command name; utime and stime are the 14th and 15th.
        let rest = s.rsplit_once(')')?.1;
        let f: Vec<&str> = rest.split_whitespace().collect();
        let ticks = f.get(11)?.parse::<f64>().ok()? + f.get(12)?.parse::<f64>().ok()?;
        return Some(ticks * 10.0); // USER_HZ is 100 on Linux.
    }
    let out = std::process::Command::new("ps")
        .args(["-o", "time=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    parse_ps_time(String::from_utf8(out.stdout).ok()?.trim())
}

/// `ps -o time=`'s `[[dd-]hh:]mm:ss.cc`, in ms.
fn parse_ps_time(s: &str) -> Option<f64> {
    let (days, rest) = match s.split_once('-') {
        Some((d, r)) => (d.parse::<f64>().ok()?, r),
        None => (0.0, s),
    };
    let mut secs = 0.0;
    for part in rest.split(':') {
        secs = secs * 60.0 + part.parse::<f64>().ok()?;
    }
    Some((days * 86_400.0 + secs) * 1000.0)
}

/// Samples the resident set every 250 ms on a thread of its own, keeping its peak (macOS's
/// `ps` tells only the current one; Linux tells the peak itself).
struct RssSampler {
    peak: Arc<std::sync::Mutex<f64>>,
    stop: Arc<AtomicBool>,
}

impl RssSampler {
    fn start() -> Self {
        let peak = Arc::new(std::sync::Mutex::new(0.0f64));
        let stop = Arc::new(AtomicBool::new(false));
        let (p, s) = (Arc::clone(&peak), Arc::clone(&stop));
        std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                let (now, top) = obs_ui_egui::bench::scale::rss_mib();
                if let Ok(mut max) = p.lock() {
                    *max = max.max(now).max(top);
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });
        Self { peak, stop }
    }

    fn peak(&self) -> f64 {
        self.peak.lock().map_or(0.0, |p| *p)
    }
}

impl Drop for RssSampler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// When the last frame began (ms since the process started; 0: none yet), and whether the run
/// is over, for the thread that ends a run no frames come to ([`NO_FRAME_LIMIT`]).
#[derive(Default)]
struct Watchdog {
    last_frame_ms: std::sync::atomic::AtomicU64,
    done: AtomicBool,
}

impl Watchdog {
    fn beat(&self, process_started: Instant) {
        let ms = process_started.elapsed().as_millis() as u64;
        self.last_frame_ms.store(ms.max(1), Ordering::Relaxed);
    }

    /// Watch on a thread of its own: when no frame has begun for [`NO_FRAME_LIMIT`], write a
    /// report saying so to `json` and end the process.
    fn watch(self: &Arc<Self>, process_started: Instant, ui: String, json: PathBuf) {
        let dog = Arc::clone(self);
        std::thread::spawn(move || {
            let launched = process_started.elapsed().as_millis() as u64;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                if dog.done.load(Ordering::Relaxed) {
                    return;
                }
                let last = dog.last_frame_ms.load(Ordering::Relaxed).max(launched);
                let now = process_started.elapsed().as_millis() as u64;
                if now.saturating_sub(last) > NO_FRAME_LIMIT.as_millis() as u64 {
                    let why = format!(
                        "no frame for {} s: is the window on a real display that is awake and not covered?",
                        NO_FRAME_LIMIT.as_secs()
                    );
                    eprintln!("openbible --bench-windowed: {why}");
                    let report = json!({ "ui": ui, "errors": [why] });
                    let _ = std::fs::write(&json, report.to_string());
                    std::process::exit(2);
                }
            }
        });
    }
}

/// `openbible --bench-windowed-prepare DIR`.
pub fn prepare(args: &[String]) -> ExitCode {
    let Some(dir) = args.first() else {
        eprintln!("openbible --bench-windowed-prepare: needs a folder");
        return ExitCode::FAILURE;
    };
    match obs_ui_egui::bench::windowed::write_library(Path::new(dir)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("openbible --bench-windowed-prepare: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `openbible --bench-windowed --ui gpui|egui --library DIR [--bibles a,b,c,d] [--hz N]
/// --json OUT [--quick]`.
pub fn run(started: Instant, args: &[String]) -> ExitCode {
    let mut ui = None;
    let mut hz = 60.0;
    let mut library = None;
    let mut bibles: Vec<String> = obs_ui_egui::bench::windowed::BIBLES
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut json = None;
    let mut quick = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--ui" => ui = it.next().cloned(),
            "--hz" => hz = it.next().and_then(|v| v.parse().ok()).unwrap_or(60.0),
            "--library" => library = it.next().map(PathBuf::from),
            "--bibles" => {
                bibles = (it.next().map(String::as_str).unwrap_or_default())
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            "--json" => json = it.next().map(PathBuf::from),
            "--quick" => quick = true,
            other => {
                eprintln!("openbible --bench-windowed: unknown option {other}");
                return ExitCode::FAILURE;
            }
        }
    }
    let (Some(ui), Some(library), Some(json)) = (ui, library, json) else {
        eprintln!("openbible --bench-windowed: needs --ui, --library and --json");
        return ExitCode::FAILURE;
    };
    let mut session = obs_engine::Session::new(obs_engine::JobMode::default_for_host());
    session.library = obs_engine::Library::new();
    if let Some((path, e)) = session.library.scan(&library).into_iter().next() {
        eprintln!("openbible --bench-windowed: {}: {e}", path.display());
        return ExitCode::FAILURE;
    }
    session.library.set_preferred_order(bibles.clone());
    // Jumps land at once and the Look is fixed, as in the prototype, so both UIs do the same
    // work whatever the system's settings.
    session.appearance.reduce_motion = true;
    session.appearance.theme = obs_engine::Theme::Light;
    let cfg = Config {
        ui: ui.clone(),
        hz,
        library,
        bibles: bibles.clone(),
        json,
        quick,
    };
    let json_path = cfg.json.clone();
    let mut driver = Driver::new(cfg, started);
    driver.watchdog.watch(started, ui.clone(), json_path);
    let outcome = match ui.as_str() {
        "gpui" => obs_ui_gpui::windowed_bench::run(
            obs_ui_gpui::windowed_bench::WindowedBench {
                session,
                bibles,
                size: WINDOW,
            },
            Box::new(move |f| driver.step(f)),
        ),
        "egui" => obs_ui_egui::bench::windowed::run(
            obs_ui_egui::bench::windowed::WindowedBench {
                session,
                bibles,
                size: WINDOW,
            },
            Box::new(move |f| driver.step(f)),
        ),
        other => Err(format!("--ui {other}: expected gpui or egui")),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("openbible --bench-windowed: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ps_cpu_times_read_as_milliseconds() {
        assert_eq!(parse_ps_time("0:02.34"), Some(2340.0));
        assert_eq!(parse_ps_time("1:00:00.00"), Some(3_600_000.0));
        assert_eq!(parse_ps_time("1-00:00:01.00"), Some(86_401_000.0));
        assert_eq!(parse_ps_time("x"), None);
    }

    /// The scenario is the prototype's: still, scrolled, flung three times (each then still
    /// for 20 frames, counted idle), eight jumps, scrolled back, still; every jump has 30
    /// frames for its followers.
    #[test]
    fn the_scenario_scrolls_flings_and_jumps() {
        let frames = scenario(false);
        let count = |p: &str| frames.iter().filter(|(phase, _)| *phase == p).count();
        assert_eq!(count("scroll"), 900);
        assert_eq!(count("jump"), 8 * 30);
        assert_eq!(count("idle"), 90 + 3 * 20);
        // Only moving frames are fling frames: 150 points a frame, 6 % less each, to 1.
        assert_eq!(count("fling"), 3 * 81);
        assert!(
            (frames.iter()).all(|(phase, a)| *phase != "fling" || matches!(a, Action::Scroll(_)))
        );
        let jumps = frames
            .iter()
            .filter(|(_, a)| matches!(a, Action::Jump(_)))
            .count();
        assert_eq!(jumps, 8);
    }

    /// A frame as a test sets it: the followers settled or not, whether a jump goes.
    struct FakeFrame {
        started: Instant,
        settled: bool,
        jump_goes: bool,
    }

    impl Frame for FakeFrame {
        fn started(&self) -> Instant {
            self.started
        }
        fn last_painted(&self) -> Option<Instant> {
            None
        }
        fn first_painted(&self) -> Option<Instant> {
            None
        }
        fn last_frame_cpu(&self) -> Option<Duration> {
            None
        }
        fn ui_refresh_hz(&self) -> Option<f64> {
            None
        }
        fn last_ui_layout(&self) -> Option<Duration> {
            None
        }
        fn last_glyphs(&self) -> Option<usize> {
            None
        }
        fn window_size(&self) -> Option<(f32, f32)> {
            None
        }
        fn ready(&mut self) -> bool {
            true
        }
        fn followers_settled(&mut self) -> bool {
            self.settled
        }
        fn scroll(&mut self, _dy: f32) {}
        fn jump(&mut self, _reference: &str) -> bool {
            self.jump_goes
        }
    }

    /// A driver over one jump and `still` still frames after it, never reaching its end (so
    /// it writes no report).
    fn one_jump(still: usize) -> Driver {
        let cfg = Config {
            ui: "test".into(),
            hz: 120.0,
            library: PathBuf::new(),
            bibles: Vec::new(),
            json: PathBuf::new(),
            quick: true,
        };
        let mut d = Driver::new(cfg, Instant::now());
        d.frames = vec![("jump", Action::Jump("John 3:16"))];
        d.frames.extend((0..still).map(|_| ("jump", Action::None)));
        d
    }

    /// Steps `d` through setup, the jump's frame, then frames whose starts see the followers
    /// settled from the `settle_at`th frame after the jump's own (`None`: never).
    fn follow(d: &mut Driver, frames: usize, settle_at: Option<usize>, jump_goes: bool) {
        let t0 = Instant::now();
        for step in 0..frames + 2 {
            // Step 0 is setup, step 1 the jump's frame; step 2 starts the frame after it and
            // sees what the jump's own frame drew.
            let after_jump = step.checked_sub(2);
            let mut f = FakeFrame {
                started: t0 + Duration::from_millis(8 * step as u64),
                settled: settle_at.zip(after_jump).is_some_and(|(at, k)| k >= at),
                jump_goes,
            };
            assert!(d.step(&mut f), "the driver ended at step {step}");
        }
    }

    /// The follow count is the frames after the jump's own until the followers are seen
    /// settled at a frame's start: 0 when the jump's own frame drew them settled.
    #[test]
    fn the_follow_count_starts_at_the_jumps_own_frame() {
        for settle_at in [0, 1, 3, 7] {
            let mut d = one_jump(40);
            follow(&mut d, 12, Some(settle_at), true);
            assert_eq!(d.follow_frames, [settle_at], "settled at {settle_at}");
            assert_eq!(d.unsettled_jumps, 0);
            assert!(d.failed_jumps.is_empty());
        }
    }

    /// A jump never settled within the watch is counted apart; one that went nowhere is a
    /// failed jump, never watched.
    #[test]
    fn unsettled_and_failed_jumps_are_counted_apart() {
        let mut d = one_jump(40);
        follow(&mut d, FOLLOW_LIMIT + 5, None, true);
        assert!(d.follow_frames.is_empty());
        assert_eq!(d.unsettled_jumps, 1);
        let mut d = one_jump(40);
        follow(&mut d, 5, Some(0), false);
        assert!(d.follow_frames.is_empty());
        assert_eq!(d.unsettled_jumps, 0);
        assert_eq!(d.failed_jumps, ["John 3:16"]);
    }

    #[test]
    fn ui_layout_is_held_to_the_2_ms_budget() {
        let mut v = vec![0.5, 2.5, 0.0, 1.0];
        let s = layout_stats(&mut v);
        assert_eq!(s["count"], 4);
        assert_eq!(s["p50_ms"], 1.0);
        assert_eq!(s["max_ms"], 2.5);
        assert_eq!(s["frames_over_budget"], 1);
        assert!(layout_stats(&mut []).is_null());
    }

    #[test]
    fn missed_frames_are_over_one_and_a_half_intervals() {
        let mut v = vec![8.3, 8.4, 16.7, 13.0, 2000.0];
        let s = stats(&mut v, 120.0);
        assert_eq!(s["count"], 4);
        assert_eq!(s["missed_frames"], 2);
        assert_eq!(s["stalls_over_1s"], 1);
    }
}
