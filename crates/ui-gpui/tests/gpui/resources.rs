//! Get Resources and the Starter library on GPUI (#389), driven headlessly (#379). Each test
//! names the egui test it ports: `starter_library_tests`, `library_wording_tests` (their
//! Starter library and Get Resources parts) and `shell_tests::get_bibles`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_base::test_support::texts;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Pixels, Point, Role, TestAppContext, Window,
    point, px, size,
};
use obs_engine::ImportPhase;
use obs_engine::starter::{StarterRow, StarterStatus};
use obs_engine::testing::{MockRepos, starter_set, write_starter_bundle};
use obs_ui_gpui::Shell;
use obs_ui_gpui::resources::{
    INTRO_BUNDLED, INTRO_DOWNLOADED, INTRO_WITHOUT, NOTHING_MATCHES, STARTER_COMPLETE,
    starter_add_label, starter_intro,
};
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

fn scratch(name: &str) -> PathBuf {
    obs_store::clock::fix(Some(support::NOW_MS));
    let root = std::env::temp_dir().join(format!(
        "obs-ui-gpui-resources-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("library")).unwrap();
    root
}

/// A Session with a User database and an empty library folder in `root`.
fn session_in(root: &std::path::Path) -> obs_engine::Session {
    let mut s = obs_engine::Session::new(obs_engine::JobMode::Inline);
    let (store, _) = obs_store::UserStore::open(&root.join("user.db")).unwrap();
    s.attach_user(Box::new(store));
    s.library.set_directory(root.join("library"));
    s.set_search_cache_dir(root.join("cache"));
    s
}

fn open_window(cx: &mut TestAppContext, session: obs_engine::Session, root: PathBuf) -> Open {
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
        obs_ui_gpui::open_main_window(session, options, cx).unwrap()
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
    drop(o.shell.clone());
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(o);
}

/// Run queued jobs (inline mode) and draw: each frame applies their events.
fn settle(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..20 {
        cx.update(|cx| o.shell.update(cx, |s, _| s.session_mut().jobs().pump(64)));
        for _ in 0..2 {
            cx.update_window(o.handle, |_, window, cx| window.frame(cx))
                .unwrap();
            cx.run_until_parked();
        }
        let busy = cx.update(|cx| {
            let s = o.shell.read(cx).session();
            s.starter.download().is_some()
                || s.starter.is_checking()
                || s.imports.is_running()
                || s.get_bibles.is_refreshing()
        });
        if !busy {
            break;
        }
    }
    cx.update_window(o.handle, |_, window, cx| window.frame(cx))
        .unwrap();
    cx.run_until_parked();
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

fn click_label(cx: &mut TestAppContext, o: &Open, label: &str) {
    let at = with_window(cx, o.handle, |w, _| {
        w.find_by_label(label).bounds().center()
    });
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

/// Where the text `text` first shows, top to bottom.
fn text_at(cx: &mut TestAppContext, o: &Open, text: &str) -> Bounds<Pixels> {
    with_window(cx, o.handle, |w, _| {
        texts(w)
            .into_iter()
            .filter(|t| t.visible() && t.text() == text)
            .map(|t| t.bounds())
            .min_by(|a, b| f32::from(a.origin.y).total_cmp(&f32::from(b.origin.y)))
            .unwrap_or_else(|| panic!("{text:?} not shown"))
    })
}

// ---------------------------------------------------------------------------------------------
// The Starter library (starter_library_tests).

const TBESG: &str = "Brief lexicon of Extended Strongs for Greek";
const BDB: &str = "Brown-Driver-Briggs";

fn open_starter_library(cx: &mut TestAppContext, o: &Open) {
    run(cx, o, "library.starter", json!({}));
    settle(cx, o);
    let open = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .any(|t| t.kind == obs_engine::TabKind::StarterLibrary)
    });
    assert!(open);
}

/// Port of starter_library_tests
/// `the_starter_library_tab_lists_type_size_licence_and_features_and_add_back_restores`.
#[gpui_kit::test]
fn the_starter_library_tab_lists_type_size_licence_and_features_and_add_back_restores(
    cx: &mut TestAppContext,
) {
    let root = scratch("starter-tab");
    let bundle = root.join("starter");
    write_starter_bundle(&bundle, &starter_set());
    let mut session = session_in(&root);
    let sync = session.sync_starter_library(Some(&bundle));
    assert!(sync.problems.is_empty(), "{:?}", sync.problems);
    let o = open_window(cx, session, root);
    for id in ["kjv-strongs", "tbesh", "tbesg", "bdb", "strongs-hebrew"] {
        assert!(cx.update(|cx| o.shell.read(cx).session().library.get(id).is_some()));
    }
    open_starter_library(cx, &o);
    assert!(has(cx, &o, "IN YOUR LIBRARY · 5"), "{:?}", shown(cx, &o));
    assert!(!has(cx, &o, "NOT IN YOUR LIBRARY · 0"));
    assert!(has(cx, &o, TBESG));
    let bytes = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .starter
            .manifest()
            .unwrap()
            .get("tbesg")
            .unwrap()
            .bytes
    });
    let facts = format!("Lexicon · TBESG · {:.1} MB", bytes as f64 / 1e6);
    assert!(has(cx, &o, &facts), "{facts}: {:?}", shown(cx, &o));
    assert!(has(cx, &o, "CC BY"), "licence badge");
    assert!(has(cx, &o, "Public domain"), "the KJV's badge");
    assert!(has(
        cx,
        &o,
        "Word Study: Lexicon entries · Word Info: Gloss"
    ));
    assert!(has(cx, &o, "In Library"));
    assert!(has(cx, &o, STARTER_COMPLETE));
    // Removed: listed first, under its own heading, with Add back.
    run(
        cx,
        &o,
        "library.remove",
        json!({ "id": "bdb", "confirm": true }),
    );
    settle(cx, &o);
    assert!(has(cx, &o, "Removed"), "{:?}", shown(cx, &o));
    let not_in = text_at(cx, &o, "NOT IN YOUR LIBRARY · 1");
    let have = text_at(cx, &o, "IN YOUR LIBRARY · 4");
    let bdb = text_at(cx, &o, BDB);
    assert!(not_in.top() < bdb.top() && bdb.top() < have.top());
    click_label(cx, &o, &format!("Add back {BDB}"));
    assert!(cx.update(|cx| o.shell.read(cx).session().library.get("bdb").is_some()));
    assert!(!has(cx, &o, "Removed"), "{:?}", shown(cx, &o));
    close(cx, o);
}

/// Port of starter_library_tests
/// `without_a_bundle_one_click_downloads_verifies_and_adds_the_starter_library`.
#[gpui_kit::test]
fn without_a_bundle_one_click_downloads_verifies_and_adds_the_starter_library(
    cx: &mut TestAppContext,
) {
    let root = scratch("starter-download");
    let release = root.join("release");
    write_starter_bundle(&release, &starter_set());
    let mut session = session_in(&root);
    session
        .starter
        .set_download_base(&obs_engine::sword_repo::file_url(&release));
    assert!(session.sync_starter_library(None).offer_download);
    let o = open_window(cx, session, root);
    open_starter_library(cx, &o);
    let wanted = cx.update(|cx| o.shell.read(cx).session().starter_wanted_bytes());
    let label = format!(
        "Download Starter library (≈{} MB)",
        wanted.div_ceil(1_000_000)
    );
    assert!(labelled(cx, &o, &label), "{label}: {:?}", shown(cx, &o));
    assert!(has(cx, &o, "Not in Library"));
    click_label(cx, &o, &label);
    let s_ok = cx.update(|cx| {
        let s = o.shell.read(cx).session();
        (
            s.starter.error().map(str::to_string),
            s.starter_rows()
                .iter()
                .all(|r| r.status == StarterStatus::InLibrary),
            s.library
                .of_type(obs_model::ResourceType::Lexicon)
                .map(|e| e.manifest.resource_id.clone())
                .collect::<Vec<_>>(),
        )
    });
    assert_eq!(s_ok.0, None);
    assert!(s_ok.1);
    assert_eq!(s_ok.2, ["tbesh", "tbesg", "bdb", "strongs-hebrew"]);
    assert!(!labelled(cx, &o, &label));
    close(cx, o);
}

/// Port of starter_library_tests `a_download_that_fails_verification_says_so_and_retry_adds_it`.
#[gpui_kit::test]
fn a_download_that_fails_verification_says_so_and_retry_adds_it(cx: &mut TestAppContext) {
    let root = scratch("starter-mismatch");
    let release = root.join("release");
    write_starter_bundle(&release, &starter_set());
    let tbesh = release.join("tbesh.obr");
    let mut bytes = std::fs::read(&tbesh).unwrap();
    bytes[100] ^= 0xff;
    std::fs::write(&tbesh, bytes).unwrap();
    let mut session = session_in(&root);
    session
        .starter
        .set_download_base(&obs_engine::sword_repo::file_url(&release));
    let o = open_window(cx, session, root);
    open_starter_library(cx, &o);
    let wanted = cx.update(|cx| o.shell.read(cx).session().starter_wanted_bytes());
    click_label(
        cx,
        &o,
        &format!(
            "Download Starter library (≈{} MB)",
            wanted.div_ceil(1_000_000)
        ),
    );
    assert!(labelled(cx, &o, "The Starter library could not be added."));
    // The error itself after Details.
    let details = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| e.label() == Some("Details") && format!("{:?}", e.path()).contains("starter"))
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, &o, details);
    let error = shown(cx, &o)
        .into_iter()
        .find(|t| t.contains("failed verification"))
        .unwrap_or_else(|| panic!("{:?}", shown(cx, &o)));
    assert!(error.contains("Nothing was added"), "{error}");
    assert!(cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .starter_rows()
            .iter()
            .all(|r| r.status == StarterStatus::Missing)
    }));
    write_starter_bundle(&release, &starter_set());
    let retry = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| e.label() == Some("Retry") && format!("{:?}", e.path()).contains("starter"))
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, &o, retry);
    let revision = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .library
            .get("tbesh")
            .map(|e| e.manifest.revision)
    });
    assert_eq!(revision, Some(1));
    close(cx, o);
}

/// Port of starter_library_tests `retry_after_a_failed_add_back_adds_that_resource_back`.
#[gpui_kit::test]
fn retry_after_a_failed_add_back_adds_that_resource_back(cx: &mut TestAppContext) {
    let root = scratch("starter-retry-add-back");
    let release = root.join("release");
    write_starter_bundle(&release, &starter_set());
    let mut session = session_in(&root);
    session
        .starter
        .set_download_base(&obs_engine::sword_repo::file_url(&release));
    let o = open_window(cx, session, root);
    open_starter_library(cx, &o);
    run(cx, &o, "starter.add", json!({}));
    settle(cx, &o);
    run(
        cx,
        &o,
        "library.remove",
        json!({ "id": "bdb", "confirm": true }),
    );
    let bdb = release.join("bdb.obr");
    let good = std::fs::read(&bdb).unwrap();
    let mut bad = good.clone();
    bad[100] ^= 0xff;
    std::fs::write(&bdb, bad).unwrap();
    settle(cx, &o);
    click_label(cx, &o, &format!("Add back {BDB}"));
    let error = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .starter
            .error()
            .map(str::to_string)
    });
    assert!(
        error
            .as_deref()
            .is_some_and(|e| e.contains("failed verification")),
        "{error:?}"
    );
    std::fs::write(&bdb, good).unwrap();
    let retry = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| e.label() == Some("Retry") && format!("{:?}", e.path()).contains("starter"))
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, &o, retry);
    cx.update(|cx| {
        let s = o.shell.read(cx).session();
        assert!(s.library.get("bdb").is_some());
        assert!(s.starter.error().is_none());
    });
    close(cx, o);
}

/// A Starter KJV at `revision`: revision 1 has a typo before "God created", so the fixed
/// text moves that Highlight one byte left.
fn kjv(revision: u32) -> obs_model::Resource {
    use obs_engine::testing::bibles::{bible, v};
    use obs_scripture::Book;
    let first = if revision == 1 {
        "In the beginnning God created the heaven and the earth."
    } else {
        "In the beginning God created the heaven and the earth."
    };
    let mut r = bible(
        "kjv-strongs",
        "KJV",
        &[
            (v(Book::Genesis, 1, 1), first),
            (
                v(Book::Genesis, 1, 2),
                "And the earth was without form, and void.",
            ),
        ],
        None,
        &[],
    );
    r.manifest.origin = obs_model::Origin::Starter;
    r.manifest.revision = revision;
    r.manifest.license = "LicenseRef-PublicDomain".into();
    r
}

/// The text of the open KJV Tab, and the text under the one Highlight its pane draws.
fn kjv_tab(cx: &mut TestAppContext, o: &Open, tab: u64) -> (String, String) {
    // Re-anchoring after a revision runs as jobs; the Shell applies them in its frames.
    for _ in 0..20 {
        let busy = cx.update(|cx| o.shell.read(cx).session().reanchoring.is_busy());
        if !busy {
            break;
        }
        settle(cx, o);
    }
    settle(cx, o);
    cx.update(|cx| {
        let pane = o.shell.read(cx).pane(obs_engine::TabId(tab)).unwrap();
        let p = pane.read(cx);
        let doc = &p.view().doc;
        let highlights: Vec<_> = (p.marks().iter())
            .filter(|m| matches!(m.kind, obs_reading::marks::MarkKind::Highlight(_)))
            .collect();
        assert_eq!(highlights.len(), 1, "{:?}", p.marks());
        let m = highlights[0];
        assert_eq!(m.start.unit, m.end.unit);
        let text = &doc.units[m.start.unit].text;
        (
            doc.units.iter().map(|u| u.text.as_str()).collect(),
            text[m.start.byte..m.end.byte].to_string(),
        )
    })
}

/// Port of starter_library_tests `a_downloaded_revision_reloads_the_open_tab_and_its_highlight`
/// (#382 on #389): a Starter KJV's next revision downloaded while its Tab is open reloads the
/// Tab, its Highlight still over the same words; opened again, it reads the new text.
#[gpui_kit::test]
fn a_downloaded_revision_reloads_the_open_tab_and_its_highlight(cx: &mut TestAppContext) {
    let root = scratch("starter-revision");
    let release = root.join("release");
    write_starter_bundle(&release, &[kjv(1)]);
    let mut session = session_in(&root);
    session
        .starter
        .set_download_base(&obs_engine::sword_repo::file_url(&release));
    let o = open_window(cx, session, root);
    open_starter_library(cx, &o);
    run(cx, &o, "starter.add", json!({}));
    settle(cx, &o);
    let open = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                cx.notify();
                s.run("resource.open", &json!({ "id": "kjv-strongs" }))
                    .unwrap()["tab"]
                    .as_u64()
                    .unwrap()
            })
        })
    };
    let tab = open(cx);
    let v1 = kjv(1);
    let at = v1.units[0].text.find("God created").unwrap();
    run(
        cx,
        &o,
        "annotation.highlight",
        json!({
            "resource": "kjv-strongs",
            "start_unit": v1.units[0].id.as_str(),
            "start": at,
            "end": at + "God created".len(),
        }),
    );
    settle(cx, &o);
    let (text, marked) = kjv_tab(cx, &o, tab);
    assert!(text.contains("beginnning"), "{text}");
    assert_eq!(marked, "God created");

    // Revision 2 is released and downloaded while the Tab is open.
    write_starter_bundle(&release, &[kjv(2)]);
    run(cx, &o, "starter.check", json!({}));
    settle(cx, &o);
    run(cx, &o, "starter.add", json!({}));
    settle(cx, &o);
    let revision = cx.update(|cx| {
        let s = o.shell.read(cx).session();
        s.library.get("kjv-strongs").unwrap().manifest.revision
    });
    assert_eq!(revision, 2);
    // The open Tab reads the new text, and the Highlight is still over "God created".
    let (text, marked) = kjv_tab(cx, &o, tab);
    assert!(text.contains("In the beginning God"), "{text}");
    assert!(!text.contains("beginnning"), "{text}");
    assert_eq!(marked, "God created");

    // Closed and opened again: the new text, not a copy loaded before the revision.
    run(cx, &o, "tab.close", json!({ "tab": tab }));
    settle(cx, &o);
    let tab = open(cx);
    let (text, marked) = kjv_tab(cx, &o, tab);
    assert!(!text.contains("beginnning"), "{text}");
    assert_eq!(marked, "God created");
    close(cx, o);
}

/// Port of library_wording_tests
/// `the_starter_library_says_it_is_missing_only_when_it_is_and_its_feature_lines_are_hints`.
#[gpui_kit::test]
fn the_starter_library_says_it_is_missing_only_when_it_is_and_its_feature_lines_are_hints(
    cx: &mut TestAppContext,
) {
    let root = scratch("starter-wording");
    let release = root.join("release");
    write_starter_bundle(&release, &starter_set());
    let mut session = session_in(&root);
    session
        .starter
        .set_download_base(&obs_engine::sword_repo::file_url(&release));
    let o = open_window(cx, session, root);
    open_starter_library(cx, &o);
    run(cx, &o, "starter.add", json!({}));
    settle(cx, &o);
    let texts = shown(cx, &o);
    assert!(
        !texts.iter().any(|t| t.contains("came without")),
        "{texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("downloaded from the app's releases")),
        "{texts:?}"
    );
    let feature = text_at(cx, &o, "Word Study: Lexicon entries · Word Info: Gloss");
    // A hint: it is not a control, and clicking it opens nothing.
    let tabs = cx.update(|cx| o.shell.read(cx).session().workspace.tabs().count());
    click_at(cx, &o, feature.center());
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).session().workspace.tabs().count()),
        tabs
    );
    assert!(!with_window(cx, o.handle, |w, _| {
        w.elements().iter().any(|e| {
            e.label()
                .is_some_and(|l| l.starts_with("Word Study: Lexicon entries"))
                && e.role() == Some(Role::Link)
        })
    }));
    close(cx, o);
}

/// Port of library_wording_tests `the_starter_intro_follows_what_is_in_the_library`.
#[test]
fn the_starter_intro_follows_what_is_in_the_library() {
    let row = |status| StarterRow {
        resource_id: "kjv".into(),
        title: "KJV".into(),
        abbreviation: "KJV".into(),
        resource_type: None,
        language: "en".into(),
        license: String::new(),
        bytes: 1,
        features: Vec::new(),
        status,
    };
    assert_eq!(
        starter_intro(true, &[row(StarterStatus::InLibrary)]),
        INTRO_BUNDLED
    );
    assert_eq!(starter_intro(false, &[]), INTRO_WITHOUT);
    assert_eq!(
        starter_intro(false, &[row(StarterStatus::Missing)]),
        INTRO_WITHOUT
    );
    assert_eq!(
        starter_intro(false, &[row(StarterStatus::Adding)]),
        INTRO_WITHOUT
    );
    let outdated = || StarterStatus::Outdated {
        installed: 1,
        offered: 2,
    };
    for status in [StarterStatus::InLibrary, StarterStatus::Removed, outdated()] {
        assert_eq!(
            starter_intro(false, &[row(StarterStatus::Missing), row(status)]),
            INTRO_DOWNLOADED
        );
    }
    let none = [row(StarterStatus::Missing), row(StarterStatus::Missing)];
    assert_eq!(
        starter_add_label(false, &none, 2, 182_400_000),
        "Download Starter library (≈183 MB)"
    );
    let partly = [row(StarterStatus::InLibrary), row(StarterStatus::Missing)];
    assert_eq!(
        starter_add_label(false, &partly, 1, 4_500_000),
        "Download 1 missing Resource (≈5 MB)"
    );
    let partly = [
        row(outdated()),
        row(StarterStatus::Missing),
        row(StarterStatus::Missing),
    ];
    assert_eq!(
        starter_add_label(false, &partly, 2, 9_000_000),
        "Download 2 missing Resources (≈9 MB)"
    );
    assert_eq!(
        starter_add_label(true, &none, 2, 1),
        "Add 2 missing Resources"
    );
}

// ---------------------------------------------------------------------------------------------
// Get Resources (shell_tests::get_bibles), against mock `file://` SWORD repositories.

const NASB: &str = "New American Standard Bible - NASB 1995";
const STRONGS: &str = "Strong's Greek Bible Dictionary";
const MT_NOTES: &str = "Synthetic ObsHebrewNotes regression fixture";

fn open_get_resources(cx: &mut TestAppContext, name: &str) -> (Open, Arc<MockRepos>) {
    let root = scratch(name);
    let repos = Arc::new(MockRepos::new(&root.join("repos")));
    let mut s = session_in(&root);
    s.set_fetch(repos.clone());
    s.get_bibles.set_cache_path(root.join("sword-catalog.json"));
    s.get_bibles.set_sword_dir(root.join("sword"));
    // These tests count the SWORD catalog's rows; the Open catalogue has its own tests.
    s.get_bibles.set_open_catalogue(Vec::new());
    let o = open_window(cx, s, root);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    (o, repos)
}

/// Type into Get Resources' search.
fn search(cx: &mut TestAppContext, o: &Open, text: &str) {
    click_label(cx, o, obs_ui_gpui::resources::SEARCH_LABEL);
    with_window(cx, o.handle, |w, cx| {
        w.press("secondary-a", cx);
        w.press("backspace", cx);
        w.type_text(text, cx);
    });
    settle(cx, o);
}

fn set_language(cx: &mut TestAppContext, o: &Open, language: Option<&str>) {
    cx.update(|cx| {
        let view = o.shell.read(cx).get_resources().unwrap().clone();
        view.update(cx, |v, cx| {
            v.language = language.map(str::to_string);
            cx.notify();
        });
    });
    settle(cx, o);
}

fn click_chip(cx: &mut TestAppContext, o: &Open, label: &str) {
    let at = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| {
                e.label() == Some(label) && format!("{:?}", e.path()).contains("get-resources-type")
            })
            .unwrap_or_else(|| panic!("no {label} filter"))
            .bounds()
            .center()
    });
    click_at(cx, o, at);
}

/// Port of shell_tests
/// `library_get_bibles_shows_nasb_1995_first_with_licence_and_size_then_one_click_installs_it`.
#[gpui_kit::test]
fn library_get_bibles_shows_nasb_1995_first_with_licence_and_size_then_one_click_installs_it(
    cx: &mut TestAppContext,
) {
    let (o, repos) = open_get_resources(cx, "get-flow");
    click_chip(cx, &o, "Bibles");
    assert!(has(cx, &o, "FEATURED BIBLES · 1"), "{:?}", shown(cx, &o));
    assert!(has(cx, &o, "ALL BIBLES · 7"), "{:?}", shown(cx, &o));
    let nasb = text_at(cx, &o, NASB);
    let featured = text_at(cx, &o, "FEATURED BIBLES · 1");
    let all = text_at(cx, &o, "ALL BIBLES · 7");
    assert!(featured.top() < nasb.top() && nasb.top() < all.top());
    assert!(has(cx, &o, "Copyrighted"));
    for f in [
        "NASB95 · ",
        "English",
        " · 4.5 MB · from Lockman Foundation",
    ] {
        assert!(has(cx, &o, f), "{f:?}: {:?}", shown(cx, &o));
    }
    assert!(has(
        cx,
        &o,
        "Used by Word Study › Translated as and Occurrences · Copyrighted; Permission to \
         distribute granted to CrossWire"
    ));
    assert!(has(cx, &o, "Public domain"), "open-text rows badge too");
    // One click: download and import; no picker, no prompt.
    let download = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .filter(|e| e.label() == Some(&format!("Download {NASB}")))
            .min_by(|a, b| {
                f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y))
            })
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, &o, download);
    let id = "nasb1995-1";
    let record = cx.update(|cx| o.shell.read(cx).session().imports.report(id).cloned());
    let record = record.unwrap();
    assert_eq!(record.phase, ImportPhase::Complete, "{:?}", record.error);
    assert!(cx.update(|cx| o.shell.read(cx).session().library.get(id).is_some()));
    assert!(o.root.join("library/nasb1995-1.obr").is_file());
    let fetched = repos.fetched.lock().unwrap().clone();
    assert!(fetched.iter().all(|u| u.starts_with("file://")
        || u.starts_with("HEAD file://")
        || u == obs_engine::sword_repo::MASTER_REPO_LIST_URL));
    // Back on Get Resources the row says Installed and opens the Bible.
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    assert!(has(cx, &o, "Installed"), "{:?}", shown(cx, &o));
    let open = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| e.label() == Some(&format!("Open {NASB}")))
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, &o, open);
    let opened = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .any(|t| t.kind == obs_engine::TabKind::Resource(id.into()))
    });
    assert!(opened);
    close(cx, o);
}

/// Port of shell_tests `all_bibles_filters_by_search_and_language`.
#[gpui_kit::test]
fn all_bibles_filters_by_search_and_language(cx: &mut TestAppContext) {
    let (o, _repos) = open_get_resources(cx, "get-filter");
    click_chip(cx, &o, "Bibles");
    set_language(cx, &o, Some("grc"));
    assert!(has(cx, &o, "ALL BIBLES · 2"), "{:?}", shown(cx, &o));
    assert!(has(cx, &o, "Greek test Bible"));
    assert!(has(cx, &o, NASB), "Featured is not filtered");
    set_language(cx, &o, None);
    search(cx, &o, "gbf");
    assert!(has(cx, &o, "ALL BIBLES · 1"), "{:?}", shown(cx, &o));
    search(cx, &o, "nothing like this");
    assert!(labelled(cx, &o, NOTHING_MATCHES));
    close(cx, o);
}

/// Port of shell_tests `the_type_filter_search_and_language_filter_combine`.
#[gpui_kit::test]
fn the_type_filter_search_and_language_filter_combine(cx: &mut TestAppContext) {
    let (o, _repos) = open_get_resources(cx, "get-combine");
    search(cx, &o, "greek");
    click_chip(cx, &o, "Lexicons");
    assert!(has(cx, &o, "ALL LEXICONS · 1"), "{:?}", shown(cx, &o));
    set_language(cx, &o, Some("grc"));
    assert!(has(cx, &o, "ALL LEXICONS · 0"), "{:?}", shown(cx, &o));
    assert!(labelled(cx, &o, NOTHING_MATCHES));
    click_chip(cx, &o, "Bibles");
    assert!(has(cx, &o, "ALL BIBLES · 2"), "{:?}", shown(cx, &o));
    assert!(has(cx, &o, "Greek test Bible"));
    // Show everything clears the search, the language, the type and the licence.
    click_chip(cx, &o, "Lexicons");
    click_label(cx, &o, obs_ui_gpui::resources::SHOW_EVERYTHING);
    let state = cx.update(|cx| {
        let s = o.shell.read(cx);
        let v = s.get_resources().unwrap().read(cx);
        (
            v.query_text(cx),
            v.language.clone(),
            s.session().get_bibles.filter(),
        )
    });
    assert_eq!(
        state,
        (
            String::new(),
            None,
            obs_engine::get_bibles::ResourceFilter::All
        )
    );
    close(cx, o);
}

/// Port of shell_tests `a_commentary_import_refuses_is_shown_disabled_with_the_reason`.
#[gpui_kit::test]
fn a_commentary_import_refuses_is_shown_disabled_with_the_reason(cx: &mut TestAppContext) {
    let (o, _repos) = open_get_resources(cx, "get-refused");
    click_chip(cx, &o, "Commentaries");
    assert!(has(cx, &o, "ALL COMMENTARIES · 3"), "{:?}", shown(cx, &o));
    assert!(has(
        cx,
        &o,
        "Used by Passage Guide › Commentaries · Creative Commons: CC0"
    ));
    assert!(has(cx, &o, "Not supported yet"));
    let download = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| e.label() == Some(&format!("Download {MT_NOTES}")))
            .unwrap()
    });
    assert_eq!(download.disabled(), Some(true));
    click_at(cx, &o, download.bounds().center());
    assert!(cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .imports
            .records()
            .next()
            .is_none()
    }));
    close(cx, o);
}

/// Port of shell_tests
/// `get_resources_lists_every_type_and_the_lexicons_filter_installs_strongs_greek_in_one_click`.
#[gpui_kit::test]
fn get_resources_lists_every_type_and_the_lexicons_filter_installs_strongs_greek_in_one_click(
    cx: &mut TestAppContext,
) {
    let (o, _repos) = open_get_resources(cx, "get-types");
    click_chip(cx, &o, "All");
    assert!(has(cx, &o, "FEATURED BIBLES · 1"), "{:?}", shown(cx, &o));
    assert!(has(cx, &o, "FEATURED LEXICONS · 1"), "{:?}", shown(cx, &o));
    assert!(!has(cx, &o, "FEATURED COMMENTARIES · 0"));
    assert!(
        has(cx, &o, "FEATURED HEBREW & GREEK · 2"),
        "{:?}",
        shown(cx, &o)
    );
    for t in [
        "Bibles",
        "Hebrew & Greek",
        "Lexicons",
        "Commentaries",
        "Dictionaries",
        "All",
    ] {
        assert!(labelled(cx, &o, t), "type filter {t:?}");
    }
    for f in [
        "Lexicon · StrongsGreek · ",
        "English",
        " · 0.9 MB · from CrossWire",
    ] {
        assert!(has(cx, &o, f), "{f:?}: {:?}", shown(cx, &o));
    }
    click_chip(cx, &o, "Lexicons");
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).session().get_bibles.type_filter()),
        Some(obs_model::ResourceType::Lexicon)
    );
    assert!(has(cx, &o, "FEATURED LEXICONS · 1"));
    assert!(has(cx, &o, "ALL LEXICONS · 1"));
    assert!(!has(cx, &o, NASB), "Bibles filtered out");
    assert!(has(
        cx,
        &o,
        "Used by Word Study › Lexicon entries and Word Info · Public Domain"
    ));
    let download = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| e.label() == Some(&format!("Download {STRONGS}")))
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, &o, download);
    let id = "strongsgreek-1";
    let record = cx.update(|cx| o.shell.read(cx).session().imports.report(id).cloned());
    assert_eq!(record.unwrap().phase, ImportPhase::Complete);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    assert!(has(cx, &o, "Installed"), "{:?}", shown(cx, &o));
    close(cx, o);
}

/// Port of shell_tests `a_failed_download_offers_retry_on_its_row`.
#[gpui_kit::test]
fn a_failed_download_offers_retry_on_its_row(cx: &mut TestAppContext) {
    let (o, repos) = open_get_resources(cx, "get-retry");
    click_chip(cx, &o, "Bibles");
    repos.set_offline(true);
    let first = |cx: &mut TestAppContext, label: &str| {
        with_window(cx, o.handle, |w, _| {
            w.elements()
                .into_iter()
                .filter(|e| e.label() == Some(label))
                .min_by(|a, b| {
                    f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y))
                })
                .unwrap_or_else(|| panic!("no {label}"))
                .bounds()
                .center()
        })
    };
    let at = first(cx, &format!("Download {NASB}"));
    click_at(cx, &o, at);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    assert!(has(cx, &o, "Failed"), "{:?}", shown(cx, &o));
    repos.set_offline(false);
    let at = first(cx, &format!("Retry {NASB}"));
    click_at(cx, &o, at);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    assert!(has(cx, &o, "Installed"), "{:?}", shown(cx, &o));
    close(cx, o);
}

/// Port of library_wording_tests `list_rows_keep_their_buttons_clear_of_the_scroll_bar`: a row's
/// buttons end before the scroll bar's room at the list's right edge (LIBRARY-14).
#[gpui_kit::test]
fn list_rows_keep_their_buttons_clear_of_the_scroll_bar(cx: &mut TestAppContext) {
    let (o, _repos) = open_get_resources(cx, "get-scroll-bar");
    click_chip(cx, &o, "All");
    let buttons: Vec<Bounds<Pixels>> = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .filter(|e| e.label().is_some_and(|l| l.starts_with("Download ")) && e.visible())
            .map(|e| e.bounds())
            .collect()
    });
    assert!(!buttons.is_empty());
    let right = buttons
        .iter()
        .map(|b| f32::from(b.right()))
        .fold(0.0, f32::max);
    // The page's inner right edge: the window's, less the Workspace's inset, the Panel's
    // margin and frame, and the page's inset.
    use obs_ui_gpui::tokens::{inset, space, stroke};
    let page_right =
        obs_ui_gpui::tokens::WINDOW_WIDTH - space::XS - space::XXS - stroke::HAIR - inset::PAGE.0;
    assert!(
        right <= page_right - obs_ui_gpui::tokens::size::SCROLLBAR + 0.5,
        "a Download button ends at {right} under the scroll bar (page ends at {page_right})"
    );
    close(cx, o);
}

const MORPHGNT: &str = "Morphologically Parsed Greek New Testament based on the SBLGNT";
const OSHB: &str = "Open Scriptures Hebrew Bible";

/// An Open catalogue row in `language`, for the language filter tests (#244).
fn open_row(id: &str, title: &str, language: &str) -> obs_engine::open_catalogue::OpenSource {
    let mut row = obs_engine::open_catalogue::open_sources()[0].clone();
    row.id = id.into();
    row.title = title.into();
    row.abbreviation = id.to_uppercase();
    row.language = language.into();
    row
}

/// The language filter's choices on screen ("English · 4"), top to bottom.
fn language_choices(cx: &mut TestAppContext, o: &Open) -> Vec<String> {
    with_window(cx, o.handle, |w, _| {
        let mut items: Vec<(f32, String)> = w
            .elements()
            .into_iter()
            .filter(|e| format!("{:?}", e.path()).contains("language-") && e.visible())
            .filter_map(|e| {
                let l = e.label()?.to_string();
                l.contains(" · ")
                    .then(|| (f32::from(e.bounds().origin.y), l))
            })
            .collect();
        items.sort_by(|a, b| a.0.total_cmp(&b.0));
        items.dedup_by(|a, b| a.1 == b.1);
        items.into_iter().map(|(_, l)| l).collect()
    })
}

/// Open the language filter (when it is not open) and type `query` into its search.
fn search_languages(cx: &mut TestAppContext, o: &Open, query: &str) {
    let open = cx.update(|cx| {
        o.shell
            .read(cx)
            .get_resources()
            .unwrap()
            .read(cx)
            .language_open
    });
    if !open {
        click_label(cx, o, obs_ui_gpui::resources::LANGUAGE_LABEL);
    }
    with_window(cx, o.handle, |w, cx| {
        w.press("secondary-a", cx);
        w.press("backspace", cx);
        w.type_text(query, cx);
    });
    settle(cx, o);
}

/// Port of shell_tests `the_language_filter_is_a_searchable_list_of_language_names`.
#[gpui_kit::test]
fn the_language_filter_is_a_searchable_list_of_language_names(cx: &mut TestAppContext) {
    let root = scratch("get-language-names");
    let repos = Arc::new(MockRepos::new(&root.join("repos")));
    let mut s = session_in(&root);
    s.set_fetch(repos.clone());
    s.get_bibles.set_cache_path(root.join("sword-catalog.json"));
    s.get_bibles.set_sword_dir(root.join("sword"));
    s.get_bibles.set_open_catalogue(vec![
        open_row("bentest", "Bengali test Bible", "bn"),
        open_row("bentest2", "Second Bengali test Bible", "ben"),
        open_row("kmotest", "Kwoma test Bible", "kmo"),
        open_row("oddtest", "Odd test Bible", "qqq"),
        open_row("beftest", "Benabena test Bible", "bef"),
    ]);
    s.get_bibles.set_system_language(Some("el-GR".into()));
    let o = open_window(cx, s, root);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    click_chip(cx, &o, "Bibles");
    click_label(cx, &o, obs_ui_gpui::resources::LANGUAGE_LABEL);
    assert!(labelled(
        cx,
        &o,
        obs_ui_gpui::resources::LANGUAGE_SEARCH_LABEL
    ));
    let choices = language_choices(cx, &o);
    for c in [
        "English · 4",
        "Ancient Greek · 2",
        "Ancient Hebrew · 1",
        "Kwoma · 1",
    ] {
        assert!(choices.iter().any(|x| x == c), "{c:?} in {choices:?}");
    }
    assert!(
        choices
            .iter()
            .any(|c| c.starts_with("Bangla") && c.ends_with(" · 2")),
        "{choices:?}"
    );
    assert!(
        choices.iter().any(|c| c == "Unknown language (qqq) · 1"),
        "{choices:?}"
    );
    assert!(
        !choices
            .iter()
            .any(|c| c.starts_with("kmo") || c.starts_with("grc"))
    );
    let at = |t: &str| choices.iter().position(|c| c.starts_with(t)).unwrap();
    assert!(at("Ancient Greek") < at("Bangla") && at("Bangla") < at("English"));
    for query in ["Bengali", "Bangla", "ben"] {
        search_languages(cx, &o, query);
        let shown = language_choices(cx, &o);
        let bangla: Vec<&String> = shown.iter().filter(|t| t.starts_with("Bangla")).collect();
        assert_eq!(bangla.len(), 1, "{query:?}: bn and ben together, {shown:?}");
        assert!(bangla[0].ends_with(" · 2"), "{bangla:?}");
        // Bengali's code comes before "Benabena", which only holds it.
        assert!(shown[0].starts_with("Bangla"), "{query:?}: {shown:?}");
        assert!(
            !shown.iter().any(|t| t == "English · 4"),
            "{query:?} hides the rest"
        );
    }
    search_languages(cx, &o, "klingon");
    assert!(has(cx, &o, "No language matches"));
    // Enter takes the first match.
    search_languages(cx, &o, "kwoma");
    with_window(cx, o.handle, |w, cx| w.press("enter", cx));
    settle(cx, &o);
    let (language, open) = cx.update(|cx| {
        let v = o.shell.read(cx).get_resources().unwrap().read(cx);
        (v.language.clone(), v.language_open)
    });
    assert_eq!(language.as_deref(), Some("kmo"));
    assert!(!open, "closed");
    assert!(has(cx, &o, "Kwoma test Bible"));
    assert!(!has(cx, &o, "kmo"), "{:?}", shown(cx, &o));
    // The OS language heads the list.
    cx.update(|cx| {
        o.shell.update(cx, |s, _| {
            s.session_mut()
                .get_bibles
                .set_system_language(Some("en-US".into()));
        });
        let v = o.shell.read(cx).get_resources().unwrap().clone();
        v.update(cx, |v, _| v.language = None);
    });
    settle(cx, &o);
    click_label(cx, &o, obs_ui_gpui::resources::LANGUAGE_LABEL);
    assert_eq!(language_choices(cx, &o)[0], "English · 4");
    close(cx, o);
}

/// Port of shell_tests `offline_the_tab_shows_the_cached_catalog_and_says_so`.
#[gpui_kit::test]
fn offline_the_tab_shows_the_cached_catalog_and_says_so(cx: &mut TestAppContext) {
    let (o, repos) = open_get_resources(cx, "get-offline");
    click_chip(cx, &o, "Bibles");
    assert!(has(cx, &o, NASB));
    repos.set_offline(true);
    run(cx, &o, "getbibles.refresh", json!({}));
    settle(cx, &o);
    let offline = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .filter_map(|e| e.label().map(str::to_string))
            .any(|l| l.starts_with("Offline: showing the catalog from"))
    });
    assert!(offline, "{:?}", shown(cx, &o));
    assert!(has(cx, &o, NASB), "cached catalog still listed");
    assert!(labelled(cx, &o, "Retry") && labelled(cx, &o, "Details"));
    // Back online, Retry clears the banner.
    repos.set_offline(false);
    click_label(cx, &o, "Retry");
    let offline = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .filter_map(|e| e.label().map(str::to_string))
            .any(|l| l.starts_with("Offline:"))
    });
    assert!(!offline);
    close(cx, o);
}

/// Port of shell_tests
/// `the_hebrew_and_greek_filter_shows_tag_badges_and_downloads_a_tagged_greek_nt_in_one_click`.
#[gpui_kit::test]
fn the_hebrew_and_greek_filter_shows_tag_badges_and_downloads_a_tagged_greek_nt_in_one_click(
    cx: &mut TestAppContext,
) {
    let (o, _repos) = open_get_resources(cx, "get-hebrew-greek");
    click_chip(cx, &o, "Hebrew & Greek");
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).session().get_bibles.filter()),
        obs_engine::get_bibles::ResourceFilter::HebrewAndGreek
    );
    assert!(
        has(cx, &o, "FEATURED HEBREW & GREEK · 2"),
        "{:?}",
        shown(cx, &o)
    );
    assert!(has(cx, &o, "ALL HEBREW & GREEK · 3"), "{:?}", shown(cx, &o));
    assert!(!has(cx, &o, NASB), "English Bibles filtered out");
    assert!(!has(cx, &o, STRONGS), "Lexicons filtered out");
    assert!(text_at(cx, &o, OSHB).top() < text_at(cx, &o, MORPHGNT).top());
    // Each tagged row has both badges: on the title's row.
    let badges_of = |cx: &mut TestAppContext, title: &str| -> Vec<String> {
        let row = text_at(cx, &o, title);
        with_window(cx, o.handle, |w, _| {
            texts(w)
                .into_iter()
                .filter(|t| {
                    t.visible()
                        && t.bounds().top() > row.top()
                        && t.bounds().top() < row.top() + px(40.0)
                })
                .map(|t| t.text().to_string())
                .collect()
        })
    };
    for title in [OSHB, MORPHGNT] {
        let b = badges_of(cx, title);
        assert!(
            b.iter().any(|t| t == "Strong's") && b.iter().any(|t| t == "Morphology"),
            "{title}: {b:?}"
        );
    }
    let b = badges_of(cx, "Greek test Bible");
    assert!(b.iter().any(|t| t == "Strong's"), "{b:?}");
    assert!(has(
        cx,
        &o,
        "Used by Word Info, Word Study › Occurrences and Forms, and the Exegetical Guide · \
         Creative Commons: BY 4.0"
    ));
    let download = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .filter(|e| e.label() == Some(&format!("Download {MORPHGNT}")))
            .min_by(|a, b| {
                f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y))
            })
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, &o, download);
    let record = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .imports
            .report("morphgnt-1")
            .cloned()
    });
    let record = record.unwrap();
    assert_eq!(record.phase, ImportPhase::Complete, "{:?}", record.error);
    assert!(record.report.unwrap().tagged_words > 0);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    assert!(has(cx, &o, "Installed"), "{:?}", shown(cx, &o));
    close(cx, o);
}

// ---------------------------------------------------------------------------------------------
// The licence filter and the Open catalogue (open_catalogue_tests, #134).

const OPEN_ROW: &str = "World English Bible excerpt";

fn open_with_open_catalogue(cx: &mut TestAppContext, name: &str) -> (Open, Arc<MockRepos>) {
    let root = scratch(name);
    let repos = Arc::new(MockRepos::new(&root.join("repos")));
    let mut s = session_in(&root);
    s.set_fetch(repos.clone());
    s.get_bibles.set_cache_path(root.join("sword-catalog.json"));
    s.get_bibles.set_sword_dir(root.join("sword"));
    s.get_bibles
        .set_open_catalogue(obs_engine::testing::mock_open_catalogue(
            &root.join("open"),
            obs_engine::testing::MOCK_OPEN_NOTICE,
        ));
    let o = open_window(cx, s, root);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    (o, repos)
}

/// Wheel Get Resources' list until `text` shows; false if it never does.
fn scroll_list_to(cx: &mut TestAppContext, o: &Open, text: &str) -> bool {
    // To the top first.
    for dy in [100_000.0, -150.0] {
        for _ in 0..if dy > 0.0 { 1 } else { 200 } {
            if dy < 0.0 && has(cx, o, text) {
                return true;
            }
            with_window(cx, o.handle, |w, cx| {
                w.dispatch_event(
                    gpui_kit::InputEvent::to_platform_input(gpui_kit::ScrollEvent {
                        position: point(px(640.0), px(600.0)),
                        delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(dy))),
                        modifiers: Default::default(),
                        touch_phase: gpui_kit::TouchPhase::Moved,
                        source: Default::default(),
                    }),
                    cx,
                );
                w.frame(cx);
            });
        }
    }
    has(cx, o, text)
}

/// Port of open_catalogue_tests `free_to_share_hides_the_rows_that_are_not_free_to_share`.
#[gpui_kit::test]
fn free_to_share_hides_the_rows_that_are_not_free_to_share(cx: &mut TestAppContext) {
    let (o, _repos) = open_with_open_catalogue(cx, "open-licence-filter");
    click_chip(cx, &o, "Bibles");
    assert!(has(cx, &o, NASB), "{:?}", shown(cx, &o));
    assert!(labelled(cx, &o, "All licences"));
    click_label(cx, &o, "Free to share");
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).session().get_bibles.licence_filter()),
        obs_engine::LicenceFilter::FreeToShare
    );
    assert!(!has(cx, &o, NASB), "NASB 1995 is permission-to-distribute");
    assert!(has(cx, &o, "FEATURED BIBLES · 0"), "{:?}", shown(cx, &o));
    assert!(!has(cx, &o, "Copyrighted"), "{:?}", shown(cx, &o));
    assert!(has(cx, &o, "OPEN CATALOGUE · 1"), "{:?}", shown(cx, &o));
    assert!(has(cx, &o, OPEN_ROW), "the Open catalogue is free to share");
    // Every licence badge down the whole list is a free one.
    assert!(scroll_list_to(cx, &o, "ALL BIBLES · 7"));
    for badge in [
        "Copyrighted",
        "Non-commercial",
        "CC BY-NC",
        "CC BY-ND",
        "Licence unknown",
    ] {
        assert!(!has(cx, &o, badge), "{badge} shown: {:?}", shown(cx, &o));
    }
    assert!(!has(cx, &o, NASB));
    click_label(cx, &o, "Free for personal use");
    assert!(scroll_list_to(cx, &o, NASB));
    click_label(cx, &o, "All licences");
    assert!(scroll_list_to(cx, &o, NASB));
    close(cx, o);
}

/// Port of open_catalogue_tests `one_click_downloads_an_open_catalogue_bible_and_credits_it`.
#[gpui_kit::test]
fn one_click_downloads_an_open_catalogue_bible_and_credits_it(cx: &mut TestAppContext) {
    let (o, repos) = open_with_open_catalogue(cx, "open-download");
    assert!(scroll_list_to(cx, &o, OPEN_ROW));
    let source = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .get_bibles
            .open_source("web-excerpt")
            .unwrap()
            .clone()
    });
    // The row links to its archived licence evidence.
    let row = text_at(cx, &o, OPEN_ROW);
    let link = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .filter(|e| e.label() == Some("Licence evidence") && e.visible())
            .min_by(|a, b| {
                let d = |e: &gpui_base::test_support::ElementSnapshot| {
                    (f32::from(e.bounds().origin.y) - f32::from(row.origin.y)).abs()
                };
                d(a).total_cmp(&d(b))
            })
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, &o, link);
    assert_eq!(
        cx.opened_url().as_deref(),
        Some(source.evidence_url.as_str())
    );
    let download = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| e.label() == Some(&format!("Download {OPEN_ROW}")) && e.visible())
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, &o, download);
    let id = "web-excerpt-1";
    let record = cx.update(|cx| o.shell.read(cx).session().imports.report(id).cloned());
    let record = record.unwrap();
    assert_eq!(record.phase, ImportPhase::Complete, "{:?}", record.error);
    assert!(o.root.join("library/web-excerpt-1.obr").is_file());
    assert!(repos.fetched.lock().unwrap().contains(&source.url));
    cx.update(|cx| {
        let m = &o.shell.read(cx).session().library.get(id).unwrap().manifest;
        assert_eq!(m.attribution, source.attribution);
        assert_eq!(m.license, source.spdx);
    });
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    assert!(scroll_list_to(cx, &o, OPEN_ROW));
    assert!(has(cx, &o, "Installed"), "{:?}", shown(cx, &o));
    // Help → Credits lists it under Downloaded open Resources, its licence in words.
    run(cx, &o, "help.credits", json!({}));
    settle(cx, &o);
    let seen: Vec<String> = with_window(cx, o.handle, |w, _| {
        texts(w).into_iter().map(|t| t.text().to_string()).collect()
    });
    let title = obs_engine::credits::OPEN_RESOURCES_TITLE.to_uppercase();
    assert!(seen.contains(&title), "{seen:?}");
    assert!(seen.iter().any(|t| t == OPEN_ROW), "{seen:?}");
    let licence = obs_ui_gpui::library::licence_name(&source.spdx);
    assert!(seen.contains(&licence), "{seen:?}");
    close(cx, o);
}

/// Port of open_catalogue_tests `the_open_catalogue_lists_while_the_sword_catalog_is_not_loaded`.
#[gpui_kit::test]
fn the_open_catalogue_lists_while_the_sword_catalog_is_not_loaded(cx: &mut TestAppContext) {
    let root = scratch("open-unloaded");
    let o = open_window(cx, session_in(&root), root);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    assert!(cx.update(|cx| o.shell.read(cx).session().get_bibles.catalog().is_none()));
    let n = obs_engine::open_catalogue::open_sources().len();
    assert!(
        has(cx, &o, &format!("OPEN CATALOGUE · {n}")),
        "{:?}",
        shown(cx, &o)
    );
    assert!(has(cx, &o, "Young's Literal Translation"));
    close(cx, o);
}

/// Port of library_wording_tests `get_resources_sections_start_a_section_gap_below_what_is_above_them`
/// (LIBRARY-5: about 75 points of nothing sat above every section's heading).
#[gpui_kit::test]
fn get_resources_sections_start_a_section_gap_below_what_is_above_them(cx: &mut TestAppContext) {
    let (o, _repos) = open_get_resources(cx, "get-sections");
    click_chip(cx, &o, "Lexicons");
    let refresh = with_window(cx, o.handle, |w, _| w.find_by_label("Refresh").bounds());
    let featured = with_window(cx, o.handle, |w, _| {
        texts(w)
            .into_iter()
            .find(|t| t.visible() && t.text().starts_with("FEATURED LEXICONS"))
            .unwrap()
            .bounds()
    });
    let gap = f32::from(featured.top() - refresh.bottom());
    assert!(
        gap <= obs_ui_gpui::tokens::space::XXL + obs_ui_gpui::tokens::space::L,
        "{gap} points from the search row to the first section"
    );
    let (all, above) = with_window(cx, o.handle, |w, _| {
        let ts: Vec<_> = texts(w).into_iter().filter(|t| t.visible()).collect();
        let all = ts
            .iter()
            .find(|t| t.text().starts_with("ALL LEXICONS"))
            .unwrap()
            .bounds();
        let above = ts
            .iter()
            .map(|t| t.bounds())
            .filter(|b| b.bottom() <= all.top())
            .map(|b| f32::from(b.bottom()))
            .fold(f32::MIN, f32::max);
        (all, above)
    });
    let gap = f32::from(all.top()) - above;
    assert!(
        gap <= obs_ui_gpui::tokens::size::ROW_TRIPLE / 2.0,
        "{gap} points between sections"
    );
    close(cx, o);
}

/// Port of starter_library_tests `a_restored_starter_library_tab_loads_the_released_list_on_relaunch`.
#[gpui_kit::test]
fn a_restored_starter_library_tab_loads_the_released_list_on_relaunch(cx: &mut TestAppContext) {
    let root = scratch("starter-restored");
    let release = root.join("release");
    write_starter_bundle(&release, &starter_set());
    let base = obs_engine::sword_repo::file_url(&release);
    let setup = |s: &mut obs_engine::Session| {
        s.starter.set_download_base(&base);
        s.sync_starter_library(None)
    };
    let mut session = session_in(&root);
    assert!(setup(&mut session).offer_download);
    let o = open_window(cx, session, root.clone());
    cx.update(|cx| o.shell.update(cx, |s, _| s.set_save_session(true)));
    open_starter_library(cx, &o);
    assert!(cx.update(|cx| o.shell.read(cx).session().starter.manifest().is_some()));
    // Quit with the Tab open, nothing downloaded.
    cx.update(|cx| {
        o.shell.update(cx, |s, _| {
            s.session_mut().save_last_session().unwrap();
        })
    });
    let handle = o.handle;
    cx.update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    std::mem::forget(o);
    // Relaunch as the app does: the Last session restores the Tab before any command runs.
    let mut session = session_in(&root);
    assert!(!setup(&mut session).offer_download);
    let o = open_window(cx, session, root);
    cx.update(|cx| o.shell.update(cx, |s, _| s.restore_at_launch()));
    settle(cx, &o);
    let restored = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .any(|t| t.kind == obs_engine::TabKind::StarterLibrary)
    });
    assert!(restored);
    let (listed, wanted) = cx.update(|cx| {
        let s = o.shell.read(cx).session();
        (s.starter.manifest().is_some(), s.starter_wanted_bytes())
    });
    assert!(listed);
    let label = format!(
        "Download Starter library (≈{} MB)",
        wanted.div_ceil(1_000_000)
    );
    assert!(labelled(cx, &o, &label), "{label}: {:?}", shown(cx, &o));
    close(cx, o);
}

// ---------------------------------------------------------------------------------------------
// Updates (#136).

const GBF: &str = "King James Version (GBF excerpt)";

/// Download the GBF test Bible and show only its row (the egui tests' `downloaded_gbf`).
fn downloaded_gbf(cx: &mut TestAppContext, name: &str) -> (Open, Arc<MockRepos>) {
    let (o, repos) = open_get_resources(cx, name);
    run(
        cx,
        &o,
        "getbibles.download",
        json!({ "module": "ObsKjvGbf" }),
    );
    settle(cx, &o);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    search(cx, &o, "gbf");
    assert!(has(cx, &o, "Installed"), "{:?}", shown(cx, &o));
    (o, repos)
}

fn says_up_to_date(cx: &mut TestAppContext, o: &Open) -> bool {
    shown(cx, o).iter().any(|t| t.contains("up to date"))
}

/// Whether the Library menu (the toolbar's Library Launcher, egui's topmost "Library"), opened,
/// has an item labelled `label`. Esc closes it again.
fn library_menu_has(cx: &mut TestAppContext, o: &Open, label: &str) -> bool {
    let at = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| {
                e.label() == Some("Library")
                    && format!("{:?}", e.path()).contains("launcher-library")
            })
            .expect("no Library Launcher")
            .bounds()
            .center()
    });
    click_at(cx, o, at);
    let found = has(cx, o, label);
    with_window(cx, o.handle, |w, cx| w.press("escape", cx));
    settle(cx, o);
    found
}

/// The count drawn on the Library Launcher's button, if any (the egui tests' `library_badge`):
/// text inside the button other than its label.
fn library_badge(cx: &mut TestAppContext, o: &Open) -> Option<String> {
    with_window(cx, o.handle, |w, _| {
        let button = w
            .elements()
            .into_iter()
            .find(|e| {
                e.label() == Some("Library")
                    && format!("{:?}", e.path()).contains("launcher-library")
            })
            .expect("no Library Launcher")
            .bounds();
        texts(w)
            .into_iter()
            .find(|t| t.visible() && t.text() != "Library" && button.contains(&t.bounds().center()))
            .map(|t| t.text().to_string())
    })
}

/// Port of shell_tests
/// `an_update_shows_on_its_row_and_in_the_library_menu_and_update_all_reloads_open_tabs`.
#[gpui_kit::test]
fn an_update_shows_on_its_row_and_in_the_library_menu_and_update_all_reloads_open_tabs(
    cx: &mut TestAppContext,
) {
    let (o, repos) = downloaded_gbf(cx, "get-update");
    let id = "obskjvgbf-1";
    assert!(has(
        cx,
        &o,
        "Your downloaded Resources are up to date (checked just now)."
    ));
    run(cx, &o, "resource.open", json!({ "id": id }));
    let bible = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .find(|t| t.kind == obs_engine::TabKind::Resource(id.into()))
            .unwrap()
            .id
    });
    let revision = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let s = o.shell.read(cx);
            s.pane(bible).unwrap().read(cx).view().doc.manifest.revision
        })
    };
    assert_eq!(revision(cx), 1);
    repos.publish(
        "crosswire",
        "obskjvgbf.conf",
        "1.1",
        Some(("In<WG1722> the beginning", "In<WG1722> the very beginning")),
    );
    run(cx, &o, "getbibles.refresh", json!({}));
    settle(cx, &o);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    assert!(has(cx, &o, "Update available"), "{:?}", shown(cx, &o));
    assert!(labelled(cx, &o, "1 update available: ObsKjvGbf 1.1"));
    assert!(labelled(cx, &o, "Update all"));
    assert!(!says_up_to_date(cx, &o), "{:?}", shown(cx, &o));
    assert!(labelled(cx, &o, &format!("Update {GBF}")));
    assert!(labelled(cx, &o, &format!("Open {GBF}")));
    // The Library launcher counts it, and so does Get Resources… in its pane.
    assert_eq!(library_badge(cx, &o), Some("1".to_string()));
    assert!(
        library_menu_has(cx, &o, "Get Resources… (1 update)"),
        "{:?}",
        shown(cx, &o)
    );
    click_label(cx, &o, "Update all");
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    let library_revision = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .library
            .get(id)
            .unwrap()
            .manifest
            .revision
    });
    assert_eq!(library_revision, 2);
    assert_eq!(revision(cx), 2, "the open Tab shows the new revision");
    assert!(!has(cx, &o, "Update available"));
    assert!(has(cx, &o, "Installed"), "{:?}", shown(cx, &o));
    assert!(has(
        cx,
        &o,
        "Your downloaded Resources are up to date (checked just now)."
    ));
    assert_eq!(library_badge(cx, &o), None);
    assert!(!library_menu_has(cx, &o, "Get Resources… (1 update)"));
    assert!(library_menu_has(cx, &o, "Get Resources…"));
    close(cx, o);
}

/// Click the control labelled `label` in Get Resources' list, wheeling the list until it is
/// well inside the window (the list ends above the page's bottom inset).
fn click_in_list(cx: &mut TestAppContext, o: &Open, label: &str) {
    for _ in 0..40 {
        let b = with_window(cx, o.handle, |w, _| w.find_by_label(label).bounds());
        if b.bottom() < px(obs_ui_gpui::tokens::WINDOW_HEIGHT - 40.0) {
            click_at(cx, o, b.center());
            return;
        }
        with_window(cx, o.handle, |w, cx| {
            w.dispatch_event(
                gpui_kit::InputEvent::to_platform_input(gpui_kit::ScrollEvent {
                    position: point(px(640.0), px(600.0)),
                    delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(-60.0))),
                    modifiers: Default::default(),
                    touch_phase: gpui_kit::TouchPhase::Moved,
                    source: Default::default(),
                }),
                cx,
            );
            w.frame(cx);
        });
    }
    panic!("{label:?} never in view");
}

/// Port of shell_tests `one_click_on_update_replaces_the_resource`.
#[gpui_kit::test]
fn one_click_on_update_replaces_the_resource(cx: &mut TestAppContext) {
    let (o, repos) = downloaded_gbf(cx, "get-update-one");
    let resources = cx.update(|cx| o.shell.read(cx).session().library.entries().len());
    repos.publish("crosswire", "obskjvgbf.conf", "2", None);
    run(cx, &o, "getbibles.refresh", json!({}));
    settle(cx, &o);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    click_in_list(cx, &o, &format!("Update {GBF}"));
    cx.update(|cx| {
        let s = o.shell.read(cx).session();
        assert_eq!(s.library.get("obskjvgbf-1").unwrap().manifest.revision, 2);
        assert_eq!(s.library.entries().len(), resources, "no second Resource");
    });
    close(cx, o);
}

/// Port of shell_tests `an_update_with_new_copyright_notes_refreshes_the_open_about_tab`.
#[gpui_kit::test]
fn an_update_with_new_copyright_notes_refreshes_the_open_about_tab(cx: &mut TestAppContext) {
    let (o, repos) = downloaded_gbf(cx, "get-update-about");
    let id = "obskjvgbf-1";
    run(cx, &o, "resource.about", json!({ "id": id }));
    settle(cx, &o);
    let about = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .find(|t| t.kind == obs_engine::TabKind::About(id.into()))
            .unwrap()
            .id
    });
    let attribution = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let s = o.shell.read(cx);
            let view = s.about_view(about).unwrap().read(cx);
            view.attribution().unwrap().read(cx).view().doc.units[0]
                .text
                .clone()
        })
    };
    assert!(!attribution(cx).contains("Copyright notes"));
    repos.publish("crosswire", "obskjvgbf.conf", "1.1", None);
    repos.add_conf_line(
        "crosswire",
        "obskjvgbf.conf",
        "CopyrightNotes=Corrected in 1.1",
    );
    run(cx, &o, "getbibles.refresh", json!({}));
    settle(cx, &o);
    run(cx, &o, "getbibles.update", json!({ "module": "ObsKjvGbf" }));
    settle(cx, &o);
    let manifest = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .library
            .get(id)
            .unwrap()
            .manifest
            .clone()
    });
    assert_eq!(manifest.revision, 2);
    assert!(
        manifest
            .attribution
            .contains("Copyright notes: Corrected in 1.1")
    );
    assert_eq!(
        attribution(cx),
        manifest.attribution,
        "the open About Tab shows the new revision's Attribution"
    );
    close(cx, o);
}

/// Port of shell_tests `offline_the_tab_never_says_the_downloads_are_up_to_date`.
#[gpui_kit::test]
fn offline_the_tab_never_says_the_downloads_are_up_to_date(cx: &mut TestAppContext) {
    let (o, repos) = downloaded_gbf(cx, "get-update-offline");
    assert!(says_up_to_date(cx, &o));
    repos.set_offline(true);
    run(cx, &o, "getbibles.refresh", json!({}));
    settle(cx, &o);
    assert!(has(
        cx,
        &o,
        "Updates to your downloaded Resources could not be checked while offline."
    ));
    assert!(!says_up_to_date(cx, &o), "{:?}", shown(cx, &o));
    assert!(scroll_list_to(cx, &o, "Installed"), "{:?}", shown(cx, &o));
    close(cx, o);
}

/// Port of shell_tests `offline_the_tab_opens_from_the_cache_with_lexicons_commentaries_and_dictionaries`.
#[gpui_kit::test]
fn offline_the_tab_opens_from_the_cache_with_lexicons_commentaries_and_dictionaries(
    cx: &mut TestAppContext,
) {
    let (o, repos) = open_get_resources(cx, "get-offline-types");
    repos.set_offline(true);
    run(cx, &o, "getbibles.refresh", json!({}));
    settle(cx, &o);
    let offline = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .filter_map(|e| e.label().map(str::to_string))
            .any(|l| l.starts_with("Offline: showing the catalog from"))
    });
    assert!(offline);
    for (filter, header, title) in [
        ("Lexicons", "ALL LEXICONS · 1", STRONGS),
        (
            "Commentaries",
            "ALL COMMENTARIES · 3",
            "Open Bible test notes (ThML commentary)",
        ),
        (
            "Dictionaries",
            "ALL DICTIONARIES · 1",
            "Open Bible test topics (OSIS dictionary)",
        ),
    ] {
        click_chip(cx, &o, filter);
        assert!(
            scroll_list_to(cx, &o, header),
            "{filter}: {:?}",
            shown(cx, &o)
        );
        assert!(
            scroll_list_to(cx, &o, title),
            "{filter}: {:?}",
            shown(cx, &o)
        );
    }
    close(cx, o);
}

/// The tooltips shown where the pointer rests at `at`.
fn tooltips_at(cx: &mut TestAppContext, o: &Open, at: Point<Pixels>) -> Vec<String> {
    with_window(cx, o.handle, |w, cx| w.pointer_move(at, cx));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    settle(cx, o);
    with_window(cx, o.handle, |w, _| {
        (w.find_all_by_role(Role::Tooltip).into_iter())
            .filter_map(|t| t.label().map(str::to_string))
            .collect()
    })
}

/// Port of shell_tests `a_rows_language_shows_its_code_on_hover`.
#[gpui_kit::test]
fn a_rows_language_shows_its_code_on_hover(cx: &mut TestAppContext) {
    let root = scratch("get-language-hover");
    let repos = Arc::new(MockRepos::new(&root.join("repos")));
    let mut s = session_in(&root);
    s.set_fetch(repos.clone());
    s.get_bibles.set_cache_path(root.join("sword-catalog.json"));
    s.get_bibles.set_sword_dir(root.join("sword"));
    s.get_bibles
        .set_open_catalogue(vec![open_row("kmotest", "Kwoma test Bible", "kmo")]);
    let o = open_window(cx, s, root);
    run(cx, &o, "library.get_resources", json!({}));
    settle(cx, &o);
    set_language(cx, &o, Some("kmo"));
    let kwoma = with_window(cx, o.handle, |w, _| {
        texts(w)
            .into_iter()
            .filter(|t| t.visible() && t.text() == "Kwoma")
            .map(|t| t.bounds())
            .max_by(|a, b| f32::from(a.origin.y).total_cmp(&f32::from(b.origin.y)))
            .expect("the row names Kwoma")
    });
    let tips = tooltips_at(cx, &o, kwoma.center());
    assert!(tips.iter().any(|t| t == "Language code: kmo"), "{tips:?}");
    close(cx, o);
}

/// Port of library_wording_tests `list_rows_keep_their_buttons_clear_of_the_scroll_bar`: the
/// Starter library's half (LIBRARY-14).
#[gpui_kit::test]
fn starter_library_rows_keep_their_buttons_clear_of_the_scroll_bar(cx: &mut TestAppContext) {
    let root = scratch("starter-scroll-bar");
    let bundle = root.join("starter");
    write_starter_bundle(&bundle, &starter_set());
    let mut session = session_in(&root);
    session.sync_starter_library(Some(&bundle));
    let o = open_window(cx, session, root);
    open_starter_library(cx, &o);
    let right = with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .filter(|e| {
                e.label().is_some_and(|l| l.starts_with("Open "))
                    && e.visible()
                    && format!("{:?}", e.path()).contains("starter-open")
            })
            .map(|e| f32::from(e.bounds().right()))
            .fold(0.0, f32::max)
    });
    assert!(right > 0.0, "no Open buttons");
    // The page's inner right edge: the window's, less the Workspace's inset, the Panel's
    // margin and frame, and the page's inset.
    use obs_ui_gpui::tokens::{inset, space, stroke};
    let page_right =
        obs_ui_gpui::tokens::WINDOW_WIDTH - space::XS - space::XXS - stroke::HAIR - inset::PAGE.0;
    assert!(
        right <= page_right - obs_ui_gpui::tokens::size::SCROLLBAR + 0.5,
        "an Open button ends at {right} under the scroll bar (page ends at {page_right})"
    );
    close(cx, o);
}

// ---------------------------------------------------------------------------------------------
// From the keyboard alone (a11y_audit_tests).

/// Ctrl+L (Cmd+L), `text`, Enter: the Command box runs its best suggestion.
fn command(cx: &mut TestAppContext, o: &Open, text: &str) {
    with_window(cx, o.handle, |w, cx| {
        w.press("secondary-l", cx);
        w.type_text(text, cx);
        w.press("enter", cx);
    });
    settle(cx, o);
}

/// Press Tab until the element labelled `label` has the keyboard.
fn tab_to(cx: &mut TestAppContext, o: &Open, label: &str) {
    let mut seen = Vec::new();
    for _ in 0..300 {
        // The element with the keyboard, and those holding it, all say they are focused.
        let focused: Vec<String> = with_window(cx, o.handle, |w, _| {
            w.elements()
                .into_iter()
                .filter(|e| e.focused() == Some(true))
                .filter_map(|e| e.label().map(str::to_string))
                .collect()
        });
        if focused.iter().any(|f| f == label) {
            return;
        }
        seen.push(focused.join(" > "));
        with_window(cx, o.handle, |w, cx| w.press("tab", cx));
    }
    panic!("Tab never reached {label:?}; it went through {seen:?}");
}

fn focused_kind(cx: &mut TestAppContext, o: &Open) -> Option<obs_engine::TabKind> {
    cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        ws.tab(ws.focused()?).map(|t| t.kind.clone())
    })
}

/// Port of a11y_audit_tests `keyboard_only_starter_library`: open it, open a Starter Resource
/// from it, close it.
#[gpui_kit::test]
fn keyboard_only_starter_library(cx: &mut TestAppContext) {
    let root = scratch("kb-starter");
    let bundle = root.join("starter");
    write_starter_bundle(&bundle, &starter_set());
    let mut session = session_in(&root);
    session.sync_starter_library(Some(&bundle));
    let o = open_window(cx, session, root);
    command(cx, &o, "starter library");
    assert_eq!(
        focused_kind(cx, &o),
        Some(obs_engine::TabKind::StarterLibrary)
    );
    tab_to(cx, &o, "Open KJV (test)");
    with_window(cx, o.handle, |w, cx| w.press("enter", cx));
    settle(cx, &o);
    assert_eq!(
        focused_kind(cx, &o),
        Some(obs_engine::TabKind::Resource("kjv-strongs".into()))
    );
    command(cx, &o, "starter library");
    assert_eq!(
        focused_kind(cx, &o),
        Some(obs_engine::TabKind::StarterLibrary)
    );
    with_window(cx, o.handle, |w, cx| w.press("secondary-w", cx));
    settle(cx, &o);
    assert!(!cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .any(|t| t.kind == obs_engine::TabKind::StarterLibrary)
    }));
    close(cx, o);
}

/// Port of a11y_audit_tests `keyboard_only_get_resources`: open it, filter to Lexicons, close it.
#[gpui_kit::test]
fn keyboard_only_get_resources(cx: &mut TestAppContext) {
    let root = scratch("kb-get-resources");
    let o = open_window(cx, session_in(&root), root);
    command(cx, &o, "get resources");
    assert_eq!(focused_kind(cx, &o), Some(obs_engine::TabKind::GetBibles));
    tab_to(cx, &o, "Lexicons");
    with_window(cx, o.handle, |w, cx| w.press("enter", cx));
    settle(cx, &o);
    assert_eq!(
        cx.update(|cx| o.shell.read(cx).session().get_bibles.filter()),
        obs_engine::get_bibles::ResourceFilter::Type(obs_model::ResourceType::Lexicon)
    );
    with_window(cx, o.handle, |w, cx| w.press("secondary-w", cx));
    settle(cx, &o);
    assert!(!cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .any(|t| t.kind == obs_engine::TabKind::GetBibles)
    }));
    close(cx, o);
}

/// Port of a11y_audit_tests `keyboard_only_collections`: New Collection… in the Library, a
/// name, rules, Save; Esc closes the window.
#[gpui_kit::test]
fn keyboard_only_collections(cx: &mut TestAppContext) {
    let root = scratch("kb-collections");
    let bundle = root.join("starter");
    write_starter_bundle(&bundle, &starter_set());
    let mut session = session_in(&root);
    session.sync_starter_library(Some(&bundle));
    let o = open_window(cx, session, root);
    run(cx, &o, "library.open", json!({}));
    settle(cx, &o);
    tab_to(cx, &o, obs_ui_gpui::library::NEW_COLLECTION);
    with_window(cx, o.handle, |w, cx| w.press("enter", cx));
    settle(cx, &o);
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().editor.is_some()));
    tab_to(cx, &o, "Name");
    with_window(cx, o.handle, |w, cx| w.type_text("Mine", cx));
    tab_to(cx, &o, "Rules");
    with_window(cx, o.handle, |w, cx| w.type_text("type:lexicon", cx));
    tab_to(cx, &o, "Save");
    with_window(cx, o.handle, |w, cx| w.press("enter", cx));
    settle(cx, &o);
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().editor.is_none()));
    assert!(
        cx.update(
            |cx| (o.shell.read(cx).session().library.collections().iter())
                .any(|c| c.name == "Mine")
        ),
        "no Collection saved"
    );
    tab_to(cx, &o, obs_ui_gpui::library::NEW_COLLECTION);
    with_window(cx, o.handle, |w, cx| w.press("enter", cx));
    settle(cx, &o);
    with_window(cx, o.handle, |w, cx| w.press("escape", cx));
    settle(cx, &o);
    if cx.update(|cx| o.shell.read(cx).library_ui().editor.is_some()) {
        // The first Esc left the field that had the keyboard.
        with_window(cx, o.handle, |w, cx| w.press("escape", cx));
        settle(cx, &o);
    }
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().editor.is_none()));
    close(cx, o);
}

/// Get Resources' two empty states put their Button to the right of the text, on its line, as
/// egui's `get_bibles_tab.rs` draws them (`ui.horizontal` around `components::empty_state`), with
/// egui's item spacing and the `space::XS` its `empty_state` adds between them (#485 review B2).
#[gpui_kit::test]
fn get_resources_empty_states_put_the_button_beside_the_text(cx: &mut TestAppContext) {
    use obs_ui_gpui::tokens::space;
    let beside = |cx: &mut TestAppContext, o: &Open, message: &str, button: &str| {
        let (text, action) = with_window(cx, o.handle, |w, _| {
            (
                w.find_by_label(message).bounds(),
                w.find_by_label(button).bounds(),
            )
        });
        let gap = f32::from(action.left() - text.right());
        assert!(
            (gap - (space::M + space::XS)).abs() < 1.0,
            "{button:?} is {gap} points right of the text: {action:?} {text:?}"
        );
        assert!(
            action.top() < text.bottom() && action.bottom() > text.top(),
            "{button:?} is not on the text's line: {action:?} {text:?}"
        );
    };
    // Opened as a restored Layout opens it, before any refresh: the catalog is not loaded.
    let root = scratch("empty-row-unloaded");
    let o = open_window(cx, session_in(&root), root);
    o.shell.update(cx, |s, cx| {
        let request = obs_engine::OpenRequest {
            panel: None,
            split: false,
        };
        let ws = &mut s.session_mut().workspace;
        ws.open(
            obs_engine::TabKind::GetBibles,
            "Get Resources".into(),
            request,
        );
        cx.notify();
    });
    settle(cx, &o);
    beside(
        cx,
        &o,
        "The SWORD repositories' catalog has not been loaded.",
        "Load catalog",
    );
    close(cx, o);
    let (o, _repos) = open_get_resources(cx, "empty-row-nothing");
    search(cx, &o, "nothing like this");
    beside(
        cx,
        &o,
        NOTHING_MATCHES,
        obs_ui_gpui::resources::SHOW_EVERYTHING,
    );
    close(cx, o);
}
