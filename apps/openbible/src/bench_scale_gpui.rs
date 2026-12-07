//! The scale scenario (#227) on the GPUI app (#459): `openbible --bench-scale-gpui --dir DIR
//! [--resources N] [--six-panel-rss] [--library] [--get-resources] [--library-search]
//! [--passage-guide] [--json OUT]`, which `cargo xtask bench --scale` runs with every step.
//! Over egui's generated library (`obs_ui_egui::bench::scale`), a preparation process saves a
//! returning user's Last session, then a measurement process launches the real GPUI app over
//! it, from `main` to the ★ Bible's text, and takes the steps asked for. Its report has the
//! fields of egui's `ScaleReport` that GPUI measures, written to `OUT`.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

use obs_ui_egui::bench::scale::{
    LIBRARY_QUERY, LIBRARY_SEARCH, PANELS, PeakSampler, SCALE_RESOURCES, ScaleDirs,
    check_scale_env, rss_mib, write_scale_catalog, write_scale_library,
};
use obs_ui_gpui::windowed_bench::ScaleWorkloads;
use serde_json::json;

pub fn run(args: &[String]) -> ExitCode {
    finish(probe(args))
}

fn probe(args: &[String]) -> Result<(), String> {
    let mut args = args.iter();
    let mut root = None;
    let mut resources = SCALE_RESOURCES;
    let mut workloads = Vec::new();
    let mut json_out = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dir" => root = Some(PathBuf::from(args.next().ok_or("missing --dir value")?)),
            "--resources" => {
                resources = args
                    .next()
                    .and_then(|n| n.parse::<usize>().ok())
                    .filter(|n| (1..=SCALE_RESOURCES).contains(n))
                    .ok_or("invalid --resources value")?;
            }
            "--json" => json_out = Some(PathBuf::from(args.next().ok_or("missing --json value")?)),
            "--six-panel-rss" | "--library" | "--get-resources" | "--library-search"
            | "--passage-guide" => {
                workloads.push(arg.as_str());
            }
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    let dirs = ScaleDirs::new(
        std::path::absolute(root.ok_or("--dir is required")?).map_err(|e| e.to_string())?,
    );
    write_scale_library(&dirs, resources)?;
    // A kept library's catalog may be past its refresh age; Get Resources must not refresh it.
    write_scale_catalog(&dirs)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    for phase in ["prepare", "measure"] {
        let output = Command::new(&exe)
            .arg("--bench-scale-gpui-child")
            .arg(&dirs.root)
            .arg(phase)
            .arg(resources.to_string())
            .args(workloads.iter().filter(|_| phase == "measure"))
            .envs(dirs.env())
            .env_remove("OBS_GPUI_CATALOGUE")
            .env_remove("OBS_GPUI_READ")
            .stderr(Stdio::inherit())
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!("{phase} process exited with {}", output.status));
        }
        // macOS may exit successfully from the event loop. Require positive evidence
        // of preparation and measurement rather than trusting the exit code alone.
        let report: serde_json::Value = serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("{phase} process did not deliver a startup report: {e}"))?;
        if report["probe"].as_str() != Some("gpui-cold-start")
            || report["phase"].as_str() != Some(phase)
            || report["resources"].as_u64() != Some(resources as u64)
            || !report["cold_start_ms"].as_f64().is_some_and(|ms| ms > 0.0)
            || (workloads.contains(&"--six-panel-rss")
                && phase == "measure"
                && (report["panels"].as_u64() != Some(PANELS as u64)
                    || !report["peak_rss_mib"].as_f64().is_some_and(|mib| mib > 0.0)))
            || (workloads.contains(&"--library")
                && phase == "measure"
                && (!report["library_filter_ms_max"]
                    .as_f64()
                    .is_some_and(|ms| ms > 0.0)
                    || !report["library_wheel_steps"]
                        .as_u64()
                        .is_some_and(|steps| steps > 0)))
            || (workloads.contains(&"--get-resources")
                && phase == "measure"
                && (!report["get_resources_filter_ms_max"]
                    .as_f64()
                    .is_some_and(|ms| ms > 0.0)
                    || !report["get_resources_wheel_steps"]
                        .as_u64()
                        .is_some_and(|steps| steps > 0)))
            || (workloads.contains(&"--library-search")
                && phase == "measure"
                && (report["library_search"].as_str() != Some(LIBRARY_SEARCH)
                    || !report["library_search_ms"]
                        .as_f64()
                        .is_some_and(|ms| ms > 0.0)
                    || !report["library_search_resources"]
                        .as_u64()
                        .is_some_and(|count| count > 0)
                    || !report["library_search_hits"]
                        .as_u64()
                        .is_some_and(|hits| hits > 0)))
            || (workloads.contains(&"--passage-guide")
                && phase == "measure"
                && ["passage_guide_ms", "passage_guide_moved_ms"]
                    .iter()
                    .any(|key| !report[*key].as_f64().is_some_and(|ms| ms > 0.0)))
        {
            return Err(format!(
                "{phase} process delivered an invalid startup report: {report}"
            ));
        }
        if phase == "measure" {
            println!("{report}");
            if let Some(path) = &json_out {
                std::fs::write(path, report.to_string())
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
    }
    Ok(())
}

pub fn child(started: Instant, args: &[String]) -> ExitCode {
    finish(measure(started, args))
}

fn measure(started: Instant, args: &[String]) -> Result<(), String> {
    let [root, phase, resources, options @ ..] = args else {
        return Err("expected scale root, phase, and resource count".into());
    };
    let dirs = ScaleDirs::new(root);
    check_scale_env(&dirs.root)?;
    for (name, path) in dirs.env() {
        if std::env::var_os(name).is_none_or(|value| value != path.as_os_str()) {
            return Err(format!("{name} does not match the scale environment"));
        }
    }
    let prepare = match phase.as_str() {
        "prepare" => true,
        "measure" => false,
        other => return Err(format!("unknown phase {other}")),
    };
    let mut workloads = ScaleWorkloads::default();
    for option in options {
        match option.as_str() {
            "--six-panel-rss" if !prepare => workloads.rss_panels = Some(PANELS),
            "--library" if !prepare => workloads.library_filter = Some(LIBRARY_QUERY.to_owned()),
            "--get-resources" if !prepare => {
                workloads.get_resources = Some(LIBRARY_QUERY.to_owned())
            }
            "--library-search" if !prepare => {
                workloads.library_search = Some(LIBRARY_SEARCH.to_owned())
            }
            "--passage-guide" if !prepare => workloads.passage_guide = true,
            other => return Err(format!("invalid probe {other} for {phase}")),
        }
    }
    let expected: usize = resources.parse::<usize>().map_err(|e| e.to_string())?;
    let sampler = workloads.rss_panels.map(|_| PeakSampler::start());
    let sample_stages = sampler.is_some();
    // The resident set after each step, as egui's report has it.
    let rss_after = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(String, f64)>::new()));
    let steps = rss_after.clone();
    let launch = obs_engine::launch::open_session(None);
    if !launch.problems.is_empty() {
        return Err(launch.problems.join("; "));
    }
    obs_ui_gpui::windowed_bench::scale_startup(
        launch,
        started,
        prepare,
        workloads,
        move |stage| {
            if sample_stages {
                steps.borrow_mut().push((stage.to_owned(), rss_mib().0));
            }
        },
        move |result| match result {
            Ok(report) if report.resources == expected => {
                let mut value = json!({
                    "cold_start_ms": report.first_text.as_secs_f64() * 1000.0,
                    "launch_ms": report.launch.as_secs_f64() * 1000.0,
                    "phase": if prepare { "prepare" } else { "measure" },
                    "probe": "gpui-cold-start",
                    "resources": report.resources,
                    "rss_after": rss_after.borrow().clone(),
                });
                if let Some(library) = report.library {
                    value["library_filter_ms_max"] =
                        json!(library.filter_max.as_secs_f64() * 1000.0);
                    value["library_filter_ms_p50"] =
                        json!(library.filter_p50.as_secs_f64() * 1000.0);
                    value["library_wheel_steps"] = json!(library.wheel_steps);
                    value["library_wheel_elapsed_ms"] =
                        json!(library.wheel_elapsed.as_secs_f64() * 1000.0);
                }
                if let Some(catalog) = report.get_resources {
                    value["get_resources_filter_ms_max"] =
                        json!(catalog.filter_max.as_secs_f64() * 1000.0);
                    value["get_resources_wheel_steps"] = json!(catalog.wheel_steps);
                    value["get_resources_wheel_elapsed_ms"] =
                        json!(catalog.wheel_elapsed.as_secs_f64() * 1000.0);
                }
                if let Some(search) = report.library_search {
                    value["library_search"] = json!(search.query);
                    value["library_search_ms"] = json!(search.elapsed.as_secs_f64() * 1000.0);
                    value["library_search_resources"] = json!(search.resources);
                    value["library_search_hits"] = json!(search.hits);
                }
                if let Some(guide) = report.passage_guide {
                    value["passage_guide_ms"] = json!(guide.opened.as_secs_f64() * 1000.0);
                    value["passage_guide_moved_ms"] = json!(guide.moved.as_secs_f64() * 1000.0);
                }
                if let (Some(panels), Some(sampler)) = (report.panels, sampler.as_ref()) {
                    let (now, peak) = rss_mib();
                    value["panels"] = json!(panels);
                    value["rss_mib"] = json!(now);
                    value["peak_rss_mib"] = json!(peak.max(sampler.peak()).max(now));
                }
                let mut stdout = std::io::stdout().lock();
                if let Err(e) = writeln!(stdout, "{value}").and_then(|()| stdout.flush()) {
                    eprintln!("openbible --bench-scale-gpui: could not write startup report: {e}");
                }
            }
            Ok(report) => eprintln!(
                "openbible --bench-scale-gpui: loaded {} resources; expected {expected}",
                report.resources
            ),
            Err(e) => eprintln!("openbible --bench-scale-gpui: {e}"),
        },
    );
    Ok(())
}

fn finish(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("openbible --bench-scale-gpui: {error}");
            ExitCode::FAILURE
        }
    }
}
