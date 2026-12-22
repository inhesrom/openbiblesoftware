//! Text Comparison on GPUI (#393), driven headlessly. Each test ports the egui test of the same
//! name (`crates/ui-egui/src/shell_tests.rs`' `text_comparison` module, `compare_view.rs`'s
//! tests, `find_tests.rs`, `resource_text_size_tests.rs`, `context_menu_tests.rs`,
//! `narrow_panels_tests.rs`, `pane_states_tests.rs` and `a11y_audit_tests.rs`'s keyboard tests;
//! its unnamed-node audit, with the + Bible menu open, is in `a11y_audit.rs`): TB, HEB and
//! HNUM compared beside TB in Link set A, the chips' ☆ and × and + Bible, the word differences
//! and their ‸, the Bibles' own numbers, Absent verses, an unreadable Bible's row and error
//! state, the Find bar in its rows, the right-click menu, each row's own Text size, the rows'
//! accessible paragraphs, the keyboard alone, and a floated Text Comparison.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use std::time::Duration;

use gpui_base::test_support::texts;
use gpui_kit::{
    AppContext as _, Bounds, InputEvent as _, Modifiers, MouseButton, Pixels, Role, TestAppContext,
    point, px,
};
use obs_engine::testing::bibles::{bible, paragraphed_bible, write_library};
use obs_engine::{Cell, Marks, TabId, TabKind, Tool};
use obs_layout::{ColorRole, LaidBlock, TextSettings, snippet_paragraph};
use obs_model::Direction;
use obs_reading::TonePalette;
use obs_scripture::{Book, Verse};
use obs_ui_gpui::comparison::{
    self, ABSENT, BASE_UNAVAILABLE, ComparisonPane, NOT_COMPARED, NOTHING_TO_COMPARE, UNAVAILABLE,
    caret_at, range_rects,
};
use serde_json::json;
use support::Driver as _;
use support::tool_tabs::*;

fn ge(chapter: u16, verse: u16) -> Verse {
    Verse::new(Book::Genesis, chapter, verse)
}

fn jn(chapter: u16, verse: u16) -> Verse {
    Verse::new(Book::John, chapter, verse)
}

/// The egui tests' `hebrew_doc`: Hebrew Genesis 1:1-2 (HEB), right to left.
fn hebrew() -> obs_model::Resource {
    let mut r = paragraphed_bible(
        "heb-test",
        "HEB",
        &[
            (ge(1, 1), "בְּרֵאשִׁ֖ית בָּרָ֣א (created) אֱלֹהִ֑ים אֵ֥ת הַשָּׁמַ֖יִם"),
            (ge(1, 2), "וְהָאָ֗רֶץ הָיְתָ֥ה תֹ֙הוּ֙ וָבֹ֔הוּ"),
        ],
        Direction::Rtl,
    );
    r.manifest.language = "hbo".into();
    r.manifest.title = "Hebrew test".into();
    r
}

/// The egui harness's library: TB (Genesis 30–33), HEB (Hebrew Genesis 1) and HNUM (TB's
/// text numbered the Hebrew way), in that Preferred order.
fn fixtures() -> Vec<obs_model::Resource> {
    vec![
        support::numbered_bible("test-bible", "Test Bible", "TB", false),
        hebrew(),
        support::numbered_bible("heb-num", "Hebrew-numbered Bible", "HNUM", true),
    ]
}

const PREFERRED: [&str; 3] = ["test-bible", "heb-test", "heb-num"];

/// A launch over `resources` (in this Preferred order) in a scratch folder named `name`.
fn launch_with(cx: &mut TestAppContext, name: &str, resources: &[obs_model::Resource]) -> T {
    let root = scratch(&format!("compare-{name}"));
    write_library(&root.join("library"), resources);
    let order: Vec<&str> = resources
        .iter()
        .map(|r| r.manifest.resource_id.as_str())
        .collect();
    let t = launch(cx, &root, &order);
    settle_all(cx, &t);
    t
}

/// The egui `text_comparison::harness`: TB (Link set A) and a Text Comparison beside it in
/// Link set A, comparing TB, HEB and HNUM (the default: the first Bibles in Preferred order).
fn harness(cx: &mut TestAppContext, name: &str) -> (T, TabId, TabId) {
    let t = launch_with(cx, name, &fixtures());
    let (tb, cmp) = open_comparison(cx, &t);
    (t, tb, cmp)
}

/// TB focused, a Text Comparison split beside it and put in Link set A.
fn open_comparison(cx: &mut TestAppContext, t: &T) -> (TabId, TabId) {
    let tb = cx
        .update(|cx| {
            let ws = &t.shell.read(cx).session().workspace;
            ws.tabs()
                .find(|tab| matches!(tab.kind, TabKind::Resource(_)))
                .map(|tab| tab.id)
        })
        .expect("the ★ Bible is open");
    focus(cx, t, tb);
    let cmp = run_ok(cx, t, "tool.text_comparison", json!({ "split": true }))["tab"]
        .as_u64()
        .map(TabId)
        .unwrap();
    run_ok(cx, t, "tab.link", json!({ "tab": cmp.0, "set": "A" }));
    settle_all(cx, t);
    (tb, cmp)
}

fn focus(cx: &mut TestAppContext, t: &T, tab: TabId) {
    cx.update(|cx| {
        t.shell.update(cx, |s, cx| {
            s.session_mut().workspace.user_focused(tab);
            cx.notify();
        })
    });
}

fn pane(cx: &mut TestAppContext, t: &T, cmp: TabId) -> gpui_kit::Entity<ComparisonPane> {
    cx.update(|cx| t.shell.read(cx).comparison(cmp).cloned())
        .expect("the Text Comparison's pane")
}

/// Run `read` on the Text Comparison's pane.
fn with_pane<R>(
    cx: &mut TestAppContext,
    t: &T,
    cmp: TabId,
    read: impl FnOnce(&ComparisonPane) -> R,
) -> R {
    let p = pane(cx, t, cmp);
    cx.update(|cx| read(p.read(cx)))
}

/// Run queued jobs and draw (the main window and any floating ones) until no reading pane or
/// Text Comparison has a layout pending (the egui `settle`).
fn settle_all(cx: &mut TestAppContext, t: &T) {
    settle(cx, t);
    for _ in 0..600 {
        cx.update(|cx| t.shell.update(cx, |s, _| s.session().jobs().pump(16)));
        frame(cx, t);
        let floating: Vec<gpui_kit::AnyWindowHandle> = cx.update(|cx| {
            let s = t.shell.read(cx);
            (s.floating_windows().into_iter())
                .filter_map(|w| s.floating_window(w))
                .collect()
        });
        for w in floating {
            let _ = cx.update_window(w, |_, window, cx| window.frame(cx));
            cx.run_until_parked();
        }
        let busy = cx.update(|cx| {
            let s = t.shell.read(cx);
            (s.session().workspace.tabs())
                .filter_map(|tab| s.comparison(tab.id))
                .any(|p| {
                    let p = p.read(cx);
                    p.view().has_pending() || p.find().is_some_and(|b| b.is_finding())
                })
        });
        if !busy {
            frames(cx, t, 2);
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the comparison never settled");
}

/// The global Text size set to `size` points (View → Larger text, pressed a few times).
fn text_size(cx: &mut TestAppContext, t: &T, size: f32) {
    cx.update(|cx| {
        t.shell.update(cx, |s, cx| {
            s.session_mut().text.size = size;
            cx.notify();
        })
    });
    settle_all(cx, t);
}

fn location(cx: &mut TestAppContext, t: &T, tab: TabId) -> Option<Verse> {
    cx.update(|cx| {
        (t.shell.read(cx).session().workspace.tab(tab)).and_then(|t| t.history.current())
    })
}

fn go(cx: &mut TestAppContext, t: &T, tab: TabId, text: &str) {
    run_ok(cx, t, "tab.go", json!({ "tab": tab.0, "text": text }));
    settle_all(cx, t);
}

/// The texts drawn in the Text Comparison Tab `cmp` (its chips, error state and blocks), with
/// where each is, top to bottom.
fn drawn_in(cx: &mut TestAppContext, t: &T, cmp: TabId) -> Vec<(String, Bounds<Pixels>)> {
    let id = gpui_kit::ElementId::NamedInteger("text-comparison".into(), cmp.0);
    let mut out: Vec<(String, Bounds<Pixels>)> = cx
        .update_window(t.handle, |_, window, _| {
            texts(window)
                .into_iter()
                .filter(|s| s.visible() && s.path().contains(&id))
                .map(|s| (s.text().to_string(), s.bounds()))
                .collect()
        })
        .unwrap();
    out.sort_by(|a, b| f32::from(a.1.origin.y).total_cmp(&f32::from(b.1.origin.y)));
    out
}

fn texts_in(cx: &mut TestAppContext, t: &T, cmp: TabId) -> Vec<String> {
    drawn_in(cx, t, cmp).into_iter().map(|(s, _)| s).collect()
}

/// Where the text `text` is drawn in the Text Comparison (the first, top to bottom).
fn text_spot(cx: &mut TestAppContext, t: &T, cmp: TabId, text: &str) -> Bounds<Pixels> {
    let drawn = drawn_in(cx, t, cmp);
    drawn
        .iter()
        .find(|(s, _)| s == text)
        .map(|(_, b)| *b)
        .unwrap_or_else(|| panic!("{text:?} not drawn: {drawn:?}"))
}

/// The accessible paragraphs of the Text Comparison's rows: (name, text).
fn paragraphs(cx: &mut TestAppContext, t: &T) -> Vec<(String, String, Bounds<Pixels>)> {
    frame(cx, t);
    elements(cx, t)
        .into_iter()
        .filter(|e| e.role() == Some(Role::Paragraph) && e.visible())
        .filter_map(|e| {
            Some((
                e.label()?.to_string(),
                e.value().unwrap_or_default().to_string(),
                e.bounds(),
            ))
        })
        .collect()
}

#[gpui_kit::test]
fn gen_31_32_compares_kjv_and_a_hebrew_numbered_bible_on_the_same_rows(cx: &mut TestAppContext) {
    let (t, tb, cmp) = harness(cx, "rows");
    go(cx, &t, tb, "Gen 31:55");
    let (at, blocks) = with_pane(cx, &t, cmp, |p| {
        (p.view().current_location(), p.view().blocks().to_vec())
    });
    assert_eq!(at, Some(ge(31, 55)));
    // The whole chapter, one block per Standard Verse.
    assert_eq!(blocks.len(), 55);
    assert_eq!(blocks[0].verse, ge(31, 1));
    let b = blocks.iter().find(|b| b.verse == ge(31, 55)).unwrap();
    // TB 31:55 and HNUM 32:1 share the row; HEB (Gen 1 only) is absent.
    assert!(
        matches!(&b.cells[0].cell, Cell::Text { natives, .. } if natives == &[(ge(31, 55), 55)])
    );
    assert_eq!(b.cells[1].cell, Cell::Absent);
    assert!(matches!(&b.cells[2].cell, Cell::Text { natives, .. } if natives == &[(ge(32, 1), 1)]));
    let texts = texts_in(cx, &t, cmp);
    for want in ["Genesis 31:55", "TB", "HEB", "HNUM", "32:1", ABSENT] {
        assert!(texts.iter().any(|s| s == want), "{want:?} not in {texts:?}");
    }

    // Chapter 32 the same way: KJV 32:1 is HNUM 32:2.
    go(cx, &t, tb, "Gen 32:1");
    let blocks = with_pane(cx, &t, cmp, |p| p.view().blocks().to_vec());
    assert_eq!(blocks.len(), 32);
    let b = &blocks[0];
    assert_eq!(b.verse, ge(32, 1));
    assert!(matches!(&b.cells[2].cell, Cell::Text { natives, .. } if natives == &[(ge(32, 2), 2)]));
    assert!(texts_in(cx, &t, cmp).iter().any(|s| s == "32:2"));
    close(cx, t);
}

#[gpui_kit::test]
fn scrolling_the_comparison_drives_linked_bibles(cx: &mut TestAppContext) {
    let (t, tb, cmp) = harness(cx, "scroll");
    focus(cx, &t, tb);
    let hn = run_ok(
        cx,
        &t,
        "resource.open",
        json!({ "id": "heb-num", "split": true }),
    )["tab"]
        .as_u64()
        .map(TabId)
        .unwrap();
    settle_all(cx, &t);
    go(cx, &t, tb, "Gen 31:50");
    assert_eq!(
        with_pane(cx, &t, cmp, |p| p.view().current_location()),
        Some(ge(31, 50))
    );
    // Wheel over the comparison until its top row is Standard Gen 31:55.
    let over = with_pane(cx, &t, cmp, |p| p.bounds().center());
    let mut steps = 0;
    while with_pane(cx, &t, cmp, |p| p.view().current_location()) != Some(ge(31, 55)) {
        wheel(cx, &t, over, -8.0);
        frame(cx, &t);
        steps += 1;
        assert!(
            steps < 600,
            "stuck at {:?}",
            with_pane(cx, &t, cmp, |p| p.view().current_location())
        );
    }
    frames(cx, &t, 2);
    assert_eq!(location(cx, &t, cmp), Some(ge(31, 55)));
    // The linked Bibles follow: TB to 31:55, HNUM to its own 32:1.
    settle_all(cx, &t);
    assert_eq!(location(cx, &t, tb), Some(ge(31, 55)));
    assert_eq!(location(cx, &t, hn), Some(ge(32, 1)));
    assert_eq!(
        with_pane(cx, &t, cmp, |p| p.view().current_location()),
        Some(ge(31, 55))
    );
    close(cx, t);
}

#[gpui_kit::test]
fn chips_choose_the_base_and_differences_are_marked_against_it(cx: &mut TestAppContext) {
    let (t, tb, cmp) = harness(cx, "chips");
    go(cx, &t, tb, "Gen 31:10");
    let marks = |cx: &mut TestAppContext| -> Vec<Marks> {
        with_pane(cx, &t, cmp, |p| {
            let b = (p.view().blocks().iter())
                .find(|b| b.verse == ge(31, 10))
                .unwrap();
            b.cells.iter().map(|c| c.marks.clone()).collect()
        })
    };
    // HNUM's text at Standard 31:10 is its own 31:10 here (same words), so nothing differs.
    let m = marks(cx);
    assert_eq!(m[0], Marks::Base);
    assert_eq!(m[1], Marks::None, "HEB is absent here");
    assert_eq!(m[2], Marks::Diff(Default::default()));

    // ☆ on the HNUM chip makes it the ★ base.
    click(cx, &t, "Compare the others with HNUM");
    let base = cx.update(|cx| {
        let s = t.shell.read(cx).session();
        s.workspace.tab(cmp).unwrap().comparison.base.clone()
    });
    assert_eq!(base.as_deref(), Some("heb-num"));
    assert_eq!(marks(cx)[2], Marks::Base);
    assert_eq!(marks(cx)[0], Marks::Diff(Default::default()));

    // In chapter 32 the numbering differs, so the texts do: words are tinted.
    go(cx, &t, tb, "Gen 32:3");
    let diff = with_pane(cx, &t, cmp, |p| {
        let b = (p.view().blocks().iter())
            .find(|b| b.verse == ge(32, 3))
            .unwrap();
        b.cells[0].marks.clone()
    });
    assert!(matches!(&diff, Marks::Diff(d) if !d.changed.is_empty()));
    let tinted = comparison::observed::comparisons()
        .iter()
        .any(|c| !c.tints.is_empty());
    assert!(tinted, "the differing words are tinted");

    // The Hebrew Bible's rows are not compared with an English base.
    go(cx, &t, cmp, "Gen 1:1");
    let m = with_pane(cx, &t, cmp, |p| p.view().blocks()[0].cells[1].marks.clone());
    assert_eq!(m, Marks::NotCompared);
    assert!(texts_in(cx, &t, cmp).iter().any(|s| s == NOT_COMPARED));
    close(cx, t);
}

#[gpui_kit::test]
fn a_typed_range_shows_as_a_removable_chip(cx: &mut TestAppContext) {
    let (t, _, cmp) = harness(cx, "range");
    focus(cx, &t, cmp);
    go(cx, &t, cmp, "Gen 31:50-32:2");
    assert_eq!(with_pane(cx, &t, cmp, |p| p.view().blocks().len()), 8);
    // The range's chip: its Passage drawn, and a Close icon.
    assert!(named(cx, &t).iter().any(|s| s == "Gen 31:50-32:2"));
    assert!(
        texts_in(cx, &t, cmp).iter().any(|s| s == "Gen 31:50-32:2"),
        "{:?}",
        texts_in(cx, &t, cmp)
    );
    click(cx, &t, "Gen 31:50-32:2");
    let range = cx.update(|cx| {
        let s = t.shell.read(cx).session();
        s.workspace.tab(cmp).unwrap().comparison.range
    });
    assert_eq!(range, None);
    settle_all(cx, &t);
    assert_eq!(with_pane(cx, &t, cmp, |p| p.view().blocks().len()), 55);
    close(cx, t);
}

const KJV_JN_3_16: &str = "For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.";
const WEB_JN_3_16: &str = "For God so loved the world, that he gave his one and only Son, that whoever believes in him should not perish, but have eternal life.";

/// The comparison narrowed to KJV and WEB (each holding only John 3:16) at John 3:16.
fn kjv_web_harness(cx: &mut TestAppContext, name: &str) -> (T, TabId) {
    let mut resources = fixtures();
    resources.push(bible("kjv", "KJV", &[(jn(3, 16), KJV_JN_3_16)], None, &[]));
    resources.push(bible("web", "WEB", &[(jn(3, 16), WEB_JN_3_16)], None, &[]));
    let t = launch_with(cx, name, &resources);
    let (_, cmp) = open_comparison(cx, &t);
    for id in PREFERRED {
        run_ok(cx, &t, "compare.bible", json!({ "tab": cmp.0, "id": id }));
    }
    for id in ["kjv", "web"] {
        let shown = cx.update(|cx| {
            let s = t.shell.read(cx).session();
            s.workspace
                .tab(cmp)
                .unwrap()
                .comparison
                .bibles(&s.library)
                .contains(&id.to_string())
        });
        if !shown {
            run_ok(cx, &t, "compare.bible", json!({ "tab": cmp.0, "id": id }));
        }
    }
    go(cx, &t, cmp, "Jn 3:16");
    (t, cmp)
}

#[gpui_kit::test]
fn diff_marks_known_kjv_web_wording_differences_in_jn_3_16(cx: &mut TestAppContext) {
    let (t, cmp) = kjv_web_harness(cx, "kjv-web");
    let b = with_pane(cx, &t, cmp, |p| {
        (p.view().blocks().iter())
            .find(|b| b.verse == jn(3, 16))
            .cloned()
            .unwrap()
    });
    assert_eq!(b.cells.len(), 2);
    assert_eq!(b.cells[0].marks, Marks::Base);
    let Marks::Diff(d) = &b.cells[1].marks else {
        panic!("{:?}", b.cells[1].marks)
    };
    let words: Vec<&str> = d.changed.iter().map(|r| &WEB_JN_3_16[r.clone()]).collect();
    assert_eq!(words, ["one", "and", "whoever", "believes", "eternal"]);
    assert_eq!(d.missing, [WEB_JN_3_16.find("Son").unwrap()]);
    let texts = texts_in(cx, &t, cmp);
    assert!(texts.iter().any(|s| s == "KJV") && texts.iter().any(|s| s == "WEB"));
    // Painted: a tint per changed word, and the ‸ before "Son".
    let drawn = comparison::observed::comparisons();
    let c = drawn.last().expect("the comparison painted its marks");
    assert_eq!(c.tints.len(), 5, "{:?}", c.tints);
    assert_eq!(c.carets.len(), 1, "{:?}", c.carets);
    close(cx, t);
}

/// The egui Shell's one `docs` cache: a Bible open in a reading pane is compared without being
/// read again, and a Bible compared once is kept until it is removed or replaced (× then + Bible,
/// a Text Comparison closed and opened again).
#[gpui_kit::test]
fn a_compared_bible_is_read_once_and_kept(cx: &mut TestAppContext) {
    let t = launch_with(cx, "read-once", &fixtures());
    let before = comparison::resource_reads();
    let (_, cmp) = open_comparison(cx, &t);
    // TB is open in its Tab: only HEB and HNUM are read.
    assert_eq!(comparison::resource_reads() - before, 2);
    let compared = |cx: &mut TestAppContext| with_pane(cx, &t, cmp, |p| p.chips().bibles.len());
    assert_eq!(compared(cx), 3);
    run_ok(
        cx,
        &t,
        "compare.bible",
        json!({ "tab": cmp.0, "id": "heb-num" }),
    );
    settle_all(cx, &t);
    assert_eq!(compared(cx), 2);
    run_ok(
        cx,
        &t,
        "compare.bible",
        json!({ "tab": cmp.0, "id": "heb-num" }),
    );
    settle_all(cx, &t);
    assert_eq!(compared(cx), 3);
    assert_eq!(comparison::resource_reads() - before, 2, "× then + Bible");
    run_ok(cx, &t, "tab.close", json!({ "tab": cmp.0 }));
    settle_all(cx, &t);
    let (_, cmp) = open_comparison(cx, &t);
    assert_eq!(with_pane(cx, &t, cmp, |p| p.chips().bibles.len()), 3);
    assert!(with_pane(cx, &t, cmp, |p| p.errors().is_empty()));
    assert_eq!(
        comparison::resource_reads() - before,
        2,
        "closed and opened again"
    );
    close(cx, t);
}

/// Open Resource `id` in a Tab of the focused Panel.
fn open_resource(cx: &mut TestAppContext, t: &T, id: &str) -> TabId {
    let tab = run_ok(cx, t, "resource.open", json!({ "id": id }))["tab"]
        .as_u64()
        .map(TabId)
        .unwrap();
    settle_all(cx, t);
    tab
}

/// The egui Shell's one `docs` is filled by its Resource Tabs too: a Bible read for a Tab since
/// closed is compared without being read again.
#[gpui_kit::test]
fn a_bible_read_for_a_closed_tab_is_compared_without_reading_it(cx: &mut TestAppContext) {
    let t = launch_with(cx, "read-once-closed-tab", &fixtures());
    let before = comparison::resource_reads();
    let heb = open_resource(cx, &t, "heb-test");
    assert_eq!(
        comparison::resource_reads() - before,
        1,
        "HEB read for its Tab"
    );
    run_ok(cx, &t, "tab.close", json!({ "tab": heb.0 }));
    settle_all(cx, &t);
    let (_, cmp) = open_comparison(cx, &t);
    assert_eq!(with_pane(cx, &t, cmp, |p| p.chips().bibles.len()), 3);
    assert!(with_pane(cx, &t, cmp, |p| p.errors().is_empty()));
    assert_eq!(
        comparison::resource_reads() - before,
        2,
        "only HNUM read for the comparison"
    );
    close(cx, t);
}

/// The same the other way: a Bible compared first is opened in a Tab without being read again.
#[gpui_kit::test]
fn a_compared_bible_opens_in_a_tab_without_reading_it(cx: &mut TestAppContext) {
    let t = launch_with(cx, "read-once-then-tab", &fixtures());
    let before = comparison::resource_reads();
    let (tb, _) = open_comparison(cx, &t);
    assert_eq!(comparison::resource_reads() - before, 2, "HEB and HNUM");
    focus(cx, &t, tb);
    let hnum = open_resource(cx, &t, "heb-num");
    let opened = cx.update(|cx| {
        let s = t.shell.read(cx);
        s.pane(hnum)
            .map(|p| p.read(cx).view().doc.manifest.resource_id.clone())
    });
    assert_eq!(opened.as_deref(), Some("heb-num"));
    assert_eq!(
        comparison::resource_reads() - before,
        2,
        "HNUM opened in a Tab after it was compared"
    );
    close(cx, t);
}

/// Details is kept open per message, as egui keeps it (its memory, keyed by the message):
/// after a Retry that reads the Bible, the same failure again shows its error still open; a
/// different message shows folded away.
#[gpui_kit::test]
fn details_stay_open_for_the_same_message_after_a_retry(cx: &mut TestAppContext) {
    let t = launch_with(cx, "details-kept", &fixtures());
    let (path, away) = unreadable(cx, &t, "heb-num");
    let (_, cmp) = open_comparison(cx, &t);
    let error = with_pane(cx, &t, cmp, |p| p.errors()["heb-num"].clone());
    click(cx, &t, "Details");
    assert!(named(cx, &t).iter().any(|s| s.contains(&error)));
    std::fs::rename(&away, &path).unwrap();
    click(cx, &t, "Retry");
    settle_all(cx, &t);
    assert!(with_pane(cx, &t, cmp, |p| p.errors().is_empty()));
    assert!(
        !named(cx, &t)
            .iter()
            .any(|s| s == "HNUM could not be opened.")
    );
    // HNUM fails again: the same message, its Details still open.
    unreadable(cx, &t, "heb-num");
    settle_all(cx, &t);
    let shown = named(cx, &t);
    assert!(shown.iter().any(|s| s == "HNUM could not be opened."));
    assert!(shown.iter().any(|s| s.contains(&error)), "{shown:?}");
    assert!(shown.iter().any(|s| s == "Hide details"));
    // HEB fails too: a different message, folded away.
    unreadable(cx, &t, "heb-test");
    settle_all(cx, &t);
    let shown = named(cx, &t);
    assert!(
        shown.iter().any(|s| s == "HEB, HNUM could not be opened."),
        "{shown:?}"
    );
    assert!(!shown.iter().any(|s| s.contains(&error)), "{shown:?}");
    assert!(shown.iter().any(|s| s == "Details"));
    close(cx, t);
}

/// Egui compares as the Tab is drawn: a Text Comparison behind another Tab in its Panel does
/// not follow its Link set until it shows again.
#[gpui_kit::test]
fn a_text_comparison_behind_another_tab_compares_when_it_shows(cx: &mut TestAppContext) {
    let (t, tb, cmp) = harness(cx, "hidden");
    go(cx, &t, tb, "Gen 31:1");
    let at = |cx: &mut TestAppContext| with_pane(cx, &t, cmp, |p| p.view().current_location());
    assert_eq!(at(cx), Some(ge(31, 1)));
    // Favorites opens over it, in its Panel.
    focus(cx, &t, cmp);
    let over = run_ok(cx, &t, "tool.favorites", json!({}))["tab"]
        .as_u64()
        .map(TabId)
        .unwrap();
    settle_all(cx, &t);
    let shown = cx.update(|cx| {
        let ws = &t.shell.read(cx).session().workspace;
        ws.panel_of(cmp).and_then(|p| ws.active_in(p))
    });
    assert_eq!(shown, Some(over), "Favorites is over the Text Comparison");
    go(cx, &t, tb, "Gen 32:1");
    assert_eq!(
        location(cx, &t, cmp),
        Some(ge(32, 1)),
        "its Link set moved it"
    );
    assert_eq!(at(cx), Some(ge(31, 1)), "not compared while hidden");
    cx.update(|cx| {
        t.shell.update(cx, |s, cx| {
            s.session_mut().workspace.focus(cmp);
            cx.notify();
        })
    });
    settle_all(cx, &t);
    assert_eq!(at(cx), Some(ge(32, 1)), "compared once shown");
    close(cx, t);
}

/// Move Tab `tab`'s dock panel onto the tab group showing Tab `onto`, activated (the dock's own
/// drop, as a dragged tab lands on a group's content), in the dock `dock` of `window`.
fn drop_onto(
    cx: &mut TestAppContext,
    t: &T,
    window: gpui_kit::AnyWindowHandle,
    floating: Option<obs_engine::WindowId>,
    tab: TabId,
    onto: TabId,
) {
    use gpui_kit::base::dock::{DockPlacement, InsertTarget, PanelId as DockPanelId};
    cx.update_window(window, |_, window, cx| {
        let (dock, id, node) = {
            let s = t.shell.read(cx);
            let (dock, map) = match floating {
                Some(w) => (s.floating_dock(w), s.floating_dock_map(w)),
                None => (s.dock(), Some(s.dock_map())),
            };
            let (dock, map) = (dock.unwrap().clone(), map.unwrap());
            let id = DockPanelId::from(map.views[&tab].entity_id());
            let onto = DockPanelId::from(map.views[&onto].entity_id());
            let layout = dock.read(cx).layout(DockPlacement::Center).unwrap();
            (dock, id, layout.find_panel_node(onto).unwrap())
        };
        dock.update(cx, |d, cx| {
            let target = InsertTarget::Tabs {
                node,
                ix: None,
                activate: true,
            };
            d.move_panel(id, target, window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    settle_all(cx, t);
}

/// Egui compares the Tab it draws: a Text Comparison dropped onto another tab group is shown
/// there (the dock activates it; the engine's Panel keeps its Tab until one is clicked), so it
/// follows its Link set at once.
#[gpui_kit::test]
fn a_text_comparison_dropped_onto_another_group_compares_as_it_shows(cx: &mut TestAppContext) {
    let (t, tb, cmp) = harness(cx, "dropped");
    go(cx, &t, tb, "Gen 31:1");
    let at = |cx: &mut TestAppContext| with_pane(cx, &t, cmp, |p| p.view().current_location());
    assert_eq!(at(cx), Some(ge(31, 1)));
    drop_onto(cx, &t, t.handle, None, cmp, tb);
    let (panel, active) = cx.update(|cx| {
        let ws = &t.shell.read(cx).session().workspace;
        (
            ws.panel_of(cmp),
            ws.panel_of(cmp).and_then(|p| ws.active_in(p)),
        )
    });
    assert_eq!(
        panel,
        cx.update(|cx| t.shell.read(cx).session().workspace.panel_of(tb))
    );
    assert_ne!(active, Some(cmp), "the engine still shows TB in the Panel");
    go(cx, &t, tb, "Gen 32:1");
    assert_eq!(location(cx, &t, cmp), Some(ge(32, 1)));
    assert_eq!(at(cx), Some(ge(32, 1)), "the dropped comparison follows");
    assert!(texts_in(cx, &t, cmp).iter().any(|s| s == "Genesis 32:1"));
    close(cx, t);
}

/// The same in a floating window (#388): a Text Comparison its dock shows there after a drop
/// follows its Link set though the engine's Panel keeps the Tab it showed.
#[gpui_kit::test]
fn a_text_comparison_dropped_in_a_floating_window_compares_as_it_shows(cx: &mut TestAppContext) {
    let (t, tb, cmp) = harness(cx, "dropped-floating");
    go(cx, &t, tb, "Gen 31:1");
    run_ok(cx, &t, "tab.float", json!({ "tab": cmp.0 }));
    settle_all(cx, &t);
    focus(cx, &t, cmp);
    let over = run_ok(cx, &t, "tool.favorites", json!({}))["tab"]
        .as_u64()
        .map(TabId)
        .unwrap();
    settle_all(cx, &t);
    let (w, f) = t.shell.read_with(cx, |s, _| {
        let w = s.floating_windows()[0];
        (w, s.floating_window(w).expect("its window is open"))
    });
    let shown = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            let ws = &t.shell.read(cx).session().workspace;
            (ws.panel_of(over) == ws.panel_of(cmp))
                .then(|| ws.panel_of(cmp).and_then(|p| ws.active_in(p)))
        })
    };
    assert_eq!(
        shown(cx),
        Some(Some(over)),
        "Favorites over it in its window"
    );
    let at = |cx: &mut TestAppContext| with_pane(cx, &t, cmp, |p| p.view().current_location());
    go(cx, &t, tb, "Gen 32:1");
    assert_eq!(at(cx), Some(ge(31, 1)), "not compared while hidden");
    drop_onto(cx, &t, f, Some(w), cmp, over);
    assert_eq!(
        shown(cx),
        Some(Some(over)),
        "the engine still shows Favorites"
    );
    go(cx, &t, tb, "Gen 33:1");
    assert_eq!(at(cx), Some(ge(33, 1)), "the dropped comparison follows");
    let _ = cx.update_window(f, |_, window, _| window.remove_window());
    close(cx, t);
}

/// Move Resource `id`'s file away (as when a disk fails) and let go of it as on Removed (the
/// egui `unreadable` takes it out of the Shell's `docs`); returns where it went.
fn unreadable(
    cx: &mut TestAppContext,
    t: &T,
    id: &str,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let path = cx.update(|cx| {
        t.shell
            .read(cx)
            .session()
            .library
            .get(id)
            .unwrap()
            .path
            .clone()
    });
    let away = path.with_extension("obr-away");
    std::fs::rename(&path, &away).unwrap();
    cx.update(|cx| {
        t.shell.update(cx, |s, cx| {
            (s.session_mut().workspace).push_effect(obs_engine::Effect::Removed(id.into()));
            cx.notify();
        })
    });
    frame(cx, t);
    (path, away)
}

/// The accessible labels in the last frame.
fn named(cx: &mut TestAppContext, t: &T) -> Vec<String> {
    frame(cx, t);
    labels(cx, t)
}

#[gpui_kit::test]
fn unavailable_selected_bibles_keep_rows_and_retry_only_on_request(cx: &mut TestAppContext) {
    for (id, is_base) in [("heb-num", false), ("test-bible", true)] {
        let t = launch_with(cx, &format!("unavailable-{id}"), &fixtures());
        let (path, away) = unreadable(cx, &t, id);
        let cmp = run_ok(
            cx,
            &t,
            "tool.text_comparison",
            json!({ "passage": "Gen 31:55" }),
        )["tab"]
            .as_u64()
            .map(TabId)
            .unwrap();
        settle_all(cx, &t);
        assert_eq!(
            with_pane(cx, &t, cmp, |p| p
                .view()
                .blocks()
                .last()
                .unwrap()
                .cells
                .len()),
            3
        );
        let errors = with_pane(cx, &t, cmp, |p| p.errors().clone());
        assert_eq!(errors.len(), 1);
        let error = errors[id].clone();
        let message = if is_base {
            BASE_UNAVAILABLE
        } else {
            UNAVAILABLE
        };
        // #223: the plain message on the page, never the error itself.
        let shown = texts_in(cx, &t, cmp);
        assert!(shown.iter().any(|s| s == message), "{shown:?}");
        assert!(!shown.iter().any(|s| s.contains(&error)));
        assert!(!named(cx, &t).iter().any(|s| s.contains(&error)));
        let abbreviation = if is_base { "TB" } else { "HNUM" };
        let said = format!("{abbreviation} could not be opened.");
        assert!(named(cx, &t).contains(&said), "{:?}", named(cx, &t));
        assert!(named(cx, &t).iter().any(|s| s == "Retry"));
        // Details shows the error on demand; Hide details folds it away.
        click(cx, &t, "Details");
        assert!(
            named(cx, &t).iter().any(|s| s.contains(&error)),
            "Details does not show the error: {:?}",
            named(cx, &t)
        );
        click(cx, &t, "Hide details");
        assert!(!named(cx, &t).iter().any(|s| s.contains(&error)));
        assert!(texts_in(cx, &t, cmp).iter().any(|s| s == abbreviation));
        if is_base {
            let none = with_pane(cx, &t, cmp, |p| {
                (p.view().blocks().iter())
                    .flat_map(|b| &b.cells)
                    .all(|c| c.marks == Marks::None)
            });
            assert!(none, "no diff against an unavailable base");
        }
        // Even if reading could now succeed, frames keep the failure.
        std::fs::rename(&away, &path).unwrap();
        frames(cx, &t, 4);
        assert_eq!(with_pane(cx, &t, cmp, |p| p.errors()[id].clone()), error);
        assert!(texts_in(cx, &t, cmp).iter().any(|s| s == message));
        click(cx, &t, "Retry");
        settle_all(cx, &t);
        assert!(with_pane(cx, &t, cmp, |p| p.errors().is_empty()));
        assert!(!texts_in(cx, &t, cmp).iter().any(|s| s == message));
        let block = with_pane(cx, &t, cmp, |p| p.view().blocks().last().cloned().unwrap());
        assert_eq!(block.cells[0].marks, Marks::Base);
        assert!(matches!(block.cells[2].marks, Marks::Diff(_)));
        close(cx, t);
    }
}

/// The egui Shell gives every Text Comparison a fresh `TabUi` when a Bible is replaced and when
/// the Workspace is rebuilt: a failure fixed by the new file goes without Retry, and a rebuilt
/// Tab keeps no Find bar or failure of the one whose id it reuses.
#[gpui_kit::test]
fn a_replaced_bible_or_a_rebuild_starts_the_comparison_afresh(cx: &mut TestAppContext) {
    let t = launch_with(cx, "afresh", &fixtures());
    let (path, away) = unreadable(cx, &t, "heb-num");
    let (_, cmp) = open_comparison(cx, &t);
    assert!(with_pane(cx, &t, cmp, |p| p
        .errors()
        .contains_key("heb-num")));
    std::fs::rename(&away, &path).unwrap();
    frames(cx, &t, 2);
    assert!(with_pane(cx, &t, cmp, |p| p
        .errors()
        .contains_key("heb-num")));
    let push = |cx: &mut TestAppContext, effect: obs_engine::Effect| {
        cx.update(|cx| {
            t.shell.update(cx, |s, cx| {
                s.session_mut().workspace.push_effect(effect);
                cx.notify();
            })
        });
        settle_all(cx, &t);
    };
    push(cx, obs_engine::Effect::Replaced("heb-num".into()));
    assert!(with_pane(cx, &t, cmp, |p| p.errors().is_empty()));
    assert!(
        !named(cx, &t)
            .iter()
            .any(|s| s == "HNUM could not be opened.")
    );

    // A rebuild: the Tab's Find bar and a failure do not carry over.
    let (path, away) = unreadable(cx, &t, "heb-test");
    run_ok(cx, &t, "tab.find", json!({ "tab": cmp.0, "text": "Laban" }));
    settle_all(cx, &t);
    assert!(with_pane(cx, &t, cmp, |p| p.find().is_some()));
    assert!(with_pane(cx, &t, cmp, |p| p
        .errors()
        .contains_key("heb-test")));
    std::fs::rename(&away, &path).unwrap();
    push(cx, obs_engine::Effect::Rebuild);
    assert!(with_pane(cx, &t, cmp, |p| p.find().is_none()));
    assert!(with_pane(cx, &t, cmp, |p| p.errors().is_empty()));
    close(cx, t);
}

#[gpui_kit::test]
fn comparison_publishes_visible_bible_text_and_reference_labels_to_accesskit(
    cx: &mut TestAppContext,
) {
    let (t, cmp) = kjv_web_harness(cx, "a11y");
    let document = elements(cx, &t)
        .into_iter()
        .find(|e| e.role() == Some(Role::Document) && e.label() == Some("Text Comparison"))
        .expect("the blocks are one Document named Text Comparison");
    assert!(document.visible());
    let rows = paragraphs(cx, &t);
    assert!(
        !rows.is_empty() && rows.len() < 36 * 2,
        "only visible Verse rows published: {rows:?} {:?}",
        elements(cx, &t)
            .iter()
            .filter(|e| e.role() == Some(Role::Paragraph))
            .map(|e| (e.label().map(str::to_string), e.visible(), e.bounds()))
            .collect::<Vec<_>>()
    );
    // The rows are the Document's children (inside the blocks).
    let blocks = gpui_kit::ElementId::NamedInteger("compare-blocks".into(), cmp.0);
    let outside: Vec<String> = (elements(cx, &t).into_iter())
        .filter(|e| e.role() == Some(Role::Paragraph) && e.visible())
        .filter(|e| !e.path().contains(&blocks))
        .filter_map(|e| e.label().map(str::to_string))
        .collect();
    assert!(outside.is_empty(), "rows outside the blocks: {outside:?}");
    for (bible, text) in [("KJV", KJV_JN_3_16), ("WEB", WEB_JN_3_16)] {
        let (_, value, bounds) = rows
            .iter()
            .find(|(name, ..)| name.starts_with(&format!("{bible} — John 3:16")))
            .unwrap_or_else(|| panic!("no {bible} row: {rows:?}"));
        assert_eq!(value, text);
        assert!(f32::from(bounds.size.height) > 0.0);
    }
    go(cx, &t, cmp, "Jn 3:1");
    assert!(
        !paragraphs(cx, &t)
            .iter()
            .any(|(name, ..)| name.contains("John 3:16"))
    );
    close(cx, t);
}

/// Every label in the blocks is drawn in the Page tone's colours, in every Theme and Page tone:
/// the Bibles' abbreviations in ink, the rest (references, notes, Absent) in the verse-number
/// colour, each readable on the page.
#[gpui_kit::test]
fn comparison_body_labels_use_page_colours_for_every_theme_and_tone(cx: &mut TestAppContext) {
    let (t, _, cmp) = harness(cx, "colours");
    for (_, theme, _) in obs_engine::Theme::ALL {
        run_ok(cx, &t, "view.theme", json!({ "value": theme }));
        for (_, tone, _) in obs_engine::PageTone::ALL {
            run_ok(cx, &t, "view.page_tone", json!({ "value": tone }));
            let palette = cx.update(|cx| {
                let look = obs_ui_gpui::theme::look(cx);
                obs_ui_gpui::reading::palette_for(t.shell.read(cx).session(), &look)
            });
            let hsla =
                |c: obs_engine::Rgb| -> gpui_kit::Hsla { obs_ui_gpui::tokens::rgba(c).into() };
            let mut found = Vec::new();
            for passage in ["Gen 31:55", "Gen 1:1"] {
                go(cx, &t, cmp, passage);
                for (text, color) in comparison::observed::labels() {
                    let expected = if ["TB", "HEB", "HNUM"].contains(&text.as_str()) {
                        palette.ink
                    } else {
                        palette.verse_number
                    };
                    assert_eq!(color, hsla(expected), "{theme}/{tone}: {text}");
                    assert!(
                        obs_reading::contrast(expected, palette.page) >= 4.5,
                        "{theme}/{tone}: {text}"
                    );
                    found.push(text);
                }
            }
            for want in ["TB", "HEB", "HNUM", "32:1", ABSENT, NOT_COMPARED] {
                assert!(
                    found.iter().any(|s| s == want),
                    "{theme}/{tone}: {want} missing"
                );
            }
        }
    }
    close(cx, t);
}

/// The Text Comparison surface of the egui `page_tone_tests::every_reading_surface_follows_the_\
/// theme_with_page_tone_auto` (#240): with Page tone Auto, Genesis 1:1-3 compared is on the
/// Paper page in Light and on the Dark page in Dark, its labels in that tone's colours.
#[gpui_kit::test]
fn every_reading_surface_follows_the_theme_with_page_tone_auto(cx: &mut TestAppContext) {
    let t = launch_with(cx, "page-tone", &fixtures());
    run_ok(cx, &t, "view.page_tone", json!({ "value": "auto" }));
    let cmp = run_ok(
        cx,
        &t,
        "tool.text_comparison",
        json!({ "passage": "Gen 1:1-3", "split": true }),
    )["tab"]
        .as_u64()
        .map(TabId)
        .unwrap();
    settle_all(cx, &t);
    let hsla = |c: obs_engine::Rgb| -> gpui_kit::Hsla { obs_ui_gpui::tokens::rgba(c).into() };
    for (theme, palette, other) in [
        ("light", TonePalette::PAPER, TonePalette::DARK),
        ("dark", TonePalette::DARK, TonePalette::PAPER),
    ] {
        run_ok(cx, &t, "view.theme", json!({ "value": theme }));
        settle_all(cx, &t);
        assert_eq!(with_pane(cx, &t, cmp, |p| p.palette()), palette, "{theme}");
        let pane = with_pane(cx, &t, cmp, |p| p.bounds());
        let drawn = comparison::observed::comparisons();
        let c = (drawn.iter())
            .find(|c| c.pane == pane)
            .unwrap_or_else(|| panic!("{theme}: the comparison painted no page"));
        assert_eq!(c.page, hsla(palette.page), "{theme}: the page");
        assert_ne!(c.page, hsla(other.page), "{theme}: the other tone's page");
        let labels = comparison::observed::labels();
        assert!(!labels.is_empty(), "{theme}: no labels");
        for (text, color) in labels {
            assert!(
                color == hsla(palette.ink) || color == hsla(palette.verse_number),
                "{theme}: {text} is not in the tone's colours"
            );
            assert!(
                color != hsla(other.ink) && color != hsla(other.verse_number),
                "{theme}: {text} is in the other tone's colours"
            );
        }
    }
    close(cx, t);
}

// ------------------------------------------------------------------------------------------
// compare_view.rs's own tests.

fn laid(text: &str, rtl: bool, width: f32) -> LaidBlock {
    let para = snippet_paragraph(text, ColorRole::Ink, rtl, &TextSettings::default());
    obs_reading::lay_out(&para, width)
}

/// The x where `word` starts on the first line it is on.
fn word_x(laid: &LaidBlock, text: &str, word: &str) -> f32 {
    let at = text.find(word).unwrap();
    range_rects(laid, &(at..at + word.len()))[0][0]
}

#[test]
fn jn_3_16_web_differences_are_tinted_word_by_word_with_a_caret_before_son() {
    let d = obs_engine::word_diff(KJV_JN_3_16, WEB_JN_3_16);
    let laid = laid(WEB_JN_3_16, false, 260.0);
    assert!(laid.lines.len() > 2, "wraps over several lines");
    // One tint per changed word ("one and" are adjacent but separate tokens).
    let tints: Vec<_> = d.changed.iter().map(|r| range_rects(&laid, r)).collect();
    assert_eq!(tints.len(), 5);
    for (r, rects) in d.changed.iter().zip(&tints) {
        assert_eq!(rects.len(), 1, "{:?}", &WEB_JN_3_16[r.clone()]);
        let [x0, y0, x1, y1] = rects[0];
        assert!(x1 > x0 && y1 > y0);
    }
    // ‸ for the missing "begotten" sits at the left edge of "Son".
    let [caret] = d.missing[..] else {
        panic!("{:?}", d.missing)
    };
    let [x, top, bottom] = caret_at(&laid, caret).unwrap();
    assert!((x - word_x(&laid, WEB_JN_3_16, "Son")).abs() < 0.5);
    assert!(bottom > top);
    // Missing words at the very end go after the last word.
    let [end_x, ..] = caret_at(&laid, WEB_JN_3_16.len()).unwrap();
    let last = laid.lines.last().unwrap();
    let right = last.items.iter().map(|i| i.x + i.width).fold(0.0, f32::max);
    assert!(end_x <= right + 0.5 && end_x > right - 20.0);
}

#[test]
fn hebrew_rows_are_laid_out_right_to_left() {
    let text = "בְּרֵאשִׁית בָּרָא אֱלֹהִים";
    let laid = laid(text, true, 400.0);
    let first = word_x(&laid, text, "בְּרֵאשִׁית");
    let second = word_x(&laid, text, "בָּרָא");
    assert!(first > second, "the first word is on the right");
    // A ‸ before the second word sits at its right edge.
    let at = text.find("בָּרָא").unwrap();
    let [x, ..] = caret_at(&laid, at).unwrap();
    assert!(x > second);
}

/// A Find match (#175) or a changed range starting or ending inside a ligature marks the
/// whole ligature.
#[test]
fn a_range_inside_a_ligature_marks_the_ligature() {
    let text = "the first fish";
    let laid = laid(text, false, 400.0);
    let fi = text.find("fi").unwrap();
    let ligature = laid
        .lines
        .iter()
        .flat_map(|l| &l.items)
        .flat_map(obs_layout::LaidItem::clusters)
        .find(|(bytes, _, _)| bytes.start == fi)
        .unwrap();
    assert_eq!(ligature.0, fi..fi + 2, "the body font forms an fi ligature");
    let [[x0, _, x1, _]] = range_rects(&laid, &(fi + 1..fi + 2))[..] else {
        panic!("the \"i\" of \"first\" is marked");
    };
    assert!((x0 - ligature.1).abs() < 0.5 && (x1 - ligature.2).abs() < 0.5);
    // "irst": the ligature and the letters after it, one rectangle.
    let [[x0, _, x1, _]] = range_rects(&laid, &(fi + 1..fi + 5))[..] else {
        panic!("one rectangle over \"irst\"");
    };
    assert!((x0 - ligature.1).abs() < 0.5 && x1 > ligature.2);
    assert!(range_rects(&laid, &(fi + 1..fi + 1)).is_empty());
}

#[test]
fn a_reading_doc_answers_as_a_compared_bible() {
    use obs_engine::ComparedBible;
    let doc = obs_reading::ReadingDoc::from_resource(support::numbered_bible(
        "heb-num",
        "Hebrew-numbered",
        "HNUM",
        true,
    ));
    let b: &dyn ComparedBible = &doc;
    assert_eq!(b.language(), "en");
    assert!(b.verse_map().is_some());
    assert_eq!(b.verse_at(ge(32, 1)), Some((ge(32, 1), 1)));
    assert_eq!(b.verse_at(ge(31, 55)), None, "it ends chapter 31 at 54");
    let text = b.verse_text(ge(32, 1)).unwrap();
    assert!(!text.is_empty() && !text.contains("  ") && text.ends_with('.'));
    assert_eq!(text.trim(), text);
}

#[gpui_kit::test]
fn chapter_layout_is_virtualized_and_resize_keeps_the_current_location(cx: &mut TestAppContext) {
    let (t, _, cmp) = harness(cx, "virtual");
    run_ok(
        cx,
        &t,
        "compare.bible",
        json!({ "tab": cmp.0, "id": "heb-test" }),
    );
    run_ok(
        cx,
        &t,
        "compare.bible",
        json!({ "tab": cmp.0, "id": "heb-num" }),
    );
    go(cx, &t, cmp, "Gen 31:1");
    let (measured, blocks) = with_pane(cx, &t, cmp, |p| {
        let v = p.view();
        let measured = (0..v.blocks().len()).filter(|&i| v.is_measured(i)).count();
        (measured, v.blocks().len())
    });
    assert!(!with_pane(cx, &t, cmp, |p| p.view().has_pending()));
    assert!(
        measured > 0 && measured < 10,
        "only the viewport laid out: {measured}"
    );
    assert_eq!(blocks, 55, "the whole chapter is there");
    // Resize the window, and larger text: still on the same Verse.
    let verse = ge(31, 30);
    go(cx, &t, cmp, "Gen 31:30");
    gpui_kit::VisualTestContext::from_window(t.handle, cx)
        .simulate_resize(gpui_kit::size(px(900.0), px(600.0)));
    text_size(cx, &t, 24.0);
    settle_all(cx, &t);
    assert_eq!(
        with_pane(cx, &t, cmp, |p| p.view().current_location()),
        Some(verse)
    );
    close(cx, t);
}

/// The egui `pending_layouts_settle_after_text_disappears`: rows queued for layout, then a
/// move to where no row has text; the layouts drain and the window stops asking for frames.
fn pending_layouts_settle_after_text_disappears(cx: &mut TestAppContext, remove_bibles: bool) {
    let name = if remove_bibles {
        "drain-none"
    } else {
        "drain-absent"
    };
    let (t, _, cmp) = harness(cx, name);
    run_ok(
        cx,
        &t,
        "compare.bible",
        json!({ "tab": cmp.0, "id": "heb-test" }),
    );
    run_ok(
        cx,
        &t,
        "compare.bible",
        json!({ "tab": cmp.0, "id": "heb-num" }),
    );
    // Queue real work, then move before any frame can collect its result.
    cx.update(|cx| {
        t.shell.update(cx, |s, cx| {
            s.run("tab.go", &json!({ "tab": cmp.0, "text": "Gen 31:55" }));
            cx.notify();
        })
    });
    // The update drew the window (GPUI draws a notified window as the update ends): its rows
    // are queued, and no frame has collected them.
    assert!(
        with_pane(cx, &t, cmp, |p| p.view().current_location()
            == Some(ge(31, 55))
            && p.view().has_pending()),
        "the rows are queued for layout"
    );
    cx.update(|cx| {
        t.shell.update(cx, |s, cx| {
            if remove_bibles {
                s.run(
                    "compare.bible",
                    &json!({ "tab": cmp.0, "id": "test-bible" }),
                );
            }
            s.run("tab.go", &json!({ "tab": cmp.0, "text": "Gen 34:1" }));
            cx.notify();
        })
    });
    settle_all(cx, &t);
    let blocks = with_pane(cx, &t, cmp, |p| p.view().blocks().to_vec());
    assert!(!blocks.is_empty());
    assert!(blocks.iter().all(|b| {
        if remove_bibles {
            b.cells.is_empty()
        } else {
            b.cells.len() == 1 && matches!(b.cells[0].cell, Cell::Absent)
        }
    }));
    assert!(
        !with_pane(cx, &t, cmp, |p| p.view().has_pending()),
        "completed text layouts must drain"
    );
    // A textless comparison stops asking for frames (`scheduled_frames` panics otherwise).
    scheduled_frames(cx, &t);
    close(cx, t);
}

#[gpui_kit::test]
fn pending_layouts_drain_after_navigating_to_an_all_absent_chapter(cx: &mut TestAppContext) {
    pending_layouts_settle_after_text_disappears(cx, false);
}

#[gpui_kit::test]
fn pending_layouts_drain_after_removing_all_selected_bibles(cx: &mut TestAppContext) {
    pending_layouts_settle_after_text_disappears(cx, true);
}

#[gpui_kit::test]
fn wheel_exposes_the_bottom_of_a_final_block_taller_than_the_viewport(cx: &mut TestAppContext) {
    let resources: Vec<obs_model::Resource> = (0..6)
        .map(|i| {
            support::numbered_bible(
                &format!("bible-{i}"),
                "Numbered Bible",
                &format!("B{i}"),
                false,
            )
        })
        .collect();
    let t = launch_with(cx, "tall-block", &resources);
    let (_, cmp) = open_comparison(cx, &t);
    for i in 3..6 {
        run_ok(
            cx,
            &t,
            "compare.bible",
            json!({ "tab": cmp.0, "id": format!("bible-{i}") }),
        );
    }
    text_size(cx, &t, 28.0);
    go(cx, &t, cmp, "Gen 31:54-55");
    let verse = ge(31, 55);
    let (height, viewport) = with_pane(cx, &t, cmp, |p| {
        (p.view().block_height(1), p.view().viewport_height())
    });
    assert!(height > viewport, "{height} > {viewport}");
    // The wheel turned on until the view stops: the last block's height is measured as it
    // comes into view (egui's smooth scroll goes on over the frames after the wheel).
    let over = with_pane(cx, &t, cmp, |p| p.bounds().center());
    for _ in 0..3 {
        wheel(cx, &t, over, -10000.0);
        settle_all(cx, &t);
    }
    let (at, (_, offset), height) = with_pane(cx, &t, cmp, |p| {
        (
            p.view().current_location(),
            p.view().anchor(),
            p.view().block_height(1),
        )
    });
    assert_eq!(at, Some(verse));
    assert!(
        (offset - (height - viewport)).abs() < 0.5,
        "{offset} {height} {viewport}"
    );
    let bounds = with_pane(cx, &t, cmp, |p| p.bounds());
    let (_, text, row) = paragraphs(cx, &t)
        .into_iter()
        .find(|(name, ..)| name.starts_with("B5 — Genesis 31:55"))
        .expect("the last Bible's row is published after the wheel");
    assert!(text.ends_with('.'), "its text");
    // In a narrow slot the last row can itself be taller than the viewport. Its end,
    // not necessarily its start, must be in view after scrolling to the bottom.
    assert!(
        row.bottom() > bounds.top() && row.bottom() <= bounds.bottom() + px(0.5),
        "last row's end {row:?} in {bounds:?}"
    );
    close(cx, t);
}

#[gpui_kit::test]
fn tiny_and_nonpositive_viewports_render_without_panicking(cx: &mut TestAppContext) {
    let (t, tb, cmp) = harness(cx, "tiny");
    go(cx, &t, tb, "Gen 31:55");
    // The window shrinks 2 points at a time, so the pane (below the chrome) passes through
    // the egui test's heights: under a row tall (egui's 23 and 1), then none (0; GPUI's layout
    // gives no negative height, egui's -5).
    let mut heights = Vec::new();
    for height in (15..=200).rev().map(|h| h as f32 * 2.0) {
        gpui_kit::VisualTestContext::from_window(t.handle, cx)
            .simulate_resize(gpui_kit::size(px(600.0), px(height)));
        frames(cx, &t, 3);
        heights.push(f32::from(
            with_pane(cx, &t, cmp, |p| p.bounds()).size.height,
        ));
    }
    assert!(
        heights.iter().any(|h| *h > 0.0 && *h <= 24.0),
        "no pane a few points tall: {heights:?}"
    );
    assert!(
        heights.iter().any(|h| *h <= 0.0),
        "no empty pane: {heights:?}"
    );
    close(cx, t);
}

// ------------------------------------------------------------------------------------------
// The Find bar in a Text Comparison (find_tests.rs).

fn press_key(cx: &mut TestAppContext, t: &T, key: &str) {
    cx.update_window(t.handle, |_, w, cx| w.press(key, cx))
        .unwrap();
    cx.run_until_parked();
    settle_all(cx, t);
}

/// The current Find match's rectangles in the last frame.
fn current_hits() -> Vec<Bounds<Pixels>> {
    comparison::observed::comparisons()
        .iter()
        .flat_map(|c| c.found.iter().filter(|(_, cur)| *cur).map(|(r, _)| *r))
        .collect()
}

fn current_match(cx: &mut TestAppContext, t: &T, cmp: TabId) -> Option<usize> {
    with_pane(cx, t, cmp, |p| p.find().and_then(|b| b.current))
}

fn inside(outer: Bounds<Pixels>, r: Bounds<Pixels>) -> bool {
    r.origin.y >= outer.origin.y - px(0.5)
        && r.origin.y + r.size.height <= outer.origin.y + outer.size.height + px(0.5)
}

#[gpui_kit::test]
fn text_comparison_rows_are_found_and_stepped_through(cx: &mut TestAppContext) {
    let (t, _, cmp) = harness(cx, "find");
    focus(cx, &t, cmp);
    go(cx, &t, cmp, "Gen 31:1");
    // The keyboard in the comparison, then Ctrl+F.
    let at = with_pane(cx, &t, cmp, |p| p.bounds().center());
    click_at(cx, &t, at);
    press_key(cx, &t, "ctrl-f");
    assert_shows(cx, &t, obs_ui_gpui::find::FIND_HINT);
    type_text(cx, &t, "Laban");
    settle_all(cx, &t);
    let (rows, matches) = with_pane(cx, &t, cmp, |p| {
        (p.view().find_rows(), p.find().unwrap().matches().to_vec())
    });
    let expected: usize = rows
        .iter()
        .map(|(_, _, s)| s.matches("Laban").count())
        .sum();
    assert_eq!(matches.len(), expected);
    assert!(expected > 10);
    // Two Bibles share this text: the same verse's hits come row by row.
    assert!(matches.windows(2).all(|w| {
        (w[0].unit, w[0].row, w[0].range.start) < (w[1].unit, w[1].row, w[1].range.start)
    }));
    let viewport = with_pane(cx, &t, cmp, |p| p.bounds());
    for k in 1..=expected {
        press_key(cx, &t, "enter");
        assert_eq!(current_match(cx, &t, cmp), Some(k % expected));
        let hit = current_hits();
        assert_eq!(hit.len(), 1, "Enter #{k}: one current hit painted: {hit:?}");
        assert!(
            hit.iter().all(|r| inside(viewport, *r)),
            "Enter #{k}: the current hit {hit:?} is in the viewport {viewport:?}"
        );
    }
    // Esc closes the bar and clears the matches.
    press_key(cx, &t, "escape");
    assert!(with_pane(cx, &t, cmp, |p| p.find().is_none()));
    close(cx, t);
}

/// A Verse block taller than the view: stepping to a match in one of its lower rows scrolls
/// within the block until that match is inside the view.
#[gpui_kit::test]
fn text_comparison_steps_scroll_within_a_verse_block_taller_than_the_view(cx: &mut TestAppContext) {
    let (t, _, cmp) = harness(cx, "find-tall");
    gpui_kit::VisualTestContext::from_window(t.handle, cx)
        .simulate_resize(gpui_kit::size(px(900.0), px(560.0)));
    focus(cx, &t, cmp);
    go(cx, &t, cmp, "Gen 31:1");
    text_size(cx, &t, 26.0);
    let at = with_pane(cx, &t, cmp, |p| p.bounds().center());
    click_at(cx, &t, at);
    press_key(cx, &t, "ctrl-f");
    type_text(cx, &t, "Laban");
    settle_all(cx, &t);
    let found = with_pane(cx, &t, cmp, |p| p.find().unwrap().matches().to_vec());
    assert!(found.len() > 10, "{}", found.len());
    let viewport = with_pane(cx, &t, cmp, |p| p.bounds());
    let mut below_the_fold = 0;
    for k in 1..=found.len() {
        press_key(cx, &t, "enter");
        let i = k % found.len();
        assert_eq!(current_match(cx, &t, cmp), Some(i));
        let block = found[i].unit;
        let tall = with_pane(cx, &t, cmp, |p| {
            p.view().block_height(block) > p.view().viewport_height()
        });
        if tall && found[i].row > 0 {
            below_the_fold += 1;
        }
        let hit = current_hits();
        assert_eq!(hit.len(), 1, "Enter #{k}: one current hit painted: {hit:?}");
        assert!(
            hit.iter().all(|r| inside(viewport, *r)),
            "Enter #{k}: the current hit {hit:?} is inside the viewport {viewport:?}"
        );
    }
    assert!(
        below_the_fold > 0,
        "some hits sit in lower rows of a tall block"
    );
    close(cx, t);
}

// ------------------------------------------------------------------------------------------
// Each row's own Text size (resource_text_size_tests.rs).

/// Decision: a Text Comparison Tab draws each row at its Bible's own size, and its Aa button
/// and ⋯ row change the Bible last clicked into, named.
#[gpui_kit::test]
fn a_text_comparison_draws_each_row_at_its_bibles_size_and_sizes_the_one_clicked_into(
    cx: &mut TestAppContext,
) {
    let (t, tb, cmp) = harness(cx, "own-size");
    go(cx, &t, tb, "Gen 31:20");
    let rows = |cx: &mut TestAppContext| {
        with_pane(cx, &t, cmp, |p| {
            (0..3)
                .map(|r| p.view().row_settings(r).size)
                .collect::<Vec<_>>()
        })
    };
    let default = cx.update(|cx| t.shell.read(cx).session().text.size);
    assert_eq!(rows(cx), [default; 3]);
    // The first compared Bible until one is clicked into.
    frame(cx, &t);
    assert!(
        labels(cx, &t).iter().any(|l| l == "Text size for TB"),
        "{:?}",
        labels(cx, &t)
    );
    // Click into HEB's row (the second): the Aa button now names HEB.
    let heb = with_pane(cx, &t, cmp, |p| {
        p.row_bounds()
            .into_iter()
            .find(|(_, row, _)| *row == 1)
            .map(|(.., b)| b)
            .unwrap()
    });
    click_at(
        cx,
        &t,
        point(
            heb.origin.x + px(comparison::LABEL_WIDTH + 30.0),
            heb.origin.y + px(6.0),
        ),
    );
    let resource = cx.update(|cx| t.shell.read(cx).session().text_size_resource(cmp));
    assert_eq!(resource.as_deref(), Some("heb-test"));
    click(cx, &t, "Text size for HEB");
    assert_shows(cx, &t, "Text size · HEB");
    click(cx, &t, "Larger text for HEB");
    click(cx, &t, "Larger text for HEB");
    settle_all(cx, &t);
    assert_eq!(rows(cx), [default, default + 2.0, default]);
    close(cx, t);
}

/// Egui's `clicked()` takes any click on the pane: a click in the scroll bar's track beside a
/// row makes that row's Bible the one clicked into, and does not scroll (its `click_and_drag`
/// drags only past the click distance). At the chapter's first Verse the thumb is at the top
/// of the track, and the row is HEB's in the lowest block shown, well below it, where a jump
/// of the thumb to the pointer would bring another part of the chapter under it.
#[gpui_kit::test]
fn a_click_in_the_scroll_bar_beside_a_row_clicks_into_its_bible_without_scrolling(
    cx: &mut TestAppContext,
) {
    let (t, tb, cmp) = harness(cx, "track-click");
    go(cx, &t, tb, "Gen 31:1");
    let (pane, heb, before) = with_pane(cx, &t, cmp, |p| {
        let pane = p.bounds();
        let row = (p.row_bounds().into_iter())
            .filter(|(_, row, b)| *row == 1 && b.bottom() < pane.bottom())
            .map(|(.., b)| b)
            .max_by(|a, b| f32::from(a.origin.y).total_cmp(&f32::from(b.origin.y)))
            .unwrap();
        (pane, row, p.view().anchor())
    });
    // The view is at its top, so the thumb is too: a pane that jumped to the pointer or paged
    // would move the view (the #494 review's P2 7).
    assert_eq!(before, (0, 0.0), "the view starts at its top");
    // Use the actual pane and row edges: the HEB row moves when text wraps differently
    // in narrower panels. Its blocks are taller there, so the lowest whole HEB row is above
    // the middle, but still far below the thumb.
    assert!(
        heb.top() > pane.top() + pane.size.height * 0.3,
        "HEB's row {heb:?} sits low in the pane {pane:?}"
    );
    let at = point(pane.right() - px(2.0), heb.top() + px(4.0));
    assert!(pane.contains(&at) && heb.top() <= at.y && at.y < heb.bottom());
    let resource = |cx: &mut TestAppContext| {
        cx.update(|cx| t.shell.read(cx).session().text_size_resource(cmp))
    };
    assert_ne!(resource(cx).as_deref(), Some("heb-test"));
    click_at(cx, &t, at);
    assert_eq!(resource(cx).as_deref(), Some("heb-test"));
    let after = with_pane(cx, &t, cmp, |p| p.view().anchor());
    assert_eq!(after, before, "a click in the track does not scroll");
    close(cx, t);
}

/// Egui's `clicked()` is false for a drag: dragging the scroll bar's thumb from beside a row
/// does not make that row's Bible the one clicked into, and the drag scrolls once it moves past
/// the click distance (egui's `dragged()`).
#[gpui_kit::test]
fn a_thumb_drag_beside_a_row_does_not_click_into_its_bible(cx: &mut TestAppContext) {
    let (t, tb, cmp) = harness(cx, "track-drag");
    go(cx, &t, tb, "Gen 31:20");
    let (pane, hnum) = with_pane(cx, &t, cmp, |p| {
        let row = (p.row_bounds().into_iter())
            .find(|(_, row, _)| *row == 2)
            .map(|(.., b)| b)
            .unwrap();
        (p.bounds(), row)
    });
    let resource = |cx: &mut TestAppContext| {
        cx.update(|cx| t.shell.read(cx).session().text_size_resource(cmp))
    };
    assert_ne!(resource(cx).as_deref(), Some("heb-num"));
    let anchor = |cx: &mut TestAppContext| with_pane(cx, &t, cmp, |p| p.view().anchor());
    let before = anchor(cx);
    let from = point(
        pane.origin.x + pane.size.width - px(2.0),
        hnum.origin.y + px(4.0),
    );
    let to = point(from.x, from.y + px(60.0));
    cx.update_window(t.handle, |_, w, cx| {
        w.pointer_move(from, cx);
        w.pointer_down(from, cx);
        for step in 1..=10 {
            let at = point(from.x, from.y + px(6.0 * step as f32));
            w.dispatch_event(
                gpui_kit::MouseMoveEvent {
                    position: at,
                    pressed_button: Some(MouseButton::Left),
                    modifiers: Modifiers::default(),
                }
                .to_platform_input(),
                cx,
            );
            w.frame(cx);
        }
        w.pointer_up(to, cx);
    })
    .unwrap();
    settle_all(cx, &t);
    assert_ne!(
        resource(cx).as_deref(),
        Some("heb-num"),
        "a drag is no click"
    );
    assert_ne!(anchor(cx), before, "a drag past the click distance scrolls");
    close(cx, t);
}

// ------------------------------------------------------------------------------------------
// The right-click menu (context_menu_tests.rs).

fn menu_open(cx: &mut TestAppContext, t: &T) -> bool {
    cx.update(|cx| t.shell.read(cx).context_menu().is_some())
}

/// The Text Comparison half (the Search half is `tests/gpui/context_menu.rs`'s, #394): a
/// right-click on a Verse block offers its Verse, and Passage Guide opens there.
#[gpui_kit::test]
fn text_comparison_and_search_rows_offer_their_verse(cx: &mut TestAppContext) {
    let (t, cmp) = kjv_web_harness(cx, "menu-rows");
    let block = text_spot(cx, &t, cmp, "John 3:16");
    click_with(
        cx,
        &t,
        point(block.center().x, block.center().y + px(30.0)),
        MouseButton::Right,
        Modifiers::default(),
    );
    assert!(menu_open(cx, &t), "{:?}", labels(cx, &t));
    assert!(
        labels(cx, &t).iter().any(|l| l == "Copy with reference"),
        "{:?}",
        labels(cx, &t)
    );
    click(cx, &t, "Passage Guide");
    assert_eq!(
        focused_kind(cx, &t),
        Some(TabKind::Guide(obs_engine::Guide::PassageGuide))
    );
    close(cx, t);
}

#[gpui_kit::test]
fn comparison_copy_cites_the_rows_own_numbering(cx: &mut TestAppContext) {
    // TB, HEB and HNUM: HNUM numbers Genesis 32:1 what the Standard numbers 31:55.
    let (t, tb, cmp) = harness(cx, "menu-copy");
    go(cx, &t, tb, "Gen 31:55");
    // HNUM's row in the Gen 31:55 block, by its own number.
    let hnum = text_spot(cx, &t, cmp, "32:1");
    click_with(
        cx,
        &t,
        hnum.center(),
        MouseButton::Right,
        Modifiers::default(),
    );
    assert!(menu_open(cx, &t), "{:?}", labels(cx, &t));
    assert!(
        labels(cx, &t).iter().any(|l| l.contains("Gen 31:55")),
        "{:?}",
        labels(cx, &t)
    );
    click(cx, &t, "Copy with reference");
    let copied = cx
        .read_from_clipboard()
        .and_then(|c| c.text())
        .unwrap_or_default();
    assert!(copied.ends_with("\nGenesis 32:1 (HNUM)"), "{copied:?}");

    // TB's row in the same block: the Standard numbering is its own.
    let tb_row = drawn_in(cx, &t, cmp)
        .into_iter()
        .filter(|(s, b)| s == "TB" && b.origin.y < hnum.origin.y)
        .map(|(_, b)| b)
        .next_back()
        .expect("TB's row");
    click_with(
        cx,
        &t,
        tb_row.center(),
        MouseButton::Right,
        Modifiers::default(),
    );
    click(cx, &t, "Copy with reference");
    let copied = cx
        .read_from_clipboard()
        .and_then(|c| c.text())
        .unwrap_or_default();
    assert!(copied.ends_with("\nGenesis 31:55 (TB)"), "{copied:?}");
    close(cx, t);
}

// ------------------------------------------------------------------------------------------
// A narrow Panel (narrow_panels_tests.rs) and the error and empty states
// (pane_states_tests.rs).

/// GUIDES-15: the Bible chips wrap whole onto the next row, and each Bible's text wraps at the
/// Panel's width. As egui's `comparison_from_parallels`: the KJV's John, the Bibles with
/// Matthew 3:13-14 and the BSB's Parallel passages; a Passage Guide at Mark 1:9-11 (its
/// Commentaries and Cross-references folded away), then a click on "Matt 3:13-17" under
/// Parallel passages, which opens the Text Comparison in a narrow Panel beside the Guide.
/// egui's case; egui's checks (in a side Panel, the ASV, WEB and TAHOT chips inside its right
/// edge, nothing drawn past it) plus the KJV, TAGNT and range chips, each chip's left edge, the
/// range chip under the first and no text cut short.
#[gpui_kit::test]
fn a_text_comparison_beside_a_guide_wraps_its_chips_and_each_bibles_text(cx: &mut TestAppContext) {
    let mut resources = vec![obs_engine::testing::kjv_john()];
    resources.extend(support::matthew_bibles());
    resources.push(obs_engine::testing::bsb_parallels());
    let t = launch_with(cx, "narrow", &resources);
    let guide = run_ok(
        cx,
        &t,
        "guide.passage_guide",
        json!({ "passage": "Mark 1:9-11" }),
    )["tab"]
        .as_u64()
        .map(TabId)
        .unwrap();
    for section in ["commentaries", "cross_references"] {
        run_ok(
            cx,
            &t,
            "guide.collapse_section",
            json!({ "guide": "passage_guide", "section": section, "collapsed": true }),
        );
    }
    for _ in 0..600 {
        if shows(cx, &t, "Matt 3:13-17") {
            break;
        }
        settle_all(cx, &t);
    }
    let link = text_at(cx, &t, "Matt 3:13-17");
    click_at(cx, &t, link);
    settle_all(cx, &t);
    let cmp = tab_of(cx, &t, &TabKind::Tool(Tool::TextComparison)).expect("a Text Comparison");
    assert_eq!(
        focused_kind(cx, &t),
        Some(TabKind::Tool(Tool::TextComparison))
    );
    assert!(texts_in(cx, &t, cmp).iter().any(|s| s == "Matthew 3:13"));
    let panel = with_pane(cx, &t, cmp, |p| p.bounds());
    let (left, right) = (panel.origin.x, panel.origin.x + panel.size.width);
    // In a side Panel: the window's rightmost, narrow, the Guide's page to its left.
    let window = px(obs_ui_gpui::tokens::WINDOW_WIDTH);
    assert!(
        right > window * 0.9,
        "{panel:?} is not at the window's right"
    );
    // One fourth of reset's 2:1 row: egui adds weight 1.0 beside the Guide rather
    // than halving its slot (#455). The reading pane is inset from its slot edges.
    let quarter = window / 4.0;
    assert!(
        panel.size.width > quarter - px(24.0) && panel.size.width <= quarter,
        "{panel:?} is not a fourth of the window"
    );
    let header = cx
        .update_window(t.handle, |_, window, _| {
            let guide_view = gpui_kit::ElementId::NamedInteger("tab-view".into(), guide.0);
            texts(window)
                .into_iter()
                .find(|s| {
                    s.visible() && s.text() == "Mark 1:9-11" && s.path().contains(&guide_view)
                })
                .map(|s| s.bounds())
        })
        .unwrap()
        .expect("the Guide's heading");
    assert!(
        header.origin.x + header.size.width <= left,
        "the Guide {header:?} is not beside {panel:?}"
    );
    // The chips keep to the Panel, and wrap: the range chip goes under the first Bible's.
    for chip in ["KJV", "ASV", "WEB", "TAGNT", "TAHOT", "Matt 3:13-17"] {
        let r = text_spot(cx, &t, cmp, chip);
        assert!(
            r.origin.x >= left && r.origin.x + r.size.width <= right,
            "{chip} {r:?} {panel:?}"
        );
    }
    let first = text_spot(cx, &t, cmp, "KJV");
    let range = text_spot(cx, &t, cmp, "Matt 3:13-17");
    assert!(
        range.origin.y >= first.origin.y + first.size.height,
        "the chips are on one line: {first:?} {range:?}"
    );
    // Nothing drawn past the Panel's edge, and no text cut short.
    for (text, b) in drawn_in(cx, &t, cmp) {
        assert!(
            b.origin.x + b.size.width <= right + px(1.0),
            "{text:?} {b:?} past {panel:?}"
        );
        assert!(!text.contains('…'), "{text:?} is cut short");
    }
    let snippets = obs_ui_gpui::reading::observed::snippet_bounds();
    assert!(!snippets.is_empty());
    for b in snippets {
        assert!(
            b.origin.x + b.size.width <= right + px(1.0),
            "{b:?} past {panel:?}"
        );
    }
    close(cx, t);
}

/// The Text Comparison part of `error_states_hide_the_error_until_details_and_retry_asks_again`
/// ("Text Comparison: error"): KJV unreadable, the error only after Details, and Retry reads
/// it again at once (read on the UI thread, no loading state).
#[gpui_kit::test]
fn error_states_hide_the_error_until_details_and_retry_asks_again(cx: &mut TestAppContext) {
    let (session, lab) = support::session("compare-error");
    let t = open(cx, session, &lab.root.clone());
    let (path, away) = unreadable(cx, &t, "kjv-strongs");
    let cmp = run_ok(
        cx,
        &t,
        "tool.text_comparison",
        json!({ "passage": "Gen 1:1", "split": true }),
    )["tab"]
        .as_u64()
        .map(TabId)
        .unwrap();
    settle_all(cx, &t);
    assert_eq!(
        focused_kind(cx, &t),
        Some(TabKind::Tool(Tool::TextComparison))
    );
    assert!(
        named(cx, &t)
            .iter()
            .any(|s| s == "KJV could not be opened.")
    );
    let error = with_pane(cx, &t, cmp, |p| p.errors()["kjv-strongs"].clone());
    let raw = |cx: &mut TestAppContext| {
        named(cx, &t).iter().any(|s| s.contains(&error))
            || texts_in(cx, &t, cmp).iter().any(|s| s.contains(&error))
    };
    assert!(!raw(cx), "the raw error is on screen");
    click(cx, &t, "Details");
    assert!(raw(cx), "Details does not show the error");
    assert_shows(cx, &t, "Hide details");
    click(cx, &t, "Hide details");
    assert!(!raw(cx), "Hide details leaves the error shown");
    std::fs::rename(&away, &path).unwrap();
    click(cx, &t, "Retry");
    settle_all(cx, &t);
    assert!(
        !named(cx, &t)
            .iter()
            .any(|s| s == "KJV could not be opened."),
        "Retry did not read the Bible again"
    );
    close(cx, t);
    drop(lab);
}

/// The Text Comparison part of `no_tab_is_blank_in_an_empty_library`: with nothing in the
/// Library, it says what to do.
#[gpui_kit::test]
fn no_tab_is_blank_in_an_empty_library(cx: &mut TestAppContext) {
    let t = launch_with(cx, "empty", &[]);
    let cmp = run_ok(cx, &t, "tool.text_comparison", json!({ "split": true }))["tab"]
        .as_u64()
        .map(TabId)
        .unwrap();
    settle_all(cx, &t);
    let said = texts_in(cx, &t, cmp);
    assert!(said.iter().any(|s| s == NOTHING_TO_COMPARE), "{said:?}");
    close(cx, t);
}

// ------------------------------------------------------------------------------------------
// New: the keyboard alone, and a floated Text Comparison.

/// With the keyboard alone: Tab reaches each chip's ☆ and ×, + Bible (its menu adds a Bible
/// with Down and Enter, Esc closes it), the Differences switch and the blocks, which Page
/// Down, ↓, End and Home scroll, moving the Link set.
#[gpui_kit::test]
fn keyboard_only_text_comparison(cx: &mut TestAppContext) {
    let t = launch_with(cx, "keyboard", &fixtures());
    let (tb, cmp) = open_comparison(cx, &t);
    go(cx, &t, tb, "Gen 31:1");
    focus(cx, &t, cmp);
    // ☆ on HNUM with Enter: the ★ base.
    tab_to(cx, &t, "Compare the others with HNUM");
    press(cx, &t, "enter");
    settle_all(cx, &t);
    let base = cx.update(|cx| {
        let s = t.shell.read(cx).session();
        s.workspace.tab(cmp).unwrap().comparison.base.clone()
    });
    assert_eq!(base.as_deref(), Some("heb-num"));
    // × on HEB removes it.
    tab_to(cx, &t, "Remove HEB");
    press(cx, &t, "enter");
    settle_all(cx, &t);
    let compared = |cx: &mut TestAppContext| {
        with_pane(cx, &t, cmp, |p| p.chips().bibles.clone())
            .into_iter()
            .any(|(id, _)| id == "heb-test")
    };
    assert!(!compared(cx), "HEB was removed");
    // + Bible: its menu takes the keyboard; Esc closes it and gives it back; Enter on its
    // item adds HEB again.
    tab_to(cx, &t, "+ Bible");
    press(cx, &t, "enter");
    assert_eq!(
        focused(cx, &t).as_deref(),
        Some("HEB — Hebrew test"),
        "{:?}",
        labels(cx, &t)
    );
    press(cx, &t, "escape");
    assert_eq!(focused(cx, &t).as_deref(), Some("+ Bible"));
    press(cx, &t, "enter");
    press(cx, &t, "enter");
    settle_all(cx, &t);
    assert!(compared(cx), "HEB was added again");
    // Every Bible shown: + Bible's menu says so, the keyboard stays on + Bible, and Esc
    // closes the menu.
    tab_to(cx, &t, "+ Bible");
    press(cx, &t, "enter");
    assert_shows(cx, &t, comparison::EVERY_BIBLE_SHOWN);
    assert_eq!(focused(cx, &t).as_deref(), Some("+ Bible"));
    press(cx, &t, "escape");
    assert!(!shows(cx, &t, comparison::EVERY_BIBLE_SHOWN));
    assert_eq!(focused(cx, &t).as_deref(), Some("+ Bible"));
    // The Differences switch.
    tab_to(cx, &t, "Differences");
    press(cx, &t, "space");
    let differences = cx.update(|cx| {
        let s = t.shell.read(cx).session();
        s.workspace.tab(cmp).unwrap().comparison.differences
    });
    assert!(!differences, "Space turned Differences off");
    // The blocks: Page Down, ↓, End and Home scroll them, and TB follows.
    tab_to(cx, &t, "Text Comparison");
    press_key(cx, &t, "pagedown");
    let after_page = with_pane(cx, &t, cmp, |p| p.view().current_location()).unwrap();
    assert!(after_page > ge(31, 1), "{after_page:?}");
    press_key(cx, &t, "end");
    assert_eq!(
        with_pane(cx, &t, cmp, |p| p.view().current_location()),
        Some(ge(31, 55))
    );
    assert_eq!(location(cx, &t, tb), Some(ge(31, 55)));
    press_key(cx, &t, "home");
    assert_eq!(
        with_pane(cx, &t, cmp, |p| p.view().current_location()),
        Some(ge(31, 1))
    );
    press_key(cx, &t, "down");
    assert_eq!(
        location(cx, &t, cmp),
        with_pane(cx, &t, cmp, |p| p.view().current_location())
    );
    close(cx, t);
}

/// #393 on the floating windows (#388): a Text Comparison floated into a window of its own
/// draws its blocks there; its Find bar's field, made with that window, takes what is typed
/// there and finds in its rows; the wheel there moves its Link set in the main window; and the
/// job events are applied once a tick with both windows drawing.
#[gpui_kit::test]
fn a_floated_text_comparison_finds_and_scrolls_in_its_window(cx: &mut TestAppContext) {
    let (t, tb, cmp) = harness(cx, "floated");
    go(cx, &t, tb, "Gen 31:1");
    run_ok(cx, &t, "tab.float", json!({ "tab": cmp.0 }));
    let f = t.shell.read_with(cx, |s, _| {
        let w = s.floating_windows()[0];
        s.floating_window(w).expect("its window is open")
    });
    settle_all(cx, &t);
    let shown_in = |cx: &mut TestAppContext| -> Vec<String> {
        cx.update_window(f, |_, window, cx| {
            window.frame(cx);
            texts(window)
                .into_iter()
                .filter(|s| s.visible())
                .map(|s| s.text().to_string())
                .collect()
        })
        .unwrap()
    };
    let s = shown_in(cx);
    assert!(s.iter().any(|x| x == "Genesis 31:1"), "{s:?}");
    // Ctrl+F in the floating window, the text typed into its field there.
    let at = with_pane(cx, &t, cmp, |p| p.bounds().center());
    cx.update_window(f, |_, window, cx| {
        window.pointer_move(at, cx);
        window.pointer_down(at, cx);
        window.pointer_up(at, cx);
        window.press("ctrl-f", cx);
    })
    .unwrap();
    cx.run_until_parked();
    settle_all(cx, &t);
    assert!(
        with_pane(cx, &t, cmp, |p| p.find().is_some()),
        "Ctrl+F in the floating window opens the Find bar"
    );
    let field = cx
        .update_window(f, |_, window, _| {
            window
                .elements()
                .into_iter()
                .any(|e| e.label() == Some(obs_ui_gpui::find::FIND_HINT) && e.visible())
        })
        .unwrap();
    assert!(field, "its field is drawn in the floating window");
    cx.update_window(f, |_, window, cx| window.type_text("Laban", cx))
        .unwrap();
    cx.run_until_parked();
    settle_all(cx, &t);
    let found = with_pane(cx, &t, cmp, |p| {
        (
            p.find().map(|b| b.text.clone()),
            p.find().map(|b| b.matches().len()),
        )
    });
    assert_eq!(found.0.as_deref(), Some("Laban"));
    assert!(found.1.unwrap_or(0) > 10, "{found:?}");
    // Esc in its window closes the bar.
    cx.update_window(f, |_, window, cx| window.press("escape", cx))
        .unwrap();
    settle_all(cx, &t);
    assert!(with_pane(cx, &t, cmp, |p| p.find().is_none()));
    // The wheel in the floating window: TB follows in the main window.
    cx.update_window(f, |_, window, cx| {
        window.pointer_move(at, cx);
        window.dispatch_event(
            gpui_kit::ScrollEvent {
                position: at,
                delta: gpui_kit::ScrollDelta::Pixels(point(px(0.0), px(-2000.0))),
                modifiers: Modifiers::default(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: Default::default(),
            }
            .to_platform_input(),
            cx,
        );
    })
    .unwrap();
    cx.run_until_parked();
    settle_all(cx, &t);
    let moved = with_pane(cx, &t, cmp, |p| p.view().current_location()).unwrap();
    assert!(moved > ge(31, 1), "{moved:?}");
    assert_eq!(location(cx, &t, tb), Some(moved));
    for tick in 0..5 {
        let before = obs_ui_gpui::job_polls();
        cx.executor().advance_clock(Duration::from_millis(16));
        frame(cx, &t);
        let _ = cx.update_window(f, |_, window, cx| window.frame(cx));
        cx.run_until_parked();
        assert!(
            obs_ui_gpui::job_polls() - before == 1,
            "tick {tick} applied the job events more than once"
        );
    }
    let _ = cx.update_window(f, |_, window, _| window.remove_window());
    close(cx, t);
}

/// The chips' text is in the chrome fonts (no missing-glyph boxes): the bundled Interface font
/// has "—" and "+ Bible"; their stars and Close buttons are icons.
#[test]
fn chip_symbols_are_in_the_chrome_fonts() {
    let interface = epaint_default_fonts::UBUNTU_LIGHT.to_vec();
    let id = obs_fonts::load_user_face(std::sync::Arc::new(interface), 0).unwrap();
    let face = obs_fonts::face(id).unwrap();
    let missing: Vec<char> = "—+ Bible"
        .chars()
        .filter(|c| !c.is_whitespace() && !face.covers(*c))
        .collect();
    obs_fonts::unload_user_face(id);
    assert!(missing.is_empty(), "{missing:?}");
}

/// New (#137: egui's `zoom_factor` draws the whole window's points larger, the comparison's
/// Resource text with them; `text_size_tests::interface_size_scales_the_chrome_survives_a_restart_and_text_keys_never_change_it`
/// checks the zoom): at Larger, each row's text is laid out at the Text size times the zoom,
/// and the rows start past the margin and the Bible label column at the zoom times their
/// default width.
#[gpui_kit::test]
fn the_interface_size_scales_the_comparison_rows(cx: &mut TestAppContext) {
    let zoom = obs_engine::InterfaceSize::Larger.zoom();
    let (t, tb, cmp) = harness(cx, "interface-size");
    go(cx, &t, tb, "Gen 31:1");
    let measure = |cx: &mut TestAppContext| {
        let size = with_pane(cx, &t, cmp, |p| p.view().row_settings(0).size);
        let first = paragraphs(cx, &t)
            .into_iter()
            .find(|(name, _, _)| name.starts_with("TB — "))
            .expect("TB's row")
            .2;
        let pane = obs_ui_gpui::comparison::observed::comparisons()
            .into_iter()
            .find(|c| c.pane.contains(&first.origin))
            .expect("the comparison's pane")
            .pane;
        (size, f32::from(first.left() - pane.left()))
    };
    let (size, left) = measure(cx);
    let text = cx.update(|cx| t.shell.read(cx).session().text.size);
    assert_eq!(size, text);
    run_ok(cx, &t, "view.interface_size", json!({ "value": "larger" }));
    settle_all(cx, &t);
    let (size_l, left_l) = measure(cx);
    support::near_scaled(size_l, text * zoom, "the rows' Text size");
    support::near_scaled(left_l, left * zoom, "the margin and the label column");
    // Back at the default, as before.
    run_ok(cx, &t, "view.interface_size", json!({ "value": "default" }));
    settle_all(cx, &t);
    assert_eq!(measure(cx), (size, left));
    close(cx, t);
}
