//! `cargo xtask bench --windowed`: the windowed bench (#384), a manual gate run on a real
//! display (docs/dev/bench.md). It builds the app with both UIs (`--features bench-windowed`),
//! runs the scripted four-Panel scenario in a real window in GPUI and in egui, alternating,
//! writes each run's JSON report and a summary (`summary.md`, GPUI against egui) to one folder,
//! and fails unless the GPUI runs meet the #19 targets at the display's refresh rate: at most
//! 1 % of frames missed while scrolling and flinging (#372's 120 Hz check), and Link-set
//! followers settled within 3 frames of each jump (#386).
//!
//! The display's refresh rate is asked of Hyprland (`hyprctl`), wlroots compositors
//! (`wlr-randr`), X11 (`xrandr`), macOS (`system_profiler`) or Windows (PowerShell), unless
//! `--hz` gives it; GPUI's own reading of it is in its reports beside.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::bench::target_dir;

/// The #19 targets the GPUI runs are held to.
const MAX_MISSED_PCT: f64 = 1.0;
const MAX_FOLLOW_FRAMES: u64 = 3;
/// #19's UI-thread text work a frame (p99), against which the app's real per-frame layout
/// (every pane's together) is reported. Reported, not held: the app gives each pane 2 ms of
/// its own, so four Panels may spend ~8 ms a frame, a rule for the owner to settle (#461).
const MAX_UI_LAYOUT_MS: f64 = 2.0;
/// How far GPUI's own reading of the window's display rate may be from the rate the run timed
/// frames against before the run's missed frames are counted against the wrong interval.
const MAX_REFRESH_DIFF: f64 = 0.05;
/// Below this many glyphs a frame while scrolling, the run is lighter than #372's load (about
/// 2,800 in four Panels): a window a tiling desktop shrank, say. Warned of, not held.
const MIN_GLYPHS: f64 = 2500.0;
/// The window the app asks for, in points (`openbible --bench-windowed`'s).
const WINDOW: [f64; 2] = [1400.0, 900.0];

/// A check's outcome: a `Fail` fails the run, a `Warn` is reported only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Pass,
    Warn,
    Fail,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Status::Pass => "PASS",
            Status::Warn => "WARN",
            Status::Fail => "FAIL",
        }
    }

    fn held(ok: bool) -> Self {
        if ok { Status::Pass } else { Status::Fail }
    }
}

/// Longest one run may take before it is stopped.
const RUN_LIMIT: Duration = Duration::from_secs(900);

/// The four synthetic Bibles `openbible --bench-windowed-prepare` writes.
const SYNTHETIC: [&str; 4] = ["bench-kjv", "bench-web", "bench-hot", "bench-asv"];

#[derive(Debug, PartialEq)]
struct Options {
    uis: Vec<&'static str>,
    runs: usize,
    hz: Option<f64>,
    out: Option<PathBuf>,
    library: Option<PathBuf>,
    bibles: Option<String>,
    quick: bool,
    build: bool,
}

fn options(args: &[String]) -> Result<Options> {
    let mut o = Options {
        uis: vec!["gpui", "egui"],
        runs: 1,
        hz: None,
        out: None,
        library: None,
        bibles: None,
        quick: false,
        build: true,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().with_context(|| format!("{name} needs a value"));
        match a.as_str() {
            "--windowed" => {}
            "--ui" => {
                o.uis = match value("--ui")?.as_str() {
                    "gpui" => vec!["gpui"],
                    "egui" => vec!["egui"],
                    "both" => vec!["gpui", "egui"],
                    other => bail!("--ui {other}: expected gpui, egui or both"),
                }
            }
            "--runs" => o.runs = value("--runs")?.parse().context("--runs needs a number")?,
            "--hz" => o.hz = Some(value("--hz")?.parse().context("--hz needs a number")?),
            "--out" => o.out = Some(value("--out")?.into()),
            "--library" => o.library = Some(value("--library")?.into()),
            "--bibles" => o.bibles = Some(value("--bibles")?.clone()),
            "--quick" => o.quick = true,
            "--no-build" => o.build = false,
            other => bail!("bench --windowed: unknown option {other}"),
        }
    }
    if o.runs == 0 {
        bail!("--runs needs at least 1");
    }
    if o.bibles.is_some() != o.library.is_some() {
        bail!("--library and --bibles go together (a library of your own and four of its Bibles)");
    }
    Ok(o)
}

/// Hyprland's `hyprctl monitors -j`: the focused monitor's refresh rate.
fn parse_hyprctl(json: &str) -> Option<f64> {
    let monitors: Vec<Value> = serde_json::from_str(json).ok()?;
    let focused = monitors.iter().find(|m| m["focused"] == true);
    focused.or(monitors.first())?["refreshRate"].as_f64()
}

/// `wlr-randr`: each output's current mode's rate (`1920x1080 px, 120.000000 Hz (preferred,
/// current)`), in the order listed (it does not tell which output a window opens on).
fn parse_wlr_randr(text: &str) -> Vec<f64> {
    text.lines()
        .filter(|l| l.contains("current"))
        .filter_map(|l| rate_before(l, "Hz"))
        .collect()
}

/// `xrandr --current`: each connected output's rate marked `*` (`1920x1080 120.00*+ 60.00`),
/// the primary output's first (where a window opens unless placed).
fn parse_xrandr(text: &str) -> Vec<f64> {
    let mut rates = Vec::new();
    let mut primary = false;
    for l in text.lines() {
        if !l.starts_with(char::is_whitespace) {
            primary = l.contains(" connected primary");
            continue;
        }
        let rate = l
            .split_whitespace()
            .skip(1)
            .find(|w| w.contains('*'))
            .and_then(|w| w.trim_end_matches(['*', '+']).parse().ok());
        if let Some(hz) = rate {
            if primary {
                rates.insert(0, hz);
            } else {
                rates.push(hz);
            }
        }
    }
    rates
}

/// The first of `rates` (the output the window most likely opens on), with a warning when
/// other outputs run at other rates.
fn first_rate(rates: Vec<f64>, source: &str) -> Option<f64> {
    let first = *rates.first()?;
    if rates.iter().any(|hz| (hz - first).abs() > 0.5) {
        eprintln!(
            "bench --windowed: WARNING {source}: outputs at {rates:?} Hz; taking {first} Hz (give --hz with the window's monitor's rate if it opens elsewhere)"
        );
    }
    Some(first)
}

/// macOS `system_profiler SPDisplaysDataType`: `UI Looks like: 1920 x 1080 @ 120.00Hz`.
fn parse_system_profiler(text: &str) -> Option<f64> {
    text.lines().filter(|l| l.contains('@')).find_map(|l| {
        l.rsplit_once('@')?
            .1
            .trim()
            .strip_suffix("Hz")?
            .parse()
            .ok()
    })
}

/// Windows' `Win32_VideoController.CurrentRefreshRate`, one number a line.
fn parse_windows(text: &str) -> Option<f64> {
    text.lines()
        .find_map(|l| l.trim().parse::<f64>().ok().filter(|hz| *hz > 1.0))
}

/// The number before `unit` in `line` (`120.000000 Hz`).
fn rate_before(line: &str, unit: &str) -> Option<f64> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let at = words.iter().position(|w| w.trim_end_matches(',') == unit)?;
    words.get(at.checked_sub(1)?)?.parse().ok()
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The display's refresh rate and where it was read.
fn detect_refresh() -> Option<(f64, &'static str)> {
    let env = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    let found = if cfg!(target_os = "macos") {
        output("system_profiler", &["SPDisplaysDataType"])
            .and_then(|t| parse_system_profiler(&t))
            .map(|hz| (hz, "macOS system_profiler"))
    } else if cfg!(windows) {
        output(
            "powershell",
            &[
                "-NoProfile",
                "-Command",
                "(Get-CimInstance Win32_VideoController).CurrentRefreshRate",
            ],
        )
        .and_then(|t| parse_windows(&t))
        .map(|hz| (hz, "Windows Win32_VideoController"))
    } else if env("HYPRLAND_INSTANCE_SIGNATURE") {
        output("hyprctl", &["monitors", "-j"])
            .and_then(|t| parse_hyprctl(&t))
            .map(|hz| (hz, "Hyprland hyprctl"))
    } else if env("WAYLAND_DISPLAY") {
        output("wlr-randr", &[])
            .and_then(|t| first_rate(parse_wlr_randr(&t), "wlr-randr"))
            .map(|hz| (hz, "wlroots wlr-randr"))
    } else if env("DISPLAY") {
        output("xrandr", &["--current"])
            .and_then(|t| first_rate(parse_xrandr(&t), "xrandr"))
            .map(|hz| (hz, "X11 xrandr"))
    } else {
        None
    };
    found.filter(|(hz, _)| *hz > 1.0)
}

/// What the runs were measured on.
fn system(hz: f64, source: &str, binary: &Path) -> String {
    let uname = output("uname", &["-srm"]).unwrap_or_default();
    let cpu = if cfg!(target_os = "macos") {
        output("sysctl", &["-n", "machdep.cpu.brand_string"]).unwrap_or_default()
    } else {
        std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|s| {
                s.lines().find_map(|l| {
                    l.strip_prefix("model name")
                        .map(|v| v.trim_start_matches([' ', '\t', ':']).to_string())
                })
            })
            .unwrap_or_default()
    };
    let gpu = if cfg!(target_os = "macos") {
        output("system_profiler", &["SPDisplaysDataType"])
            .and_then(|t| {
                t.lines().find_map(|l| {
                    l.trim()
                        .strip_prefix("Chipset Model:")
                        .map(str::trim)
                        .map(String::from)
                })
            })
            .unwrap_or_default()
    } else {
        output("lspci", &[])
            .map(|t| {
                t.lines()
                    .filter(|l| {
                        let l = l.to_lowercase();
                        l.contains("vga") || l.contains("3d") || l.contains("display")
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_default()
    };
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    format!(
        "host: {}\ncpu: {}\ngpu: {}\nsession: {} DISPLAY={} WAYLAND_DISPLAY={} HYPRLAND={}\ndisplay_hz: {hz} ({source})\nbinary: {}\n",
        uname.trim(),
        cpu.trim(),
        gpu.trim(),
        var("XDG_SESSION_TYPE"),
        var("DISPLAY"),
        var("WAYLAND_DISPLAY"),
        if var("HYPRLAND_INSTANCE_SIGNATURE").is_empty() {
            "no"
        } else {
            "yes"
        },
        binary.display(),
    )
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let o = options(args)?;
    let target = target_dir(root);
    let (hz, source) = match (o.hz, detect_refresh()) {
        (Some(hz), _) => (hz, "--hz"),
        (None, Some(found)) => found,
        (None, None) => {
            eprintln!(
                "bench --windowed: WARNING could not read the display's refresh rate; assuming 60 Hz (give --hz)"
            );
            (60.0, "assumed")
        }
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    if o.build {
        eprintln!("bench --windowed: building the app with both UIs (release)");
        let status = Command::new(&cargo)
            .args([
                "build",
                "--release",
                "--locked",
                "-p",
                "openbible",
                "--features",
                "bench-windowed",
            ])
            .current_dir(root)
            .status()
            .context("could not build the app")?;
        if !status.success() {
            bail!("the build failed: {status}");
        }
    }
    let binary = target
        .join("release")
        .join(format!("openbible{}", std::env::consts::EXE_SUFFIX));
    let base = target.join("bench-windowed");
    let (library, bibles) = match (&o.library, &o.bibles) {
        (Some(l), Some(b)) => (l.clone(), b.clone()),
        _ => {
            let library = base.join("library");
            if !SYNTHETIC
                .iter()
                .all(|id| library.join(format!("{id}.obr")).exists())
            {
                eprintln!(
                    "bench --windowed: writing the synthetic Bibles to {}",
                    library.display()
                );
                let status = Command::new(&binary)
                    .arg("--bench-windowed-prepare")
                    .arg(&library)
                    .status()
                    .context("could not write the windowed library")?;
                if !status.success() {
                    bail!("writing the windowed library failed: {status}");
                }
            }
            (library, SYNTHETIC.join(","))
        }
    };
    let out = match &o.out {
        Some(dir) => dir.clone(),
        None => {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let host = output("hostname", &[]).unwrap_or_default();
            base.join(format!("run-{secs}-{}", host.trim()))
        }
    };
    std::fs::create_dir_all(&out)?;
    let system = system(hz, source, &binary);
    std::fs::write(out.join("system.txt"), &system)?;
    eprint!("{system}");
    eprintln!(
        "bench --windowed: keep the window visible until each run ends; a hidden window gets no frames"
    );
    let mut reports: Vec<(String, Value)> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    for n in 1..=o.runs {
        for ui in &o.uis {
            let json = out.join(format!("{ui}-{n}.json"));
            let log = out.join(format!("{ui}-{n}.log"));
            eprintln!("bench --windowed: {ui} run {n}");
            let _ = std::fs::remove_file(&json);
            let mut cmd = Command::new(&binary);
            cmd.args(["--bench-windowed", "--ui", ui, "--hz"])
                .arg(hz.to_string())
                .arg("--library")
                .arg(&library)
                .arg("--bibles")
                .arg(&bibles)
                .arg("--json")
                .arg(&json);
            if o.quick {
                cmd.arg("--quick");
            }
            let log_file = std::fs::File::create(&log)?;
            let mut child = cmd
                .stdout(log_file.try_clone()?)
                .stderr(log_file)
                .spawn()
                .context("could not start the app")?;
            let started = Instant::now();
            let status = loop {
                if let Some(status) = child.try_wait()? {
                    break Some(status);
                }
                if started.elapsed() > RUN_LIMIT {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(200));
            };
            let report: Option<Value> = std::fs::read_to_string(&json)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok());
            let errors: Vec<String> = report
                .as_ref()
                .and_then(|r| r["errors"].as_array())
                .map(|e| {
                    e.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            match (status, report) {
                (Some(s), Some(report)) if s.success() && errors.is_empty() => {
                    reports.push((ui.to_string(), report));
                }
                (status, _) => failures.push(format!(
                    "{ui} run {n} failed ({}){}; see {}",
                    status.map_or("timed out".into(), |s| s.to_string()),
                    if errors.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", errors.join("; "))
                    },
                    log.display()
                )),
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }
    let summary = summary(&reports, hz, source);
    std::fs::write(out.join("summary.md"), &summary)?;
    println!("{summary}");
    eprintln!("bench --windowed: reports and summary in {}", out.display());
    for (status, what) in verdicts(&reports) {
        match status {
            Status::Fail => failures.push(what),
            Status::Warn => eprintln!("bench --windowed: WARN {what}"),
            Status::Pass => {}
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    for f in &failures {
        eprintln!("bench --windowed: FAIL {f}");
    }
    bail!("{} windowed check(s) failed", failures.len())
}

/// `report`'s statistic at `path` (`phases.scroll.interval.missed_pct`).
fn at<'a>(report: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(report, |v, k| &v[k])
}

/// The median of `ui`'s runs' `path`, when any has it.
fn median(reports: &[(String, Value)], ui: &str, path: &str) -> Option<f64> {
    let mut v: Vec<f64> = reports
        .iter()
        .filter(|(u, _)| u == ui)
        .filter_map(|(_, r)| at(r, path).as_f64())
        .collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    Some(v[v.len() / 2])
}

/// The worst of `ui`'s runs' `path`.
fn worst(reports: &[(String, Value)], ui: &str, path: &str) -> Option<f64> {
    reports
        .iter()
        .filter(|(u, _)| u == ui)
        .filter_map(|(_, r)| at(r, path).as_f64())
        .reduce(f64::max)
}

/// The #19 checks on the GPUI runs: (outcome, what).
fn verdicts(reports: &[(String, Value)]) -> Vec<(Status, String)> {
    if !reports.iter().any(|(u, _)| u == "gpui") {
        return Vec::new();
    }
    let mut out = vec![refresh_check(reports)];
    for phase in ["scroll", "fling"] {
        let missed = worst(
            reports,
            "gpui",
            &format!("phases.{phase}.interval.missed_pct"),
        );
        // Intervals over 1 s are left out of the missed share (a hidden window's), so a stall
        // fails the check on its own: a freeze of seconds is no frame missed otherwise.
        let stalls = worst(
            reports,
            "gpui",
            &format!("phases.{phase}.interval.stalls_over_1s"),
        )
        .unwrap_or(0.0);
        // The load the share was measured under (the `GPUI load` check warns when light).
        let load = least(reports, "gpui", &format!("phases.{phase}.glyphs.p50"))
            .map_or(String::new(), |n| format!(", {n:.0} glyphs a frame"));
        out.push(match missed {
            Some(pct) => (
                Status::held(pct <= MAX_MISSED_PCT && stalls == 0.0),
                format!(
                    "GPUI {phase}: {pct:.2}% of frames missed, {stalls:.0} stalls over 1 s (at most {MAX_MISSED_PCT}% and no stall, #19, #372){load}"
                ),
            ),
            None => (
                Status::Fail,
                format!("GPUI {phase}: not measured ({stalls:.0} stalls over 1 s)"),
            ),
        });
    }
    let follow = worst(reports, "gpui", "follow.settle_frames_max");
    let unsettled = worst(reports, "gpui", "follow.unsettled_jumps").unwrap_or(0.0);
    // A jump `tab.go` refused is a jump whose follow was never timed.
    let mut failed: Vec<&str> = (reports.iter())
        .filter(|(u, _)| u == "gpui")
        .filter_map(|(_, r)| r["follow"]["failed_jumps"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    failed.sort_unstable();
    failed.dedup();
    let failed = if failed.is_empty() {
        String::new()
    } else {
        format!("; jumps that went nowhere: {}", failed.join(", "))
    };
    out.push(match follow {
        Some(frames) => (
            Status::held(
                frames <= MAX_FOLLOW_FRAMES as f64 && unsettled == 0.0 && failed.is_empty(),
            ),
            format!(
                "GPUI Link-set follow: followers settled in at most {frames:.0} frames, {unsettled:.0} jumps never (at most {MAX_FOLLOW_FRAMES}, every jump going, #19, #386){failed}"
            ),
        ),
        None => (
            Status::Fail,
            format!("GPUI Link-set follow: not measured{failed}"),
        ),
    });
    out.push(load_check(reports));
    let layout = worst(reports, "gpui", "phases.all.ui_layout.p99_ms");
    let held_back = "reported, not held: each pane has 2 ms of its own in the app, #461";
    out.push(match layout {
        Some(ms) => (
            if ms <= MAX_UI_LAYOUT_MS {
                Status::Pass
            } else {
                Status::Warn
            },
            format!(
                "GPUI UI-thread layout a frame, every Panel's together: p99 {ms:.2} ms (at most {MAX_UI_LAYOUT_MS} ms, #19; {held_back})"
            ),
        ),
        None => (
            Status::Warn,
            format!("GPUI UI-thread layout a frame: not measured ({held_back})"),
        ),
    });
    out
}

/// Whether the rate the runs timed frames against (`display_hz`) is the one GPUI reads for the
/// window's own display (`ui_refresh_hz`; Wayland, macOS and Windows tell it, X11 does not):
/// at 60 Hz a frame is missed only past 25 ms, so a 120 Hz display read as 60 Hz passes #372's
/// check far too easily.
fn refresh_check(reports: &[(String, Value)]) -> (Status, String) {
    let mut told = Vec::new();
    for (_, r) in reports.iter().filter(|(u, _)| u == "gpui") {
        if let (Some(ui), Some(timed)) = (r["ui_refresh_hz"].as_f64(), r["display_hz"].as_f64()) {
            told.push((ui, timed));
        }
    }
    let off = told
        .iter()
        .copied()
        .find(|(ui, timed)| (ui - timed).abs() > timed * MAX_REFRESH_DIFF);
    match (off, told.first()) {
        (Some((ui, timed)), _) => (
            Status::Fail,
            format!(
                "GPUI refresh: GPUI reads the window's display as {ui:.1} Hz, the run timed frames at {timed} Hz, over {:.0}% apart: the missed frames are counted against the wrong interval; run again with --hz {ui:.0}",
                MAX_REFRESH_DIFF * 100.0
            ),
        ),
        (None, Some((ui, timed))) => (
            Status::Pass,
            format!("GPUI refresh: GPUI reads the window's display as {ui:.1} Hz, the run timed frames at {timed} Hz"),
        ),
        (None, None) => (
            Status::Warn,
            "GPUI refresh: GPUI's platform does not tell the window's display rate (X11): check display_hz is the window's monitor's".into(),
        ),
    }
}

/// The least of `ui`'s runs' `path`.
fn least(reports: &[(String, Value)], ui: &str, path: &str) -> Option<f64> {
    reports
        .iter()
        .filter(|(u, _)| u == ui)
        .filter_map(|(_, r)| at(r, path).as_f64())
        .reduce(f64::min)
}

/// Each `ui` run's drawn window size where it is not the one asked.
fn odd_windows(reports: &[(String, Value)], ui: &str) -> Vec<String> {
    (reports.iter())
        .filter(|(u, _)| u == ui)
        .filter_map(|(_, r)| {
            let w = r["window_drawn"][0].as_f64()?;
            let h = r["window_drawn"][1].as_f64()?;
            ((w - WINDOW[0]).abs() > 1.0 || (h - WINDOW[1]).abs() > 1.0)
                .then(|| format!("{w:.0} × {h:.0}"))
        })
        .collect()
}

/// The GPUI runs' text load: the glyphs painted a frame while scrolling (the lightest run's
/// median) and the window drawn, against #372's ~2,800 glyphs in a 1400 × 900 window. Warned
/// of, not held: a lighter load passes #372's check too easily, which the owner should see.
fn load_check(reports: &[(String, Value)]) -> (Status, String) {
    let glyphs = least(reports, "gpui", "phases.scroll.glyphs.p50");
    let odd = odd_windows(reports, "gpui");
    let window = if odd.is_empty() {
        format!(
            "the window drawn {:.0} × {:.0} as asked",
            WINDOW[0], WINDOW[1]
        )
    } else {
        format!(
            "the window drawn {} where {:.0} × {:.0} was asked (float it on a tiling desktop)",
            odd.join(", "),
            WINDOW[0],
            WINDOW[1]
        )
    };
    match glyphs {
        Some(n) => (
            if n >= MIN_GLYPHS && odd.is_empty() {
                Status::Pass
            } else {
                Status::Warn
            },
            format!(
                "GPUI load: {n:.0} glyphs a frame while scrolling (#372: about 2,800; under {MIN_GLYPHS:.0} the check is too easy), {window}"
            ),
        ),
        None => (
            Status::Warn,
            format!("GPUI load: glyphs a frame not measured, {window}"),
        ),
    }
}

fn cell(v: Option<f64>) -> String {
    match v {
        Some(x) if x.abs() >= 100.0 => format!("{x:.0}"),
        Some(x) => format!("{x:.2}"),
        None => "–".into(),
    }
}

/// The summary: each UI's medians over its runs, GPUI beside egui, then the #19 checks.
fn summary(reports: &[(String, Value)], hz: f64, source: &str) -> String {
    let runs = |ui: &str| reports.iter().filter(|(u, _)| u == ui).count();
    let mut s = format!(
        "# Windowed bench: GPUI against egui (#384)\n\nDisplay {hz} Hz ({source}). Runs: GPUI {}, egui {}; medians over runs. A frame is missed when its interval is over 1.5 refresh intervals.\n",
        runs("gpui"),
        runs("egui")
    );
    if let Some(ui_hz) = median(reports, "gpui", "ui_refresh_hz") {
        s.push_str(&format!("GPUI reads the display as {ui_hz:.1} Hz.\n"));
    }
    for (name, ui) in [("GPUI", "gpui"), ("egui", "egui")] {
        if runs(ui) == 0 {
            continue;
        }
        let odd = odd_windows(reports, ui);
        if odd.is_empty() {
            s.push_str(&format!(
                "{name}'s window drawn {:.0} × {:.0}, as asked.\n",
                WINDOW[0], WINDOW[1]
            ));
        } else {
            s.push_str(&format!(
                "{name}'s window drawn {} where {:.0} × {:.0} was asked: float it on a tiling desktop.\n",
                odd.join(", "),
                WINDOW[0],
                WINDOW[1]
            ));
        }
    }
    s.push_str("\n| Measure | GPUI | egui |\n|---|---:|---:|\n");
    for (label, path) in [
        ("Startup: first frame begun (ms)", "startup.first_frame_ms"),
        (
            "Startup: first frame painted (ms)",
            "startup.first_paint_ms",
        ),
        ("Startup: every Panel showing text (ms)", "startup.ready_ms"),
        ("Peak RSS (MiB)", "peak_rss_mib"),
        (
            "Process CPU per frame, all threads (ms)",
            "cpu.process_cpu_ms_per_frame",
        ),
        ("Scenario wall time (ms)", "cpu.scenario_wall_ms"),
        ("Link-set follow, most frames", "follow.settle_frames_max"),
        (
            "Link-set follow, jumps never settled",
            "follow.unsettled_jumps",
        ),
        (
            "Glyphs painted a frame while scrolling, median (GPUI only)",
            "phases.scroll.glyphs.p50",
        ),
    ] {
        s.push_str(&format!(
            "| {label} | {} | {} |\n",
            cell(median(reports, "gpui", path)),
            cell(median(reports, "egui", path))
        ));
    }
    for (title, measure) in [
        (
            "Frame interval (frame start to next frame start: what you see)",
            "interval",
        ),
        (
            "Frame work (frame start to the end of the UI's paint)",
            "work",
        ),
    ] {
        s.push_str(&format!(
            "\n## {title}\n\n| Phase | Stat | GPUI | egui |\n|---|---|---:|---:|\n"
        ));
        for phase in ["all", "scroll", "fling", "jump", "idle"] {
            for stat in [
                "p50_ms",
                "p95_ms",
                "p99_ms",
                "max_ms",
                "missed_pct",
                "stalls_over_1s",
            ] {
                let path = format!("phases.{phase}.{measure}.{stat}");
                s.push_str(&format!(
                    "| {phase} | {stat} | {} | {} |\n",
                    cell(median(reports, "gpui", &path)),
                    cell(median(reports, "egui", &path))
                ));
            }
        }
    }
    s.push_str(&format!(
        "\n## UI-thread layout a frame (every reading pane's together; #19: p99 at most {MAX_UI_LAYOUT_MS} ms, each pane having 2 ms of its own in the app: #461)\n\n| Phase | Stat | GPUI | egui |\n|---|---|---:|---:|\n"
    ));
    for phase in ["all", "scroll", "fling", "jump", "idle"] {
        for stat in ["p50_ms", "p99_ms", "max_ms", "frames_over_budget"] {
            let path = format!("phases.{phase}.ui_layout.{stat}");
            s.push_str(&format!(
                "| {phase} | {stat} | {} | {} |\n",
                cell(median(reports, "gpui", &path)),
                cell(median(reports, "egui", &path))
            ));
        }
    }
    if reports
        .iter()
        .any(|(u, r)| u == "egui" && !r["phases"]["all"]["frame_cpu"].is_null())
    {
        s.push_str("\n## egui only: eframe's frame CPU (UI, tessellation, GL calls; not the swap)\n\n| Phase | p50 | p99 | max |\n|---|---:|---:|---:|\n");
        for phase in ["all", "scroll", "fling", "jump", "idle"] {
            let m = |stat: &str| {
                cell(median(
                    reports,
                    "egui",
                    &format!("phases.{phase}.frame_cpu.{stat}"),
                ))
            };
            s.push_str(&format!(
                "| {phase} | {} | {} | {} |\n",
                m("p50_ms"),
                m("p99_ms"),
                m("max_ms")
            ));
        }
    }
    let checks = verdicts(reports);
    if !checks.is_empty() {
        s.push_str("\n## #19 checks (GPUI, worst run)\n\n");
        for (status, what) in checks {
            s.push_str(&format!("- {} {what}\n", status.label()));
        }
        s.push_str("- SKIP GPUI Link-set follow of an entry-keyed Lexicon: settles off the UI thread only once #433 lands\n");
    }
    if source == "assumed" {
        s.push_str("\nWARNING: the display's refresh rate was not read; 60 Hz was assumed.\n");
    }
    s.push_str("\nOnly numbers from a real display count: frame pacing differs on Xvfb.\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn refresh_rates_are_read_from_each_desktop() {
        let hypr = r#"[{"name":"DP-1","focused":false,"refreshRate":60.0},
                       {"name":"DP-2","focused":true,"refreshRate":119.998}]"#;
        assert_eq!(parse_hyprctl(hypr), Some(119.998));
        let wlr = "DP-1 \"Dell\"\n  Modes:\n    1920x1080 px, 60.000000 Hz\n    1920x1080 px, 120.000000 Hz (preferred, current)\n";
        assert_eq!(parse_wlr_randr(wlr), [120.0]);
        let x = "Screen 0: minimum 8 x 8\nDP-0 connected primary 2560x1440+0+0\n   2560x1440    143.97 +  119.88*   59.95  \n";
        assert_eq!(parse_xrandr(x), [119.88]);
        // The primary output's rate first, wherever xrandr lists it.
        let two = "Screen 0: minimum 8 x 8\nHDMI-0 connected 1920x1080+2560+0\n   1920x1080     60.00*+\nDP-0 connected primary 2560x1440+0+0\n   2560x1440    143.97 +  119.88*   59.95  \nDP-1 disconnected\n";
        assert_eq!(parse_xrandr(two), [119.88, 60.0]);
        assert_eq!(first_rate(parse_xrandr(two), "xrandr"), Some(119.88));
        let mac = "      Display Type: Retina\n          UI Looks like: 1920 x 1080 @ 120.00Hz\n";
        assert_eq!(parse_system_profiler(mac), Some(120.0));
        assert_eq!(parse_windows("\r\n144\r\n"), Some(144.0));
        assert!(parse_xrandr("no rates here").is_empty());
        assert_eq!(first_rate(Vec::new(), "xrandr"), None);
    }

    #[test]
    fn options_default_to_both_uis_once() {
        let o = options(&["--windowed".into()]).unwrap();
        assert_eq!(o.uis, ["gpui", "egui"]);
        assert_eq!(o.runs, 1);
        assert!(o.build);
        let args: Vec<String> = ["--windowed", "--ui", "gpui", "--runs", "3", "--hz", "120"]
            .map(String::from)
            .into();
        let o = options(&args).unwrap();
        assert_eq!((o.uis, o.runs, o.hz), (vec!["gpui"], 3, Some(120.0)));
        assert!(options(&["--library".into(), "x".into()]).is_err());
        assert!(options(&["--frobnicate".into()]).is_err());
    }

    fn report(ui: &str, scroll_missed: f64, fling_missed: f64, follow: u64) -> (String, Value) {
        (
            ui.into(),
            json!({
                "ui": ui,
                "display_hz": 120.0,
                "ui_refresh_hz": 119.9,
                "window_drawn": [1400.0, 900.0],
                "phases": {
                    "scroll": {
                        "interval": { "missed_pct": scroll_missed, "p50_ms": 8.3 },
                        "glyphs": { "p50": 2810.0 },
                    },
                    "fling": { "interval": { "missed_pct": fling_missed } },
                    "all": { "frame_cpu": null, "ui_layout": { "p99_ms": 1.5 } },
                },
                "follow": { "settle_frames_max": follow, "unsettled_jumps": 0 },
            }),
        )
    }

    /// #372's check and #386's: GPUI's scrolling and flinging at most 1 % missed, followers
    /// within 3 frames, its worst run counting; egui's runs are not held to them.
    #[test]
    fn the_gpui_runs_are_held_to_the_19_targets() {
        let good = [report("gpui", 0.5, 1.0, 3), report("egui", 30.0, 18.0, 9)];
        assert!(
            verdicts(&good).iter().all(|(st, _)| *st == Status::Pass),
            "{:?}",
            verdicts(&good)
        );
        let bad = [report("gpui", 0.5, 1.0, 1), report("gpui", 2.5, 0.0, 4)];
        let failed: Vec<String> = verdicts(&bad)
            .into_iter()
            .filter_map(|(st, w)| (st == Status::Fail).then_some(w))
            .collect();
        assert_eq!(failed.len(), 2, "{failed:?}");
        assert!(failed[0].starts_with("GPUI scroll: 2.50% of frames missed, 0 stalls"));
        assert!(failed[1].contains("at most 4 frames"));
        assert!(verdicts(&[report("egui", 50.0, 50.0, 9)]).is_empty());
        let s = summary(&good, 120.0, "Hyprland hyprctl");
        assert!(
            s.contains("(at most 1% and no stall, #19, #372), 2810 glyphs a frame"),
            "{s}"
        );
        assert!(s.contains("| scroll | p50_ms | 8.30 | 8.30 |"), "{s}");
        assert!(s.contains("- PASS GPUI fling"), "{s}");
        assert!(s.contains("#433"), "{s}");
        assert!(s.contains("| all | p99_ms | 1.50 | 1.50 |"), "{s}");
    }

    /// A lighter text load than #372's (a window a tiling desktop shrank) warns, naming the
    /// window drawn, and the summary says to float it.
    #[test]
    fn a_light_load_or_a_resized_window_warns() {
        let good = [report("gpui", 0.0, 0.0, 1), report("egui", 0.0, 0.0, 1)];
        let (status, what) = load_check(&good);
        assert_eq!(status, Status::Pass, "{what}");
        assert!(what.starts_with("GPUI load: 2810 glyphs a frame"), "{what}");
        let (ui, mut r) = report("gpui", 0.0, 0.0, 1);
        r["window_drawn"] = json!([1400.0, 700.0]);
        r["phases"]["scroll"]["glyphs"]["p50"] = json!(2100.0);
        let reports = [(ui, r)];
        let (status, what) = load_check(&reports);
        assert_eq!(status, Status::Warn, "{what}");
        assert!(
            what.contains("2100 glyphs") && what.contains("1400 × 700"),
            "{what}"
        );
        let checks = verdicts(&reports);
        assert!(
            checks.iter().all(|(st, _)| *st != Status::Fail),
            "{checks:?}"
        );
        let s = summary(&reports, 120.0, "--hz");
        assert!(
            s.contains("GPUI's window drawn 1400 × 700 where 1400 × 900 was asked: float it"),
            "{s}"
        );
        assert!(s.contains("- WARN GPUI load"), "{s}");
    }

    /// A jump that went nowhere fails the follow check, however fast the others settled.
    #[test]
    fn a_failed_jump_fails_the_follow_check() {
        let (ui, mut r) = report("gpui", 0.0, 0.0, 1);
        r["follow"]["failed_jumps"] = json!(["Isaiah 53:1"]);
        let checks = verdicts(&[(ui, r)]);
        let follow = checks
            .iter()
            .find(|(_, w)| w.starts_with("GPUI Link-set follow"))
            .unwrap();
        assert_eq!(follow.0, Status::Fail, "{follow:?}");
        assert!(
            follow.1.ends_with("jumps that went nowhere: Isaiah 53:1"),
            "{follow:?}"
        );
    }

    /// A run timed at 60 Hz on a display GPUI reads as 120 Hz (xrandr's other monitor, an
    /// assumed rate) fails, telling the rate to give; no rate from GPUI (X11) only warns.
    #[test]
    fn a_refresh_rate_gpui_disagrees_with_fails() {
        let (ui, mut r) = report("gpui", 0.0, 0.0, 1);
        r["display_hz"] = json!(60.0);
        let checks = verdicts(&[(ui.clone(), r.clone())]);
        let refresh = checks
            .iter()
            .find(|(_, w)| w.starts_with("GPUI refresh"))
            .unwrap();
        assert_eq!(refresh.0, Status::Fail, "{refresh:?}");
        assert!(refresh.1.contains("--hz 120"), "{refresh:?}");
        r["display_hz"] = json!(116.0);
        assert_eq!(refresh_check(&[(ui.clone(), r.clone())]).0, Status::Pass);
        r["ui_refresh_hz"] = Value::Null;
        assert_eq!(refresh_check(&[(ui, r)]).0, Status::Warn);
    }

    /// A GPUI freeze of over a second while scrolling or flinging fails its check, however few
    /// frames were missed otherwise, and the summary shows it.
    #[test]
    fn a_stall_fails_the_scroll_and_fling_checks() {
        let (ui, mut r) = report("gpui", 0.0, 0.0, 1);
        r["phases"]["fling"]["interval"]["stalls_over_1s"] = json!(1);
        let reports = [(ui, r)];
        let failed: Vec<String> = verdicts(&reports)
            .into_iter()
            .filter_map(|(st, w)| (st == Status::Fail).then_some(w))
            .collect();
        assert_eq!(failed.len(), 1, "{failed:?}");
        assert!(failed[0].contains("GPUI fling: 0.00% of frames missed, 1 stalls over 1 s"));
        let s = summary(&reports, 120.0, "--hz");
        assert!(s.contains("| fling | stalls_over_1s | 1.00 | – |"), "{s}");
    }

    /// The app's real UI-thread layout a frame is held against #19's 2 ms only as a warning,
    /// until the owner settles how the budget applies to several Panels (#461).
    #[test]
    fn the_ui_thread_layout_over_2_ms_warns_and_does_not_fail() {
        let (ui, mut r) = report("gpui", 0.5, 1.0, 3);
        r["phases"]["all"]["ui_layout"]["p99_ms"] = json!(4.0);
        let checks = verdicts(&[(ui, r)]);
        let layout = checks
            .iter()
            .find(|(_, w)| w.contains("UI-thread layout"))
            .unwrap();
        assert_eq!(layout.0, Status::Warn, "{layout:?}");
        assert!(layout.1.contains("p99 4.00 ms") && layout.1.contains("#461"));
        assert!(checks.iter().all(|(st, _)| *st != Status::Fail));
    }
}
