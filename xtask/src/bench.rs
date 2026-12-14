//! `cargo xtask bench`: run the headless reading-pane benchmark and its feature scenarios
//! (#183) in release mode and fail if any number is past its threshold in `xtask/bench.toml`
//! (#19), or a feature scenario listed there did not run. It measures both UIs until the
//! cutover (ADR 0025, #384): the egui app's (`openbible --bench`) and GPUI's
//! (`crates/ui-gpui/benches/headless.rs`), each held to the same thresholds; `--ui egui` or
//! `--ui gpui` runs one.
//!
//! `cargo xtask bench --windowed` runs the windowed scenario instead ([`crate::bench_windowed`]).
//!
//! `cargo xtask bench --scale` runs the scale scenario (#227) instead: the app over a
//! generated library of 2,000 Resources, held to `[scale]` in `xtask/bench.toml`, in egui
//! (`openbible --bench --scale`) and in GPUI (`openbible --bench-scale-gpui`, #459; `--ui`
//! as above).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Thresholds {
    pub refresh_hz: f32,
    pub steady: ScrollLimits,
    pub fling: ScrollLimits,
    pub jumps: JumpLimits,
    pub budget: BudgetLimits,
    /// Feature scenarios (#183) by name; every one listed must be in the report.
    pub features: BTreeMap<String, FeatureLimits>,
    pub scale: ScaleLimits,
    pub gpui: GpuiLimits,
}

/// What the GPUI headless bench does not measure yet (#384).
#[derive(Debug, Deserialize)]
pub struct GpuiLimits {
    /// Feature scenarios not yet driven through GPUI: reported, not held to their budgets.
    /// A scenario listed here that the GPUI bench does measure fails the gate, so the list
    /// shrinks as they land.
    pub not_yet: Vec<String>,
    /// `[scale]` budgets GPUI's scale run is not held to yet (`max_peak_rss_mib`, `library`):
    /// reported, not held. The Library's frames measured fail the gate, so the list shrinks
    /// too; a peak within its cap only warns ([`scale_warnings`]).
    #[serde(default)]
    pub scale_not_yet: Vec<String>,
    /// Whether the GPUI headless bench's missed frames (`max_missed_pct`, every scenario) are
    /// held. Off, they are reported ([`Breaches::reported`]), not held: they depend on the
    /// runner's cores, and the owner's windowed run on real hardware holds them (#384).
    pub hold_missed_frames: bool,
}

/// The UI a headless bench report is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ui {
    Egui,
    Gpui,
}

impl Ui {
    pub fn name(self) -> &'static str {
        match self {
            Ui::Egui => "egui",
            Ui::Gpui => "gpui",
        }
    }
}

/// What `cargo xtask bench` is asked: the UIs (`--ui egui|gpui|both`, both by default) and
/// whether `--quick`.
pub fn options(args: &[String]) -> Result<(Vec<Ui>, bool)> {
    let mut it = args.iter();
    let (mut asked, mut quick) = ("both", false);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--ui" => asked = it.next().context("--ui needs egui, gpui or both")?,
            "--quick" => quick = true,
            other => bail!("bench: unknown option {other}"),
        }
    }
    let uis = match asked {
        "egui" => vec![Ui::Egui],
        "gpui" => vec![Ui::Gpui],
        "both" => vec![Ui::Egui, Ui::Gpui],
        other => bail!("--ui {other}: expected egui, gpui or both"),
    };
    Ok((uis, quick))
}

/// The scale scenario's budgets (#227).
#[derive(Debug, Deserialize)]
pub struct ScaleLimits {
    /// Resources the library must have: the scenario fails on a smaller one.
    pub resources: usize,
    pub max_cold_start_ms: f64,
    pub max_library_filter_ms: f64,
    /// The Library Tab scrolled and typed into, as a feature scenario.
    pub library: FeatureLimits,
    pub max_peak_rss_mib: f64,
    pub min_panels: usize,
}

/// What `openbible --bench --scale` reports (`obs_ui_egui::bench::scale::ScaleReport`), and
/// `openbible --bench-scale-gpui` its fields GPUI measures (the Library's frames are not).
#[derive(Debug, Deserialize)]
pub struct ScaleReport {
    pub resources: usize,
    pub cold_start_ms: f64,
    pub launch_ms: f64,
    pub library_filter_ms_max: f64,
    pub library_filter_ms_p50: f64,
    pub library: Option<Scenario>,
    pub get_resources_filter_ms_max: f64,
    pub get_resources: Option<Scenario>,
    pub library_search: String,
    pub library_search_ms: f64,
    pub library_search_resources: usize,
    pub library_search_hits: usize,
    pub passage_guide_ms: f64,
    pub passage_guide_moved_ms: f64,
    pub panels: usize,
    pub rss_mib: f64,
    pub peak_rss_mib: f64,
    #[serde(default)]
    pub rss_after: Vec<(String, f64)>,
    #[serde(default)]
    pub errors: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct FeatureLimits {
    pub max_missed_pct: f64,
    /// Synchronous work per frame, p99 (#19: 2 ms): the feature's UI-thread work, which can
    /// be over budget while every frame still fits in the refresh interval.
    pub max_sync_p99_ms: f64,
    /// Frames an action may take to show its result (0: its own frame).
    pub max_settle_frames: Option<usize>,
    pub max_placeholder_frames: Option<usize>,
    /// Milliseconds an action may take to show its result, from its frame starting (#299: a
    /// Text size change in every open Tab, 100 ms).
    pub max_action_ms: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct ScrollLimits {
    pub max_missed_pct: f64,
    pub max_placeholder_frames: usize,
}

#[derive(Debug, Deserialize)]
pub struct JumpLimits {
    pub max_missed_pct: f64,
    pub max_origin_settle_frames: usize,
    pub max_all_settle_frames: usize,
}

#[derive(Debug, Deserialize)]
pub struct BudgetLimits {
    pub max_sync_layout_p99_ms: f64,
    pub max_text_gpu_mib: f64,
}

#[derive(Debug, Deserialize)]
pub struct Scenario {
    pub name: String,
    pub missed_pct: f64,
    pub placeholder_frames: usize,
    pub cpu_p99_ms: f64,
    #[serde(default)]
    pub cpu_p50_ms: f64,
    /// Synchronous work per frame, p99: the reading panes' layout, or a Shell-driven
    /// scenario's feature Tab.
    #[serde(default)]
    pub sync_layout_p99_ms: Option<f64>,
    /// Feature scenarios: most frames an action took to show its result.
    #[serde(default)]
    pub settle_frames_max: Option<usize>,
    /// Feature scenarios timed in milliseconds: longest an action took to show its result.
    #[serde(default)]
    pub action_ms_max: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct Report {
    pub scenarios: Vec<Scenario>,
    pub sync_layout_p99_ms: f64,
    pub jump_origin_settle_frames_max: usize,
    pub jump_all_settle_frames_max: usize,
    /// The egui glyph atlas as uploaded; GPUI's sprite atlas is GPUI's own and is not
    /// measured headless (`null`).
    #[serde(default)]
    pub text_gpu_mib: Option<f64>,
    /// Find in Resource (#175): matches drawn over every pane each frame, and the time the
    /// whole-document find took (reported, not a threshold: it runs on a worker).
    #[serde(default)]
    pub find_matches: usize,
    #[serde(default)]
    pub find_ms: f64,
    /// Feature scenarios that could not be set up or run.
    #[serde(default)]
    pub feature_errors: Vec<String>,
}

/// The thresholds a report breaks, as messages: `held` fail the gate; `reported` break a
/// budget the gate does not hold on that UI (GPUI's missed frames while `[gpui]
/// hold_missed_frames` is off), printed only.
#[derive(Debug, Default)]
pub struct Breaches {
    pub held: Vec<String>,
    pub reported: Vec<String>,
}

/// Collects [`Breaches`]: a missed-frame budget broken is held or only reported, as asked.
struct Checks {
    breaches: Breaches,
    hold_missed_frames: bool,
}

impl Checks {
    fn new(hold_missed_frames: bool) -> Self {
        Checks {
            breaches: Breaches::default(),
            hold_missed_frames,
        }
    }

    fn check(&mut self, ok: bool, what: String) {
        if !ok {
            self.breaches.held.push(what);
        }
    }

    fn check_missed(&mut self, ok: bool, what: String) {
        match (ok, self.hold_missed_frames) {
            (true, _) => {}
            (false, true) => self.breaches.held.push(what),
            (false, false) => self.breaches.reported.push(what),
        }
    }
}

/// Every threshold `ui`'s report breaks: held, or reported only (GPUI's missed frames while
/// `[gpui] hold_missed_frames` is off; egui's are always held).
pub fn breaches(report: &Report, t: &Thresholds, ui: Ui) -> Breaches {
    let mut checks = Checks::new(ui == Ui::Egui || t.gpui.hold_missed_frames);
    for s in &report.scenarios {
        let (missed, placeholders) = match s.name.as_str() {
            "steady" => (
                t.steady.max_missed_pct,
                Some(t.steady.max_placeholder_frames),
            ),
            "fling" => (t.fling.max_missed_pct, Some(t.fling.max_placeholder_frames)),
            "jumps" => (t.jumps.max_missed_pct, None),
            _ => continue,
        };
        checks.check_missed(
            s.missed_pct <= missed,
            format!(
                "{}: {:.2}% missed frames (max {missed}%)",
                s.name, s.missed_pct
            ),
        );
        if let Some(max) = placeholders {
            checks.check(
                s.placeholder_frames <= max,
                format!(
                    "{}: {} placeholder frames (max {max})",
                    s.name, s.placeholder_frames
                ),
            );
        }
    }
    checks.check(
        report.jump_origin_settle_frames_max <= t.jumps.max_origin_settle_frames,
        format!(
            "jumps: origin settled in {} frames (max {})",
            report.jump_origin_settle_frames_max, t.jumps.max_origin_settle_frames
        ),
    );
    checks.check(
        report.jump_all_settle_frames_max <= t.jumps.max_all_settle_frames,
        format!(
            "jumps: all panes settled in {} frames (max {})",
            report.jump_all_settle_frames_max, t.jumps.max_all_settle_frames
        ),
    );
    checks.check(
        report.sync_layout_p99_ms <= t.budget.max_sync_layout_p99_ms,
        format!(
            "UI-thread layout p99 {:.2} ms (max {})",
            report.sync_layout_p99_ms, t.budget.max_sync_layout_p99_ms
        ),
    );
    match (ui, report.text_gpu_mib) {
        (_, Some(mib)) => checks.check(
            mib <= t.budget.max_text_gpu_mib,
            format!(
                "text GPU memory {mib:.1} MiB (max {})",
                t.budget.max_text_gpu_mib
            ),
        ),
        (Ui::Egui, None) => checks.check(false, "text GPU memory not measured".into()),
        // GPUI's sprite atlas is not measured headless.
        (Ui::Gpui, None) => {}
    }
    for e in &report.feature_errors {
        checks.check(false, format!("feature scenario failed: {e}"));
    }
    for (name, limits) in &t.features {
        let measured = report.scenarios.iter().find(|s| s.name == *name);
        if ui == Ui::Gpui && t.gpui.not_yet.contains(name) {
            checks.check(
                measured.is_none(),
                format!("{name}: measured on GPUI; take it out of [gpui] not_yet"),
            );
            continue;
        }
        let Some(s) = measured else {
            checks.check(false, format!("{name}: not measured"));
            continue;
        };
        check_feature(&mut checks, name, s, limits);
    }
    checks.breaches
}

/// The feature budgets `limits` holds `name`'s scenario `s` to.
fn check_feature(checks: &mut Checks, name: &str, s: &Scenario, limits: &FeatureLimits) {
    checks.check_missed(
        s.missed_pct <= limits.max_missed_pct,
        format!(
            "{name}: {:.2}% missed frames (max {}%)",
            s.missed_pct, limits.max_missed_pct
        ),
    );
    match s.sync_layout_p99_ms {
        Some(ms) => checks.check(
            ms <= limits.max_sync_p99_ms,
            format!(
                "{name}: synchronous work p99 {ms:.2} ms a frame (max {})",
                limits.max_sync_p99_ms
            ),
        ),
        None => checks.check(false, format!("{name}: no synchronous work measured")),
    }
    if let Some(max) = limits.max_settle_frames {
        match s.settle_frames_max {
            Some(n) => checks.check(
                n <= max,
                format!("{name}: an action took {n} frames to show (max {max})"),
            ),
            None => checks.check(false, format!("{name}: no settle frames measured")),
        }
    }
    if let Some(max) = limits.max_action_ms {
        match s.action_ms_max {
            Some(ms) => checks.check(
                ms <= max,
                format!("{name}: an action took {ms:.1} ms to show (max {max})"),
            ),
            None => checks.check(false, format!("{name}: no action time measured")),
        }
    }
    if let Some(max) = limits.max_placeholder_frames {
        checks.check(
            s.placeholder_frames <= max,
            format!(
                "{name}: {} placeholder frames (max {max})",
                s.placeholder_frames
            ),
        );
    }
}

/// Every `[scale]` budget the scale report breaks, as messages. A budget named in `not_yet`
/// (GPUI's `[gpui] scale_not_yet`) is not held, but one met fails, to be taken out of the list;
/// except the peak RSS, met only as a warning ([`scale_warnings`]).
pub fn scale_violations(r: &ScaleReport, t: &ScaleLimits, not_yet: &[String]) -> Vec<String> {
    let held = |budget: &str| !not_yet.iter().any(|n| n == budget);
    let mut out: Vec<String> = r
        .errors
        .iter()
        .map(|e| format!("scale step failed: {e}"))
        .collect();
    let mut check = |ok: bool, what: String| {
        if !ok {
            out.push(what);
        }
    };
    check(
        r.resources >= t.resources,
        format!(
            "scale: the library has {} Resources (needs {})",
            r.resources, t.resources
        ),
    );
    check(
        r.cold_start_ms <= t.max_cold_start_ms,
        format!(
            "scale: cold start {:.0} ms (max {})",
            r.cold_start_ms, t.max_cold_start_ms
        ),
    );
    check(
        r.library_filter_ms_max <= t.max_library_filter_ms,
        format!(
            "scale: the Library Tool filtered in {:.1} ms (max {})",
            r.library_filter_ms_max, t.max_library_filter_ms
        ),
    );
    // A platform whose resident set cannot be read reports 0: not measured is not met.
    check(
        r.peak_rss_mib > 0.0,
        "scale: peak RSS not measured on this platform".into(),
    );
    if held("max_peak_rss_mib") {
        check(
            r.peak_rss_mib <= t.max_peak_rss_mib,
            format!(
                "scale: peak RSS {:.0} MiB (max {:.1} MiB)",
                r.peak_rss_mib, t.max_peak_rss_mib
            ),
        );
    }
    check(
        r.panels >= t.min_panels,
        format!(
            "scale: {} Panels open when memory was measured (needs {})",
            r.panels, t.min_panels
        ),
    );
    match (&r.library, held("library")) {
        (Some(s), true) => {
            let mut checks = Checks::new(true);
            check_feature(&mut checks, "scale library", s, &t.library);
            out.extend(checks.breaches.held);
        }
        (None, true) => out.push("scale library: not measured".into()),
        (Some(_), false) => {
            out.push("scale library: measured; take library out of [gpui] scale_not_yet".into())
        }
        (None, false) => {}
    }
    out
}

/// What the scale report meets that is not held, as messages the gate prints but does not fail
/// on: GPUI's peak RSS within the cap while `max_peak_rss_mib` is in `[gpui] scale_not_yet`.
/// Under Xvfb the software renderer's memory counts in the app's resident set and a hardware
/// GPU's does not (#459), so a run on real hardware may meet the cap that every Xvfb run
/// breaks: taking the budget out of the list is the owner's decision, not the gate's.
pub fn scale_warnings(r: &ScaleReport, t: &ScaleLimits, not_yet: &[String]) -> Vec<String> {
    let rss_not_yet = not_yet.iter().any(|n| n == "max_peak_rss_mib");
    // Met over a smaller library proves nothing.
    if rss_not_yet
        && r.peak_rss_mib > 0.0
        && r.peak_rss_mib <= t.max_peak_rss_mib
        && r.resources >= t.resources
    {
        return vec![format!(
            "scale: peak RSS {:.0} MiB is within {:.1} MiB, not held on GPUI \
             ([gpui] scale_not_yet): report it to #459",
            r.peak_rss_mib, t.max_peak_rss_mib
        )];
    }
    Vec::new()
}

fn thresholds(root: &Path) -> Result<Thresholds> {
    toml::from_str(
        &std::fs::read_to_string(root.join("xtask/bench.toml"))
            .context("cannot read xtask/bench.toml")?,
    )
    .context("cannot parse xtask/bench.toml")
}

/// `cargo xtask bench --scale [--ui egui|gpui|both] [--dir DIR] [--resources N] [--quick]`:
/// the scale scenario (#227), in each UI asked for (both by default), over one library. It is
/// generated under `DIR` (default `target/bench-scale`) the first time and kept for later
/// runs; it needs about 22 GB of disk, nearly none on a filesystem that clones files (APFS,
/// Btrfs, XFS). GPUI's run opens a real window (on Linux, a display: Xvfb will do). `--quick`
/// shortens egui's Library and Get Resources frames; GPUI's run has no shorter form.
pub fn run_scale(root: &Path, args: &[String]) -> Result<()> {
    let thresholds = thresholds(root)?;
    let mut dir = root.join("target/bench-scale");
    let mut extra: Vec<String> = Vec::new();
    let mut rest: Vec<String> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--scale" => {}
            "--dir" => dir = it.next().context("--dir needs a folder")?.into(),
            "--resources" => {
                extra.push(a.clone());
                extra.push(it.next().context("--resources needs a number")?.clone());
            }
            "--quick" => rest.push(a.clone()),
            "--ui" => {
                rest.push(a.clone());
                rest.push(it.next().context("--ui needs egui, gpui or both")?.clone());
            }
            other => bail!("bench --scale: unknown option {other}"),
        }
    }
    let (uis, quick) = options(&rest)?;
    let mut failed = Vec::new();
    for ui in uis {
        let report = run_scale_ui(root, ui, &thresholds, &dir, &extra, quick)?;
        print_scale_report(ui, &report, &thresholds);
        let not_yet: &[String] = match ui {
            Ui::Egui => &[],
            Ui::Gpui => &thresholds.gpui.scale_not_yet,
        };
        let v = scale_violations(&report, &thresholds.scale, not_yet);
        for m in scale_warnings(&report, &thresholds.scale, not_yet) {
            eprintln!("bench --scale ({}): WARN {m}", ui.name());
        }
        if v.is_empty() {
            eprintln!("bench --scale ({}): all thresholds met", ui.name());
        }
        for m in &v {
            eprintln!("bench --scale ({}): REGRESSION {m}", ui.name());
        }
        failed.extend(v);
    }
    if failed.is_empty() {
        return Ok(());
    }
    bail!("{} scale threshold(s) exceeded", failed.len())
}

/// Run `ui`'s scale bench over the library in `dir` and read its report.
fn run_scale_ui(
    root: &Path,
    ui: Ui,
    thresholds: &Thresholds,
    dir: &Path,
    extra: &[String],
    quick: bool,
) -> Result<ScaleReport> {
    let json = target_dir(root).join(format!("bench-scale-report-{}.json", ui.name()));
    let _ = std::fs::remove_file(&json);
    if let Some(parent) = json.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = Command::new(&cargo);
    cmd.args(["run", "--release", "--locked", "--quiet", "-p", "openbible"]);
    match ui {
        Ui::Egui => {
            cmd.args(["--", "--bench", "--scale", "--hz"])
                .arg(thresholds.refresh_hz.to_string());
            if quick {
                cmd.arg("--quick");
            }
        }
        // Every step, as egui's run takes them.
        Ui::Gpui => {
            cmd.args([
                "--features",
                "bench-windowed",
                "--",
                "--bench-scale-gpui",
                "--six-panel-rss",
                "--library",
                "--get-resources",
                "--library-search",
                "--passage-guide",
            ]);
        }
    }
    let status = cmd
        .arg("--dir")
        .arg(dir)
        .args(extra)
        .arg("--json")
        .arg(&json)
        .current_dir(root)
        .stdout(std::process::Stdio::null())
        .status()
        .with_context(|| format!("could not run the {} scale bench", ui.name()))?;
    if !status.success() {
        bail!("the {} scale bench exited with {status}", ui.name());
    }
    serde_json::from_str(&std::fs::read_to_string(&json)?)
        .with_context(|| format!("cannot parse the {} scale bench report", ui.name()))
}

fn print_scale_report(ui: Ui, report: &ScaleReport, t: &Thresholds) {
    eprintln!(
        "bench --scale ({}) at {} Hz, {} Resources:",
        ui.name(),
        t.refresh_hz,
        report.resources
    );
    eprintln!(
        "  cold start {:.0} ms (launch {:.0} ms); Library filter max {:.1} ms, median {:.1} ms",
        report.cold_start_ms,
        report.launch_ms,
        report.library_filter_ms_max,
        report.library_filter_ms_p50
    );
    for s in report.library.iter().chain(&report.get_resources) {
        eprintln!(
            "  {:<16} missed {:>5.2}%  frame CPU p50 {:>5.2} ms, p99 {:>5.2} ms  sync p99 {:>5.2} ms",
            s.name,
            s.missed_pct,
            s.cpu_p50_ms,
            s.cpu_p99_ms,
            s.sync_layout_p99_ms.unwrap_or(0.0)
        );
    }
    eprintln!(
        "  Get Resources filter max {:.1} ms; Library search {:?}: {} hits in {} Resources, {:.0} ms",
        report.get_resources_filter_ms_max,
        report.library_search,
        report.library_search_hits,
        report.library_search_resources,
        report.library_search_ms
    );
    eprintln!(
        "  Passage Guide {:.0} ms opened, {:.0} ms moved; {} Panels; RSS {:.0} MiB, peak {:.0} MiB",
        report.passage_guide_ms,
        report.passage_guide_moved_ms,
        report.panels,
        report.rss_mib,
        report.peak_rss_mib
    );
    let steps: Vec<String> = (report.rss_after.iter())
        .map(|(step, mib)| format!("{step} {mib:.0}"))
        .collect();
    eprintln!("  RSS after each step, MiB: {}", steps.join(", "));
    if ui == Ui::Gpui && !t.gpui.scale_not_yet.is_empty() {
        eprintln!(
            "  not held on GPUI yet ([gpui] scale_not_yet): {}",
            t.gpui.scale_not_yet.join(", ")
        );
    }
}

/// The build's target folder: `CARGO_TARGET_DIR` when set, else the workspace's `target/`.
pub fn target_dir(root: &Path) -> PathBuf {
    match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) => root.join(dir),
        None => root.join("target"),
    }
}

/// `cargo xtask bench [--ui egui|gpui|both] [--quick]`: each UI's headless bench, held to
/// `xtask/bench.toml`. Every UI asked for runs, then the gate fails if any broke a threshold.
pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let thresholds = thresholds(root)?;
    let (uis, quick) = options(args)?;
    let mut failed = Vec::new();
    for ui in uis {
        let report = run_ui(root, ui, thresholds.refresh_hz, quick)?;
        print_report(ui, &report, &thresholds);
        let Breaches { held, reported } = breaches(&report, &thresholds, ui);
        for m in &reported {
            eprintln!(
                "bench ({}): WARN {m}: reported, not held ([gpui] hold_missed_frames)",
                ui.name()
            );
        }
        match (held.is_empty(), reported.is_empty()) {
            (true, true) => eprintln!("bench ({}): all thresholds met", ui.name()),
            (true, false) => eprintln!("bench ({}): all held thresholds met", ui.name()),
            (false, _) => {}
        }
        for m in &held {
            eprintln!("bench ({}): REGRESSION {m}", ui.name());
        }
        failed.extend(held.into_iter().map(|m| format!("{}: {m}", ui.name())));
    }
    if failed.is_empty() {
        return Ok(());
    }
    bail!("{} performance threshold(s) exceeded", failed.len())
}

/// Run `ui`'s headless bench at `hz` and read its report.
fn run_ui(root: &Path, ui: Ui, hz: f32, quick: bool) -> Result<Report> {
    let json = target_dir(root).join(format!("bench-report-{}.json", ui.name()));
    let _ = std::fs::remove_file(&json);
    if let Some(dir) = json.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = Command::new(&cargo);
    match ui {
        Ui::Egui => cmd.args([
            "run",
            "--release",
            "--locked",
            "--quiet",
            "-p",
            "openbible",
            "--",
            "--bench",
        ]),
        // A bench target (bench profile: release), so it may use GPUI's test support.
        Ui::Gpui => cmd.args([
            "bench",
            "--locked",
            "--quiet",
            "-p",
            "obs-ui-gpui",
            "--bench",
            "headless",
            "--",
        ]),
    };
    cmd.arg("--hz").arg(hz.to_string()).arg("--json").arg(&json);
    if quick {
        cmd.arg("--quick");
    }
    let status = cmd
        .current_dir(root)
        .stdout(std::process::Stdio::null())
        .status()
        .with_context(|| format!("could not run the {} bench", ui.name()))?;
    if !status.success() {
        bail!("the {} bench exited with {status}", ui.name());
    }
    serde_json::from_str(&std::fs::read_to_string(&json)?)
        .with_context(|| format!("cannot parse the {} bench report", ui.name()))
}

fn print_report(ui: Ui, report: &Report, t: &Thresholds) {
    eprintln!("bench ({}) at {} Hz, 4 panes:", ui.name(), t.refresh_hz);
    for s in &report.scenarios {
        let settle = s
            .settle_frames_max
            .map_or(String::new(), |n| format!("  settle {n} frames"));
        let sync = s
            .sync_layout_p99_ms
            .map_or(String::new(), |ms| format!("  sync p99 {ms:>5.2} ms"));
        let action = s
            .action_ms_max
            .map_or(String::new(), |ms| format!("  action max {ms:.1} ms"));
        eprintln!(
            "  {:<18} missed {:>5.2}%  placeholder frames {:>3}  frame CPU p50 {:>5.2} ms, p99 {:>5.2} ms{sync}{settle}{action}",
            s.name, s.missed_pct, s.placeholder_frames, s.cpu_p50_ms, s.cpu_p99_ms
        );
    }
    let gpu = report
        .text_gpu_mib
        .map_or("not measured headless".into(), |mib| {
            format!("{mib:.1} MiB")
        });
    eprintln!(
        "  jumps settle: origin {} frames, all panes {} frames; UI layout p99 {:.2} ms; text GPU {gpu}",
        report.jump_origin_settle_frames_max,
        report.jump_all_settle_frames_max,
        report.sync_layout_p99_ms,
    );
    if ui == Ui::Egui {
        eprintln!(
            "  find: {} matches drawn over each pane; whole-document find {:.1} ms (worker)",
            report.find_matches, report.find_ms
        );
    }
    if ui == Ui::Gpui && !t.gpui.not_yet.is_empty() {
        eprintln!(
            "  not on GPUI yet ([gpui] not_yet): {}",
            t.gpui.not_yet.join(", ")
        );
    }
    if ui == Ui::Gpui && !t.gpui.hold_missed_frames {
        eprintln!("  missed frames reported, not held on GPUI ([gpui] hold_missed_frames)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thresholds() -> Thresholds {
        toml::from_str(include_str!("../bench.toml")).unwrap()
    }

    /// Every threshold `ui`'s report breaks that the gate holds.
    fn violations(report: &Report, t: &Thresholds, ui: Ui) -> Vec<String> {
        breaches(report, t, ui).held
    }

    fn scenario(
        name: &str,
        missed_pct: f64,
        placeholders: usize,
        settle: Option<usize>,
    ) -> Scenario {
        Scenario {
            name: name.into(),
            missed_pct,
            placeholder_frames: placeholders,
            cpu_p50_ms: 1.0,
            cpu_p99_ms: 2.0,
            sync_layout_p99_ms: Some(1.0),
            settle_frames_max: settle,
            action_ms_max: Some(10.0),
        }
    }

    /// A report meeting every threshold, the feature scenarios (#183) included.
    fn report(steady_missed: f64, placeholders: usize, sync_p99: f64) -> Report {
        let mut scenarios = vec![
            scenario("steady", steady_missed, placeholders, None),
            scenario("fling", 0.0, 0, None),
            scenario("jumps", 2.0, 20, None),
        ];
        for name in thresholds().features.keys() {
            scenarios.push(scenario(name, 0.0, 0, Some(0)));
        }
        Report {
            scenarios,
            sync_layout_p99_ms: sync_p99,
            jump_origin_settle_frames_max: 1,
            jump_all_settle_frames_max: 2,
            text_gpu_mib: Some(4.0),
            find_matches: 0,
            find_ms: 0.0,
            feature_errors: Vec::new(),
        }
    }

    #[test]
    fn a_good_report_passes() {
        assert_eq!(
            violations(&report(0.0, 0, 1.2), &thresholds(), Ui::Egui),
            Vec::<String>::new()
        );
    }

    #[test]
    fn regressions_are_named() {
        let v = violations(&report(3.5, 12, 4.0), &thresholds(), Ui::Egui);
        assert_eq!(v.len(), 3, "{v:?}");
        assert!(v[0].starts_with("steady: 3.50% missed frames"));
        assert!(v[1].starts_with("steady: 12 placeholder frames"));
        assert!(v[2].starts_with("UI-thread layout p99 4.00 ms"));
    }

    /// Every feature the issue lists has a scenario with a budget (#183).
    #[test]
    fn every_heavy_feature_has_a_budgeted_scenario() {
        let t = thresholds();
        let names: Vec<&str> = t.features.keys().map(String::as_str).collect();
        for feature in [
            "interlinear",
            "reading-layout",
            "atlas",
            "search-grid",
            "search-chart",
            "exegetical-guide",
            "topic-guide",
            "find",
            "filters",
            "get-resources",
            "resize",
            "text-size",
            "text-size-tools",
            "resource-text-size",
            "search-preview",
        ] {
            assert!(
                names.contains(&feature),
                "{feature} has no budget: {names:?}"
            );
            assert!(t.features[feature].max_missed_pct <= 1.0, "{feature}");
            assert!(t.features[feature].max_sync_p99_ms <= 2.0, "{feature}");
        }
    }

    #[test]
    fn feature_regressions_and_missing_scenarios_fail_the_gate() {
        let mut r = report(0.0, 0, 1.2);
        r.scenarios.retain(|s| s.name != "atlas");
        for s in &mut r.scenarios {
            match s.name.as_str() {
                "exegetical-guide" => s.missed_pct = 4.0,
                "find" => s.settle_frames_max = Some(5),
                "interlinear" => s.placeholder_frames = 3,
                _ => {}
            }
        }
        r.feature_errors
            .push("topic-guide: never saw the Prayer topic".into());
        let v = violations(&r, &thresholds(), Ui::Egui);
        for expected in [
            "feature scenario failed: topic-guide: never saw the Prayer topic",
            "atlas: not measured",
            "exegetical-guide: 4.00% missed frames",
            "find: an action took 5 frames to show",
            "interlinear: 3 placeholder frames",
        ] {
            assert!(
                v.iter().any(|m| m.starts_with(expected)),
                "{expected}: {v:?}"
            );
        }
        assert_eq!(v.len(), 5, "{v:?}");
    }

    /// A Text size change (#299) shows in every open Tab within 100 ms of the key press, in
    /// reading Tabs and in Text Comparison and Search Tabs alike; slower, or not timed, fails.
    #[test]
    fn a_text_size_change_slower_than_100_ms_fails_the_gate() {
        let t = thresholds();
        for name in ["text-size", "text-size-tools", "resource-text-size"] {
            assert_eq!(t.features[name].max_action_ms, Some(100.0), "{name}");
        }
        let mut r = report(0.0, 0, 1.2);
        for s in &mut r.scenarios {
            match s.name.as_str() {
                "text-size" => s.action_ms_max = Some(530.0),
                "text-size-tools" => s.action_ms_max = None,
                _ => {}
            }
        }
        assert_eq!(
            violations(&r, &t, Ui::Egui),
            [
                "text-size: an action took 530.0 ms to show (max 100)",
                "text-size-tools: no action time measured",
            ]
        );
    }

    /// The Command box's Search preview (#295) shows a whole-Bible ★ Bible's hits within
    /// about 150 ms of the last key; slower, or not timed, fails.
    #[test]
    fn a_search_preview_slower_than_150_ms_fails_the_gate() {
        let t = thresholds();
        assert_eq!(t.features["search-preview"].max_action_ms, Some(150.0));
        let mut r = report(0.0, 0, 1.2);
        for s in &mut r.scenarios {
            if s.name == "search-preview" {
                s.action_ms_max = Some(400.0);
            }
        }
        assert_eq!(
            violations(&r, &t, Ui::Egui),
            ["search-preview: an action took 400.0 ms to show (max 150)"]
        );
        for s in &mut r.scenarios {
            if s.name == "search-preview" {
                s.action_ms_max = None;
            }
        }
        assert_eq!(
            violations(&r, &t, Ui::Egui),
            ["search-preview: no action time measured"]
        );
    }

    fn scale_report() -> ScaleReport {
        ScaleReport {
            resources: 2000,
            cold_start_ms: 900.0,
            launch_ms: 700.0,
            library_filter_ms_max: 6.0,
            library_filter_ms_p50: 1.0,
            library: Some(scenario("library", 0.0, 0, Some(1))),
            get_resources_filter_ms_max: 6.0,
            get_resources: Some(scenario("get-resources", 0.0, 0, Some(1))),
            library_search: "lord".into(),
            library_search_ms: 800.0,
            library_search_resources: 240,
            library_search_hits: 190_000,
            passage_guide_ms: 1800.0,
            passage_guide_moved_ms: 100.0,
            panels: 6,
            rss_mib: 400.0,
            peak_rss_mib: 400.0,
            rss_after: Vec::new(),
            errors: Vec::new(),
        }
    }

    /// The scale gate holds #227's criteria: cold start at most twice #19's floor-machine
    /// target, the Library Tool filtering in 50 ms, peak RSS at most 500 MB with 6 Panels.
    #[test]
    fn the_scale_gate_holds_the_issue_targets() {
        let t = thresholds().scale;
        assert_eq!(t.resources, 2000);
        assert!((t.max_cold_start_ms - 2.0 * 1500.0).abs() < f64::EPSILON);
        assert!((t.max_library_filter_ms - 50.0).abs() < f64::EPSILON);
        // 500 MB, in MiB.
        assert!((t.max_peak_rss_mib - 500e6 / 1_048_576.0).abs() < 0.05);
        assert_eq!(t.min_panels, 6);
        assert_eq!(
            scale_violations(&scale_report(), &t, &[]),
            Vec::<String>::new()
        );
        let mut r = scale_report();
        r.resources = 120;
        r.cold_start_ms = 3200.0;
        r.library_filter_ms_max = 61.0;
        r.peak_rss_mib = 951.0;
        r.panels = 3;
        if let Some(s) = r.library.as_mut() {
            s.sync_layout_p99_ms = Some(4.1);
        }
        r.errors
            .push("passage guide: never saw every section".into());
        assert_eq!(
            scale_violations(&r, &t, &[]),
            [
                "scale step failed: passage guide: never saw every section",
                "scale: the library has 120 Resources (needs 2000)",
                "scale: cold start 3200 ms (max 3000)",
                "scale: the Library Tool filtered in 61.0 ms (max 50)",
                "scale: peak RSS 951 MiB (max 476.8 MiB)",
                "scale: 3 Panels open when memory was measured (needs 6)",
                "scale library: synchronous work p99 4.10 ms a frame (max 2)",
            ]
        );
        r.library = None;
        assert!(
            scale_violations(&r, &t, &[])
                .iter()
                .any(|m| m == "scale library: not measured")
        );
        // Where the resident set cannot be read (0), the memory criterion fails.
        let mut r = scale_report();
        r.peak_rss_mib = 0.0;
        assert_eq!(
            scale_violations(&r, &t, &[]),
            ["scale: peak RSS not measured on this platform"]
        );
    }

    /// GPUI's scale run (#459) is held to `[scale]` less `[gpui] scale_not_yet`: its peak RSS
    /// and the Library's frames are reported, not held. The Library's frames met fail until
    /// taken out; the peak RSS met only warns, as a run on real hardware may meet the cap
    /// that every Xvfb run breaks.
    #[test]
    fn the_gpui_scale_run_is_held_to_the_scale_budgets_less_those_not_yet_on_gpui() {
        let t = thresholds();
        for budget in &t.gpui.scale_not_yet {
            assert!(
                ["max_peak_rss_mib", "library"].contains(&budget.as_str()),
                "{budget} is not a scale budget [gpui] scale_not_yet can name"
            );
        }
        let not_yet = ["max_peak_rss_mib".to_string(), "library".to_string()];
        let mut r = scale_report();
        r.library = None;
        r.peak_rss_mib = 506.0;
        assert_eq!(
            scale_violations(&r, &t.scale, &not_yet),
            Vec::<String>::new()
        );
        // The budgets still held are held as egui's.
        r.cold_start_ms = 3200.0;
        assert_eq!(
            scale_violations(&r, &t.scale, &not_yet),
            ["scale: cold start 3200 ms (max 3000)"]
        );
        assert_eq!(scale_warnings(&r, &t.scale, &not_yet), Vec::<String>::new());
        // Met, the Library's frames must leave the list; the peak RSS only warns.
        let r = scale_report();
        assert_eq!(
            scale_violations(&r, &t.scale, &not_yet),
            ["scale library: measured; take library out of [gpui] scale_not_yet"]
        );
        assert_eq!(
            scale_warnings(&r, &t.scale, &not_yet),
            [
                "scale: peak RSS 400 MiB is within 476.8 MiB, not held on GPUI \
              ([gpui] scale_not_yet): report it to #459"
            ]
        );
        // Held, the peak RSS met is neither.
        assert_eq!(scale_warnings(&r, &t.scale, &[]), Vec::<String>::new());
        // Under the cap over a smaller library proves nothing.
        let mut r = scale_report();
        r.resources = 48;
        r.library = None;
        assert_eq!(
            scale_violations(&r, &t.scale, &not_yet),
            ["scale: the library has 48 Resources (needs 2000)"]
        );
        assert_eq!(scale_warnings(&r, &t.scale, &not_yet), Vec::<String>::new());
    }

    /// GPUI's report (#384) is held to the same budgets, less the feature scenarios not yet
    /// driven through GPUI; its glyph atlas is not measured headless. One of those measured
    /// on GPUI fails until it leaves `[gpui] not_yet`; egui's report must still have them all.
    #[test]
    fn the_gpui_report_is_held_to_the_same_budgets_less_those_not_yet_on_gpui() {
        let t = thresholds();
        assert!(!t.gpui.not_yet.is_empty());
        for name in &t.gpui.not_yet {
            assert!(t.features.contains_key(name), "{name} has no budget");
        }
        let mut r = report(0.0, 0, 1.2);
        r.scenarios.retain(|s| !t.gpui.not_yet.contains(&s.name));
        r.text_gpu_mib = None;
        assert_eq!(violations(&r, &t, Ui::Gpui), Vec::<String>::new());
        let egui = violations(&r, &t, Ui::Egui);
        assert!(
            egui.iter().any(|m| m == "text GPU memory not measured"),
            "{egui:?}"
        );
        assert!(egui.iter().any(|m| m == "atlas: not measured"), "{egui:?}");
        // The reading panes' scenarios are held on GPUI as on egui, but for missed frames.
        for s in &mut r.scenarios {
            match s.name.as_str() {
                "steady" => s.placeholder_frames = 2,
                "resize" => s.sync_layout_p99_ms = Some(4.0),
                _ => {}
            }
        }
        r.scenarios.push(scenario("atlas", 0.0, 0, Some(0)));
        assert_eq!(
            violations(&r, &t, Ui::Gpui),
            [
                "steady: 2 placeholder frames (max 0)",
                "atlas: measured on GPUI; take it out of [gpui] not_yet",
                "resize: synchronous work p99 4.00 ms a frame (max 2)",
            ]
        );
    }

    /// GPUI's headless missed frames are reported, not held (`[gpui] hold_missed_frames`): on
    /// CI's 4 vCPUs the Shell scenarios missed 4-6% of their frames, the 16-thread Ryzen none
    /// over 1%; the owner's windowed run holds them (#384). Every other budget is still held on
    /// GPUI, and egui's missed frames are held whatever the setting.
    #[test]
    fn gpui_missed_frames_are_reported_not_held_and_egui_holds_them() {
        let mut t = thresholds();
        assert!(!t.gpui.hold_missed_frames);
        let mut r = report(0.0, 0, 1.2);
        r.scenarios.retain(|s| !t.gpui.not_yet.contains(&s.name));
        r.text_gpu_mib = None;
        for s in &mut r.scenarios {
            match s.name.as_str() {
                "steady" => s.missed_pct = 2.0,
                "jumps" => s.missed_pct = 7.5,
                "text-size" => s.missed_pct = 6.04,
                "resource-text-size" => {
                    s.missed_pct = 5.47;
                    s.sync_layout_p99_ms = Some(2.16);
                }
                "search-preview" => s.action_ms_max = Some(400.0),
                _ => {}
            }
        }
        let gpui = breaches(&r, &t, Ui::Gpui);
        assert_eq!(
            gpui.held,
            [
                "resource-text-size: synchronous work p99 2.16 ms a frame (max 2)",
                "search-preview: an action took 400.0 ms to show (max 150)",
            ]
        );
        assert_eq!(
            gpui.reported,
            [
                "steady: 2.00% missed frames (max 1%)",
                "jumps: 7.50% missed frames (max 5%)",
                "resource-text-size: 5.47% missed frames (max 1%)",
                "text-size: 6.04% missed frames (max 1%)",
            ]
        );
        r.text_gpu_mib = Some(4.0);
        let egui = breaches(&r, &t, Ui::Egui);
        assert_eq!(egui.reported, Vec::<String>::new());
        for m in &gpui.reported {
            assert!(egui.held.contains(m), "{m}: {:?}", egui.held);
        }
        // Held again, GPUI's missed frames fail the gate as egui's do.
        t.gpui.hold_missed_frames = true;
        let gpui = breaches(&r, &t, Ui::Gpui);
        assert_eq!(gpui.reported, Vec::<String>::new());
        assert!(
            gpui.held
                .iter()
                .any(|m| m == "text-size: 6.04% missed frames (max 1%)"),
            "{:?}",
            gpui.held
        );
    }

    /// get-resources is not held on GPUI: its synchronous p99 was 2.16 ms on CI's 4-vCPU
    /// runner (1.55-1.70 ms on the Ryzen), so the gate does not drive it and measured, it
    /// fails until taken out of `[gpui] not_yet`.
    #[test]
    fn get_resources_is_not_held_on_gpui_yet() {
        let t = thresholds();
        assert!(t.gpui.not_yet.iter().any(|n| n == "get-resources"));
        let r = report(0.0, 0, 1.2);
        assert!(
            violations(&r, &t, Ui::Gpui)
                .iter()
                .any(|m| m == "get-resources: measured on GPUI; take it out of [gpui] not_yet")
        );
    }

    /// `--ui` picks the UIs, both by default.
    #[test]
    fn bench_runs_both_uis_unless_one_is_asked() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(options(&[]).unwrap(), (vec![Ui::Egui, Ui::Gpui], false));
        assert_eq!(
            options(&args(&["--ui", "gpui", "--quick"])).unwrap(),
            (vec![Ui::Gpui], true)
        );
        assert!(options(&args(&["--ui", "qt"])).is_err());
        assert!(options(&args(&["--fast"])).is_err());
    }

    /// 3 ms of synchronous work in every frame fits a 60 Hz frame (no missed frames) but is
    /// over #19's 2 ms budget, so it fails the gate; a feature that did not measure its
    /// synchronous work fails too.
    #[test]
    fn sync_work_over_budget_within_a_frame_fails_the_gate() {
        let mut r = report(0.0, 0, 1.2);
        for s in &mut r.scenarios {
            match s.name.as_str() {
                "atlas" => s.sync_layout_p99_ms = Some(3.0),
                "get-resources" => s.sync_layout_p99_ms = None,
                _ => {}
            }
        }
        let v = violations(&r, &thresholds(), Ui::Egui);
        assert_eq!(
            v,
            [
                "atlas: synchronous work p99 3.00 ms a frame (max 2)",
                "get-resources: no synchronous work measured",
            ],
        );
    }
}
