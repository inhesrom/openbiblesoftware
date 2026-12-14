//! `cargo xtask gpui-smoke` (#400): the GPUI app opens every surface, one launch each, on a
//! library of the test fixtures, and each is photographed.
//!
//! For each surface (`SURFACES`: every Tab kind, Guide and Tool, the windows and dialogs, the
//! menu bar's menus, the + and right-click menus, a floating window) the app built with
//! `--no-default-features --features gpui` is launched with `OBS_SCRIPT` (the command that
//! opens the surface), `OBS_STEPS` (clicks, then a screenshot once the surface's text is on
//! screen) and `OBS_SHOT` (a late frame that closes the app). A surface passes when
//!
//! - its text showed and its screenshot was taken (`OBS_STEPS`; otherwise the frame the app
//!   closed on is kept as `<surface>-failed.png`),
//! - the screenshot is not blank (more than [`MIN_COLOURS`] colours) and differs from the
//!   screenshot of the app with nothing opened (the `home` surface) in more than
//!   [`MIN_CHANGED`] of its pixels,
//! - the app closed by itself, successfully, and left no Crash report (no panic).
//!
//! Screenshots are written as PNG to `target/gpui-smoke/shots/` (under `CARGO_TARGET_DIR` when
//! it is set). Needs a display (Linux CI: `xvfb-run`); the run's data is under
//! `target/gpui-smoke/data/`.
//!
//! The run touches no network: the Get Resources catalog cache is seeded fresh from the
//! engine's mock `file://` SWORD repositories ([`write_catalog`]), so Get Resources and Get
//! Bibles never refresh it; the Starter library's release source is a `file://` folder that
//! does not exist and the Update checks ask a loopback port nothing listens on
//! (`update_e2e::command`, [`launch`]).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::update_e2e;

const USAGE: &str = "usage: cargo xtask gpui-smoke [--only NAME,…] [--bin PATH] [--list]

Builds the GPUI app (`--no-default-features --features gpui`), then opens every surface in it,
one launch each, on a library of the test fixtures: each must show its text, draw a frame
that is not blank and differs from the app with nothing opened, and close without a panic.
Screenshots go to target/gpui-smoke/shots/.

--only NAME,…  only these surfaces (and `home`, which the others are compared with)
--bin PATH     this app instead of building one
--list         print the surfaces and exit

Needs a display (CI: xvfb-run).";

/// The frame the app closes at (`OBS_SHOT_FRAME`); every step must have run before it.
const CLOSE_FRAME: u32 = 420;
/// How long one launch may take before it fails.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(120);
/// A screenshot with fewer colours than this is blank.
const MIN_COLOURS: usize = 8;
/// The share of pixels that must differ from the `home` surface's screenshot.
const MIN_CHANGED: f64 = 0.002;
/// The frame each surface's command runs at: the window has settled by then.
const OPEN_FRAME: u32 = 30;

/// One surface: how it is opened, and the text that shows it opened.
struct Surface {
    name: &'static str,
    /// `OBS_SCRIPT`, at [`OPEN_FRAME`] unless it says otherwise (`<frame> <command> …`).
    script: String,
    /// Buttons to click, by name, in order, before the screenshot.
    clicks: Vec<&'static str>,
    /// `OBS_INPUT`, when the surface is opened by the pointer.
    input: Option<Value>,
    /// Text on screen once the surface is open: part of an element's name or value, or of
    /// drawn text.
    when: &'static str,
    /// Text the main window must not show once `when` has: the screenshot's step waits for
    /// `when` to hold first, then skips (no screenshot: the surface fails) if this shows.
    never: Option<&'static str>,
}

fn at(script: &str) -> String {
    if script.is_empty() {
        String::new()
    } else {
        format!("{OPEN_FRAME} {script}")
    }
}

fn opened_by(name: &'static str, script: &str, when: &'static str) -> Surface {
    Surface {
        name,
        script: at(script),
        clicks: Vec::new(),
        input: None,
        when,
        never: None,
    }
}

fn menu(name: &'static str, title: &'static str, when: &'static str) -> Surface {
    Surface {
        name,
        script: String::new(),
        clicks: vec![title],
        input: None,
        when,
        never: None,
    }
}

/// `OBS_INPUT`: a right-click at (`x`, `y`), from frame `frame`. A step's `click` is a
/// left-click (egui's step language), so a right-click is input at a point.
fn right_click(x: f64, y: f64, frame: u32) -> Value {
    let press = |pressed: bool, frame: u32| {
        json!([frame, { "PointerButton": {
            "pos": { "x": x, "y": y }, "button": "Secondary", "pressed": pressed,
            "modifiers": {} } }])
    };
    json!([
        [frame, { "PointerMoved": { "x": x, "y": y } }],
        press(true, frame + 1),
        press(false, frame + 2),
    ])
}

/// Every surface, as the Cutover checklist (#371) asks: each Tab kind, Guide and Tool, the
/// windows and dialogs and the menus.
fn surfaces(import_file: &Path) -> Vec<Surface> {
    let import = json!({ "path": import_file }).to_string();
    let mut list = vec![
        // The app with nothing opened: what the others are compared with.
        opened_by("home", "", "Close Home"),
        // Tab kinds.
        // The default Workspace opens with the Library and Word Info Tabs, the Library shown:
        // each of the two waits for text only its Tab's page shows, so the screenshot cannot
        // be taken before its command has run. Word Info is shown first, from frame 1, so the
        // Library's page is not on screen until `library.open` shows it again.
        Surface {
            name: "library",
            script: format!("1 tool.word_info; {OPEN_FRAME} library.open"),
            clicks: Vec::new(),
            input: None,
            when: "New Collection",
            never: None,
        },
        // The KJV is open at launch (the default Workspace): another Bible.
        opened_by("bible", r#"resource.open {"id":"web"}"#, "Close WEB"),
        opened_by("commentary", r#"resource.open {"id":"mhc"}"#, "Close MHC"),
        opened_by("lexicon", r#"resource.open {"id":"tbesg"}"#, "Close TBESG"),
        opened_by(
            "dictionary",
            r#"resource.open {"id":"easton"}"#,
            "Close Easton",
        ),
        opened_by(
            "resource-about",
            r#"resource.about {"id":"kjv-strongs"}"#,
            "Close About · KJV",
        ),
        opened_by(
            "get-resources",
            "library.get_resources",
            "Close Get Resources",
        ),
        // Get Resources filtered to Bibles.
        opened_by("get-bibles", "library.get_bibles", "Close Get Resources"),
        opened_by(
            "starter-library",
            "library.starter",
            "Close Starter library",
        ),
        opened_by("credits", "help.credits", "Close Credits"),
        opened_by(
            "keyboard-shortcuts",
            "help.keyboard_shortcuts",
            "Close Keyboard shortcuts",
        ),
        opened_by("settings", "app.settings", "Close Settings"),
        opened_by("backups", "data.backups", "Close Back up & restore"),
        opened_by("user-guide", "help.user_guide", "Close User guide"),
        // Guides.
        opened_by(
            "passage-guide",
            r#"guide.passage_guide {"passage":"John 3:16"}"#,
            "Close Passage Guide",
        ),
        opened_by(
            "exegetical-guide",
            r#"guide.exegetical_guide {"passage":"John 3:16"}"#,
            "Close Exegetical Guide",
        ),
        opened_by(
            "word-study",
            r#"guide.word_study {"strongs":"G5485"}"#,
            "Close Word Study",
        ),
        opened_by(
            "factbook",
            r#"guide.factbook {"entity":"Abraham@Gen.11.26-1Pe"}"#,
            "Close Factbook",
        ),
        opened_by(
            "topic-guide",
            r#"guide.topic_guide {"topic":"Grace"}"#,
            "Close Topic Guide",
        ),
        // Tools.
        opened_by("search", "tool.search", "Close Search"),
        opened_by(
            "text-comparison",
            r#"tool.text_comparison {"passage":"Genesis 1:1-3"}"#,
            "Close Text Comparison",
        ),
        opened_by("notes", "tool.notes", "Close Notes"),
        opened_by("word-info", "tool.word_info", "Follows hover"),
        opened_by(
            "cross-references",
            r#"tool.cross_references {"passage":"Genesis 1:1"}"#,
            "Close Cross-references",
        ),
        opened_by("favorites", "tool.favorites", "Close Favorites"),
        opened_by("history", "tool.history", "Close History"),
        opened_by("reading-plans", "tool.reading_plans", "Close Reading plans"),
        opened_by(
            "atlas",
            r#"tool.atlas {"passage":"Acts 13"}"#,
            "Close Atlas",
        ),
        opened_by(
            "timeline",
            r#"tool.timeline {"passage":"1 Kings 6"}"#,
            "Close Timeline",
        ),
        // Windows and dialogs.
        opened_by(
            "about-dialog",
            "help.about",
            "A Bible study app for open texts",
        ),
        opened_by("copy-verses", "tool.copy_verses", "Copy plain text"),
        opened_by("theme-editor", "view.theme_editor", "Theme editor"),
        opened_by("fonts", "view.fonts", "Filter installed fonts"),
        opened_by(
            "highlight-styles",
            "view.highlight_styles",
            "Highlight styles",
        ),
        opened_by("visual-filters", "view.visual_filters", "Visual filters"),
        opened_by(
            "customize-toolbar",
            "view.toolbar_customize",
            "Customize toolbar",
        ),
        opened_by("report-problem", "help.report_problem", "Report a problem"),
        opened_by(
            "save-diagnostics",
            "help.save_diagnostics_zip",
            "Save diagnostics as zip",
        ),
        opened_by("layout-name", "layout.save", "Layout name"),
        opened_by("first-run-tour", "help.tour", "Skip tour"),
        opened_by(
            "update-check",
            "help.check_for_updates",
            // The release source is a port nothing listens on.
            "Could not check for updates",
        ),
        Surface {
            name: "find-bar",
            script: format!(
                r#"{OPEN_FRAME} resource.open {{"id":"kjv-strongs"}}; {} tab.find {{"tab":"focused","text":"light"}}"#,
                OPEN_FRAME + 20
            ),
            clicks: Vec::new(),
            input: None,
            when: "Find in",
            never: None,
        },
        // The Library Tab (the default Workspace's, in the right Panel) floated from its ⋯ menu.
        // The main window's right Panel shows Word Info again, and never the Library, only when
        // the Library left it: a float that fails fails the surface.
        Surface {
            name: "floating-window",
            script: at("library.open"),
            clicks: vec!["More for Library", "Float in new window"],
            input: None,
            when: "Follows hover",
            never: Some("Close Library"),
        },
        // Right-clicked at (640, 300) of the default 1280 × 800 window: the KJV's text, which
        // fills the reading pane there.
        Surface {
            name: "context-menu",
            script: at(r#"resource.open {"id":"kjv-strongs"}"#),
            clicks: Vec::new(),
            input: Some(right_click(640.0, 300.0, OPEN_FRAME + 60)),
            when: "Copy with reference",
            never: None,
        },
        Surface {
            name: "plus-menu",
            script: String::new(),
            clicks: vec!["Open a Tab in this Panel"],
            input: None,
            // A row of the menu ("abbreviation — title"), not the Library Tab's.
            when: "Easton — Easton's Bible Dictionary",
            never: None,
        },
        Surface {
            name: "tab-menu",
            script: String::new(),
            clicks: vec!["More for Home"],
            input: None,
            when: "Close Tab",
            never: None,
        },
        Surface {
            name: "command-box",
            script: at("command_box.focus"),
            clicks: Vec::new(),
            input: Some(json!([[OPEN_FRAME + 20, { "Text": "john" }]])),
            when: "john",
            never: None,
        },
        // Ctrl+Tab held over the centre Panel's KJV and WEB: the switcher stays up while Ctrl
        // is held (no key-up follows).
        Surface {
            name: "tab-switcher",
            script: at(r#"resource.open {"id":"web"}"#),
            clicks: Vec::new(),
            input: Some(json!([[OPEN_FRAME + 30, { "Key": {
                "key": "Tab", "pressed": true, "repeat": false,
                "modifiers": { "ctrl": true } } }]])),
            when: "Tabs in this Panel, last used first",
            never: None,
        },
        // The Theme editor's colour picker, from the Text colour's button.
        Surface {
            name: "colour-picker",
            script: at("view.theme_editor"),
            clicks: vec!["Text colour"],
            input: None,
            when: "U8",
            never: None,
        },
        // The Theme turned dark over a chosen Paper: the hint offers Auto.
        Surface {
            name: "page-tone-hint",
            script: format!(
                r#"{OPEN_FRAME} view.theme {{"value":"light"}}; {OPEN_FRAME} view.page_tone {{"value":"paper"}}; {} view.theme {{"value":"dark"}}"#,
                OPEN_FRAME + 20
            ),
            clicks: Vec::new(),
            input: None,
            when: "Keep Paper",
            never: None,
        },
    ];
    // The toolbar's Launchers and their panes, each waited for by its field or note. A step
    // clicks the first button of a name, and the menu bar's Tools comes before the toolbar's:
    // the Tools Launcher is opened by its command (Alt+T).
    list.push(menu("toolbar-library", "Library", "Find a Resource"));
    list.push(menu(
        "toolbar-guides",
        "Guides",
        "Enter opens the Guide at what you typed",
    ));
    list.push(opened_by("toolbar-tools", "toolbar.tools", "Filter tools"));
    list.push(opened_by(
        "toolbar-layouts",
        "toolbar.layouts",
        "Filter layouts",
    ));
    // The menu bar's menus.
    for (name, title, when) in [
        ("menu-file", "File", "Get Bibles…"),
        ("menu-edit", "Edit", "Copy verses…"),
        ("menu-view", "View", "Theme editor"),
        ("menu-go", "Go", "Back"),
        ("menu-tools", "Tools", "Topic Guide"),
        ("menu-window", "Window", "Reopen closed Tab"),
        ("menu-help", "Help", "Report a problem…"),
    ] {
        list.push(menu(name, title, when));
    }
    // Last: the import adds a Bible to the library the surfaces after it would show.
    list.push(opened_by(
        "import-report",
        &format!("import.start {import}"),
        "Import complete",
    ));
    list
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let mut only: Option<Vec<String>> = None;
    let mut bin: Option<PathBuf> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--list" => {
                for s in surfaces(Path::new("import.usfm")) {
                    println!("{}", s.name);
                }
                return Ok(());
            }
            "--only" => {
                let names = it.next().context("--only takes surface names")?;
                only = Some(names.split(',').map(str::to_string).collect());
            }
            "--bin" => bin = Some(PathBuf::from(it.next().context("--bin takes a path")?)),
            other => bail!("unknown option `{other}`\n\n{USAGE}"),
        }
    }
    let work = update_e2e::target_dir(root).join("gpui-smoke");
    if work.exists() {
        fs::remove_dir_all(&work).with_context(|| format!("{}", work.display()))?;
    }
    let shots = work.join("shots");
    fs::create_dir_all(&shots)?;
    let app = match bin {
        Some(bin) => bin,
        None => build(root)?,
    };
    let data = work.join("data");
    let import_file = work.join("import").join("JHN.usfm");
    write_library(root, &data.join("library"), &import_file)?;
    write_catalog(&work.join("sword-repos"), &data.join("sword-catalog.json"))?;

    let mut list = surfaces(&import_file);
    if let Some(only) = &only {
        let unknown: Vec<&String> = only
            .iter()
            .filter(|n| !list.iter().any(|s| s.name == n.as_str()))
            .collect();
        ensure!(unknown.is_empty(), "no surface named {unknown:?} (--list)");
        list.retain(|s| s.name == "home" || only.iter().any(|n| n == s.name));
    }
    let started = Instant::now();
    let mut failed = Vec::new();
    let mut baseline: Option<Rgb> = None;
    for surface in &list {
        let shot = shots.join(format!("{}.ppm", surface.name));
        let outcome = launch(&app, &data, &work, surface, &shot).and_then(|()| {
            let image = Rgb::read(&shot)?;
            let colours = image.colours(MIN_COLOURS);
            ensure!(
                colours >= MIN_COLOURS,
                "its screenshot is blank ({colours} colours)"
            );
            match &baseline {
                None => baseline = Some(image),
                Some(home) => {
                    let changed = image.changed_from(home);
                    ensure!(
                        changed > MIN_CHANGED,
                        "its screenshot is the app with nothing opened ({:.3} % of pixels \
                         differ)",
                        changed * 100.0
                    );
                }
            }
            Ok(())
        });
        match outcome {
            Ok(()) => eprintln!("gpui-smoke: {} opened", surface.name),
            Err(e) => {
                eprintln!("gpui-smoke: {} FAILED: {e:#}", surface.name);
                failed.push(surface.name);
                if surface.name == "home" {
                    bail!("the app with nothing opened failed; nothing else can be checked");
                }
            }
        }
    }
    let pngs = update_e2e::convert_shots(&shots)?;
    eprintln!(
        "gpui-smoke: {} of {} surfaces opened in {:.0} s; screenshots in {} ({} files)",
        list.len() - failed.len(),
        list.len(),
        started.elapsed().as_secs_f64(),
        shots.display(),
        pngs.len()
    );
    ensure!(failed.is_empty(), "surfaces that failed: {failed:?}");
    Ok(())
}

/// Build the GPUI app (debug) and return its path.
fn build(root: &Path) -> Result<PathBuf> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let status = Command::new(&cargo)
        .args(["build", "--locked", "-p", "openbible"])
        .args(update_e2e::Ui::Gpui.features())
        .current_dir(root)
        .status()
        .context("could not run cargo")?;
    ensure!(
        status.success(),
        "cargo build -p openbible --no-default-features --features gpui failed"
    );
    Ok(update_e2e::target_dir(root)
        .join("debug")
        .join(format!("openbible{}", std::env::consts::EXE_SUFFIX)))
}

/// Launch `app` on `data` with `surface`'s automation; wait for it to close by itself.
fn launch(app: &Path, data: &Path, work: &Path, surface: &Surface, shot: &Path) -> Result<()> {
    let logs = data.join("logs");
    // Each launch starts afresh: a User database of its own, no Last session, no report.
    for f in ["user.db", "user.db-wal", "user.db-shm"] {
        let _ = fs::remove_file(data.join(f));
    }
    let _ = fs::remove_dir_all(&logs);
    let mut steps: Vec<Value> = surface
        .clicks
        .iter()
        .map(|c| json!({ "click": c }))
        .collect();
    let mut shot_step = json!({ "when": surface.when, "after_secs": 1.0, "shot": shot });
    if let Some(never) = surface.never {
        // A `skip_if` is read from the step's first frame on: only once `when` holds.
        steps.push(json!({ "when": surface.when }));
        shot_step["skip_if"] = json!(never);
    }
    steps.push(shot_step);
    let closing = work.join("closing.ppm");
    let mut cmd = update_e2e::command(app, data, None);
    cmd.env("OBS_STEPS", Value::from(steps).to_string())
        .env("OBS_SHOT", &closing)
        .env("OBS_SHOT_FRAME", CLOSE_FRAME.to_string())
        // The launch Update check (on by default) asks a source that is not there.
        .env("OBS_UPDATE_URL", "http://127.0.0.1:9/")
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if !surface.script.is_empty() {
        cmd.env("OBS_SCRIPT", &surface.script);
    }
    if let Some(input) = &surface.input {
        cmd.env("OBS_INPUT", input.to_string());
    }
    let mut child = cmd
        .spawn()
        .with_context(|| format!("could not launch {}", app.display()))?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > LAUNCH_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            bail!("it did not close within {} s", LAUNCH_TIMEOUT.as_secs());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut stderr = String::new();
    if let Some(mut e) = child.stderr.take() {
        use std::io::Read as _;
        let _ = e.read_to_string(&mut stderr);
    }
    // The last frame of a surface that never showed its text, to see what showed instead.
    if shot.is_file() {
        let _ = fs::remove_file(&closing);
    } else {
        let _ = fs::rename(
            &closing,
            shot.with_file_name(format!("{}-failed.ppm", surface.name)),
        );
    }
    let crashes = obs_engine::diagnostics::crash_reports(&logs);
    ensure!(
        crashes.is_empty(),
        "it panicked: {}",
        crashes.first().map(|c| c.text.as_str()).unwrap_or_default()
    );
    ensure!(status.success(), "it exited with {status}: {stderr}");
    ensure!(
        shot.is_file(),
        "{:?} did not show within {CLOSE_FRAME} frames{}",
        surface.when,
        if stderr.is_empty() {
            String::new()
        } else {
            format!(": {stderr}")
        }
    );
    Ok(())
}

/// The library the surfaces open: the accessibility audit's Starter subset (the GPUI tests'
/// `starter_subset`) with a Dictionary, the Atlas's and the Timeline's datasets, the WEB and the
/// TAHOT for Text Comparison; and a USFM book to import.
fn write_library(root: &Path, library: &Path, import_file: &Path) -> Result<()> {
    use obs_engine::testing;
    use obs_scripture::{Book, Passage, Verse};
    fs::create_dir_all(library)?;
    let john = Passage::verse(Verse::new(Book::John, 3, 16));
    let xrefs = obs_formats::import_openbible_cross_references(
        &fs::read_to_string(
            root.join("crates/formats/tests/assets/openbible/cross-references-excerpt.txt"),
        )?,
        &obs_formats::DatasetOptions {
            resource_id: "openbible-xrefs".into(),
            title: "OpenBible.info Cross-references".into(),
            ..Default::default()
        },
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?
    .0;
    let tipnr = testing::tipnr();
    let mut set = testing::starter_set();
    set.extend([
        testing::commentary(
            "mhc",
            "Matthew Henry (smoke)",
            "MHC",
            &[(john, None, "God so loved the world.")],
        ),
        xrefs,
        testing::bsb_parallels(),
        testing::openbible_geo(Some(&tipnr)),
        testing::theographic(Some(&tipnr)),
        tipnr,
        testing::tagnt_grace(),
        testing::tagnt_love(),
        testing::dictionary("easton"),
        testing::topical_index("nave"),
        testing::bibles::web(),
        testing::bibles::tahot(),
    ]);
    for r in &mut set {
        if r.manifest.license.is_empty() {
            r.manifest.license = "LicenseRef-PublicDomain".into();
        }
        obs_store::write_obr(r, &library.join(format!("{}.obr", r.manifest.resource_id)))?;
    }
    if let Some(dir) = import_file.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(
        import_file,
        "\\id JHN Smoke Test Bible\n\\h John\n\\mt Smoke Test Bible\n\\c 1\n\\p\n\\v 1 In the \
         beginning was the Word.\n",
    )?;
    Ok(())
}

/// Seed the Get Resources catalog cache at `cache` (the app's `OBS_SWORD_CATALOG`, see
/// `update_e2e::command`) with a catalog read now from the engine's mock SWORD repositories,
/// written as `file://` folders under `repos`: fresh and of the current `CATALOG_VERSION`, so
/// opening Get Resources or Get Bibles shows it and never refreshes it from the network.
fn write_catalog(repos: &Path, cache: &Path) -> Result<()> {
    use obs_engine::{JobMode, Session, testing::MockRepos};
    let mut session = Session::new(JobMode::Inline);
    session.set_fetch(std::sync::Arc::new(MockRepos::new(repos)));
    session.get_bibles.set_cache_path(cache.to_path_buf());
    session
        .run("getbibles.refresh", &json!({}))
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    session.jobs().pump(1);
    let _ = session.poll_imports();
    ensure!(
        session.get_bibles.offline().is_none() && cache.is_file(),
        "could not seed the Resource catalog: {}",
        session.get_bibles.offline().unwrap_or("no cache written")
    );
    Ok(())
}

/// A screenshot's pixels.
struct Rgb {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Rgb {
    fn read(path: &Path) -> Result<Self> {
        let bytes = fs::read(path).with_context(|| format!("{}", path.display()))?;
        let header_end = bytes
            .iter()
            .position(|b| *b == b'\n')
            .context("no PPM header")?;
        let header = std::str::from_utf8(&bytes[..header_end])?;
        let fields: Vec<&str> = header.split_whitespace().collect();
        let [magic, w, h, max] = fields.as_slice() else {
            bail!("unexpected PPM header {header:?}");
        };
        ensure!(
            *magic == "P6" && *max == "255",
            "unexpected PPM header {header:?}"
        );
        let (width, height): (usize, usize) = (w.parse()?, h.parse()?);
        let pixels = bytes[header_end + 1..].to_vec();
        ensure!(pixels.len() == width * height * 3, "a short PPM");
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// How many colours it has, counting up to `enough`.
    fn colours(&self, enough: usize) -> usize {
        let mut seen: Vec<&[u8]> = Vec::new();
        for p in self.pixels.as_chunks::<3>().0 {
            let p = &p[..];
            if !seen.contains(&p) {
                seen.push(p);
                if seen.len() >= enough {
                    break;
                }
            }
        }
        seen.len()
    }

    /// The share of pixels more than a few levels off `other`'s (1 when the sizes differ).
    fn changed_from(&self, other: &Self) -> f64 {
        if (self.width, self.height) != (other.width, other.height) {
            return 1.0;
        }
        let changed = (self.pixels.as_chunks::<3>().0.iter())
            .zip(other.pixels.as_chunks::<3>().0)
            .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
            .count();
        changed as f64 / (self.width * self.height).max(1) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_surface_has_a_name_of_its_own_and_text_to_wait_for() {
        let list = surfaces(Path::new("JHN.usfm"));
        let mut names: Vec<&str> = list.iter().map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), list.len());
        assert_eq!(list[0].name, "home", "the baseline comes first");
        assert!(list.iter().all(|s| !s.when.is_empty()));
    }

    /// A surface waiting for text the app shows at launch could be photographed before its
    /// command runs, once its step's `after_secs` pass before [`OPEN_FRAME`] (a slow runner):
    /// its screenshot is then the `home` one. The default Workspace's Tabs are there at launch.
    #[test]
    fn no_surface_waits_for_a_tab_the_app_opens_with() {
        let launch = [
            "Close KJV",
            "Close Home",
            "Close Library",
            "Close Word Info",
        ];
        let early: Vec<(&str, &str)> = (surfaces(Path::new("JHN.usfm")).into_iter())
            .filter(|s| s.name != "home")
            .filter_map(|s| {
                (launch.iter())
                    .find(|shown| shown.contains(s.when))
                    .map(|shown| (s.name, *shown))
            })
            .collect();
        assert!(early.is_empty(), "shown at launch: {early:?}");
    }

    #[test]
    fn the_seeded_catalog_is_fresh_so_get_resources_never_refreshes_it() {
        let dir =
            std::env::temp_dir().join(format!("obs-gpui-smoke-catalog-{}", std::process::id()));
        let cache = dir.join("sword-catalog.json");
        write_catalog(&dir.join("repos"), &cache).unwrap();
        let mut session = obs_engine::Session::new(obs_engine::JobMode::Inline);
        session.get_bibles.set_cache_path(cache);
        let catalog = session.get_bibles.catalog().expect("the cache loads");
        assert_eq!(catalog.version, obs_engine::get_bibles::CATALOG_VERSION);
        assert!(!catalog.listings.is_empty());
        assert!(
            (catalog.repos.iter().flat_map(|r| &r.urls)).all(|u| u.starts_with("file://")),
            "{:?}",
            catalog.repos
        );
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(!session.get_bibles.needs_refresh(now));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_screenshot_of_one_colour_is_blank_and_a_changed_one_differs() {
        let flat = Rgb {
            width: 2,
            height: 2,
            pixels: vec![7; 12],
        };
        assert_eq!(flat.colours(MIN_COLOURS), 1);
        let mut other = Rgb {
            width: 2,
            height: 2,
            pixels: vec![7; 12],
        };
        other.pixels[0] = 200;
        assert_eq!(other.colours(MIN_COLOURS), 2);
        assert!((other.changed_from(&flat) - 0.25).abs() < 1e-9);
    }
}
