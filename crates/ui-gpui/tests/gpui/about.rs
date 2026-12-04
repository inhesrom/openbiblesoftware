//! A Resource's About Tab, Help → About and Help → Credits on GPUI (#389), driven headlessly
//! (#379). Each test names the egui test it ports: `shell_tests::library`'s About tests,
//! `credits_tests`, `credits_tab.rs`'s unit test and `library_wording_tests`' About test.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gpui_base::test_support::texts;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Pixels, Point, TestAppContext, Window, point,
    px, size,
};
use obs_engine::{HeaderBox, LibraryEntry, TabId, TabKind};
use obs_model::{Manifest, Origin, ResourceType};
use obs_ui_gpui::Shell;
use obs_ui_gpui::about::split_urls;
use serde_json::json;
use support::Driver;

struct Open {
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    _lab: support::Lab,
}

fn open(cx: &mut TestAppContext, name: &str) -> Open {
    let (session, lab) = support::session(name);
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
        _lab: lab,
    };
    settle(cx, &o);
    o
}

fn close(cx: &mut TestAppContext, o: Open) {
    cx.update_window(o.handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(o);
}

fn settle(cx: &mut TestAppContext, o: &Open) {
    for _ in 0..4 {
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
    settle(cx, o);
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

/// Every text laid out in the last frame, in view or scrolled out of it (the egui tests'
/// `scroll_through`).
fn laid_out(cx: &mut TestAppContext, o: &Open) -> BTreeSet<String> {
    with_window(cx, o.handle, |w, _| {
        texts(w).into_iter().map(|t| t.text().to_string()).collect()
    })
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

fn focused_tab(cx: &mut TestAppContext, o: &Open) -> Option<(TabId, TabKind, String)> {
    cx.update(|cx| {
        let ws = &o.shell.read(cx).session().workspace;
        let t = ws.tab(ws.focused()?)?;
        Some((t.id, t.kind.clone(), t.title.clone()))
    })
}

/// Where the element labelled `label` whose path names `scope` is.
fn element(cx: &mut TestAppContext, o: &Open, label: &str, scope: &str) -> Bounds<Pixels> {
    with_window(cx, o.handle, |w, _| {
        w.elements()
            .into_iter()
            .find(|e| e.label() == Some(label) && format!("{:?}", e.path()).contains(scope))
            .unwrap_or_else(|| panic!("no {label:?} in {scope}"))
            .bounds()
    })
}

fn add(cx: &mut TestAppContext, o: &Open, entry: LibraryEntry) {
    cx.update(|cx| {
        o.shell
            .update(cx, |s, _| s.session_mut().library.add(entry))
    });
}

fn entry(cx: &mut TestAppContext, o: &Open, id: &str) -> LibraryEntry {
    cx.update(|cx| o.shell.read(cx).session().library.get(id).unwrap().clone())
}

fn about(cx: &mut TestAppContext, o: &Open, id: &str) -> TabId {
    run(cx, o, "resource.about", json!({ "id": id }));
    let (tab, kind, _) = focused_tab(cx, o).unwrap();
    assert_eq!(kind, TabKind::About(id.into()));
    tab
}

/// The text of the About Tab's Attribution, as its reading pane reads it.
fn attribution(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Option<(String, usize)> {
    cx.update(|cx| {
        let view = o.shell.read(cx).about_view(tab)?.read(cx);
        let pane = view.attribution()?.read(cx);
        let doc = &pane.view().doc;
        Some((doc.units[0].text.clone(), doc.blocks.len()))
    })
}

// ---------------------------------------------------------------------------------------------
// About a Resource (shell_tests::library).

/// Port of shell_tests `sword_import_licence_attribution_and_source_url_render_in_about_tab`.
#[gpui_kit::test]
fn sword_import_licence_attribution_and_source_url_render_in_about_tab(cx: &mut TestAppContext) {
    let source = obs_formats::SwordSource::open(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../formats/tests/assets/sword"),
    )
    .unwrap();
    let (resource, _) =
        obs_formats::import_sword(&source, "ObsNotes", &obs_formats::SwordOptions::default())
            .unwrap();
    let manifest = resource.manifest;
    let o = open(cx, "about-sword");
    add(
        cx,
        &o,
        LibraryEntry {
            manifest: manifest.clone(),
            path: "/nonexistent/obsnotes.obr".into(),
        },
    );
    let tab = about(cx, &o, &manifest.resource_id);
    assert_eq!(focused_tab(cx, &o).unwrap().2, "About · ObsNotes");
    for text in [
        "Licence",
        "CC0 1.0",
        "Source",
        "https://github.com/inhesrom/openbiblesoftware",
        "ATTRIBUTION",
    ] {
        assert!(has(cx, &o, text), "{text:?} missing: {:?}", shown(cx, &o));
    }
    let (text, _) = attribution(cx, &o, tab).unwrap();
    assert_eq!(text, manifest.attribution);
    assert!(text.contains("Licence: Creative Commons: CC0"));
    assert!(text.contains("Copyright holder: Open Bible Software contributors"));
    close(cx, o);
}

/// A long Attribution in a page taller than its Panel keeps its box's height (#399: the
/// gallery's `about-page-in-a-side-panel` drew no Attribution at all; the box was shrunk to
/// nothing in the page's column).
#[gpui_kit::test]
fn a_long_attribution_in_a_page_taller_than_its_panel_is_drawn(cx: &mut TestAppContext) {
    let o = open(cx, "about-long-attribution");
    let mut e = entry(cx, &o, "kjv-strongs");
    e.manifest.attribution = "Translators Amalgamated Greek NT (TAGNT), data created by \
                              www.STEPBible.org based on work at Tyndale House Cambridge. "
        .repeat(8);
    e.manifest.changes = Some("Converted to the Open Bible resource format. ".repeat(20));
    add(cx, &o, e);
    let tab = about(cx, &o, "kjv-strongs");
    settle(cx, &o);
    let (laid_out, drawn) = cx.update(|cx| {
        let view = o.shell.read(cx).about_view(tab).unwrap().read(cx);
        let pane = view.attribution().unwrap().clone();
        pane.update(cx, |p, _| {
            (p.view_mut().position().1, p.bounds().size.height)
        })
    });
    assert!(laid_out > 100.0, "the Attribution is laid out: {laid_out}");
    assert!(
        f32::from(drawn) > 100.0,
        "the Attribution's box is {drawn:?} tall, its text {laid_out}"
    );
    close(cx, o);
}

/// Port of shell_tests `the_about_tab_shows_manifest_licence_attribution_and_annotation_count`.
#[gpui_kit::test]
fn the_about_tab_shows_manifest_licence_attribution_and_annotation_count(cx: &mut TestAppContext) {
    let o = open(cx, "about-fields");
    let mut e = entry(cx, &o, "kjv-strongs");
    e.manifest.attribution = "Test Bible text: public domain.\nכתב — ἀγάπη".into();
    e.manifest.changes = Some("Reformatted for the app.".into());
    e.manifest.source_file = Some("tb.usfm".into());
    e.manifest.source_format = "usfm".into();
    add(cx, &o, e.clone());
    let tab = about(cx, &o, "kjv-strongs");
    assert!(with_window(cx, o.handle, |w, _| w
        .elements()
        .iter()
        .any(|el| el.label() == Some(e.manifest.title.as_str()))));
    for t in [
        "Licence",
        "Public domain",
        "ATTRIBUTION",
        "CHANGES WE MADE",
        "Reformatted for the app.",
        "tb.usfm (usfm)",
        "No Annotations refer to this Resource.",
    ] {
        assert!(
            laid_out(cx, &o).contains(t),
            "{t:?} missing: {:?}",
            laid_out(cx, &o)
        );
    }
    element(cx, &o, "Remove…", "about-remove");
    // The Attribution is drawn by the text pipeline, verbatim, one paragraph per line.
    let (text, blocks) = attribution(cx, &o, tab).unwrap();
    assert_eq!(text, e.manifest.attribution);
    assert_eq!(blocks, 2, "one paragraph per line");
    // Opening About again focuses the same Tab.
    run(cx, &o, "resource.about", json!({ "id": "kjv-strongs" }));
    assert_eq!(focused_tab(cx, &o).unwrap().0, tab);
    let abouts = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .filter(|t| matches!(t.kind, TabKind::About(_)))
            .count()
    });
    assert_eq!(abouts, 1);
    close(cx, o);
}

/// Port of shell_tests `the_about_tab_applies_live_text_size_and_line_spacing`.
#[gpui_kit::test]
fn the_about_tab_applies_live_text_size_and_line_spacing(cx: &mut TestAppContext) {
    let o = open(cx, "about-text-size");
    let mut e = entry(cx, &o, "kjv-strongs");
    e.manifest.attribution = "Public domain text.\nAttribution shown verbatim.".into();
    add(cx, &o, e);
    let tab = about(cx, &o, "kjv-strongs");
    let height = |cx: &mut TestAppContext| -> f64 {
        settle(cx, &o);
        cx.update(|cx| {
            let view = o.shell.read(cx).about_view(tab).unwrap().clone();
            let pane = view.read(cx).attribution().unwrap().clone();
            pane.update(cx, |p, _| p.view_mut().position().1)
        })
    };
    let initial = height(cx);
    run(cx, &o, "view.text_larger", json!({}));
    let larger = height(cx);
    let size_matches = cx.update(|cx| {
        let s = o.shell.read(cx);
        let view = s.about_view(tab).unwrap().read(cx);
        view.attribution().unwrap().read(cx).view().settings().size == s.session().text.size
    });
    assert!(size_matches);
    assert!(larger > initial, "larger text: {larger} <= {initial}");
    run(cx, &o, "view.line_spacing", json!({ "value": "loose" }));
    assert!(height(cx) > larger * 1.2, "line spacing must change layout");
    assert_eq!(
        focused_tab(cx, &o).unwrap().0,
        tab,
        "About was never reopened"
    );
    close(cx, o);
}

/// Port of shell_tests `the_about_tab_shows_none_recorded_for_empty_attribution`.
#[gpui_kit::test]
fn the_about_tab_shows_none_recorded_for_empty_attribution(cx: &mut TestAppContext) {
    let o = open(cx, "about-empty");
    let mut e = entry(cx, &o, "kjv-strongs");
    e.manifest.attribution.clear();
    e.manifest.changes = Some("No text changes.".into());
    add(cx, &o, e);
    about(cx, &o, "kjv-strongs");
    assert!(has(cx, &o, "None recorded."));
    assert!(has(cx, &o, "No text changes."));
    close(cx, o);
}

/// Port of shell_tests `remove_deletes_the_obr_from_the_library_after_confirmation` (its About
/// half; the Library row's half is `tests/gpui/library.rs`'s Remove… tests).
#[gpui_kit::test]
fn remove_deletes_the_obr_from_the_library_after_confirmation(cx: &mut TestAppContext) {
    let o = open(cx, "about-remove");
    let file = o._lab.root.join("library/kjv-strongs.obr");
    assert!(file.is_file());
    about(cx, &o, "kjv-strongs");
    let at = element(cx, &o, "Remove…", "about-remove").center();
    click_at(cx, &o, at);
    let message = cx.update(|cx| o.shell.read(cx).library_ui().confirm.clone().unwrap().2);
    assert!(message.contains("No Annotations refer"), "{message}");
    assert!(has(cx, &o, &message), "{:?}", shown(cx, &o));
    let cancel = element(cx, &o, "Cancel", "remove-cancel").center();
    click_at(cx, &o, cancel);
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().confirm.is_none()));
    assert!(file.is_file());
    let at = element(cx, &o, "Remove…", "about-remove").center();
    click_at(cx, &o, at);
    let remove = element(cx, &o, "Remove", "remove-confirm").center();
    click_at(cx, &o, remove);
    assert!(!file.exists(), "the .obr is deleted");
    cx.update(|cx| {
        let s = o.shell.read(cx).session();
        assert!(s.library.get("kjv-strongs").is_none());
        assert!(
            s.workspace
                .tabs()
                .all(|t| t.kind != TabKind::About("kjv-strongs".into()))
        );
    });
    close(cx, o);
}

/// Port of library_wording_tests `about_names_the_licence_in_words_and_links_the_source`.
#[gpui_kit::test]
fn about_names_the_licence_in_words_and_links_the_source(cx: &mut TestAppContext) {
    let o = open(cx, "about-source");
    let mut e = entry(cx, &o, "kjv-strongs");
    e.manifest.source_url = Some("https://example.org/kjv".into());
    add(cx, &o, e);
    about(cx, &o, "kjv-strongs");
    let seen = shown(cx, &o);
    assert!(seen.iter().any(|t| t == "Public domain"), "{seen:?}");
    assert!(
        !seen.iter().any(|t| t.starts_with("LicenseRef-")),
        "{seen:?}"
    );
    // The link is a Link for a screen reader; a click on its text opens it.
    element(cx, &o, "https://example.org/kjv", "about-source");
    let link = with_window(cx, o.handle, |w, _| {
        texts(w)
            .into_iter()
            .find(|t| t.text() == "https://example.org/kjv")
            .unwrap()
            .bounds()
            .center()
    });
    click_at(cx, &o, link);
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.org/kjv"));
    close(cx, o);
}

/// Help → About shows the app's text window; Esc closes it.
#[gpui_kit::test]
fn help_about_shows_the_apps_window(cx: &mut TestAppContext) {
    let o = open(cx, "about-app");
    run(cx, &o, "help.about", json!({}));
    let title = cx.update(|cx| o.shell.read(cx).library_ui().window.clone());
    let (title, body) = title.expect("the text window");
    assert!(with_window(cx, o.handle, |w, _| w
        .elements()
        .iter()
        .any(|e| e.label() == Some(title.as_str()))));
    assert!(has(cx, &o, &body), "{:?}", shown(cx, &o));
    with_window(cx, o.handle, |w, cx| w.press("escape", cx));
    settle(cx, &o);
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().window.is_none()));
    close(cx, o);
}

/// The text window's × in its title band (egui's `Window::open`, #477) closes it.
#[gpui_kit::test]
fn the_text_windows_close_button_closes_it(cx: &mut TestAppContext) {
    let o = open(cx, "about-close");
    run(cx, &o, "help.about", json!({}));
    let title = cx.update(|cx| o.shell.read(cx).library_ui().window.clone());
    let (title, _) = title.expect("the text window");
    with_window(cx, o.handle, |w, cx| {
        w.click_label(&format!("Close {title}"), cx);
    });
    settle(cx, &o);
    assert!(cx.update(|cx| o.shell.read(cx).library_ui().window.is_none()));
    close(cx, o);
}

// ---------------------------------------------------------------------------------------------
// Credits (credits_tests).

fn repo_file(rel: &str) -> toml::Table {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Every `[[asset]]` row of ATTRIBUTION.toml: (path, name).
fn attribution_rows() -> Vec<(String, String)> {
    repo_file("ATTRIBUTION.toml")["asset"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["path"].as_str().unwrap().to_string(),
                a["name"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// Every `[[source]]` of the Starter lock: (resource_id, title, abbreviation, spdx).
fn starter_sources() -> Vec<(String, String, String, String)> {
    repo_file("starter/sources.toml")["source"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let f = |k: &str| s[k].as_str().unwrap().to_string();
            (f("resource_id"), f("title"), f("abbreviation"), f("spdx"))
        })
        .collect()
}

fn open_credits(cx: &mut TestAppContext, o: &Open) -> TabId {
    run(cx, o, "help.credits", json!({}));
    let (tab, kind, _) = focused_tab(cx, o).unwrap();
    assert_eq!(kind, TabKind::Credits);
    let header = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tab(tab)
            .unwrap()
            .header_box()
    });
    assert_eq!(header, HeaderBox::Keyless);
    tab
}

/// Wheel the page under the pointer until `find` sees what it looks for in view, well inside
/// the window; its bounds.
fn scroll_to(
    cx: &mut TestAppContext,
    o: &Open,
    find: impl Fn(&Window) -> Option<(Bounds<Pixels>, bool)>,
) -> Bounds<Pixels> {
    for _ in 0..400 {
        let found = with_window(cx, o.handle, |w, _| find(w)).expect("on the page");
        if found.1 && found.0.bottom() < px(obs_ui_gpui::tokens::WINDOW_HEIGHT - 20.0) {
            return found.0;
        }
        with_window(cx, o.handle, |w, cx| {
            w.dispatch_event(
                gpui_kit::InputEvent::to_platform_input(gpui_kit::ScrollEvent {
                    position: point(px(600.0), px(400.0)),
                    delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(-200.0))),
                    modifiers: Default::default(),
                    touch_phase: gpui_kit::TouchPhase::Moved,
                    source: Default::default(),
                }),
                cx,
            );
            w.frame(cx);
        });
    }
    panic!("never scrolled into view")
}

/// Click the heading `label` of Credits (a licence text, the crates) open.
fn open_part(cx: &mut TestAppContext, o: &Open, label: &str) {
    let at = scroll_to(cx, o, |w| {
        w.elements()
            .into_iter()
            .find(|e| e.label() == Some(label))
            .map(|e| (e.bounds(), e.visible()))
    });
    click_at(cx, o, at.center());
}

/// Port of credits_tests `credits_tab_shows_every_attribution_row_and_every_starter_resource`.
#[gpui_kit::test]
fn credits_tab_shows_every_attribution_row_and_every_starter_resource(cx: &mut TestAppContext) {
    let o = open(cx, "credits-rows");
    open_credits(cx, &o);
    let seen = laid_out(cx, &o);
    let rows = attribution_rows();
    assert!(rows.len() >= 15);
    for (path, name) in &rows {
        assert!(
            seen.contains(name),
            "ATTRIBUTION.toml row {path} ({name:?}) is not in Credits"
        );
    }
    for (id, title, _, _) in starter_sources() {
        assert!(seen.contains(&title), "Starter Resource {id} missing");
    }
    for t in [
        "STARTER LIBRARY",
        "DATA BUILT INTO THE APP",
        "FONTS",
        "TEST DATA IN THE SOURCE CODE",
        "THIRD-PARTY SOFTWARE",
        "OpenBible.info cross-reference votes",
        "STEP Bible, https://www.STEPBible.org",
        "Gentium Plus licence (OFL.txt)",
        "Ezra SIL licence (Licenses.txt)",
    ] {
        assert!(seen.contains(t), "{t:?} missing from {seen:#?}");
    }
    let crates = obs_engine::credits::credits().third_party.crates.len();
    assert!(seen.contains(&format!("Crates ({crates})")));
    // A second Help → Credits focuses the same Tab.
    run(cx, &o, "help.credits", json!({}));
    let n = cx.update(|cx| {
        o.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .filter(|t| t.kind == TabKind::Credits)
            .count()
    });
    assert_eq!(n, 1);
    close(cx, o);
}

/// Port of credits_tests `credits_show_the_full_font_licences_and_crate_licences`.
#[gpui_kit::test]
fn credits_show_the_full_font_licences_and_crate_licences(cx: &mut TestAppContext) {
    let o = open(cx, "credits-licences");
    open_credits(cx, &o);
    open_part(cx, &o, "Gentium Plus licence (OFL.txt)");
    let seen = laid_out(cx, &o);
    assert!(
        seen.iter()
            .any(|t| t.contains("SIL OPEN FONT LICENSE Version 1.1")),
        "OFL text not shown"
    );
    let crates = obs_engine::credits::credits().third_party.crates.len();
    open_part(cx, &o, &format!("Crates ({crates})"));
    let seen = laid_out(cx, &o);
    for name in ["egui", "egui_tiles", "rusqlite", "harfrust"] {
        assert!(seen.contains(name), "crate {name} missing");
    }
    close(cx, o);
}

/// Port of credits_tests `the_tvtms_step_bible_link_opens_in_the_browser`.
#[gpui_kit::test]
fn the_tvtms_step_bible_link_opens_in_the_browser(cx: &mut TestAppContext) {
    let o = open(cx, "credits-tvtms");
    open_credits(cx, &o);
    let credit = "STEP Bible, https://www.STEPBible.org";
    let bounds = scroll_to(cx, &o, |w| {
        texts(w)
            .into_iter()
            .find(|t| t.text() == credit)
            .map(|t| (t.bounds(), t.visible()))
    });
    // The words before the address are not the link.
    click_at(cx, &o, point(bounds.left() + px(10.0), bounds.center().y));
    assert_eq!(cx.opened_url(), None);
    // The URL at its end is.
    click_at(cx, &o, point(bounds.right() - px(20.0), bounds.center().y));
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://www.STEPBible.org")
    );
    close(cx, o);
}

/// A Starter manifest for a lock entry, as `xtask starter` writes it.
fn starter_manifest(id: &str, title: &str, abbreviation: &str, spdx: &str) -> Manifest {
    let mut m = Manifest::new(id, title, abbreviation, ResourceType::Bible, "en");
    m.license = spdx.into();
    m.attribution = format!("{title} attribution.");
    m.changes = Some("Converted.".into());
    m.origin = Origin::Starter;
    m
}

/// Port of credits_tests `every_cc_by_starter_resource_links_its_changes_record_from_about`.
#[gpui_kit::test]
fn every_cc_by_starter_resource_links_its_changes_record_from_about(cx: &mut TestAppContext) {
    let o = open(cx, "credits-records");
    let dir: PathBuf = o._lab.root.join("records");
    std::fs::create_dir_all(&dir).unwrap();
    let sources = starter_sources();
    let cc_by: Vec<&(String, String, String, String)> =
        sources.iter().filter(|s| s.3.contains("CC-BY")).collect();
    assert!(cc_by.len() >= 7, "{} CC BY sources", cc_by.len());
    let installed = cc_by[0].0.clone();
    std::fs::write(dir.join(format!("CHANGES-{installed}.md")), "# Changes").unwrap();
    for (id, title, abbreviation, spdx) in &sources {
        add(
            cx,
            &o,
            LibraryEntry {
                manifest: starter_manifest(id, title, abbreviation, spdx),
                path: dir.join(format!("{id}.obr")),
            },
        );
    }
    for (id, _, abbreviation, spdx) in &sources {
        run(cx, &o, "resource.about", json!({ "id": id }));
        let (_, kind, title) = focused_tab(cx, &o).unwrap();
        assert_eq!(kind, TabKind::About(id.clone()));
        assert_eq!(title, format!("About · {abbreviation}"));
        let file = format!("CHANGES-{id}.md");
        let shows = |cx: &mut TestAppContext| has(cx, &o, "Published change record:");
        if !spdx.contains("CC-BY") {
            assert!(
                !shows(cx) && !has(cx, &o, &file),
                "{id} ({spdx}) shows a change record"
            );
            continue;
        }
        assert!(shows(cx), "{id}");
        let at = element(cx, &o, &file, "about-change-record").center();
        click_at(cx, &o, at);
        let opened = cx.opened_url().unwrap();
        if *id == installed {
            assert!(opened.starts_with("file:///"), "{id}: {opened}");
            assert!(opened.ends_with(&format!("/{file}")), "{id}: {opened}");
        } else {
            assert_eq!(
                opened,
                format!(
                    "https://github.com/inhesrom/openbiblesoftware/releases/latest/download/{file}"
                ),
                "{id}"
            );
        }
    }
    let mut imported = starter_manifest("my-import", "My import", "MINE", "CC-BY-4.0");
    imported.origin = Origin::Imported;
    add(
        cx,
        &o,
        LibraryEntry {
            manifest: imported,
            path: dir.join("my-import.obr"),
        },
    );
    run(cx, &o, "resource.about", json!({ "id": "my-import" }));
    assert!(!has(cx, &o, "Published change record:"));
    close(cx, o);
}

/// Port of credits_tab.rs `urls_in_credit_text_become_their_own_segments`.
#[test]
fn urls_in_credit_text_become_their_own_segments() {
    assert_eq!(
        split_urls("STEP Bible, https://www.STEPBible.org"),
        [("STEP Bible, ", false), ("https://www.STEPBible.org", true)]
    );
    assert_eq!(
        split_urls("See https://a.example/x. Then http://b.example/(y)"),
        [
            ("See ", false),
            ("https://a.example/x", true),
            (". Then ", false),
            ("http://b.example/(y", true),
            (")", false),
        ]
    );
    assert_eq!(split_urls("Public domain"), [("Public domain", false)]);
    assert_eq!(split_urls(""), [("", false)]);
}
