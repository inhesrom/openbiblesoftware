//! Import and the Import report on GPUI (#389), driven headlessly (#379). Each test names the
//! egui test it ports: `shell_tests::import` and `library_wording_tests`' Import tests.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::path::{Path, PathBuf};

use gpui_base::test_support::texts;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Pixels, Point, TestAppContext, Window, point,
    px, size,
};
use obs_engine::{ImportPhase, TabKind, UNAVAILABLE_INDEX};
use obs_model::ResourceType;
use obs_ui_gpui::Shell;
use obs_ui_gpui::import::{CHOOSER_TITLE, CHOOSER_USFM, summary_counts};
use serde_json::json;
use support::Driver;

struct Open {
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    root: PathBuf,
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A scratch folder with an empty library, and a USFM folder `WEB` of two Bible books, one
/// with markup the span vocabulary drops (the egui import tests' `fixture`).
fn fixture(name: &str) -> (PathBuf, PathBuf) {
    obs_store::clock::fix(Some(support::NOW_MS));
    let root = std::env::temp_dir().join(format!(
        "obs-ui-gpui-import-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let source = root.join("WEB");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(root.join("library")).unwrap();
    std::fs::write(
        source.join("GEN.usfm"),
        "\\id GEN\n\\c 1\n\\p\n\\v 1 In the beginning God created the heavens and the earth.\n\\ip An introduction the report must list as dropped.\n",
    )
    .unwrap();
    std::fs::write(
        source.join("JHN.usfm"),
        "\\id JHN\n\\c 1\n\\p\n\\v 1 In the beginning was the Word.\n",
    )
    .unwrap();
    (root, source)
}

fn open(cx: &mut TestAppContext, root: PathBuf, bibles: &[obs_model::Resource]) -> Open {
    open_wide(cx, root, bibles, obs_ui_gpui::tokens::WINDOW_WIDTH)
}

/// [`open`] with `session`'s jobs, and a search cache folder when `cache`.
fn open_session(cx: &mut TestAppContext, root: PathBuf, mut s: obs_engine::Session) -> Open {
    let (store, _) = obs_store::UserStore::open(&root.join("user.db")).unwrap();
    s.attach_user(Box::new(store));
    s.library.set_directory(root.join("library"));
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
        obs_ui_gpui::open_main_window(s, options, cx).unwrap()
    });
    Open {
        handle,
        shell,
        root,
    }
}

/// [`open`] in a window `width` wide.
fn open_wide(
    cx: &mut TestAppContext,
    root: PathBuf,
    bibles: &[obs_model::Resource],
    width: f32,
) -> Open {
    let mut s = obs_engine::Session::new(obs_engine::JobMode::Inline);
    let (store, _) = obs_store::UserStore::open(&root.join("user.db")).unwrap();
    s.attach_user(Box::new(store));
    s.library.set_directory(root.join("library"));
    for r in bibles {
        let path = root
            .join("library")
            .join(format!("{}.obr", r.manifest.resource_id));
        obs_store::write_obr(r, &path).unwrap();
        s.library.add_file(&path).unwrap();
    }
    let (handle, shell) = cx.update(|cx| {
        obs_ui_gpui::install(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(width), px(obs_ui_gpui::tokens::WINDOW_HEIGHT)),
        };
        let options = obs_ui_gpui::main_window_options(Some(bounds), cx);
        obs_ui_gpui::open_main_window(s, options, cx).unwrap()
    });
    let o = Open {
        handle,
        shell,
        root,
    };
    settle(cx, &o);
    o
}

fn close(cx: &mut TestAppContext, o: Open) {
    let handle = o.handle;
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(o);
}

/// Run queued jobs (inline mode) and draw: each frame applies their events.
fn settle(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..10 {
        cx.update(|cx| o.shell.update(cx, |s, _| s.session_mut().jobs().pump(64)));
        cx.update_window(o.handle, |_, window, cx| window.frame(cx))
            .unwrap();
        cx.run_until_parked();
    }
}

fn run(cx: &mut TestAppContext, o: &Open, id: &str, params: serde_json::Value) {
    cx.update(|cx| {
        o.shell.update(cx, |s, cx| {
            s.run(id, &params).unwrap_or_else(|| panic!("{id} failed"));
            cx.notify();
        })
    });
}

fn with_window<R>(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    f: impl FnOnce(&mut Window, &mut gpui_kit::App) -> R,
) -> R {
    let out = cx
        .update_window(handle, |_, window, cx| {
            window.frame(cx);
            f(window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    out
}

fn click_at(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>) {
    with_window(cx, o.handle, |window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
    });
    settle(cx, o);
}

/// The center of the visible control labelled `label` in the specified GPUI path.
fn control_center(cx: &mut TestAppContext, o: &Open, label: &str, scope: &str) -> Point<Pixels> {
    with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| {
                e.label() == Some(label) && e.visible() && format!("{:?}", e.path()).contains(scope)
            })
            .unwrap_or_else(|| panic!("no {label:?} in {scope}"))
            .bounds()
            .center()
    })
}

fn click_in(cx: &mut TestAppContext, o: &Open, label: &str, scope: &str) {
    let at = control_center(cx, o, label, scope);
    click_at(cx, o, at);
}

fn shown(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    with_window(cx, o.handle, |w, _| {
        texts(w)
            .into_iter()
            .filter(|t| t.visible())
            .map(|t| t.text().to_string())
            .collect()
    })
}

fn has(cx: &mut TestAppContext, o: &Open, text: &str) -> bool {
    shown(cx, o).iter().any(|t| t == text)
}

fn labelled(cx: &mut TestAppContext, o: &Open, label: &str) -> bool {
    with_window(cx, o.handle, |w, _| {
        w.elements().iter().any(|e| e.label() == Some(label))
    })
}

fn report_tab(cx: &mut TestAppContext, o: &Open) -> Option<(obs_engine::TabId, String)> {
    cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .find_map(|t| match &t.kind {
                TabKind::ImportReport(id) => Some((t.id, id.clone())),
                _ => None,
            })
    })
}

/// Start the Import of `path`, as the picker does once the user has chosen it.
fn import(cx: &mut TestAppContext, o: &Open, path: &Path) -> String {
    run(cx, o, "import.start", json!({ "path": path }));
    settle(cx, o);
    report_tab(cx, o)
        .expect("the report Tab opens as soon as the Import starts")
        .1
}

/// Port of library_wording_tests `import_report_counts_read_in_the_words_of_what_was_imported`.
#[gpui_kit::test]
fn import_report_counts_read_in_the_words_of_what_was_imported(cx: &mut TestAppContext) {
    use obs_formats::BookReport;
    let book = BookReport {
        code: "GEN".into(),
        book: None,
        chapters: 1,
        verses: 3,
    };
    let bible = obs_engine::ImportReport {
        books: vec![book],
        verses: 3,
        notes: 1,
        tagged_words: 39,
        ..Default::default()
    };
    assert_eq!(
        summary_counts(&bible),
        "1 Bible book · 3 Verses · 1 note · 39 Tagged words"
    );
    let commentary = obs_engine::ImportReport {
        entries: 6,
        notes: 1,
        ..Default::default()
    };
    assert_eq!(summary_counts(&commentary), "6 entries · 1 note");
    let lexicon = obs_engine::ImportReport {
        entries: 1,
        tagged_words: 2,
        ..Default::default()
    };
    assert_eq!(summary_counts(&lexicon), "1 entry · 2 Strong's links");

    let (root, _) = fixture("wording-report");
    let genesis = root.join("GEN.usfm");
    std::fs::write(
        &genesis,
        "\\id GEN\n\\c 1\n\\p\n\\v 1 In the beginning.\\f + \\ft A note.\\f*\n",
    )
    .unwrap();
    let o = open(cx, root, &[]);
    import(cx, &o, &genesis);
    assert!(
        has(cx, &o, "1 Bible book · 1 Verse · 1 note · 0 Tagged words"),
        "{:?}",
        shown(cx, &o)
    );
    assert!(has(cx, &o, "1 source file · usfm"), "{:?}", shown(cx, &o));
    let title = cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.tabs()
            .find(|t| matches!(t.kind, TabKind::ImportReport(_)))
            .map(|t| t.title.clone())
    });
    assert_eq!(title.as_deref(), Some("Import report · GEN-1"));
    close(cx, o);
}

/// Port of library_wording_tests `a_failed_import_says_what_went_wrong_in_plain_words_with_a_way_on`.
#[gpui_kit::test]
fn a_failed_import_says_what_went_wrong_in_plain_words_with_a_way_on(cx: &mut TestAppContext) {
    let (root, _) = fixture("wording-failed");
    let o = open(cx, root, &[]);
    import(cx, &o, Path::new("/nonexistent/foo.usfm"));
    assert!(labelled(cx, &o, "Import failed"));
    let alert = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .filter_map(|e| e.label().map(str::to_string))
            .find(|l| l.starts_with("That file or folder does not exist"))
    });
    assert!(alert.is_some(), "{:?}", shown(cx, &o));
    let texts = shown(cx, &o);
    for raw in ["os error", "not built"] {
        assert!(!texts.iter().any(|t| t.contains(raw)), "{raw:?}: {texts:?}");
    }
    // The error itself is one click away.
    click_in(cx, &o, "Details", "import-details");
    assert!(
        shown(cx, &o).iter().any(|t| t.contains("os error")),
        "{:?}",
        shown(cx, &o)
    );
    click_in(cx, &o, "Import another…", "import-another");
    assert!(labelled(cx, &o, CHOOSER_TITLE));
    assert!(has(cx, &o, CHOOSER_USFM), "{:?}", shown(cx, &o));
    // Esc closes the window; Close closes the report.
    with_window(cx, o.handle, |w, cx| w.press("escape", cx));
    settle(cx, &o);
    assert!(!labelled(cx, &o, CHOOSER_TITLE));
    click_in(cx, &o, "Close", "import-close");
    assert!(report_tab(cx, &o).is_none(), "the report Tab is still open");
    close(cx, o);
}

/// Port of shell_tests `a_finished_report_shows_the_summary_warnings_and_actions_and_remove_import_deletes_the_resource`.
#[gpui_kit::test]
fn a_finished_report_shows_the_summary_warnings_and_actions_and_remove_import_deletes_the_resource(
    cx: &mut TestAppContext,
) {
    let (root, source) = fixture("report");
    let lib = root.join("library");
    let o = open(cx, root, &[]);
    let id = import(cx, &o, &source);
    let record = cx.update(|cx| o.shell.read(cx).session().imports.report(&id).cloned());
    let record = record.unwrap();
    assert_eq!(record.phase, ImportPhase::Complete);
    let report = record.report.clone().unwrap();
    for want in [
        UNAVAILABLE_INDEX,
        "2 source files · usfm",
        "2 Bible books · 2 Verses · 0 notes · 0 Tagged words",
        "Unmapped verses: 0",
        &format!("Absent verses: {}", report.verse_map.unwrap().absent),
        "Dropped markup (1)",
        "Source files and Bible books",
    ] {
        assert!(has(cx, &o, want), "{want:?} missing: {:?}", shown(cx, &o));
    }
    assert!(labelled(cx, &o, "Import complete"));
    assert!(report.license_missing);
    assert!(
        shown(cx, &o)
            .iter()
            .any(|t| t.starts_with("Licence: unknown"))
    );
    // Dropped markup opens to the markers and their counts.
    assert!(!has(cx, &o, "\\ip ×1"));
    click_in(cx, &o, "Dropped markup (1)", "import-dropped");
    assert!(has(cx, &o, "\\ip ×1"), "{:?}", shown(cx, &o));
    click_in(cx, &o, "Source files and Bible books", "import-files");
    assert!(has(cx, &o, "GEN.usfm"), "{:?}", shown(cx, &o));
    let john = "JHN · 1 chapters · 1 Verses";
    // The displayed source path can wrap, leaving the final book below the viewport.
    if !has(cx, &o, john) {
        let at = control_center(cx, &o, "Source files and Bible books", "import-files");
        with_window(cx, o.handle, |window, cx| {
            window.pointer_move(at, cx);
            window.dispatch_event(
                gpui_kit::InputEvent::to_platform_input(gpui_kit::ScrollEvent {
                    position: at,
                    delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(-64.0))),
                    touch_phase: gpui_kit::TouchPhase::Moved,
                    ..Default::default()
                }),
                cx,
            );
        });
        settle(cx, &o);
    }
    assert!(has(cx, &o, john), "{:?}", shown(cx, &o));
    // Closed again, so the actions are in view; then Open, and Remove import….
    click_in(cx, &o, "Dropped markup (1)", "import-dropped");
    click_in(cx, &o, "Source files and Bible books", "import-files");
    click_in(cx, &o, "Open", "import-open");
    let opened = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .any(|t| t.kind == TabKind::Resource(id.clone()))
    });
    assert!(opened);
    let last_bible = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .library
            .of_type(ResourceType::Bible)
            .last()
            .unwrap()
            .manifest
            .resource_id
            .clone()
    });
    assert_eq!(last_bible, id);
    assert!(report_tab(cx, &o).is_some());
    run(cx, &o, "import.report", json!({ "id": id }));
    settle(cx, &o);
    click_in(cx, &o, "Remove import…", "import-remove");
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().confirm.is_some()));
    click_in(cx, &o, "Remove", "remove-confirm");
    assert!(!lib.join("web-1.obr").exists(), "the .obr is deleted");
    cx.update(|cx| {
        let s = o.shell.read(cx).session();
        assert!(s.library.get(&id).is_none());
        assert!(s.imports.report(&id).is_none());
        assert!(s.workspace.tabs().all(|t| !matches!(&t.kind,
            TabKind::Resource(r) | TabKind::About(r) | TabKind::ImportReport(r) if *r == id)));
    });
    close(cx, o);
}

/// Port of library_wording_tests `library_rows_name_languages_and_licences_in_words`: an
/// imported Genesis with no language and no licence (LIBRARY-8, LIBRARY-9).
#[gpui_kit::test]
fn library_rows_name_languages_and_licences_in_words(cx: &mut TestAppContext) {
    let (root, _) = fixture("wording-library");
    let genesis = root.join("GEN.usfm");
    std::fs::write(
        &genesis,
        "\\id GEN\n\\c 1\n\\p\n\\v 1 In the beginning.\\f + \\ft A note.\\f*\n",
    )
    .unwrap();
    // A Library Panel as wide as the egui gallery's, where the badges have room.
    let o = open_wide(cx, root, &support::starter_subset(), 1520.0);
    import(cx, &o, &genesis);
    run(cx, &o, "layout.reset", json!({}));
    settle(cx, &o);
    run(cx, &o, "library.open", json!({}));
    settle(cx, &o);
    let texts = shown(cx, &o);
    for word in ["Unknown language", "English", "Greek"] {
        assert!(
            texts.iter().any(|t| t == word),
            "{word:?} missing: {texts:?}"
        );
    }
    for raw in ["und", "en", "grc"] {
        assert!(
            !texts.iter().any(|t| t == raw),
            "the code {raw:?}: {texts:?}"
        );
    }
    for word in ["Public domain", "CC BY", "Licence unknown"] {
        assert!(
            texts.iter().any(|t| t == word),
            "{word:?} missing: {texts:?}"
        );
    }
    assert!(
        !texts.iter().any(|t| t.starts_with("LicenseRef-")),
        "{texts:?}"
    );
    // The Genesis row: its licence badge, but no language.
    let row: Vec<String> = with_window(cx, o.handle, |w, _| texts_of_row(w, "gen-1"));
    assert!(row.iter().any(|t| t == "Licence unknown"), "{row:?}");
    assert!(!row.iter().any(|t| t == "Unknown language"), "{row:?}");
    close(cx, o);
}

fn texts_of_row(w: &Window, id: &str) -> Vec<String> {
    let name = format!("library-row-{id}");
    texts(w)
        .into_iter()
        .filter(|t| {
            t.path()
                .iter()
                .any(|p| matches!(p, gpui_kit::ElementId::Name(n) if n.as_ref() == name))
        })
        .map(|t| t.text().to_string())
        .collect()
}

/// The Library Tab's ⋯ menu offers Import…, which opens the Import window (the egui Tab menu's
/// Import…).
#[gpui_kit::test]
fn the_library_tabs_menu_offers_import(cx: &mut TestAppContext) {
    let (root, _) = fixture("menu");
    let o = open(cx, root, &[]);
    run(cx, &o, "library.open", json!({}));
    settle(cx, &o);
    click_in(cx, &o, "More for Library", "more");
    click_in(cx, &o, "Import…", "import");
    assert!(labelled(cx, &o, CHOOSER_TITLE));
    close(cx, o);
}

/// The Import window's × in its title band (egui's `Window::open`, #477) closes it.
#[gpui_kit::test]
fn the_import_windows_close_button_closes_it(cx: &mut TestAppContext) {
    let (root, _) = fixture("chooser-close");
    let o = open(cx, root, &[]);
    run(cx, &o, "library.open", json!({}));
    settle(cx, &o);
    click_in(cx, &o, "More for Library", "more");
    click_in(cx, &o, "Import…", "import");
    assert!(labelled(cx, &o, CHOOSER_TITLE));
    click_in(
        cx,
        &o,
        &format!("Close {CHOOSER_TITLE}"),
        "import-chooser-close",
    );
    assert!(!labelled(cx, &o, CHOOSER_TITLE));
    close(cx, o);
}

/// Port of shell_tests `a_picked_sword_conf_imports_through_the_report_tab_and_opens`: the
/// path the picker would hand back is given to `import.start` (GPUI's TestPlatform has no
/// picker to answer).
#[gpui_kit::test]
fn a_picked_sword_conf_imports_through_the_report_tab_and_opens(cx: &mut TestAppContext) {
    let (root, _) = fixture("sword");
    let lib = root.join("library");
    let conf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../formats/tests/assets/sword/mods.d/obskjvosis.conf");
    let o = open(cx, root, &[]);
    let id = import(cx, &o, &conf);
    assert_eq!(id, "obskjvosis-1");
    let record = cx.update(|cx| o.shell.read(cx).session().imports.report(&id).cloned());
    let record = record.unwrap();
    assert_eq!(record.phase, ImportPhase::Complete, "{:?}", record.error);
    assert!(!record.report.unwrap().license_missing);
    assert!(labelled(cx, &o, "Import complete"));
    assert!(
        has(cx, &o, "1 source file · sword (OSIS)"),
        "{:?}",
        shown(cx, &o)
    );
    click_in(cx, &o, "Open", "import-open");
    let opened = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .any(|t| t.title == "KJV-O")
    });
    assert!(opened);
    assert!(lib.join("obskjvosis-1.obr").is_file());
    close(cx, o);
}

/// #58's seam, standing in: reports one step of index progress, then waits to be released.
#[derive(Debug)]
struct HeldIndexer {
    entered: std::sync::mpsc::Sender<()>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl obs_engine::ImportIndexer for HeldIndexer {
    fn build(
        &self,
        _: &obs_model::Resource,
        _: &Path,
        ctx: &obs_engine::JobContext,
    ) -> Result<obs_engine::ImportIndexStatus, String> {
        ctx.progress(1, 3);
        self.entered.send(()).unwrap();
        self.release
            .lock()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap();
        ctx.progress(3, 3);
        Ok(obs_engine::ImportIndexStatus::Built)
    }
}

/// Port of shell_tests
/// `library_import_opens_a_chooser_then_a_report_tab_that_fills_in_live_without_freezing_frames`:
/// the chooser, then (the path the picker would give) the report Tab at once, live while the
/// Import's worker is held in the Index phase, frames never waiting for it, and complete in
/// place once it is released.
#[gpui_kit::test]
fn library_import_opens_a_chooser_then_a_report_tab_that_fills_in_live_without_freezing_frames(
    cx: &mut TestAppContext,
) {
    use std::time::{Duration, Instant};
    let (root, source) = fixture("live");
    let lib = root.join("library");
    let mut s = obs_engine::Session::new(obs_engine::JobMode::Threads(1));
    let (entered, held) = std::sync::mpsc::channel();
    let (release, rx) = std::sync::mpsc::channel();
    s.imports.set_indexer(std::sync::Arc::new(HeldIndexer {
        entered,
        release: std::sync::Mutex::new(rx),
    }));
    let o = open_session(cx, root, s);
    settle(cx, &o);
    // Library → Import… asks whether to pick a file, a folder or a SWORD module.
    run(cx, &o, "library.import", json!({}));
    settle(cx, &o);
    assert!(has(cx, &o, CHOOSER_USFM), "{:?}", shown(cx, &o));
    assert!(labelled(cx, &o, "USFM folder…") && labelled(cx, &o, "SWORD module…"));
    with_window(cx, o.handle, |w, cx| w.press("escape", cx));
    // The chosen folder starts an engine job and opens the report Tab at once.
    run(cx, &o, "import.start", json!({ "path": source }));
    settle(cx, &o);
    let (_, id) = report_tab(cx, &o).expect("the report Tab");
    assert_eq!(id, "web-1");
    assert!(labelled(cx, &o, "Import in progress") || labelled(cx, &o, "Import complete"));
    assert!(has(cx, &o, &source.display().to_string()));
    held.recv_timeout(Duration::from_secs(20)).unwrap();
    // Held in the Index phase: frames keep coming and show it live.
    let mut saw_index_progress = false;
    for _ in 0..40 {
        let t = Instant::now();
        with_window(cx, o.handle, |w, cx| w.frame(cx));
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "a frame blocked on the Import"
        );
        saw_index_progress |= labelled(cx, &o, "Search index: 1 / 3");
        if saw_index_progress {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(saw_index_progress, "{:?}", shown(cx, &o));
    assert!(has(cx, &o, "Parse complete"));
    assert!(cx.update(|cx| o.shell.read(cx).session().library.get(&id).is_none()));
    // Released, the report completes in place.
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        with_window(cx, o.handle, |w, cx| w.frame(cx));
        let phase = cx.update(|cx| {
            o.shell
                .read(cx)
                .session()
                .imports
                .report(&id)
                .map(|r| r.phase.clone())
        });
        if phase == Some(ImportPhase::Complete) || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    settle(cx, &o);
    assert!(labelled(cx, &o, "Import complete"), "{:?}", shown(cx, &o));
    assert!(has(cx, &o, "Search index: built"));
    assert!(lib.join("web-1.obr").is_file());
    close(cx, o);
}

/// An Import whose indexer left the Search index to the background (#58).
#[derive(Debug)]
struct LeaveItIndexer;

impl obs_engine::ImportIndexer for LeaveItIndexer {
    fn build(
        &self,
        _: &obs_model::Resource,
        _: &Path,
        _: &obs_engine::JobContext,
    ) -> Result<obs_engine::ImportIndexStatus, String> {
        Ok(obs_engine::ImportIndexStatus::Deferred)
    }
}

/// Port of shell_tests `a_report_shows_the_background_search_index_build_until_it_is_ready`
/// (the Shell's background repaint is #439's `poll_jobs`).
#[gpui_kit::test]
fn a_report_shows_the_background_search_index_build_until_it_is_ready(cx: &mut TestAppContext) {
    let (root, source) = fixture("background");
    let mut s = obs_engine::Session::new(obs_engine::JobMode::Inline);
    s.set_search_cache_dir(root.join("cache"));
    s.imports.set_indexer(std::sync::Arc::new(LeaveItIndexer));
    let o = open_session(cx, root, s);
    run(cx, &o, "import.start", json!({ "path": source }));
    cx.update(|cx| o.shell.update(cx, |s, _| s.session_mut().jobs().pump(1)));
    with_window(cx, o.handle, |w, cx| w.frame(cx));
    let (_, id) = report_tab(cx, &o).unwrap();
    let (index, status) = cx.update(|cx| {
        let s = o.shell.read(cx).session();
        (
            s.imports.report(&id).unwrap().index.clone(),
            s.search.status(&id).cloned(),
        )
    });
    assert_eq!(index, obs_engine::ImportIndexStatus::Deferred);
    assert!(
        matches!(status, Some(obs_engine::IndexStatus::Indexing { .. })),
        "queued for the background build"
    );
    assert!(
        has(cx, &o, obs_engine::DEFERRED_INDEX),
        "{:?}",
        shown(cx, &o)
    );
    cx.update(|cx| o.shell.update(cx, |s, _| s.session_mut().jobs().pump(1)));
    with_window(cx, o.handle, |w, cx| w.frame(cx));
    with_window(cx, o.handle, |w, cx| w.frame(cx));
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).session().search.status(&id).cloned()),
        Some(obs_engine::IndexStatus::Ready)
    );
    assert!(has(cx, &o, "Search index: built"), "{:?}", shown(cx, &o));
    close(cx, o);
}

/// Port of the egui `tests.rs` `a_resource_file_dropped_on_the_window_from_the_system_joins_the_library_and_opens`:
/// the system drops a `.obr` file on the window (the empty Library says to).
#[gpui_kit::test]
fn a_resource_file_dropped_on_the_window_from_the_system_joins_the_library_and_opens(
    cx: &mut TestAppContext,
) {
    let (root, _) = fixture("drop");
    let path = root.join("dropped.obr");
    let r = support::numbered_bible("dropped-bible", "Dropped Bible", "DB", false);
    obs_store::write_obr(&r, &path).unwrap();
    let o = open(cx, root, &[]);
    let at = point(px(600.0), px(400.0));
    with_window(cx, o.handle, |w, cx| {
        let paths = gpui_kit::ExternalPaths(vec![path.clone()].into());
        for event in [
            gpui_kit::FileDropEvent::Entered {
                position: at,
                paths,
            },
            gpui_kit::FileDropEvent::Pending { position: at },
            gpui_kit::FileDropEvent::Submit { position: at },
        ] {
            w.dispatch_event(gpui_kit::PlatformInput::FileDrop(event), cx);
            w.frame(cx);
        }
    });
    settle(cx, &o);
    cx.update(|cx| {
        let s = o.shell.read(cx).session();
        assert!(s.library.get("dropped-bible").is_some());
        assert!(
            s.workspace
                .tabs()
                .any(|t| t.kind == TabKind::Resource("dropped-bible".into())),
            "it opens"
        );
    });
    close(cx, o);
}
