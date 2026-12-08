//! The Search Tool on GPUI (#394), driven headlessly (#379). Each test ports the egui test of
//! the same name (`crates/ui-egui/src/search_tests.rs` and `saved_searches_tests.rs`): typing a
//! query and Enter, the Bible and Resource pickers, the summary line, highlighted Verse rows
//! and Library rows grouped by Resource, ↑/↓/Enter and Ctrl/Cmd-click to open hits, the results
//! views, the Morphology chooser, Word forms, and Saved searches and the Search history across
//! a restart.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui_base::test_support::ElementSnapshot;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, TestAppContext, point, px, size,
};
use obs_engine::testing::bibles;
use obs_engine::{JobMode, Library, SearchMode, SearchTab, Session, TabId, TabKind, Tool};
use obs_scripture::{Book, Verse};
use obs_ui_gpui::Shell;
use obs_ui_gpui::search::{QUERY_LABEL, SCOPE_LABEL, SearchTool, WORD_FORMS};
use serde_json::json;
use support::Driver;

/// The window and its Shell over a library in a scratch folder (removed when dropped, after
/// the window).
struct H {
    handle: AnyWindowHandle,
    shell: Entity<Shell>,
    root: PathBuf,
}

impl Drop for H {
    fn drop(&mut self) {
        // A floating window's ([`floated`]) folder is its main window's.
        if !self.root.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "obs-ui-gpui-search-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn open_window(cx: &mut TestAppContext, session: Session, root: PathBuf) -> H {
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
    H {
        handle,
        shell,
        root,
    }
}

/// The Shell over a library of `resources` (in this Preferred order) written as real `.obr`
/// files, their Search indexes built (the egui `harness_of`).
fn harness_of(cx: &mut TestAppContext, name: &str, resources: &[obs_model::Resource]) -> H {
    obs_store::clock::fix(Some(support::NOW_MS));
    let root = scratch(name);
    bibles::write_library(&root.join("library"), resources);
    let mut s = Session::new(JobMode::Inline);
    let (store, _) = obs_store::UserStore::open(&root.join("user.db")).unwrap();
    s.attach_user(Box::new(store));
    s.library = Library::new();
    assert!(s.library.scan(&root.join("library")).is_empty());
    s.library.set_preferred_order(
        resources
            .iter()
            .map(|r| r.manifest.resource_id.clone())
            .collect(),
    );
    s.set_search_cache_dir(root.join("cache"));
    s.refresh_search_indexes();
    let h = open_window(cx, s, root);
    settle(cx, &h);
    h
}

/// KJV, WEB, a Psalm of `psalm_verses` verses and TAHOT (the egui `harness`).
fn harness(cx: &mut TestAppContext, name: &str, psalm_verses: u16) -> H {
    harness_of(
        cx,
        name,
        &[
            bibles::kjv(),
            bibles::web(),
            bibles::psalms(psalm_verses),
            bibles::tahot(),
        ],
    )
}

/// KJV, two Commentaries (TCC ★, TC2), a Lexicon (TLX) and a Dictionary (TBD).
fn library_harness(cx: &mut TestAppContext, name: &str) -> H {
    use obs_engine::testing::study;
    harness_of(
        cx,
        name,
        &[
            bibles::kjv(),
            study::tcc(),
            study::tc2(),
            study::tlx(),
            study::tbd(),
        ],
    )
}

fn frame(cx: &mut TestAppContext, h: &H) {
    cx.update_window(h.handle, |_, window, cx| window.frame(cx))
        .unwrap();
    cx.run_until_parked();
}

fn frames(cx: &mut TestAppContext, h: &H, n: usize) {
    for _ in 0..n {
        frame(cx, h);
    }
}

/// Run queued engine jobs (Inline mode) and draw until nothing is pending: `h`'s window and
/// every floating window, as a Search Tool's list collects its finished layouts only when its
/// own window draws (the layout workers may finish after that window's last frame). The
/// Shell's own snippets (Word Info's card) are not watched: [`scheduled_frames`] waits for
/// those (it cannot end a settle, as a Bible Tab's jump flash asks for frames until the test
/// clock moves).
fn settle(cx: &mut TestAppContext, h: &H) {
    for _ in 0..2000 {
        cx.update(|cx| {
            h.shell.update(cx, |s, _| {
                s.session().jobs().pump(16);
            })
        });
        frame(cx, h);
        let floating: Vec<AnyWindowHandle> = cx.update(|cx| {
            let s = h.shell.read(cx);
            (s.floating_windows().into_iter())
                .filter_map(|w| s.floating_window(w))
                .filter(|w| *w != h.handle)
                .collect()
        });
        for w in floating {
            cx.update_window(w, |_, window, cx| window.frame(cx))
                .unwrap();
            cx.run_until_parked();
        }
        let busy = cx.update(|cx| {
            let shell = h.shell.read(cx);
            let s = shell.session();
            let layouts = s
                .workspace
                .tabs()
                .filter_map(|t| shell.search_tool(t.id))
                .any(|t| t.read(cx).list.has_pending());
            s.search.is_building()
                || s.bible_search_running()
                || s.bible_search.is_reading_ahead()
                || layouts
        });
        if !busy {
            frames(cx, h, 2);
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("never settled");
}

fn run(cx: &mut TestAppContext, h: &H, id: &str, params: serde_json::Value) {
    cx.update(|cx| {
        h.shell.update(cx, |s, cx| {
            assert!(s.run(id, &params).is_some(), "{id} {params}");
            cx.notify();
        })
    });
    frames(cx, h, 2);
}

fn search_tab(cx: &mut TestAppContext, h: &H) -> TabId {
    cx.update(|cx| {
        h.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .find(|t| t.kind == TabKind::Tool(Tool::Search))
            .map(|t| t.id)
            .expect("a Search Tab")
    })
}

fn has_search_tab(cx: &mut TestAppContext, h: &H) -> bool {
    cx.update(|cx| {
        h.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .any(|t| t.kind == TabKind::Tool(Tool::Search))
    })
}

fn st(cx: &mut TestAppContext, h: &H, tab: TabId) -> SearchTab {
    cx.update(|cx| h.shell.read(cx).session().search_tab(tab).unwrap().clone())
}

fn tool(cx: &mut TestAppContext, h: &H, tab: TabId) -> Entity<SearchTool> {
    cx.update(|cx| h.shell.read(cx).search_tool(tab).unwrap().clone())
}

fn elements(cx: &mut TestAppContext, h: &H) -> Vec<ElementSnapshot> {
    cx.update_window(h.handle, |_, window, _| window.elements())
        .unwrap()
}

/// Every accessible label in the last frame (for failure messages).
fn labels(cx: &mut TestAppContext, h: &H) -> Vec<String> {
    elements(cx, h)
        .iter()
        .filter_map(|e| e.label().map(str::to_string))
        .collect()
}

/// The visible elements labelled `label` in the last frame.
fn all(cx: &mut TestAppContext, h: &H, label: &str) -> Vec<ElementSnapshot> {
    elements(cx, h)
        .into_iter()
        .filter(|e| e.label() == Some(label) && e.visible())
        .collect()
}

fn shows(cx: &mut TestAppContext, h: &H, label: &str) -> bool {
    !all(cx, h, label).is_empty()
}

/// The lowest visible element labelled `label` (below the tab bars and chips; the egui
/// tests' `lowest`).
fn lowest(cx: &mut TestAppContext, h: &H, label: &str) -> ElementSnapshot {
    let found = all(cx, h, label);
    found
        .into_iter()
        .max_by(|a, b| f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y)))
        .unwrap_or_else(|| panic!("{label:?} not on screen: {:?}", labels(cx, h)))
}

fn assert_shows(cx: &mut TestAppContext, h: &H, label: &str) {
    assert!(
        shows(cx, h, label),
        "{label:?} not drawn: {:?}",
        labels(cx, h)
    );
}

/// A click (down and up) at `at` with `modifiers` held.
fn click_at_with(cx: &mut TestAppContext, h: &H, at: Point<Pixels>, modifiers: Modifiers) {
    cx.update_window(h.handle, |_, window, cx| {
        window.dispatch_event(
            MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers,
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    frame(cx, h);
}

fn click_at(cx: &mut TestAppContext, h: &H, at: Point<Pixels>) {
    click_at_with(cx, h, at, Modifiers::default());
}

/// Click the lowest element labelled `label`.
fn click(cx: &mut TestAppContext, h: &H, label: &str) {
    frame(cx, h);
    let at = lowest(cx, h, label).bounds().center();
    click_at(cx, h, at);
}

fn right_click(cx: &mut TestAppContext, h: &H, label: &str) {
    frame(cx, h);
    let at = lowest(cx, h, label).bounds().center();
    cx.update_window(h.handle, |_, window, cx| {
        window.dispatch_event(
            MouseDownEvent {
                button: MouseButton::Right,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
        window.dispatch_event(
            MouseUpEvent {
                button: MouseButton::Right,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
        window.frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    frame(cx, h);
}

fn press(cx: &mut TestAppContext, h: &H, key: &str) {
    cx.update_window(h.handle, |_, window, cx| window.press(key, cx))
        .unwrap();
    cx.run_until_parked();
    frames(cx, h, 2);
}

fn type_text(cx: &mut TestAppContext, h: &H, text: &str) {
    cx.update_window(h.handle, |_, window, cx| window.type_text(text, cx))
        .unwrap();
    cx.run_until_parked();
    frame(cx, h);
}

/// Click the field labelled `label` and replace what it holds with `text`, without Enter.
fn type_over(cx: &mut TestAppContext, h: &H, label: &str, text: &str) {
    click(cx, h, label);
    press(cx, h, "secondary-a");
    type_text(cx, h, text);
}

/// [`type_over`], then Enter.
fn type_into(cx: &mut TestAppContext, h: &H, label: &str, text: &str) {
    type_over(cx, h, label, text);
    press(cx, h, "enter");
}

/// What the field labelled `label` holds.
fn value_of(cx: &mut TestAppContext, h: &H, label: &str) -> String {
    frame(cx, h);
    lowest(cx, h, label).value().unwrap_or_default().to_string()
}

/// Open the Search Tool (if none is open), switch it to `mode` with its switch, type `query`
/// into its box and press Enter (the egui `type_query_in`).
fn type_query_in(cx: &mut TestAppContext, h: &H, mode: SearchMode, query: &str) {
    if !has_search_tab(cx, h) {
        run(cx, h, "tool.search", json!({}));
    }
    let tab = search_tab(cx, h);
    if st(cx, h, tab).mode != mode {
        click(cx, h, mode.label());
    }
    type_into(cx, h, QUERY_LABEL, query);
}

fn type_query(cx: &mut TestAppContext, h: &H, query: &str) {
    type_query_in(cx, h, SearchMode::Bible, query);
}

/// The results list's state last frame.
fn list<R>(
    cx: &mut TestAppContext,
    h: &H,
    tab: TabId,
    f: impl FnOnce(&obs_ui_gpui::search_results::ResultsList) -> R,
) -> R {
    let t = tool(cx, h, tab);
    cx.update(|cx| f(&t.read(cx).list))
}

/// The search-hit bands painted last frame.
fn tints() -> Vec<Bounds<Pixels>> {
    obs_ui_gpui::reading::observed::tints()
}

fn tab_titled(cx: &mut TestAppContext, h: &H, title: &str) -> TabId {
    cx.update(|cx| {
        h.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .find(|t| t.title == title)
            .map(|t| t.id)
            .unwrap_or_else(|| panic!("no {title} Tab"))
    })
}

fn current(cx: &mut TestAppContext, h: &H, tab: TabId) -> Option<Verse> {
    cx.update(|cx| {
        h.shell
            .read(cx)
            .session()
            .workspace
            .tab(tab)
            .unwrap()
            .history
            .current()
    })
}

fn tabs_of(cx: &mut TestAppContext, h: &H, resource: &str) -> usize {
    cx.update(|cx| {
        h.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .filter(|t| t.kind == TabKind::Resource(resource.into()))
            .count()
    })
}

fn panel_count(cx: &mut TestAppContext, h: &H) -> usize {
    cx.update(|cx| h.shell.read(cx).session().workspace.panels().count())
}

/// Give the Search Tab the keyboard's focus in the engine (as a click on it does).
fn focus_tab(cx: &mut TestAppContext, h: &H, tab: TabId) {
    cx.update(|cx| {
        h.shell.update(cx, |s, cx| {
            s.session_mut().workspace.focus(tab);
            cx.notify();
        })
    });
    frames(cx, h, 2);
}

fn close(cx: &mut TestAppContext, h: H) {
    cx.update_window(h.handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    drop(h);
}

/// Ports `search_tests.rs::love_thy_neighbour_in_kjv_and_web_draws_highlighted_verse_rows`.
#[gpui_kit::test]
fn love_thy_neighbour_in_kjv_and_web_draws_highlighted_verse_rows(cx: &mut TestAppContext) {
    let h = harness(cx, "phrase", 3);
    run(cx, &h, "tool.search", json!({}));
    // The ★ Bible is chosen (its chip, with ×); add WEB with the picker.
    assert_shows(cx, &h, "Remove KJV");
    click(cx, &h, "+ Bible");
    click(cx, &h, "WEB — WEB (test)");
    type_query(cx, &h, "\"love thy neighbour\"");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    let s = st(cx, &h, tab);
    assert_eq!(s.query, "\"love thy neighbour\"");
    let bibles = cx.update(|cx| s.bibles(&h.shell.read(cx).session().library));
    assert_eq!(bibles, ["kjv", "web"]);
    for text in [
        "3 verses · 3 hits · KJV 3 · WEB 0",
        "Leviticus 19:18",
        "Matthew 5:43",
        "Matthew 22:39",
    ] {
        assert_shows(cx, &h, text);
    }
    let last = list(cx, &h, tab, |l| l.last.clone());
    assert_eq!(last.visible, 0..3);
    assert_eq!(last.placeholders, 0);
    assert_eq!(last.drawn, 3);
    // Highlights under "love thy neighbour" in each of the three rows.
    let hits = tints();
    let row_tops: Vec<f32> = ["Leviticus 19:18", "Matthew 5:43", "Matthew 22:39"]
        .iter()
        .map(|r| f32::from(lowest(cx, &h, r).bounds().origin.y))
        .collect();
    for (i, top) in row_tops.iter().enumerate() {
        let bottom = row_tops.get(i + 1).copied().unwrap_or(f32::MAX);
        let width: f32 = hits
            .iter()
            .filter(|r| f32::from(r.origin.y) > *top && f32::from(r.bottom()) < bottom)
            .map(|r| f32::from(r.size.width))
            .sum();
        assert!(width > 80.0, "row {i}: {width} px of highlight in {hits:?}");
    }
    // The recent queries remember it.
    let recent = cx.update(|cx| {
        h.shell.update(cx, |s, _| {
            s.session_mut().recent_searches(SearchMode::Bible)
        })
    });
    assert_eq!(recent, ["\"love thy neighbour\""]);
    close(cx, h);
}

/// Ports `search_tests.rs::arrows_and_enter_open_hits_and_ctrl_click_opens_a_new_tab`.
#[gpui_kit::test]
fn arrows_and_enter_open_hits_and_ctrl_click_opens_a_new_tab(cx: &mut TestAppContext) {
    let h = harness(cx, "open", 3);
    type_query(cx, &h, "neighbour");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    assert_eq!(st(cx, &h, tab).selected, Some(0), "the first row is chosen");
    // ↓ moves to Matthew 5:43; Enter opens it in a new KJV Tab (no Link set, no KJV Tab).
    press(cx, &h, "down");
    assert_eq!(st(cx, &h, tab).selected, Some(1));
    press(cx, &h, "enter");
    frames(cx, &h, 3);
    let kjv = tab_titled(cx, &h, "KJV");
    let mt5_43 = Verse::new(Book::Matthew, 5, 43);
    assert_eq!(current(cx, &h, kjv), Some(mt5_43));
    // A click on the Romans row moves that same KJV Tab (the most recently active one).
    focus_tab(cx, &h, tab);
    settle(cx, &h);
    click(cx, &h, "Romans 13:10");
    let rom = Verse::new(Book::Romans, 13, 10);
    assert_eq!(current(cx, &h, kjv), Some(rom));
    assert_eq!(tabs_of(cx, &h, "kjv"), 1);
    // Ctrl/Cmd-click always opens a new Tab, split off to the right.
    let panels = panel_count(cx, &h);
    focus_tab(cx, &h, tab);
    settle(cx, &h);
    let at = lowest(cx, &h, "Leviticus 19:18").bounds().center();
    let secondary = cx.update(|cx| Modifiers::secondary_key(cx));
    click_at_with(cx, &h, at, secondary);
    frames(cx, &h, 3);
    assert_eq!(tabs_of(cx, &h, "kjv"), 2);
    assert_eq!(panel_count(cx, &h), panels + 1);
    close(cx, h);
}

/// Ports `search_tests.rs::query_errors_show_inline_under_the_box`.
#[gpui_kit::test]
fn query_errors_show_inline_under_the_box(cx: &mut TestAppContext) {
    let h = harness(cx, "errors", 3);
    type_query(cx, &h, "strong:X1");
    frames(cx, &h, 2);
    assert_shows(
        cx,
        &h,
        "“X1” is not a Strong's number (try G5485 or H1254A)",
    );
    // Notes mode (#64) starts with its own prompt.
    click(cx, &h, "Notes");
    assert_shows(cx, &h, "Search the text of your Notes, then press Enter.");
    close(cx, h);
}

/// Ports `search_tests.rs::search_errors_under_the_box_share_one_style` (#308): sentence case,
/// what was typed in curly quotes once, no backticks.
#[gpui_kit::test]
fn search_errors_under_the_box_share_one_style(cx: &mut TestAppContext) {
    use obs_ui_gpui::search::inline_error_text;
    let h = harness(cx, "error-style", 3);
    type_query(cx, &h, "@aorst");
    frames(cx, &h, 2);
    let morph = "“aorst” is not Morphology (try verb, aorist, imperative, genitive or Qal)";
    assert_shows(cx, &h, morph);
    let tab = search_tab(cx, &h);
    for (params, message) in [
        (
            json!({ "tab": tab.0, "text": "love", "scope": "Foo 3" }),
            "Unknown book “Foo”",
        ),
        (
            json!({ "tab": tab.0, "text": "", "scope": "" }),
            "Type something to search for",
        ),
    ] {
        run(cx, &h, "search.run", params);
        frames(cx, &h, 2);
        assert_shows(cx, &h, message);
    }
    let error = obs_engine::InlineError {
        field: obs_engine::ErrorField::Query,
        message: morph.into(),
        span: Some(0..6),
    };
    assert_eq!(
        inline_error_text(&error, "@aorst"),
        morph,
        "a message that quotes what was typed is not followed by it again"
    );
    let error = obs_engine::InlineError {
        message: "Expected a chapter or verse number".into(),
        span: Some(0..4),
        ..error
    };
    assert_eq!(
        inline_error_text(&error, "Rom:"),
        "Expected a chapter or verse number (“Rom:”)"
    );
    close(cx, h);
}

/// Ports `search_tests.rs::covenant_in_library_mode_draws_commentary_and_dictionary_hits_grouped_by_resource`.
#[gpui_kit::test]
fn covenant_in_library_mode_draws_commentary_and_dictionary_hits_grouped_by_resource(
    cx: &mut TestAppContext,
) {
    let h = library_harness(cx, "library-covenant");
    type_query_in(cx, &h, SearchMode::Library, "covenant");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    let s = st(cx, &h, tab);
    assert_eq!(s.mode, SearchMode::Library);
    assert_eq!(s.query, "covenant");
    // The default scope: every Commentary, Lexicon and Dictionary, as chips (each with ×).
    for text in [
        "Remove Commentaries",
        "Remove Lexicons",
        "Remove Dictionaries",
        "9 paragraphs in 4 Resources (4 searched)",
        "TCC — Test Covenant Commentary · 3 hits",
        "TC2 — Second Test Commentary · 1 hit",
    ] {
        assert_shows(cx, &h, text);
    }
    // Group headers top to bottom in Preferred order, Commentaries first.
    let top = |cx: &mut TestAppContext, t: &str| lowest(cx, &h, t).bounds().origin.y;
    let (tcc, tc2) = (
        top(cx, "TCC — Test Covenant Commentary · 3 hits"),
        top(cx, "TC2 — Second Test Commentary · 1 hit"),
    );
    assert!(tcc < tc2);
    if shows(cx, &h, "TLX — Test Lexicon · 2 hits") {
        assert!(tc2 < top(cx, "TLX — Test Lexicon · 2 hits"));
    }
    let last = list(cx, &h, tab, |l| l.last.clone());
    assert_eq!(last.placeholders, 0, "every row in view drawn");
    assert!(last.drawn >= 4, "{last:?}");
    // A highlight under "covenant" in every row in view.
    let hits = tints();
    let rows = list(cx, &h, tab, |l| l.row_rects.clone());
    for (i, r) in &rows {
        if f32::from(r.bottom()) > f32::from(list(cx, &h, tab, |l| l.bounds.bottom())) {
            continue;
        }
        assert!(
            hits.iter().any(|x| r.contains(&x.center())),
            "row {i} has no highlight"
        );
    }
    // The Dictionary group is further down: ↓ moves through the rows (TCC 3, TC2 1, TLX 2)
    // to its first one, which is scrolled into view with its header.
    for _ in 0..6 {
        press(cx, &h, "down");
    }
    settle(cx, &h);
    assert_eq!(st(cx, &h, tab).selected, Some(6));
    assert_shows(cx, &h, "TBD — Test Bible Dictionary · 3 hits");
    // The picker leaves Lexicons out and the search runs again.
    click(cx, &h, "Choose…");
    click(cx, &h, "All Lexicons");
    settle(cx, &h);
    let r = st(cx, &h, tab).library_results.unwrap();
    let abbrs: Vec<&str> = r.groups.iter().map(|g| g.abbreviation.as_str()).collect();
    assert_eq!(abbrs, ["TCC", "TC2", "TBD"]);
    let recent = cx.update(|cx| {
        h.shell.update(cx, |s, _| {
            s.session_mut().recent_searches(SearchMode::Library)
        })
    });
    assert_eq!(recent, ["covenant"]);
    close(cx, h);
}

/// Ports `search_tests.rs::clicking_a_library_hit_opens_its_unit_scrolled_to_the_paragraph`:
/// the hit's unit opens in its Commentary's Tab at the top of the pane, and again from the
/// Search Tab the same Tab goes there (no second Tab). The paragraph's place inside the unit is
/// checked against the engine's jump in `tests/gpui/text_jumps.rs` (#436).
#[gpui_kit::test]
fn clicking_a_library_hit_opens_its_unit_scrolled_to_the_paragraph(cx: &mut TestAppContext) {
    let h = library_harness(cx, "library-open");
    type_query_in(cx, &h, SearchMode::Library, "furnace");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    let row = list(cx, &h, tab, |l| l.row_rects[0].1);
    click_at(cx, &h, row.center());
    settle(cx, &h);
    let tcc = tab_titled(cx, &h, "TCC");
    let gen15_1 = Verse::new(Book::Genesis, 15, 1);
    assert_eq!(current(cx, &h, tcc), Some(gen15_1));
    // The pane is scrolled into the hit's unit, past its start, to the paragraph with the hit
    // (the engine's NavigateText, #436): the unit's first line is above the view, and the
    // hit's word is drawn in it.
    let hit_unit = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let pane = h.shell.read(cx).pane(tcc).expect("TCC's pane").clone();
            pane.update(cx, |p, _| {
                let height = f32::from(p.bounds().size.height);
                let view = p.view_mut();
                let top = view.top_unit()?;
                let at = view.doc.units[top].text.find("furnace")?;
                let start_in_view = view.text_top(top, 0, height).is_some();
                let word_in_view = view.text_top(top, at, height).is_some();
                Some(!start_in_view && word_in_view)
            })
        })
    };
    assert_eq!(hit_unit(cx), Some(true), "scrolled to the hit's paragraph");
    // Again from the Search Tab: the same TCC Tab goes there (no second Tab).
    focus_tab(cx, &h, tab);
    settle(cx, &h);
    let row = list(cx, &h, tab, |l| l.row_rects[0].1);
    click_at(cx, &h, row.center());
    settle(cx, &h);
    assert_eq!(tabs_of(cx, &h, "tcc"), 1);
    assert_eq!(current(cx, &h, tcc), Some(gen15_1));
    assert_eq!(
        hit_unit(cx),
        Some(true),
        "scrolled to the hit's paragraph again"
    );
    close(cx, h);
}

/// Ports `search_tests.rs::the_first_results_page_draws_within_150_ms_of_arriving` (#19): the
/// search job runs first; the clock starts at the frame that receives its results and stops
/// when every row in view is drawn with its text (no placeholders).
#[gpui_kit::test]
fn the_first_results_page_draws_within_150_ms_of_arriving(cx: &mut TestAppContext) {
    let h = harness(cx, "timing", 400);
    run(cx, &h, "tool.search", json!({}));
    let tab = search_tab(cx, &h);
    cx.update(|cx| {
        h.shell.update(cx, |s, _| {
            s.run(
                "search.run",
                &json!({ "tab": tab.0, "text": "law", "bibles": "psalms" }),
            );
            // The search itself (Inline mode: it runs here, now).
            while s.session().jobs().pump(16) > 0 {}
        })
    });
    let start = Instant::now();
    let mut n = 0;
    let elapsed = loop {
        frame(cx, &h);
        // Snippet pages are jobs too, run as the app's workers would.
        cx.update(|cx| h.shell.update(cx, |s, _| s.session().jobs().pump(16)));
        n += 1;
        let last = list(cx, &h, tab, |l| l.last.clone());
        if last.drawn > 0 && last.placeholders == 0 {
            break start.elapsed();
        }
        assert!(start.elapsed() < Duration::from_secs(10), "never drew");
        std::thread::sleep(Duration::from_micros(500));
    };
    let rows = list(cx, &h, tab, |l| l.last.visible.len());
    eprintln!("first results page: {rows} rows drawn {elapsed:?} after arriving ({n} frames)");
    assert!(rows >= 5, "a page of rows: {rows}");
    assert_eq!(st(cx, &h, tab).results.unwrap().rows.len(), 400);
    assert!(
        elapsed <= Duration::from_millis(150),
        "first page took {elapsed:?}"
    );
    close(cx, h);
}

/// KJV (★, Strong's numbers only) and TGNT (Lemma and Morphology), both with `strong:G26`
/// four times in John and 1 John, and the Test Lexicon; `strong:G26` searched in both, the
/// Search Tab alone in the window (the egui `agape_search`).
fn agape_search(cx: &mut TestAppContext, name: &str) -> (H, TabId) {
    use obs_engine::testing::{greek_agape, kjv_agape, study};
    let h = harness_of(cx, name, &[kjv_agape(), greek_agape(), study::tlx()]);
    run(cx, &h, "tool.search", json!({}));
    click(cx, &h, "+ Bible");
    click(cx, &h, "TGNT — Tagged Greek New Testament (test)");
    type_query(cx, &h, "strong:G26");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    // The Search Tab alone in the window, for room to show the views.
    let others: Vec<TabId> = cx.update(|cx| {
        h.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .filter(|t| t.id != tab)
            .map(|t| t.id)
            .collect()
    });
    for t in others {
        run(cx, &h, "tab.close", json!({ "tab": t.0 }));
    }
    frames(cx, &h, 3);
    assert_shows(cx, &h, "10 verses · 13 hits · KJV 10 · TGNT 3");
    (h, tab)
}

/// Ports `search_tests.rs::strong_g26_grid_shows_john_and_1_john_hottest_and_a_cell_filters_the_verse_list`.
#[gpui_kit::test]
fn strong_g26_grid_shows_john_and_1_john_hottest_and_a_cell_filters_the_verse_list(
    cx: &mut TestAppContext,
) {
    let (h, tab) = agape_search(cx, "grid");
    for view in ["Verses", "Grid", "Chart", "Analysis"] {
        assert_shows(cx, &h, view);
    }
    click(cx, &h, "Grid");
    assert_eq!(st(cx, &h, tab).view, obs_engine::ResultsView::Grid);
    for text in ["John", "Romans", "1 Corinthians", "1 John", "TGNT"] {
        assert_shows(cx, &h, text);
    }
    // John × KJV and 1 John × KJV are the two hottest cells.
    let hottest: Vec<String> = obs_ui_gpui::search_views::observed::cells()
        .into_iter()
        .filter(|(_, heat)| *heat >= 1.0)
        .map(|(l, _)| l)
        .collect();
    assert_eq!(hottest, ["John in KJV: 4", "1 John in KJV: 4"]);
    // Each is drawn on its book's row, under KJV.
    let kjv = lowest(cx, &h, "KJV").bounds().center();
    for (cell, book) in [("John in KJV: 4", "John"), ("1 John in KJV: 4", "1 John")] {
        let c = lowest(cx, &h, cell).bounds().center();
        let row = lowest(cx, &h, book).bounds().center();
        assert!((c.y - row.y).abs() < px(4.0), "{cell} not on {book}'s row");
        assert!((c.x - kjv.x).abs() < px(4.0), "{cell} not under KJV");
    }
    // Click 1 John × KJV: the Verse list shows 1 John's KJV Verses only.
    click(cx, &h, "1 John in KJV: 4");
    settle(cx, &h);
    let s = st(cx, &h, tab);
    assert_eq!(s.view, obs_engine::ResultsView::Verses);
    assert_eq!(s.row_count(), 4);
    for text in [
        "Remove Only 1 John · KJV",
        "4 verses · 4 hits · KJV 4 · TGNT 0",
        "1 John 4:7",
        "1 John 4:8",
        "1 John 4:16",
        "1 John 4:18",
    ] {
        assert_shows(cx, &h, text);
    }
    assert!(!shows(cx, &h, "John 13:35"));
    assert_eq!(list(cx, &h, tab, |l| l.last.visible.clone()), 0..4);
    // × on the chip shows every result again.
    click(cx, &h, "Remove Only 1 John · KJV");
    settle(cx, &h);
    assert_eq!(st(cx, &h, tab).row_count(), 10);
    assert_shows(cx, &h, "John 13:35");
    close(cx, h);
}

/// #499's review (B3): a search with hits in every book (one Verse in each, "love") builds
/// every Grid book row and every Chart bar, in view or out, as egui's (each a Tab stop and an
/// accessible control): Revelation's, below the view, too.
#[gpui_kit::test]
fn the_grid_and_chart_of_every_book_build_every_row_in_view_or_out(cx: &mut TestAppContext) {
    use obs_engine::testing::bibles::bible;
    let verses: Vec<(Verse, &str)> = obs_scripture::Book::ALL
        .iter()
        .map(|b| (Verse::new(*b, 1, 1), "And the love of God was there."))
        .collect();
    let h = harness_of(cx, "every-book", &[bible("kjv", "KJV", &verses, None, &[])]);
    run(cx, &h, "tool.search", json!({}));
    type_query(cx, &h, "love");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    let others: Vec<TabId> = cx.update(|cx| {
        h.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .filter(|t| t.id != tab)
            .map(|t| t.id)
            .collect()
    });
    for t in others {
        run(cx, &h, "tab.close", json!({ "tab": t.0 }));
    }
    frames(cx, &h, 3);
    let built = |cx: &mut TestAppContext, suffix: &str| {
        labels(cx, &h)
            .into_iter()
            .filter(|l| l.ends_with(suffix))
            .collect::<Vec<_>>()
    };
    click(cx, &h, "Grid");
    settle(cx, &h);
    assert_eq!(obs_ui_gpui::search_views::observed::cells().len(), 66);
    let cells = built(cx, " in KJV: 1");
    assert_eq!(cells.len(), 66, "{cells:?}");
    // Revelation's row, below the view, is built too.
    let revelation = cx
        .update_window(h.handle, |_, window, _| {
            window
                .elements()
                .into_iter()
                .find(|e| e.label() == Some("Revelation in KJV: 1"))
                .map(|e| e.visible())
        })
        .unwrap();
    assert_eq!(revelation, Some(false));
    click(cx, &h, "Chart");
    settle(cx, &h);
    assert_eq!(obs_ui_gpui::search_views::observed::bars().len(), 66);
    let bars = built(cx, ": 1");
    assert_eq!(bars.len(), 66, "{bars:?}");
    close(cx, h);
}

/// Ports `search_tests.rs::chart_bars_by_book_and_by_chapter_and_a_bar_filters_the_verse_list`.
#[gpui_kit::test]
fn chart_bars_by_book_and_by_chapter_and_a_bar_filters_the_verse_list(cx: &mut TestAppContext) {
    let (h, tab) = agape_search(cx, "chart");
    click(cx, &h, "Chart");
    for text in [
        "By book",
        "John: 4",
        "Romans: 1",
        "1 Corinthians: 1",
        "1 John: 4",
    ] {
        assert_shows(cx, &h, text);
    }
    // The bars: John and 1 John (4 Verses each) four times Romans'.
    let bars = obs_ui_gpui::search_views::observed::bars();
    assert_eq!(bars.len(), 4, "{bars:?}");
    let w: Vec<f32> = bars.iter().map(|(_, w)| *w).collect();
    assert!(
        (w[0] - w[3]).abs() < 0.5 && (w[0] - 4.0 * w[1]).abs() < 1.0,
        "{w:?}"
    );
    // Chapters of John: 21 bars, three of them with Verses.
    run(
        cx,
        &h,
        "search.chart",
        json!({ "tab": tab.0, "value": "John" }),
    );
    frames(cx, &h, 3);
    assert_shows(cx, &h, "Chart chapters of");
    let bars = obs_ui_gpui::search_views::observed::bars();
    assert_eq!(bars.len(), 21);
    assert_eq!(bars.iter().filter(|(_, w)| *w > 0.5).count(), 3);
    assert!(labels(cx, &h).iter().any(|l| l == "John 21: 0"));
    click(cx, &h, "John 15: 2");
    settle(cx, &h);
    let s = st(cx, &h, tab);
    assert_eq!(s.view, obs_engine::ResultsView::Verses);
    assert_shows(cx, &h, "Remove Only John 15");
    assert_shows(cx, &h, "John 15:9");
    assert_shows(cx, &h, "John 15:13");
    assert!(!shows(cx, &h, "John 13:35"));
    close(cx, h);
}

/// #499: the Grid's books and cells and the Chart's bars (lighter than a Button since #499,
/// but a cell or bar with no Verses) are Buttons named as before, Tab stops in the order they
/// are drawn, a cell with no Verses disabled and passed over; Enter or Space on one filters the
/// Verses as a click does.
#[gpui_kit::test]
fn the_grid_cells_and_chart_bars_are_tab_stops_that_enter_and_space_press(cx: &mut TestAppContext) {
    let (h, tab) = agape_search(cx, "grid-keys");
    let focused = |cx: &mut TestAppContext| {
        frame(cx, &h);
        (elements(cx, &h).into_iter())
            .filter(|e| e.focused() == Some(true) && e.role() == Some(gpui_kit::Role::Button))
            .find_map(|e| e.label().map(str::to_string))
    };
    let count_of = |label: &str| {
        (obs_ui_gpui::search_views::observed::cells().into_iter())
            .find(|(l, _)| l.starts_with(label))
            .map(|(l, _)| l)
            .unwrap_or_else(|| panic!("no cell {label}"))
    };
    for key in ["enter", "space"] {
        click(cx, &h, "Grid");
        settle(cx, &h);
        // Romans' row: its book, its KJV cell, then its TGNT cell, disabled with no Verses:
        // Tab passes over it to the next row's book.
        assert_eq!(count_of("Romans in TGNT: "), "Romans in TGNT: 0");
        assert_eq!(
            button_named(cx, &h, "Romans in TGNT: 0").disabled(),
            Some(true)
        );
        tab_to(cx, &h, "Romans");
        press(cx, &h, "tab");
        assert_eq!(focused(cx).as_deref(), Some("Romans in KJV: 1"));
        press(cx, &h, "tab");
        assert_eq!(focused(cx).as_deref(), Some("1 Corinthians"));
        press(cx, &h, "shift-tab");
        assert_eq!(focused(cx).as_deref(), Some("Romans in KJV: 1"));
        press(cx, &h, key);
        settle(cx, &h);
        let s = st(cx, &h, tab);
        assert_eq!(s.view, obs_engine::ResultsView::Verses);
        assert_shows(cx, &h, "Remove Only Romans · KJV");
        click(cx, &h, "Remove Only Romans · KJV");
        settle(cx, &h);
        // A Chart bar.
        click(cx, &h, "Chart");
        settle(cx, &h);
        tab_to(cx, &h, "John: 4");
        press(cx, &h, key);
        settle(cx, &h);
        assert_eq!(st(cx, &h, tab).view, obs_engine::ResultsView::Verses);
        assert_shows(cx, &h, "Remove Only John");
        click(cx, &h, "Remove Only John");
        settle(cx, &h);
    }
    close(cx, h);
}

/// The Search Tab's results with only the hits `keep` keeps, as a search run again finding
/// fewer would show them (no Results filter, so the list's results are all of them).
fn keep_hits(
    cx: &mut TestAppContext,
    h: &H,
    tab: TabId,
    keep: impl Fn(&obs_engine::VerseRow, &obs_engine::RowHit) -> bool,
) {
    cx.update(|cx| {
        h.shell.update(cx, |s, cx| {
            let st = &mut s.session_mut().workspace.tab_mut(tab).unwrap().search;
            let mut results = (**st.results.as_ref().expect("results")).clone();
            for row in &mut results.rows {
                let all = std::mem::take(&mut row.hits);
                let kept = all.iter().filter(|hit| keep(row, hit)).cloned().collect();
                row.hits = kept;
            }
            results.rows.retain(|row| !row.hits.is_empty());
            st.results = Some(std::sync::Arc::new(results));
            cx.notify();
        })
    });
    frames(cx, h, 3);
}

/// The #501 review's P2 (#502): a Grid cell that has the keyboard keeps it when its count
/// drops to 0 (a search run again), as egui's cell, which takes the keyboard whatever its
/// count, does; Tab and Shift+Tab then go on from it, passing over it.
#[gpui_kit::test]
fn a_focused_grid_cell_keeps_the_keyboard_when_its_count_drops_to_0(cx: &mut TestAppContext) {
    let (h, tab) = agape_search(cx, "grid-cell-to-0");
    click(cx, &h, "Grid");
    settle(cx, &h);
    tab_to(cx, &h, "John in TGNT: 1");
    let tgnt = (st(cx, &h, tab).all_results().unwrap().bibles.iter())
        .position(|b| b.abbreviation == "TGNT")
        .unwrap();
    keep_hits(cx, &h, tab, |row, hit| {
        hit.bible != tgnt || row.position().map(|v| v.book) != Some(Book::John)
    });
    let cell = button_named(cx, &h, "John in TGNT: 0");
    assert_eq!(cell.disabled(), Some(true));
    assert_eq!(cell.focused(), Some(true), "the cell let the keyboard go");
    frames(cx, &h, 3);
    assert_eq!(focused_label(cx, &h).as_deref(), Some("John in TGNT: 0"));
    press(cx, &h, "tab");
    assert_eq!(focused_label(cx, &h).as_deref(), Some("Romans"));
    press(cx, &h, "shift-tab");
    assert_eq!(focused_label(cx, &h).as_deref(), Some("John in KJV: 4"));
    close(cx, h);
}

/// A Chart bar that has the keyboard lets it go when its count drops to 0 (a search run
/// again), as egui's does: egui's bar with no Verses only senses the pointer, so it takes no
/// keyboard (#502).
#[gpui_kit::test]
fn a_focused_chart_bar_lets_the_keyboard_go_when_its_count_drops_to_0(cx: &mut TestAppContext) {
    let (h, tab) = agape_search(cx, "chart-bar-to-0");
    click(cx, &h, "Chart");
    settle(cx, &h);
    run(
        cx,
        &h,
        "search.chart",
        json!({ "tab": tab.0, "value": Book::John.osis() }),
    );
    let bar = |cx: &mut TestAppContext, chapter: &str| {
        frame(cx, &h);
        (obs_ui_gpui::search_views::observed::bars().into_iter())
            .map(|(l, _)| l)
            .find(|l| l.ends_with(chapter))
            .unwrap_or_else(|| panic!("no bar for chapter {chapter}"))
    };
    let fifteen = format!("{}: 2", bar(cx, " 15"));
    tab_to(cx, &h, &fifteen);
    keep_hits(cx, &h, tab, |row, _| {
        row.position().map(|v| (v.book, v.chapter)) != Some((Book::John, 15))
    });
    let emptied = format!("{}: 0", bar(cx, " 15"));
    let bar = button_named(cx, &h, &emptied);
    assert_eq!(bar.disabled(), Some(true));
    assert_ne!(bar.focused(), Some(true));
    frames(cx, &h, 3);
    assert_eq!(focused_label(cx, &h), None);
    close(cx, h);
}

/// Ports `search_tests.rs::analysis_table_sorts_by_each_column_header_and_opens_a_row`.
#[gpui_kit::test]
fn analysis_table_sorts_by_each_column_header_and_opens_a_row(cx: &mut TestAppContext) {
    let (h, tab) = agape_search(cx, "analysis");
    click(cx, &h, "Analysis");
    settle(cx, &h);
    frames(cx, &h, 20);
    for text in [
        "17 matched words",
        "Export CSV…",
        "Reference, sorted ascending",
        "Bible",
        "Word",
        "Lemma",
        "Morphology",
        "Context",
    ] {
        assert_shows(cx, &h, text);
    }
    let rows: Vec<String> = labels(cx, &h)
        .into_iter()
        .filter(|l| l.starts_with("John 13:35 "))
        .collect();
    assert!(!rows.is_empty(), "{:?}", labels(cx, &h));
    assert!(
        labels(cx, &h)
            .iter()
            .any(|l| l.ends_with("noun, acc. fem. sing.")),
        "{:?}",
        labels(cx, &h)
    );
    // The words, Lemmas and Context are Resource text, drawn by the text pipeline.
    assert!(
        !obs_ui_gpui::reading::observed::snippets().is_empty(),
        "no Resource text"
    );
    let sort = |cx: &mut TestAppContext| st(cx, &h, tab).analysis_sort;
    assert_eq!(sort(cx), obs_engine::AnalysisSort::default());
    for column in obs_engine::AnalysisColumn::ALL {
        let label = |cx: &mut TestAppContext| {
            let s = sort(cx);
            match (s.column == column).then_some(s.descending) {
                Some(false) => format!("{}, sorted ascending", column.label()),
                Some(true) => format!("{}, sorted descending", column.label()),
                None => column.label().to_string(),
            }
        };
        // Click the header: ascending (Reference, already ascending, turns round) …
        let l = label(cx);
        click(cx, &h, &l);
        frames(cx, &h, 2);
        let reference = column == obs_engine::AnalysisColumn::Reference;
        assert_eq!(sort(cx).column, column);
        assert_eq!(sort(cx).descending, reference, "{column:?}");
        // … and again: the other way.
        let l = label(cx);
        click(cx, &h, &l);
        frames(cx, &h, 2);
        assert_eq!(sort(cx).column, column);
        assert_eq!(sort(cx).descending, !reference, "{column:?}");
    }
    // Morphology in plain English, descending: nominative rows above dative above
    // accusative. No raw code is drawn in the table.
    click(cx, &h, "Morphology");
    frames(cx, &h, 2);
    click(cx, &h, "Morphology, sorted ascending");
    frames(cx, &h, 2);
    assert!(sort(cx).descending);
    let row_top = |cx: &mut TestAppContext, morph: &str| {
        elements(cx, &h)
            .into_iter()
            .filter(|e| {
                e.label().is_some_and(|l| l.ends_with(morph))
                    && e.role() == Some(gpui_kit::Role::Button)
            })
            .map(|e| e.bounds().origin.y)
            .next()
            .unwrap_or_else(|| panic!("no row of {morph}"))
    };
    let (nom, dat, acc) = (
        row_top(cx, "noun, nom. fem. sing."),
        row_top(cx, "noun, dat. fem. sing."),
        row_top(cx, "noun, acc. fem. sing."),
    );
    assert!(nom < dat && dat < acc);
    for code in ["N-NSF", "N-DSF", "N-ASF"] {
        assert!(
            !labels(cx, &h).iter().any(|l| l.contains(code)),
            "raw {code} drawn"
        );
    }
    // Resting on the Morphology cell shows the code as the Bible tags it.
    let cell = lowest(cx, &h, "noun, dat. fem. sing.").bounds().center();
    cx.update_window(h.handle, |_, window, cx| window.pointer_move(cell, cx))
        .unwrap();
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    frame(cx, &h);
    assert!(
        labels(cx, &h)
            .iter()
            .any(|t| t.contains("Morphology code: N-DSF")),
        "no code tooltip: {:?}",
        labels(cx, &h)
    );
    // Clicking a row opens its Verse.
    let dative = elements(cx, &h)
        .into_iter()
        .find(|e| {
            e.label()
                .is_some_and(|l| l.ends_with("noun, dat. fem. sing."))
        })
        .unwrap()
        .bounds();
    // On the row's Reference cell, left of its Resource text.
    let at = point(dative.origin.x + px(20.0), dative.center().y);
    click_at(cx, &h, at);
    frames(cx, &h, 3);
    let tgnt = tab_titled(cx, &h, "TGNT");
    assert_eq!(
        current(cx, &h, tgnt),
        Some(Verse::new(Book::FirstJohn, 4, 16))
    );
    close(cx, h);
}

/// Only the frames GPUI itself schedules (no forced redraw, unlike [`frames`]): a window an
/// event or a notify made dirty is drawn as effects flush, and the frames views asked for
/// (`request_animation_frame`) are delivered one at a time until none is asked for. Workers
/// (snippet layouts) get time to answer between frames.
fn scheduled_frames(cx: &mut TestAppContext, h: &H) {
    for _ in 0..400 {
        cx.run_until_parked();
        let asked = cx
            .update_window(h.handle, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        cx.run_until_parked();
        if asked == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the window kept asking for frames");
}

/// The Analysis table's Resource text (Word, Lemma, Context) fills in with only the frames
/// GPUI schedules, when the table first shows and when a scroll brings new rows into view: a
/// cell still being laid out asks for the next frame (#394 review B1; the egui
/// `table_cell_text` asks for a repaint at its placeholder).
#[gpui_kit::test]
fn analysis_cells_fill_in_without_input(cx: &mut TestAppContext) {
    use obs_ui_gpui::search_views::observed::analysis_placeholders;
    let (h, tab) = agape_search(cx, "analysis-unprompted");
    // Switch to Analysis and build the table, drawing nothing yet.
    cx.update(|cx| {
        h.shell.update(cx, |s, _| {
            let view = json!({ "tab": tab.0, "value": "analysis" });
            assert!(s.run("search.view", &view).is_some());
        })
    });
    for _ in 0..2000 {
        cx.update(|cx| {
            h.shell.update(cx, |s, _| {
                s.session().jobs().pump(16);
                s.session_mut().poll_imports();
            })
        });
        if st(cx, &h, tab).analysis.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(st(cx, &h, tab).analysis.is_some(), "no Analysis table");
    cx.update(|cx| h.shell.update(cx, |_, cx| cx.notify()));
    scheduled_frames(cx, &h);
    assert_shows(cx, &h, "Analysis");
    assert_eq!(analysis_placeholders(), 0, "cells left as placeholders");
    // The wheel over the table brings rows not yet laid out into view: one event, then only
    // what GPUI schedules.
    let table = lowest(cx, &h, "Analysis").bounds();
    let drawn_before = obs_ui_gpui::reading::observed::snippets();
    let at = table.center();
    cx.update_window(h.handle, |_, window, cx| {
        window.dispatch_event(
            gpui_kit::InputEvent::to_platform_input(gpui_kit::ScrollEvent {
                position: at,
                delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(-2000.0))),
                modifiers: Modifiers::default(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: Default::default(),
            }),
            cx,
        );
    })
    .unwrap();
    scheduled_frames(cx, &h);
    let drawn = obs_ui_gpui::reading::observed::snippets();
    assert_ne!(drawn, drawn_before, "the wheel did not scroll the table");
    assert_eq!(
        analysis_placeholders(),
        0,
        "cells scrolled into view left as placeholders; drawn: {drawn:?}"
    );
    close(cx, h);
}

/// Ports `search_tests.rs::the_morphology_chooser_builds_the_query_and_searches_it` (#145):
/// `@verb aorist imperative` from plain-English menus, searched, finding what the same
/// criteria typed find; added after a Strong's number it describes that word.
#[gpui_kit::test]
fn the_morphology_chooser_builds_the_query_and_searches_it(cx: &mut TestAppContext) {
    let h = harness_of(cx, "morph-chooser", &[obs_engine::testing::tagnt_romans()]);
    run(cx, &h, "tool.search", json!({}));
    let tab = search_tab(cx, &h);
    click(cx, &h, "Morphology…");
    assert_shows(cx, &h, "Choose a part of speech, tense, case …");
    for (category, value) in [
        ("Part of speech", "verb"),
        ("Tense", "aorist"),
        ("Mood", "imperative"),
    ] {
        click(cx, &h, &format!("{category}: Any"));
        click(cx, &h, value);
    }
    assert_shows(cx, &h, "@verb aorist imperative");
    click(cx, &h, "Add and search");
    settle(cx, &h);
    let s = st(cx, &h, tab);
    assert_eq!(s.query, "@verb aorist imperative");
    let refs = |s: &SearchTab| {
        let r = s.results.clone().expect("results");
        r.rows
            .iter()
            .map(|row| r.row_reference(row))
            .collect::<Vec<_>>()
    };
    let chosen = refs(&s);
    assert_eq!(
        chosen,
        ["John 15:9", "Romans 6:13", "Romans 13:14", "Romans 16:16"]
    );
    assert_shows(cx, &h, "4 verses · TAGNT 4");
    // The same criteria typed another way.
    run(
        cx,
        &h,
        "search.run",
        json!({ "tab": tab.0, "text": "@imperative aorist verb" }),
    );
    settle(cx, &h);
    assert_eq!(refs(&st(cx, &h, tab)), chosen);
    // After a Strong's number, the chooser's criteria describe that word.
    run(
        cx,
        &h,
        "search.run",
        json!({ "tab": tab.0, "text": "G3936" }),
    );
    settle(cx, &h);
    click(cx, &h, "Tense: aorist");
    click(cx, &h, "present");
    click(cx, &h, "Add to query");
    assert_eq!(
        value_of(cx, &h, QUERY_LABEL),
        "G3936 @verb present imperative"
    );
    click(cx, &h, "Search");
    settle(cx, &h);
    let s = st(cx, &h, tab);
    assert_eq!(s.query, "G3936 @verb present imperative");
    assert_eq!(refs(&s), ["Romans 6:13"]);
    close(cx, h);
}

/// The button with accessible name `label` (not a menu of the same name).
fn button_named(cx: &mut TestAppContext, h: &H, label: &str) -> ElementSnapshot {
    frame(cx, h);
    all(cx, h, label)
        .into_iter()
        .find(|e| e.role() == Some(gpui_kit::Role::Button))
        .unwrap_or_else(|| panic!("no {label:?} button: {:?}", labels(cx, h)))
}

/// Whether a menu named `label` shows.
fn menu_shows(cx: &mut TestAppContext, h: &H, label: &str) -> bool {
    frame(cx, h);
    all(cx, h, label)
        .iter()
        .any(|e| e.role() == Some(gpui_kit::Role::Menu))
}

/// A click on an open drop-down's own button closes it, as a second click on an egui menu
/// button does (#394 review B2): the press closes it as a press outside it, and the click
/// does not open it again.
#[gpui_kit::test]
fn a_second_click_on_a_drop_downs_button_closes_it(cx: &mut TestAppContext) {
    let h = harness(cx, "popup-toggle", 3);
    run(cx, &h, "tool.search", json!({}));
    let recent = button_named(cx, &h, "Recent").bounds().center();
    click_at(cx, &h, recent);
    assert!(
        menu_shows(cx, &h, "Recent searches"),
        "{:?}",
        labels(cx, &h)
    );
    click_at(cx, &h, recent);
    assert!(
        !menu_shows(cx, &h, "Recent searches"),
        "Recent opened again"
    );
    // And one of the Morphology chooser's menus.
    click(cx, &h, "Morphology…");
    let category = obs_engine::MorphCategory::PartOfSpeech.label();
    let opener = button_named(cx, &h, &format!("{category}: Any"))
        .bounds()
        .center();
    click_at(cx, &h, opener);
    assert!(menu_shows(cx, &h, category), "{:?}", labels(cx, &h));
    click_at(cx, &h, opener);
    assert!(!menu_shows(cx, &h, category), "{category} opened again");
    close(cx, h);
}

/// A screen reader hears what the Morphology and Notebook menus' buttons have chosen, not
/// only what they choose, and which result row is chosen (#394 review N6).
#[gpui_kit::test]
fn drop_down_buttons_name_their_value_and_the_chosen_row_is_selected(cx: &mut TestAppContext) {
    let h = harness(cx, "named-values", 3);
    type_query(cx, &h, "neighbour");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    // The chosen row's hits are selected; the others are not.
    press(cx, &h, "down");
    let chosen = st(cx, &h, tab).selected.expect("a row chosen");
    let (first, _) = list(cx, &h, tab, |l| l.row_rects[chosen]);
    assert_eq!(first, chosen);
    let items: Vec<ElementSnapshot> = elements(cx, &h)
        .into_iter()
        .filter(|e| e.role() == Some(gpui_kit::Role::ListItem))
        .collect();
    let row = list(cx, &h, tab, |l| l.row_rects[chosen].1);
    assert!(!items.is_empty());
    for item in &items {
        let inside = row.contains(&item.bounds().center());
        assert_eq!(item.selected(), Some(inside), "{:?}", item.label());
    }
    // The Morphology chooser's menus: "Part of speech: Any", then the value chosen.
    click(cx, &h, "Morphology…");
    assert_shows(cx, &h, "Part of speech: Any");
    click(cx, &h, "Part of speech: Any");
    click(cx, &h, "verb");
    assert_shows(cx, &h, "Part of speech: verb");
    // Notes mode's Notebook menu.
    run(cx, &h, "notebook.create", json!({ "name": "Sermons" }));
    click(cx, &h, "Notes");
    assert_shows(cx, &h, "Notebook: All Notebooks");
    click(cx, &h, "Notebook: All Notebooks");
    click(cx, &h, "Sermons");
    assert_shows(cx, &h, "Notebook: Sermons");
    close(cx, h);
}

/// The controls and items drawn (visible) in the last frame that a screen reader would find
/// with no name: buttons, list items, cells, switches and fields with an empty label.
fn unnamed(cx: &mut TestAppContext, h: &H) -> Vec<String> {
    use gpui_kit::Role;
    frame(cx, h);
    elements(cx, h)
        .into_iter()
        .filter(|e| e.visible())
        .filter(|e| {
            matches!(
                e.role(),
                Some(
                    Role::Button
                        | Role::ListItem
                        | Role::Cell
                        | Role::CheckBox
                        | Role::Switch
                        | Role::TextInput
                        | Role::MenuItem
                        | Role::Tab
                        | Role::Link
                )
            )
        })
        .filter(|e| e.label().is_none_or(|l| l.trim().is_empty()))
        .map(|e| format!("{:?} at {:?} {:?}", e.role(), e.bounds(), e.path()))
        .collect()
}

/// The egui `a11y_audit_tests` unnamed-node audit over the Search Tab (#394 review N2): no
/// control or item drawn without a name, in the Verse list, the Grid, Chart and Analysis
/// views, and Library and Notes modes.
#[gpui_kit::test]
fn every_search_control_and_item_has_a_name(cx: &mut TestAppContext) {
    let (h, tab) = agape_search(cx, "unnamed");
    let mut found: Vec<String> = Vec::new();
    let mut audit = |cx: &mut TestAppContext, state: &str| {
        found.extend(unnamed(cx, &h).into_iter().map(|n| format!("{state}: {n}")));
    };
    audit(cx, "the Verse list");
    for view in ["grid", "chart", "analysis"] {
        run(
            cx,
            &h,
            "search.view",
            json!({ "tab": tab.0, "value": view }),
        );
        settle(cx, &h);
        audit(cx, view);
    }
    for mode in ["library", "notes"] {
        run(
            cx,
            &h,
            "search.mode",
            json!({ "tab": tab.0, "value": mode }),
        );
        run(
            cx,
            &h,
            "search.run",
            json!({ "tab": tab.0, "text": "love" }),
        );
        settle(cx, &h);
        assert_eq!(st(cx, &h, tab).mode.id(), mode);
        audit(cx, mode);
    }
    assert!(found.is_empty(), "unnamed:\n{}", found.join("\n"));
    close(cx, h);
}

/// Ports `search_tests.rs::the_word_forms_toggle_reruns_the_search_with_every_form` (#180).
#[gpui_kit::test]
fn the_word_forms_toggle_reruns_the_search_with_every_form(cx: &mut TestAppContext) {
    let h = harness(cx, "word-forms", 3);
    type_query(cx, &h, "work");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    let forms = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            h.shell
                .update(cx, |s, _| s.session_mut().search_word_forms())
        })
    };
    assert!(!forms(cx));
    assert_shows(cx, &h, "0 verses · KJV 0");
    click(cx, &h, WORD_FORMS);
    settle(cx, &h);
    assert!(forms(cx));
    let r = st(cx, &h, tab).results.unwrap();
    assert_eq!(r.rows.len(), 1);
    assert_shows(cx, &h, "1 verse · KJV 1");
    assert_shows(cx, &h, "Romans 13:10");
    let snippet = st(cx, &h, tab).snippet(0, 0).unwrap().clone();
    let marked: Vec<&str> = snippet
        .highlights
        .iter()
        .map(|r| &snippet.text[r.clone()])
        .collect();
    assert_eq!(marked, ["worketh"]);
    assert!(!tints().is_empty());
    // A proximity search with it on: "worketh no ill to his neighbour".
    run(
        cx,
        &h,
        "search.run",
        json!({ "tab": tab.0, "text": "work NEAR/5 neighbour" }),
    );
    settle(cx, &h);
    assert_shows(cx, &h, "Romans 13:10");
    // Off again: back to the word as typed.
    run(
        cx,
        &h,
        "search.run",
        json!({ "tab": tab.0, "text": "work" }),
    );
    settle(cx, &h);
    click(cx, &h, WORD_FORMS);
    settle(cx, &h);
    assert!(!forms(cx));
    assert_shows(cx, &h, "0 verses · KJV 0");
    close(cx, h);
}

// ------------------------------------------------------------------------------------------
// Saved searches and the Search history (#179): the egui `saved_searches_tests.rs`.

/// A library of `grk`, a Strong's-tagged Bible with G26 (ἀγάπη) in two Old Testament Verses
/// and three New Testament ones, and WEB, in the folder `root`.
fn saved_folder(name: &str) -> PathBuf {
    use obs_engine::testing::bibles::{bible, v, write_library};
    let root = scratch(&format!("saved-{name}"));
    let grk = obs_engine::testing::tagged_bible(
        "grk",
        "Greek-tagged test Bible",
        "GRK",
        "en",
        &[
            (
                v(Book::SongOfSongs, 2, 4),
                "and his banner over me was love{G26}.",
            ),
            (
                v(Book::Jeremiah, 31, 3),
                "I have loved thee with an everlasting love{G26}.",
            ),
            (
                v(Book::John, 15, 13),
                "Greater love{G26} hath no man than this.",
            ),
            (
                v(Book::Romans, 5, 5),
                "because the love{G26} of God is shed abroad in our hearts.",
            ),
            (v(Book::FirstJohn, 4, 8), "for God is love{G26}."),
        ],
    );
    let web = bible(
        "web",
        "WEB",
        &[
            (v(Book::John, 15, 13), "Greater love has no one than this."),
            (v(Book::FirstJohn, 4, 8), "for God is love."),
        ],
        None,
        &[],
    );
    write_library(&root.join("library"), &[grk, web]);
    root
}

/// Launch on the folder's User database (restoring the Last session) with its library, and
/// the Search Tool alone in the window (the egui `launch`). The folder is not removed when the
/// returned window closes: [`relaunch`] opens it again.
fn launch(cx: &mut TestAppContext, root: &Path) -> H {
    obs_store::clock::fix(Some(support::NOW_MS));
    let mut s = Session::new(JobMode::Inline);
    let (store, _) = obs_store::UserStore::open(&root.join("user.db")).unwrap();
    s.attach_user(Box::new(store));
    s.library = Library::new();
    assert!(s.library.scan(&root.join("library")).is_empty());
    s.library
        .set_preferred_order(["grk", "web"].map(String::from).to_vec());
    let h = open_window(cx, s, root.to_path_buf());
    cx.update(|cx| {
        h.shell.update(cx, |shell, _| {
            shell.restore_at_launch();
            let s = shell.session_mut();
            // As the app does once the library is read.
            s.remember_resource_names();
            s.set_search_cache_dir(root.join("cache"));
            s.refresh_search_indexes();
        })
    });
    frames(cx, &h, 2);
    let others: Vec<TabId> = cx.update(|cx| {
        h.shell
            .read(cx)
            .session()
            .workspace
            .tabs()
            .filter(|t| t.kind != TabKind::Tool(Tool::Search))
            .map(|t| t.id)
            .collect()
    });
    for t in others {
        run(cx, &h, "tab.close", json!({ "tab": t.0 }));
    }
    if !has_search_tab(cx, &h) {
        run(cx, &h, "tool.search", json!({}));
    }
    settle(cx, &h);
    h
}

/// Close the window, keeping its folder for the next launch.
fn quit(cx: &mut TestAppContext, h: H) -> PathBuf {
    let root = h.root.clone();
    cx.update_window(h.handle, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    std::mem::forget(h);
    root
}

/// The Verse list's references.
fn rows(cx: &mut TestAppContext, h: &H, tab: TabId) -> Vec<String> {
    let r = st(cx, h, tab).results.expect("results");
    r.rows.iter().map(|row| r.row_reference(row)).collect()
}

/// Ports `saved_searches_tests.rs::agape_in_nt_saved_then_run_from_the_sidebar_after_a_restart_gives_the_same_results`.
#[gpui_kit::test]
fn agape_in_nt_saved_then_run_from_the_sidebar_after_a_restart_gives_the_same_results(
    cx: &mut TestAppContext,
) {
    let root = saved_folder("agape");
    let h = launch(cx, &root);
    let tab = search_tab(cx, &h);
    // A wide Search Tab shows its sidebar by itself.
    assert_shows(cx, &h, "SAVED SEARCHES");
    assert_shows(cx, &h, "Searches you run are listed here.");
    type_into(cx, &h, SCOPE_LABEL, "New Testament");
    type_into(cx, &h, QUERY_LABEL, "strong:G26");
    settle(cx, &h);
    let before = rows(cx, &h, tab);
    assert_eq!(before, ["John 15:13", "Romans 5:5", "1 John 4:8"]);
    // The history row is the search with its scope.
    assert_shows(cx, &h, "strong:G26 · Bible · New Testament");
    // Save… offers the query as the name; it is typed over.
    click(cx, &h, "Save…");
    assert_eq!(
        value_of(cx, &h, obs_ui_gpui::search::SAVE_NAME_LABEL),
        "strong:G26"
    );
    type_into(cx, &h, obs_ui_gpui::search::SAVE_NAME_LABEL, "agape in NT");
    settle(cx, &h);
    let names: Vec<String> = cx.update(|cx| {
        (h.shell.read(cx).session().saved_searches().iter())
            .map(|n| n.name.clone())
            .collect()
    });
    assert_eq!(names, ["agape in NT"]);
    assert_shows(cx, &h, "agape in NT");
    // Something else, then quit.
    run(
        cx,
        &h,
        "search.run",
        json!({ "tab": tab.0, "text": "banner", "scope": "" }),
    );
    settle(cx, &h);
    cx.update(|cx| {
        h.shell
            .update(cx, |s, _| s.session_mut().save_last_session().unwrap())
    });
    let root = quit(cx, h);

    let h = launch(cx, &root);
    let tab = search_tab(cx, &h);
    click(cx, &h, "agape in NT");
    settle(cx, &h);
    let s = st(cx, &h, tab);
    assert_eq!(
        (s.mode, s.query.as_str(), s.scope.as_str()),
        (SearchMode::Bible, "strong:G26", "New Testament")
    );
    assert_eq!(
        rows(cx, &h, tab),
        before,
        "the same results after the restart"
    );
    assert_shows(cx, &h, "3 verses · GRK 3");
    close(cx, h);
}

/// Ports `saved_searches_tests.rs::history_rows_rerun_their_search_and_clear_empties_the_history`.
#[gpui_kit::test]
fn history_rows_rerun_their_search_and_clear_empties_the_history(cx: &mut TestAppContext) {
    let root = saved_folder("history");
    let h = launch(cx, &root);
    let tab = search_tab(cx, &h);
    for (text, scope) in [("love", "John"), ("banner", ""), ("strong:G26", "OT")] {
        run(
            cx,
            &h,
            "search.run",
            json!({ "tab": tab.0, "text": text, "scope": scope }),
        );
        settle(cx, &h);
    }
    let listed = [
        "strong:G26 · Bible · OT",
        "banner · Bible · Whole Bible",
        "love · Bible · John",
    ];
    let tops: Vec<Pixels> = listed
        .iter()
        .map(|t| lowest(cx, &h, t).bounds().origin.y)
        .collect();
    assert!(tops.is_sorted(), "newest first: {tops:?}");
    click(cx, &h, "love · Bible · John");
    settle(cx, &h);
    let s = st(cx, &h, tab);
    assert_eq!((s.query.as_str(), s.scope.as_str()), ("love", "John"));
    assert_eq!(rows(cx, &h, tab), ["John 15:13"]);
    assert!(
        lowest(cx, &h, "love · Bible · John").bounds().origin.y
            < lowest(cx, &h, "strong:G26 · Bible · OT").bounds().origin.y,
        "run again, it moves to the top"
    );
    // The sidebar hides and shows again.
    click(cx, &h, "Saved & history");
    assert!(!shows(cx, &h, "SAVED SEARCHES"));
    click(cx, &h, "Saved & history");
    assert_shows(cx, &h, "SAVED SEARCHES");
    // Clear asks first.
    click(cx, &h, "Clear");
    assert_shows(cx, &h, "Clear the Search history?");
    click(cx, &h, "Cancel");
    let history =
        |cx: &mut TestAppContext| cx.update(|cx| h.shell.read(cx).session().search_history().len());
    assert_eq!(history(cx), 3);
    click(cx, &h, "Clear");
    click(cx, &h, "Clear");
    frames(cx, &h, 2);
    assert_eq!(history(cx), 0);
    assert_shows(cx, &h, "Searches you run are listed here.");
    close(cx, h);
}

/// Ports `saved_searches_tests.rs::a_saved_search_whose_bible_was_removed_opens_with_a_notice`.
#[gpui_kit::test]
fn a_saved_search_whose_bible_was_removed_opens_with_a_notice(cx: &mut TestAppContext) {
    let root = saved_folder("gone");
    let h = launch(cx, &root);
    let tab = search_tab(cx, &h);
    run(
        cx,
        &h,
        "search.run",
        json!({ "tab": tab.0, "text": "love", "bibles": "grk,web", "scope": "1 John" }),
    );
    settle(cx, &h);
    run(
        cx,
        &h,
        "search.save",
        json!({ "tab": tab.0, "name": "two Bibles" }),
    );
    run(
        cx,
        &h,
        "library.remove",
        json!({ "id": "web", "confirm": true }),
    );
    settle(cx, &h);
    click(cx, &h, "two Bibles");
    settle(cx, &h);
    assert_shows(
        cx,
        &h,
        "Searched without what is gone: WEB is no longer in your library.",
    );
    assert_eq!(rows(cx, &h, tab), ["1 John 4:8"]);
    close(cx, h);
}

/// Ports `saved_searches_tests.rs::save_keeps_the_query_and_scope_as_typed_without_enter`.
#[gpui_kit::test]
fn save_keeps_the_query_and_scope_as_typed_without_enter(cx: &mut TestAppContext) {
    let root = saved_folder("typed");
    let h = launch(cx, &root);
    let tab = search_tab(cx, &h);
    run(
        cx,
        &h,
        "search.run",
        json!({ "tab": tab.0, "text": "love", "scope": "" }),
    );
    settle(cx, &h);
    // Typed over, neither field run.
    type_over(cx, &h, QUERY_LABEL, "strong:G26");
    type_over(cx, &h, SCOPE_LABEL, "New Testament");
    click(cx, &h, "Save…");
    type_into(cx, &h, obs_ui_gpui::search::SAVE_NAME_LABEL, "agape in NT");
    settle(cx, &h);
    let saved: Vec<(String, String, String)> = cx.update(|cx| {
        (h.shell.read(cx).session().saved_searches().iter())
            .map(|n| {
                (
                    n.name.clone(),
                    n.search.query.clone(),
                    n.search.scope.clone(),
                )
            })
            .collect()
    });
    assert_eq!(
        saved,
        [(
            "agape in NT".to_string(),
            "strong:G26".to_string(),
            "New Testament".to_string()
        )]
    );
    // Saving runs nothing: the fields still show what is typed.
    let s = st(cx, &h, tab);
    assert_eq!((s.query.as_str(), s.scope.as_str()), ("love", ""));
    assert_eq!(value_of(cx, &h, QUERY_LABEL), "strong:G26");
    assert_eq!(value_of(cx, &h, SCOPE_LABEL), "New Testament");
    close(cx, h);
}

/// Ports `saved_searches_tests.rs::running_a_saved_or_history_search_replaces_what_is_typed`.
#[gpui_kit::test]
fn running_a_saved_or_history_search_replaces_what_is_typed(cx: &mut TestAppContext) {
    let root = saved_folder("replay");
    let h = launch(cx, &root);
    let tab = search_tab(cx, &h);
    run(
        cx,
        &h,
        "search.run",
        json!({ "tab": tab.0, "text": "love", "scope": "" }),
    );
    settle(cx, &h);
    run(
        cx,
        &h,
        "search.save",
        json!({ "tab": tab.0, "name": "plain love" }),
    );
    settle(cx, &h);
    let fields =
        |cx: &mut TestAppContext| (value_of(cx, &h, QUERY_LABEL), value_of(cx, &h, SCOPE_LABEL));
    // Typed over without Enter, then the Saved search (the same query and Scope) runs.
    type_over(cx, &h, QUERY_LABEL, "banner");
    type_over(cx, &h, SCOPE_LABEL, "John");
    assert_eq!(fields(cx), ("banner".into(), "John".into()));
    click(cx, &h, "plain love");
    settle(cx, &h);
    assert_eq!(fields(cx), ("love".into(), String::new()));
    // The same from the Search history.
    type_over(cx, &h, QUERY_LABEL, "banner");
    type_over(cx, &h, SCOPE_LABEL, "John");
    assert_eq!(fields(cx), ("banner".into(), "John".into()));
    click(cx, &h, "love · Bible · Whole Bible");
    settle(cx, &h);
    assert_eq!(fields(cx), ("love".into(), String::new()));
    let s = st(cx, &h, tab);
    assert_eq!((s.query.as_str(), s.scope.as_str()), ("love", ""));
    close(cx, h);
}

/// #394: hits move the Search Tab's Link set (#16 rule 14): a Search Tab in Link set A with a
/// Bible opens a hit by moving the Bible there, without a new Tab.
#[gpui_kit::test]
fn a_hit_opened_moves_the_search_tabs_link_set(cx: &mut TestAppContext) {
    let h = harness(cx, "link-set", 3);
    run(cx, &h, "resource.open", json!({ "id": "kjv" }));
    settle(cx, &h);
    let kjv = tab_titled(cx, &h, "KJV");
    run(cx, &h, "tool.search", json!({}));
    let tab = search_tab(cx, &h);
    run(cx, &h, "tab.link", json!({ "tab": kjv.0, "set": "A" }));
    run(cx, &h, "tab.link", json!({ "tab": tab.0, "set": "A" }));
    run(
        cx,
        &h,
        "search.run",
        json!({ "tab": tab.0, "text": "neighbour" }),
    );
    settle(cx, &h);
    focus_tab(cx, &h, tab);
    settle(cx, &h);
    click(cx, &h, "Matthew 22:39");
    settle(cx, &h);
    assert_eq!(
        current(cx, &h, kjv),
        Some(Verse::new(Book::Matthew, 22, 39))
    );
    assert_eq!(tabs_of(cx, &h, "kjv"), 1);
    // The keyboard: ↓ and Enter move it to the next hit.
    press(cx, &h, "down");
    press(cx, &h, "enter");
    settle(cx, &h);
    let next = st(cx, &h, tab).selected.unwrap();
    let r = st(cx, &h, tab).results.unwrap();
    let want = r.rows[next].standard.unwrap();
    assert_eq!(current(cx, &h, kjv), Some(want));
    close(cx, h);
}

/// Tab until the element labelled `label` has the keyboard.
fn tab_to(cx: &mut TestAppContext, h: &H, label: &str) {
    for _ in 0..80 {
        frame(cx, h);
        if all(cx, h, label).iter().any(|e| e.focused() == Some(true)) {
            return;
        }
        press(cx, h, "tab");
    }
    panic!("Tab never reached {label}: {:?}", labels(cx, h));
}

fn focused_label(cx: &mut TestAppContext, h: &H) -> Option<String> {
    frame(cx, h);
    elements(cx, h)
        .into_iter()
        .filter(|e| e.focused() == Some(true))
        .find_map(|e| e.label().map(str::to_string))
}

/// Ports `a11y_audit_tests.rs::keyboard_only_search_views` (#146), with the rest of the Search
/// Tool from the keyboard alone: the query box, Enter, ↓ and Enter on the results, a
/// drop-down (Recent) opened with Enter and left with Esc, Tab and Shift+Tab back to the
/// results, and a results view switched.
#[gpui_kit::test]
fn keyboard_only_search_views(cx: &mut TestAppContext) {
    let h = harness(cx, "kb-search", 3);
    run(cx, &h, "tool.search", json!({}));
    let tab = search_tab(cx, &h);
    tab_to(cx, &h, QUERY_LABEL);
    type_text(cx, &h, "neighbour");
    press(cx, &h, "enter");
    settle(cx, &h);
    assert_eq!(st(cx, &h, tab).query, "neighbour");
    // The results have the keyboard: ↓ chooses the next, Enter opens it.
    assert_eq!(
        focused_label(cx, &h).as_deref(),
        Some(obs_ui_gpui::search::RESULTS_LABEL)
    );
    press(cx, &h, "down");
    assert_eq!(st(cx, &h, tab).selected, Some(1));
    press(cx, &h, "enter");
    settle(cx, &h);
    let kjv = tab_titled(cx, &h, "KJV");
    assert_eq!(current(cx, &h, kjv), Some(Verse::new(Book::Matthew, 5, 43)));
    // A drop-down: Enter opens it with the keyboard on its first item, Esc closes it and
    // gives the keyboard back.
    focus_tab(cx, &h, tab);
    tab_to(cx, &h, "Recent");
    press(cx, &h, "enter");
    assert_eq!(focused_label(cx, &h).as_deref(), Some("neighbour"));
    press(cx, &h, "escape");
    assert!(!shows(cx, &h, "Recent searches"));
    assert_eq!(focused_label(cx, &h).as_deref(), Some("Recent"));
    // The results list is a Tab stop (#394 review N4): Tab reaches it, and Shift+Tab comes
    // back to it from the control after it, its place kept; ↓ goes on from there.
    let results = obs_ui_gpui::search::RESULTS_LABEL;
    let rows = st(cx, &h, tab).row_count();
    tab_to(cx, &h, results);
    press(cx, &h, "tab");
    assert_ne!(focused_label(cx, &h).as_deref(), Some(results));
    press(cx, &h, "shift-tab");
    assert_eq!(focused_label(cx, &h).as_deref(), Some(results));
    let before = st(cx, &h, tab).selected.expect("a row chosen");
    press(cx, &h, "down");
    assert_eq!(st(cx, &h, tab).selected, Some((before + 1).min(rows - 1)));
    // A results view.
    tab_to(cx, &h, "Grid");
    press(cx, &h, "enter");
    settle(cx, &h);
    assert_eq!(st(cx, &h, tab).view, obs_engine::ResultsView::Grid);
    close(cx, h);
}

/// #394, the egui sidebar's right-click menu (`search_sidebar.rs`; the gallery's
/// `saved-search-menu`): a Saved search's menu offers Run in a new split and Delete Saved
/// search, which deletes it.
#[gpui_kit::test]
fn a_saved_searchs_right_click_menu_runs_it_in_a_split_or_deletes_it(cx: &mut TestAppContext) {
    let root = saved_folder("menu");
    let h = launch(cx, &root);
    let tab = search_tab(cx, &h);
    run(
        cx,
        &h,
        "search.run",
        json!({ "tab": tab.0, "text": "love", "scope": "" }),
    );
    settle(cx, &h);
    run(
        cx,
        &h,
        "search.save",
        json!({ "tab": tab.0, "name": "plain love" }),
    );
    settle(cx, &h);
    right_click(cx, &h, "plain love");
    assert_shows(cx, &h, "Run in a new split");
    let panels = panel_count(cx, &h);
    click(cx, &h, "Run in a new split");
    settle(cx, &h);
    assert_eq!(panel_count(cx, &h), panels + 1);
    assert!(!shows(cx, &h, "Run in a new split"), "the menu closed");
    // The new split closed again, the Search Tab is wide enough for its sidebar.
    let split: Vec<TabId> = cx.update(|cx| {
        (h.shell.read(cx).session().workspace.tabs())
            .filter(|t| t.id != tab)
            .map(|t| t.id)
            .collect()
    });
    for t in split {
        run(cx, &h, "tab.close", json!({ "tab": t.0 }));
    }
    settle(cx, &h);
    right_click(cx, &h, "plain love");
    click(cx, &h, "Delete Saved search");
    settle(cx, &h);
    let saved = cx.update(|cx| h.shell.read(cx).session().saved_searches().len());
    assert_eq!(saved, 0);
    close(cx, h);
}

/// Search Tab `tab` floated into a window of its own (#388): that window, driven as the main
/// one is (its folder is the main window's).
fn floated(cx: &mut TestAppContext, h: &H, tab: TabId) -> H {
    run(cx, h, "tab.float", json!({ "tab": tab.0 }));
    settle(cx, h);
    let handle = cx.update(|cx| {
        let s = h.shell.read(cx);
        let w = s.floating_windows()[0];
        s.floating_window(w).expect("its window is open")
    });
    let f = H {
        handle,
        shell: h.shell.clone(),
        root: PathBuf::new(),
    };
    settle(cx, &f);
    f
}

/// #388 rebase review B1: a search run in a floating window gets its results, and draws its
/// rows, while only that window draws (macOS draws no frames in a hidden main window): the
/// floating window's frames apply the job events when the main window has not for a while.
/// Nothing here notifies the Shell, so the main window is not drawn until a poll does.
#[gpui_kit::test]
fn a_search_in_a_floating_window_draws_its_rows_with_only_that_window_drawing(
    cx: &mut TestAppContext,
) {
    let h = harness(cx, "float-poll", 3);
    run(cx, &h, "tool.search", json!({}));
    let tab = search_tab(cx, &h);
    let f = floated(cx, &h, tab);
    let polls = obs_ui_gpui::job_polls();
    cx.update(|cx| {
        h.shell.update(cx, |s, _| {
            let ran = s.run("search.run", &json!({ "tab": tab.0, "text": "neighbour" }));
            assert!(ran.is_some());
        })
    });
    for _ in 0..40 {
        cx.update(|cx| h.shell.read(cx).session().jobs().pump(16));
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.update_window(f.handle, |_, window, cx| window.frame(cx))
            .unwrap();
        cx.run_until_parked();
        if shows(cx, &f, "Leviticus 19:18") {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        obs_ui_gpui::job_polls() > polls,
        "the job events were applied"
    );
    assert_eq!(st(cx, &h, tab).query, "neighbour");
    assert_shows(cx, &f, "Leviticus 19:18");
    assert_shows(cx, &f, "Matthew 5:43");
    drop(f);
    close(cx, h);
}

/// #388 rebase review B1: while the main window draws, a floating window's frames apply no
/// job events of their own: once a tick, as the engine wants (it cancels a Guide or Word Study
/// job no Tab has asked for since the last time).
#[gpui_kit::test]
fn a_floating_window_applies_no_job_events_while_the_main_window_draws(cx: &mut TestAppContext) {
    let h = harness(cx, "float-one-poll", 3);
    run(cx, &h, "tool.search", json!({}));
    let tab = search_tab(cx, &h);
    let f = floated(cx, &h, tab);
    // A search waits to be run (the jobs are not pumped): the windows are busy.
    run(
        cx,
        &h,
        "search.run",
        json!({ "tab": tab.0, "text": "neighbour" }),
    );
    assert!(cx.update(|cx| h.shell.read(cx).session().bible_search_running()));
    for tick in 0..5 {
        let before = obs_ui_gpui::job_polls();
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.update_window(h.handle, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(f.handle, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            obs_ui_gpui::job_polls() - before,
            1,
            "tick {tick} applied the job events more than once"
        );
    }
    drop(f);
    close(cx, h);
}

/// #388 rebase review B2: a Search Tab floated into a window of its own gets its Search Tool
/// made with that window, so its fields' focus listeners are that window's. A click in the
/// query box gives it the keyboard there, its caret blinking (the field's Focus event);
/// typing and Enter runs the search; Save… and Enter in its name field give the keyboard
/// back to Save…, in that window.
#[gpui_kit::test]
fn a_floated_search_tabs_fields_take_the_keyboard_in_its_window(cx: &mut TestAppContext) {
    use gpui_kit::base::input::InputEvent;
    let h = harness(cx, "float-fields", 3);
    run(cx, &h, "tool.search", json!({}));
    let tab = search_tab(cx, &h);
    let f = floated(cx, &h, tab);
    // A window's fields take focus events only while it is the active one.
    cx.update_window(f.handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    let t = tool(cx, &f, tab);
    let query = cx.update(|cx| t.read(cx).query_field().clone());
    let focused = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = focused.clone();
    cx.update(|cx| {
        cx.subscribe(&query, move |_, ev: &InputEvent, _| {
            if matches!(ev, InputEvent::Focus) {
                seen.set(true);
            }
        })
        .detach();
    });
    click(cx, &f, QUERY_LABEL);
    assert_eq!(focused_label(cx, &f).as_deref(), Some(QUERY_LABEL));
    assert!(focused.get(), "the query box's caret never started");
    type_text(cx, &f, "neighbour");
    press(cx, &f, "enter");
    // The main window's frames apply the job events (the test clock stands still, so a
    // floating window's would only once).
    settle(cx, &h);
    assert_eq!(st(cx, &h, tab).query, "neighbour");
    frame(cx, &f);
    assert_shows(cx, &f, "Leviticus 19:18");
    click(cx, &f, "Save…");
    assert_eq!(
        focused_label(cx, &f).as_deref(),
        Some(obs_ui_gpui::search::SAVE_NAME_LABEL)
    );
    // The name field opens with the query in it, chosen: typing replaces it.
    type_text(cx, &f, "near");
    press(cx, &f, "enter");
    settle(cx, &h);
    let saved: Vec<String> = cx.update(|cx| {
        (h.shell.read(cx).session().saved_searches().iter())
            .map(|n| n.name.clone())
            .collect()
    });
    assert_eq!(saved, ["near"]);
    assert_eq!(focused_label(cx, &f).as_deref(), Some("Save…"));
    drop(f);
    // Docked back, it gets a Tool made with the main window, the query kept.
    run(cx, &h, "tab.dock", json!({ "tab": tab.0 }));
    settle(cx, &h);
    let docked = tool(cx, &h, tab);
    assert_ne!(docked, t, "a new Tool in the main window");
    let query = cx.update(|cx| docked.read(cx).query_field().clone());
    let seen = focused.clone();
    seen.set(false);
    cx.update(|cx| {
        cx.subscribe(&query, move |_, ev: &InputEvent, _| {
            if matches!(ev, InputEvent::Focus) {
                seen.set(true);
            }
        })
        .detach();
    });
    assert_eq!(value_of(cx, &h, QUERY_LABEL), "neighbour");
    // A window's fields take focus events only while it is the active one.
    cx.update_window(h.handle, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    click(cx, &h, QUERY_LABEL);
    assert_eq!(focused_label(cx, &h).as_deref(), Some(QUERY_LABEL));
    assert!(focused.get(), "the docked query box's caret never started");
    close(cx, h);
}

/// Ports `search_tests.rs::word_info_search_this_word_searches_its_bible` (#59, #390): Word
/// Info's Search this word searches the shown word's Bible (TAHOT) for its number: Genesis 1:1
/// and 1:27, one highlight each (בָּרָא in 1:1, only the root of וַיִּבְרָא in 1:27).
#[gpui_kit::test]
fn word_info_search_this_word_searches_its_bible(cx: &mut TestAppContext) {
    let h = harness(cx, "word-info", 3);
    let mut part = obs_model::MorphemePart::new("H1254A".parse().unwrap());
    part.lemma = Some("בָּרָא".into());
    let mut word =
        obs_engine::ShownWord::new("בָּרָ֣א", true, "Genesis 1:1 (TAHOT)".into(), &[part], |_| None)
            .unwrap();
    word.bible = Some("tahot".into());
    cx.update(|cx| {
        h.shell
            .update(cx, |s, _| s.session_mut().word_info.pin(word))
    });
    run(cx, &h, "tool.word_info", json!({}));
    settle(cx, &h);
    // The card's word and Lemma lay out off-thread (the Shell's snippets, which `settle` does
    // not see), and the buttons move down when they come in: click once the window stops
    // asking for frames, as egui's test waits for `snippets.has_pending()` to clear.
    scheduled_frames(cx, &h);
    click(cx, &h, "Search this word");
    assert!(
        has_search_tab(cx, &h),
        "the click missed: {:?}",
        labels(cx, &h)
    );
    settle(cx, &h);
    for text in ["2 verses · TAHOT 2", "Genesis 1:1", "Genesis 1:27"] {
        assert_shows(cx, &h, text);
    }
    assert_eq!(tints().len(), 2, "{:?}", tints());
    close(cx, h);
}

/// Each hit drawn in row `row` last frame: its Resource and bounds (`targets`).
fn hits_in_row(
    cx: &mut TestAppContext,
    h: &H,
    tab: TabId,
    row: usize,
) -> Vec<(String, Bounds<Pixels>)> {
    let s = st(cx, h, tab);
    let results = s.results.expect("Bible results");
    list(cx, h, tab, |l| {
        (l.targets.iter())
            .filter(|t| t.row == row)
            .filter_map(|t| {
                let hit = results.rows.get(t.row)?.hits.get(t.hit)?;
                Some((results.bibles.get(hit.bible)?.id.clone(), t.bounds))
            })
            .collect()
    })
}

fn text_size_of(cx: &mut TestAppContext, h: &H, resource: &str) -> f32 {
    cx.update(|cx| h.shell.read(cx).session().text_size_of(resource))
}

fn text_size_resource(cx: &mut TestAppContext, h: &H, tab: TabId) -> Option<String> {
    cx.update(|cx| h.shell.read(cx).session().text_size_resource(tab))
}

/// The centre of the Aa button named `name` in Search Tab `tab`'s Panel (over its results
/// list), not another Tab's.
fn aa_in_search_tab(cx: &mut TestAppContext, h: &H, tab: TabId, name: &str) -> Point<Pixels> {
    let list_bounds = list(cx, h, tab, |l| l.bounds);
    let (left, right) = (list_bounds.left(), list_bounds.right());
    all(cx, h, name)
        .into_iter()
        .map(|e| e.bounds().center())
        .find(|c| c.x >= left && c.x <= right)
        .unwrap_or_else(|| panic!("{name} in the Search Tab's header"))
}

/// Port of resource_text_size_tests `a_search_draws_each_bibles_hits_at_its_size_and_sizes_the_one_clicked_into`
/// (#292, left for #396 by #394): the Search Tab's Aa changes the first Bible searched until a
/// hit of another is clicked into, and only that Bible's hits are laid out again at its size.
#[gpui_kit::test]
fn a_search_draws_each_bibles_hits_at_its_size_and_sizes_the_one_clicked_into(
    cx: &mut TestAppContext,
) {
    use obs_ui_gpui::text_size::aa_name;
    let h = harness(cx, "resource-text-size", 3);
    run(cx, &h, "tool.search", json!({}));
    click(cx, &h, "+ Bible");
    click(cx, &h, "WEB — WEB (test)");
    type_query(cx, &h, "love");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    let s = st(cx, &h, tab);
    let bibles = cx.update(|cx| s.bibles(&h.shell.read(cx).session().library));
    assert_eq!(bibles, ["kjv", "web"]);
    // The first Bible searched until a hit is clicked into.
    assert_eq!(text_size_resource(cx, &h, tab).as_deref(), Some("kjv"));
    assert_shows(cx, &h, &aa_name("KJV"));

    // Click into WEB's hit in the first row (Leviticus 19:18): the Aa button now names WEB.
    let row = hits_in_row(cx, &h, tab, 0);
    let web = (row.iter().find(|(r, _)| r == "web"))
        .map(|(_, b)| *b)
        .expect("WEB's hit in the first row");
    click_at(cx, &h, web.center());
    settle(cx, &h);
    assert_eq!(text_size_resource(cx, &h, tab).as_deref(), Some("web"));
    let heights = |cx: &mut TestAppContext| {
        let row = hits_in_row(cx, &h, tab, 0);
        ["kjv", "web"].map(|b| {
            let (_, r) = row.iter().find(|(r, _)| r == b).expect(b);
            f32::from(r.size.height)
        })
    };
    let before = heights(cx);
    // The Search Tab's Aa (WEB's own Tab, opened by the click, has one too).
    let aa = aa_in_search_tab(cx, &h, tab, &aa_name("WEB"));
    click_at(cx, &h, aa);
    assert_shows(cx, &h, "Larger text for WEB");
    for _ in 0..8 {
        click(cx, &h, "Larger text for WEB");
    }
    settle(cx, &h);
    let default = cx.update(|cx| h.shell.read(cx).session().text.size);
    assert_eq!(text_size_of(cx, &h, "web"), default + 8.0);
    assert_eq!(text_size_of(cx, &h, "kjv"), default, "only WEB");
    let sizes = list(cx, &h, tab, |l| {
        (l.settings_of("web").size, l.settings_of("kjv").size)
    });
    assert_eq!(sizes, (default + 8.0, default));
    // WEB's hits are laid out again, taller; KJV's are as they were.
    let after = heights(cx);
    assert_eq!(after[0], before[0], "KJV's hit: {before:?} → {after:?}");
    assert!(after[1] > before[1], "WEB's hit: {before:?} → {after:?}");
    close(cx, h);
}

/// Port of resource_text_size_tests `a_library_search_sizes_the_resource_clicked_into` (#292,
/// left for #396 by #394): in Library mode the Aa button changes the first Resource's group
/// until a hit of another Resource is clicked into, and only that Resource's hits change size.
#[gpui_kit::test]
fn a_library_search_sizes_the_resource_clicked_into(cx: &mut TestAppContext) {
    use obs_ui_gpui::text_size::aa_name;
    let h = library_harness(cx, "resource-text-size-library");
    type_query_in(cx, &h, SearchMode::Library, "covenant");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    assert_eq!(
        text_size_resource(cx, &h, tab).as_deref(),
        Some("tcc"),
        "the first group's Resource"
    );
    assert_shows(cx, &h, &aa_name("TCC"));
    // TCC has rows 0–2, TC2 row 3: click into TC2's.
    let row = list(cx, &h, tab, |l| {
        (l.row_rects.iter()).find(|(i, _)| *i == 3).map(|(_, r)| *r)
    })
    .expect("TC2's row in view");
    click_at(cx, &h, row.center());
    settle(cx, &h);
    assert_eq!(text_size_resource(cx, &h, tab).as_deref(), Some("tc2"));
    let aa = aa_in_search_tab(cx, &h, tab, &aa_name("TC2"));
    click_at(cx, &h, aa);
    click(cx, &h, "Larger text for TC2");
    settle(cx, &h);
    let default = cx.update(|cx| h.shell.read(cx).session().text.size);
    assert_eq!(text_size_of(cx, &h, "tc2"), default + 1.0);
    let sizes = list(cx, &h, tab, |l| {
        (l.settings_of("tc2").size, l.settings_of("tcc").size)
    });
    assert_eq!(sizes, (default + 1.0, default));
    close(cx, h);
}

/// #504: the Interface size scales the results list as egui's (its points are logical
/// pixels): at Larger, a Verse row's chrome (its reference, the Bible label column, the insets)
/// and its Resource text (laid out at the Text size times the zoom), and a Library row's
/// indent and text, are the zoom times what they are at the default size.
#[gpui_kit::test]
fn the_interface_size_scales_the_search_results_list(cx: &mut TestAppContext) {
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    assert!(zoom > 1.05, "{zoom}");
    let near = |a: f32, b: f32, what: &str| {
        assert!((a - b).abs() <= 0.5 + b.abs() * 0.04, "{what}: {a} vs {b}");
    };
    // What the list drew of its first row: the text's left (from the list's), the row's height,
    // the text's height, and the Text size it was laid out at.
    let first_row = |cx: &mut TestAppContext, h: &H, tab: TabId, resource: &str| {
        list(cx, h, tab, |l| {
            let row = l.row_rects.iter().find(|(i, _)| *i == 0).expect("row 0").1;
            let hit = l
                .targets
                .iter()
                .find(|t| t.row == 0)
                .expect("row 0's hit")
                .bounds;
            (
                f32::from(hit.left() - l.bounds.left()),
                f32::from(row.size.height),
                l.settings_of(resource).size,
            )
        })
    };
    // Bible mode: a Verse row.
    let h = harness(cx, "interface-size-bible", 3);
    type_query(cx, &h, "\"love thy neighbour\"");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    let reference = |cx: &mut TestAppContext, h: &H| {
        f32::from(lowest(cx, h, "Leviticus 19:18").bounds().size.height)
    };
    let (left, row, text) = first_row(cx, &h, tab, "kjv");
    let label = reference(cx, &h);
    run(cx, &h, "view.interface_size", json!({ "value": "larger" }));
    settle(cx, &h);
    let (left_l, row_l, text_l) = first_row(cx, &h, tab, "kjv");
    near(left_l, left * zoom, "the Bible label column and inset");
    near(text_l, text * zoom, "the Resource text's size");
    near(row_l, row * zoom, "the Verse row's height");
    near(reference(cx, &h), label * zoom, "the reference's line");
    close(cx, h);

    // Library mode: a paragraph row under its group's header.
    let h = library_harness(cx, "interface-size-library");
    type_query_in(cx, &h, SearchMode::Library, "covenant");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    let header = "TCC — Test Covenant Commentary · 3 hits";
    let header_h =
        |cx: &mut TestAppContext, h: &H| f32::from(lowest(cx, h, header).bounds().size.height);
    let (left, row, text) = first_row(cx, &h, tab, "tcc");
    let head = header_h(cx, &h);
    run(cx, &h, "view.interface_size", json!({ "value": "larger" }));
    settle(cx, &h);
    let (left_l, row_l, text_l) = first_row(cx, &h, tab, "tcc");
    near(left_l, left * zoom, "the indent and inset");
    near(text_l, text * zoom, "the Resource text's size");
    near(row_l, row * zoom, "the row and its header's height");
    near(header_h(cx, &h), head * zoom, "the group header's line");
    close(cx, h);
}

/// #507 review: a Library group's header may be as wide as the rows at the Interface size (its
/// width is in window points, as the rows' is, not divided by the zoom): at Larger, in a Tab
/// too narrow for the whole header, it is cut at the rows' width.
#[gpui_kit::test]
fn a_library_group_header_is_as_wide_as_the_rows_at_the_interface_size(cx: &mut TestAppContext) {
    let h = library_harness(cx, "interface-size-header");
    run(cx, &h, "view.interface_size", json!({ "value": "larger" }));
    type_query_in(cx, &h, SearchMode::Library, "covenant");
    settle(cx, &h);
    let tab = search_tab(cx, &h);
    let header = "TCC — Test Covenant Commentary · 3 hits";
    let whole = f32::from(lowest(cx, &h, header).bounds().size.width);
    gpui_kit::VisualTestContext::from_window(h.handle, cx)
        .simulate_resize(size(px(320.0), px(obs_ui_gpui::tokens::WINDOW_HEIGHT)));
    settle(cx, &h);
    let rows = list(cx, &h, tab, |l| l.width());
    let cut = f32::from(lowest(cx, &h, header).bounds().size.width);
    assert!(
        rows < whole,
        "the Tab is too narrow for the header: {rows} < {whole}"
    );
    assert!(
        (cut - rows).abs() < 1.0,
        "the header cut at the rows' width: {cut} vs {rows}"
    );
    close(cx, h);
}
