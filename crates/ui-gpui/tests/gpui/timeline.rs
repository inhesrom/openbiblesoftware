//! The Timeline (#185, #392) on GPUI's TestPlatform: the egui `timeline_tests.rs` tests under
//! the same names (1 Kings 6 emphasises the temple, and clicks open Factbooks and Passages; the
//! Eras show where their Passages are; the whole Timeline with no Passage, and the empty state;
//! Fit; the wheel zooms the same at every Scroll speed; crowded entries counted in "+N" chips,
//! and a chip's menu), the Timeline tests of the egui `narrow_panels_tests.rs` and
//! `a11y_audit_tests.rs` (`keyboard_only_timeline`), and the GPUI checks: no frame asked for once
//! idle (zoomed and panned too), the Timeline in a floating window (#388).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::support;

use gpui_kit::{
    AppContext as _, Bounds, Modifiers, Pixels, ScrollDelta, TestAppContext, point, px,
};
use obs_engine::testing::{bibles, theographic, tipnr_timeline};
use obs_engine::{Guide, JobMode, TabId, TabKind, Tool};
use obs_model::{EventKind, Key};
use obs_scripture::{Book, Passage, Verse};
use serde_json::json;
use support::Driver as _;
use support::people::*;

/// The temple's construction, the Event 1 Kings 6 tells most of.
const TEMPLE: &str = "Construction of Solomon's Temple";

/// TIPNR, Theographic's events matched to it and a little KJV with 1 Kings 5:1 and 6:1, with
/// `more`, in a fresh library, the default layout (the egui `harness_with`).
fn harness_with(cx: &mut TestAppContext, name: &str, more: Vec<obs_model::Resource>) -> Open {
    let tipnr = tipnr_timeline();
    let events = theographic(Some(&tipnr));
    let kjv = bibles::bible(
        "kjv",
        "KJV",
        &[
            (
                Verse::new(Book::FirstKings, 5, 1),
                "And Hiram king of Tyre sent his servants unto Solomon.",
            ),
            (
                Verse::new(Book::FirstKings, 6, 1),
                "And it came to pass in the four hundred and eightieth year after the children \
                 of Israel were come out of the land of Egypt, that he began to build the house \
                 of the LORD.",
            ),
        ],
        None,
        &[],
    );
    let mut resources = vec![kjv, tipnr, events];
    resources.extend(more);
    setup_with(cx, &format!("timeline-{name}"), &resources, JobMode::Inline)
}

fn harness(cx: &mut TestAppContext, name: &str) -> Open {
    harness_with(cx, name, Vec::new())
}

fn open_timeline(cx: &mut TestAppContext, o: &Open, passage: &str) -> TabId {
    open_tab(
        cx,
        o,
        "tool.timeline",
        json!({ "passage": passage, "split": true }),
    )
}

fn timeline_view(
    cx: &mut TestAppContext,
    o: &Open,
    tab: TabId,
) -> obs_engine::timeline::TimelineView {
    o.shell.read_with(cx, |s, _| {
        (s.timeline_ui(tab).and_then(|t| t.view())).expect("the Timeline's view")
    })
}

/// The Timeline's axis: where it is (its accessible name starts "Timeline from").
fn axis(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Bounds<Pixels> {
    let mine = format!("\"tab-view\", {})", tab.0);
    cx.update_window(o.handle, |_, window, cx| {
        window.frame(cx);
        window
            .elements()
            .into_iter()
            .find(|e| {
                e.label().is_some_and(|l| l.starts_with("Timeline from"))
                    && format!("{:?}", e.path()).contains(&mine)
            })
            .map(|e| e.bounds())
            .expect("the Timeline's axis")
    })
    .unwrap()
}

/// The Bible of the default layout leaves its Link set, so a Timeline opens on no Passage.
fn unlink_bible(cx: &mut TestAppContext, o: &Open) {
    let bible = tab_of(cx, o, &TabKind::Resource("kjv".into())).unwrap();
    run(cx, o, "tab.link", json!({ "tab": bible.0, "set": "" }));
}

/// Ports `timeline_tests.rs::opening_1_kings_6_emphasises_the_temple_and_clicks_open_factbooks_and_passages`:
/// opening 1 Kings 6 centres the Timeline on the temple's construction and lists it first
/// among the chapter's events, beside the United Kingdom, David's life and Solomon's. A click
/// on David's Lifespan opens his Factbook; a click on the temple's construction moves the Link
/// set's Bible to its Passage.
#[gpui_kit::test]
fn opening_1_kings_6_emphasises_the_temple_and_clicks_open_factbooks_and_passages(
    cx: &mut TestAppContext,
) {
    let o = harness(cx, "temple");
    let timeline = open_timeline(cx, &o, "1 Kings 6");
    until(cx, &o, "the temple on the axis and in the list", |cx, o| {
        all_in(cx, o, timeline, TEMPLE).len() == 2
    });
    for text in ["1 Kings 6 · 2 events", "In 1 Kings 6", "1012–1005 BC"] {
        assert!(has_text(cx, &o, text), "{text}: {:?}", texts(cx, &o));
    }
    for shown in ["United Kingdom", "David", "Solomon", "Reign of Solomon"] {
        assert!(
            !all_in(cx, &o, timeline, shown).is_empty(),
            "{shown} is not on the axis: {:?}",
            texts(cx, &o)
        );
    }
    // Lifespans are above Events; the temple's label is on the axis, above the list.
    let david = all_in(cx, &o, timeline, "David")[0];
    let on_axis = all_in(cx, &o, timeline, TEMPLE)[0];
    assert!(david.top() < on_axis.top());
    // David's Lifespan: his Factbook.
    click_at(cx, &o, david.center(), Modifiers::default());
    let factbook = focused(cx, &o).unwrap();
    assert_eq!(
        kind_of(cx, &o, factbook),
        Some(TabKind::Guide(Guide::Factbook))
    );
    assert_eq!(
        key_of(cx, &o, factbook),
        Some(Key::Headword("David@Rut.4.17-Rev".into()))
    );
    // The temple's construction: its Passage, in the Bible.
    o.shell.update(cx, |s, cx| {
        s.session_mut().workspace.focus(timeline);
        cx.notify();
    });
    until(cx, &o, "the Timeline again", |cx, o| {
        !all_in(cx, o, timeline, TEMPLE).is_empty()
    });
    let on_axis = all_in(cx, &o, timeline, TEMPLE)[0];
    click_at(cx, &o, on_axis.center(), Modifiers::default());
    // The Timeline shares Link set A with the Bible, so the Link set moves there.
    let bible = tab_of(cx, &o, &TabKind::Resource("kjv".into())).unwrap();
    until(cx, &o, "the Bible at 1 Kings 5:1", |cx, o| {
        verse_of(cx, o, bible) == Some(Verse::new(Book::FirstKings, 5, 1))
    });
    close(cx, o);
}

/// Ports `timeline_tests.rs::the_patriarchs_kingdom_and_exile_eras_show_with_davids_life`: the
/// patriarchs, the kingdom and the Exile each show as an Era where their Passages are, with
/// David's life inside the United Kingdom.
#[gpui_kit::test]
fn the_patriarchs_kingdom_and_exile_eras_show_with_davids_life(cx: &mut TestAppContext) {
    let o = harness(cx, "eras");
    let timeline = open_timeline(cx, &o, "Genesis 25:7");
    until(cx, &o, "the Patriarchs", |cx, o| {
        find_in(cx, o, timeline, "Patriarchs").is_some()
            && find_in(cx, o, timeline, "Abraham").is_some()
    });
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": timeline.0, "text": "1 Kings 6" }),
    );
    until(cx, &o, "the United Kingdom", |cx, o| {
        find_in(cx, o, timeline, "United Kingdom").is_some()
    });
    // David's life lies inside the Era: his bar is under its band.
    let kingdom = all_in(cx, &o, timeline, "United Kingdom")[0];
    let david = all_in(cx, &o, timeline, "David")[0];
    assert!(david.top() > kingdom.bottom());
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": timeline.0, "text": "2 Kings 24:18" }),
    );
    until(cx, &o, "the Exile", |cx, o| {
        find_in(cx, o, timeline, "Exile").is_some()
            && find_in(cx, o, timeline, "Divided Kingdom").is_some()
    });
    // The Divided Kingdom ends where the Exile begins: the Exile's name is to its right.
    let divided = all_in(cx, &o, timeline, "Divided Kingdom")[0];
    let exile = all_in(cx, &o, timeline, "Exile")[0];
    assert!(divided.right() < exile.left());
    close(cx, o);
}

/// Ports `timeline_tests.rs::the_whole_timeline_opens_without_a_passage_and_says_when_it_has_no_events`:
/// without a Passage the Timeline shows everything, emphasising nothing; without an index that
/// has events it says what would fill it.
#[gpui_kit::test]
fn the_whole_timeline_opens_without_a_passage_and_says_when_it_has_no_events(
    cx: &mut TestAppContext,
) {
    let o = harness(cx, "whole");
    unlink_bible(cx, &o);
    let tab = open_tab(cx, &o, "tool.timeline", json!({ "split": true }));
    until(cx, &o, "the whole Timeline", |cx, o| {
        texts(cx, o)
            .iter()
            .any(|t| t.starts_with("Enter a Bible reference"))
            && find_in(cx, o, tab, "3000 BC").is_some()
    });
    o.shell.update(cx, |s, cx| {
        only_in(s.session_mut(), &o.lab, "none", &[tipnr_timeline()]);
        cx.notify();
    });
    until(cx, &o, "the empty state", |cx, o| {
        texts(cx, o)
            .iter()
            .any(|t| t.starts_with("None in your library."))
    });
    close(cx, o);
}

/// Ports `timeline_tests.rs::fit_shows_the_whole_timeline_across_the_whole_axis`: Fit shows the
/// whole Timeline across the whole axis, as the Timeline opens without a Passage: its first
/// and last years 24 points in from the axis's ends, not squeezed into what the controls left
/// of their row.
#[gpui_kit::test]
fn fit_shows_the_whole_timeline_across_the_whole_axis(cx: &mut TestAppContext) {
    let o = harness(cx, "fit");
    unlink_bible(cx, &o);
    let tab = open_tab(cx, &o, "tool.timeline", json!({ "split": true }));
    until(cx, &o, "the whole Timeline", |cx, o| {
        find_in(cx, o, tab, "3000 BC").is_some() && control_in(cx, o, tab, "Fit").is_some()
    });
    let width = axis(cx, &o, tab).size.width.as_f32();
    let laid_out = o
        .shell
        .read_with(cx, |s, _| s.timeline_ui(tab).unwrap().axis_width());
    assert!(
        (width - laid_out).abs() < 0.5,
        "{width} drawn, {laid_out} laid out"
    );
    let bounds = o
        .shell
        .read_with(cx, |s, _| s.timeline_ui(tab).unwrap().bounds().unwrap());
    let w = f64::from(width);
    let ends = |v: obs_engine::timeline::TimelineView| (v.x(bounds.0, w), v.x(bounds.1, w));
    let opened = timeline_view(cx, &o, tab);
    let (first, last) = ends(opened);
    assert!(
        (first - 24.0).abs() < 1.0 && (w - 24.0 - last).abs() < 1.0,
        "the Timeline opened on {first}..{last} of an axis {w} wide"
    );
    // Zoom in, then Fit: the same view as on opening.
    let plus = control_in(cx, &o, tab, "Zoom in").unwrap();
    click_at(cx, &o, plus.center(), Modifiers::default());
    assert!(
        timeline_view(cx, &o, tab).scale > opened.scale * 1.5,
        "+ did not zoom in"
    );
    let fit = control_in(cx, &o, tab, "Fit").unwrap();
    click_at(cx, &o, fit.center(), Modifiers::default());
    let fitted = timeline_view(cx, &o, tab);
    let (first, last) = ends(fitted);
    assert!(
        (fitted.scale - opened.scale).abs() < opened.scale * 1e-6,
        "Fit showed {fitted:?}, not the whole Timeline as it opened: {opened:?}"
    );
    assert!(
        (first - 24.0).abs() < 1.0 && (w - 24.0 - last).abs() < 1.0,
        "Fit put the Timeline on {first}..{last} of an axis {w} wide"
    );
    close(cx, o);
}

/// Ports `timeline_tests.rs::the_wheel_zooms_the_timeline_the_same_at_every_scroll_speed`
/// (#293), by lines and by points.
#[gpui_kit::test]
fn the_wheel_zooms_the_timeline_the_same_at_every_scroll_speed(cx: &mut TestAppContext) {
    let o = harness(cx, "scroll-speed");
    let tab = open_timeline(cx, &o, "1 Kings 6");
    until(cx, &o, "the temple on the axis", |cx, o| {
        find_in(cx, o, tab, TEMPLE).is_some()
    });
    let over = all_in(cx, &o, tab, TEMPLE)[0].center();
    let mut zooms = Vec::new();
    for speed in [1.0, 0.5, 2.0] {
        run(cx, &o, "view.scroll_speed", json!({ "value": speed }));
        for (unit, delta) in [
            ("lines", ScrollDelta::Lines(point(0.0, 1.0))),
            ("points", ScrollDelta::Pixels(point(px(0.0), px(40.0)))),
        ] {
            let before = timeline_view(cx, &o, tab).scale;
            wheel(cx, &o, over, delta);
            zooms.push((speed, unit, timeline_view(cx, &o, tab).scale / before));
        }
    }
    for (speed, unit, zoom) in &zooms {
        assert!(*zoom > 1.05, "{speed}× {unit}: the wheel zooms in ({zoom})");
        let at_one = zooms.iter().find(|z| z.0 == 1.0 && z.1 == *unit).unwrap().2;
        assert!(
            (zoom - at_one).abs() < 1e-3,
            "{speed}× {unit}: {zoom}, at 1×: {at_one}"
        );
    }
    close(cx, o);
}

/// How many entries a "+N" chip named `label` counts: "12 more Events" is 12.
fn chip_count(label: &str) -> Option<usize> {
    let (n, kind) = label.split_once(" more ")?;
    ["Event", "Events", "Lifespan", "Lifespans"]
        .contains(&kind)
        .then(|| n.parse().ok())
        .flatten()
}

/// An entry's or a "+N" chip's button on Tab `tab`'s axis: its accessible name and where it
/// is.
fn axis_buttons(cx: &mut TestAppContext, o: &Open, tab: TabId) -> Vec<(String, Bounds<Pixels>)> {
    let mine = format!("\"tab-view\", {})", tab.0);
    controls(cx, o)
        .into_iter()
        .filter(|(_, _, path)| path.contains(&mine))
        .filter(|(l, _, _)| {
            l.starts_with("Event: ") || l.starts_with("Lifespan: ") || chip_count(l).is_some()
        })
        .map(|(l, b, _)| (l, b))
        .collect()
}

/// How many Lifespans and Events the Timeline in `tab` has in view: its entries that reach into
/// the axis (by 4 points, as the axis lays them out).
fn in_view(cx: &mut TestAppContext, o: &Open, tab: TabId) -> usize {
    let view = timeline_view(cx, o, tab);
    let width = f64::from(axis(cx, o, tab).size.width.as_f32());
    let timeline = o
        .shell
        .read_with(cx, |s, _| s.tool_queries().timeline_read())
        .expect("the Timeline read");
    (timeline.entries.iter())
        .filter(|e| e.kind != EventKind::Era)
        .filter(|e| view.x(e.to, width) >= -4.0 && view.x(e.from, width) <= width + 4.0)
        .count()
}

/// Shrunk by half a point on every side.
fn shrunk(b: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds {
        origin: point(b.origin.x + px(0.5), b.origin.y + px(0.5)),
        size: gpui_kit::size(b.size.width - px(1.0), b.size.height - px(1.0)),
    }
}

/// Ports `timeline_tests.rs::crowded_entries_are_counted_in_chips_not_piled_up` (GUIDES-10,
/// #304): where Lifespans and Events crowd the axis, every bar and marker drawn has its button,
/// none covers another's, and those with no room are counted in "+N" chips: the whole
/// Timeline, 1 Kings 6 in the middle of the window, and in the narrow right Panel.
#[gpui_kit::test]
fn crowded_entries_are_counted_in_chips_not_piled_up(cx: &mut TestAppContext) {
    let cases: [(&str, Option<&str>, bool); 3] = [
        ("whole", None, false),
        ("1-kings-6", Some("1 Kings 6"), false),
        ("1-kings-6-narrow", Some("1 Kings 6"), true),
    ];
    for (name, passage, narrow) in cases {
        let o = harness_with(
            cx,
            &format!("crowded-{name}"),
            vec![support::crowded_events()],
        );
        let mut params = json!({ "split": true });
        match passage {
            Some(p) => params["passage"] = json!(p),
            None => unlink_bible(cx, &o),
        }
        if narrow {
            let library = tab_of(cx, &o, &TabKind::Library).unwrap();
            let right = o.shell.read_with(cx, |s, _| {
                s.session().workspace.panel_of(library).unwrap().0
            });
            params = json!({ "passage": passage, "panel": right });
        }
        let tab = open_tab(cx, &o, "tool.timeline", params);
        until(cx, &o, "the crowded axis", |cx, o| {
            axis_buttons(cx, o, tab)
                .iter()
                .any(|(l, _)| chip_count(l).is_some())
        });
        frames(cx, &o, 2);
        let buttons = axis_buttons(cx, &o, tab);
        for (i, (a, ra)) in buttons.iter().enumerate() {
            for (b, rb) in &buttons[i + 1..] {
                assert!(
                    !shrunk(*ra).intersects(&shrunk(*rb)),
                    "{name}: {a} {ra:?} and {b} {rb:?} overlap"
                );
            }
        }
        let drawn = buttons
            .iter()
            .filter(|(l, _)| chip_count(l).is_none())
            .count();
        let counted: usize = buttons.iter().filter_map(|(l, _)| chip_count(l)).sum();
        assert_eq!(
            drawn + counted,
            in_view(cx, &o, tab),
            "{name}: {drawn} drawn and {counted} in chips: {buttons:?}"
        );
        assert!(
            buttons.iter().any(|(l, _)| l.ends_with(" more Lifespans")),
            "{name}: the Lifespans that fit in no row are counted: {buttons:?}"
        );
        close(cx, o);
    }
}

/// Ports `timeline_tests.rs::a_chips_menu_lists_its_events_and_opens_one`: a "+N" chip's menu
/// lists the Events it counts; one chosen opens its Passage, as a click on the Event would.
#[gpui_kit::test]
fn a_chips_menu_lists_its_events_and_opens_one(cx: &mut TestAppContext) {
    let o = harness_with(cx, "crowded-menu", vec![support::crowded_events()]);
    let tab = open_timeline(cx, &o, "1 Kings 6");
    until(cx, &o, "a chip of Events", |cx, o| {
        axis_buttons(cx, o, tab)
            .iter()
            .any(|(l, _)| l.ends_with(" more Events"))
    });
    let (label, chip) = axis_buttons(cx, &o, tab)
        .into_iter()
        .find(|(l, _)| l.ends_with(" more Events"))
        .unwrap();
    let n = chip_count(&label).unwrap();
    click_at(cx, &o, chip.center(), Modifiers::default());
    // Each item is "title · dates" (a chip may count a Theographic Event among the crowded
    // ones, #301).
    let items: Vec<String> = cx
        .update_window(o.handle, |_, window, cx| {
            window.frame(cx);
            window
                .elements()
                .into_iter()
                .filter(|e| e.role() == Some(gpui_kit::Role::MenuItem))
                .filter_map(|e| e.label().map(str::to_string))
                .filter(|t| t.contains(" · ") && t.ends_with(" BC"))
                .collect()
        })
        .unwrap();
    assert_eq!(
        items.len(),
        n,
        "the menu lists the chip's {n} Events: {items:?}"
    );
    let first = (items.iter())
        .find(|t| t.starts_with("Crowded event "))
        .expect("a crowded Event in the menu")
        .clone();
    let (title, _) = first.split_once(" · ").expect("title · dates");
    let number: i32 = title.trim_start_matches("Crowded event ").parse().unwrap();
    let verse = u16::try_from((number - 1) % 34 + 1).unwrap();
    click_label(cx, &o, &first);
    // The Timeline's Link set moves to it (the little KJV has no 1 Kings 4 to show).
    let at = Passage::verse(Verse::new(Book::FirstKings, 4, verse));
    until(cx, &o, "the Link set at the Event's Verse", |cx, o| {
        o.shell.read_with(cx, |s, _| {
            s.session()
                .workspace
                .tab(tab)
                .and_then(|t| t.shown_passage())
        }) == Some(at)
    });
    close(cx, o);
}

/// The Timeline at Genesis 12 where it opens by default, a side Panel (the egui narrow Panels'
/// `timeline`).
fn side_timeline(cx: &mut TestAppContext, o: &Open) -> TabId {
    let tab = open_tab(cx, o, "tool.timeline", json!({ "passage": "Gen 12" }));
    until(cx, o, "the summary", |cx, o| {
        texts(cx, o).iter().any(|t| t.starts_with("Genesis 12 · "))
    });
    frames(cx, o, 4);
    tab
}

/// Ports `narrow_panels_tests.rs::a_timeline_in_a_side_panel_shows_its_whole_summary`
/// (SETUP-5): the Timeline's summary goes under its controls rather than being cut short, and
/// no text in the Tab is cut with "…" (egui's `elided`: the axis's labels too).
#[gpui_kit::test]
fn a_timeline_in_a_side_panel_shows_its_whole_summary(cx: &mut TestAppContext) {
    let o = harness(cx, "side");
    let tab = side_timeline(cx, &o);
    // Nothing drawn past the Panel's edge (the axis's: it fills the Panel).
    let edge = axis(cx, &o, tab).right();
    let spilled = spills(cx, &o, tab, edge);
    assert!(
        spilled.is_empty(),
        "drawn past the Panel's edge: {spilled:#?}"
    );
    let cut: Vec<String> = shown(cx, &o)
        .into_iter()
        .filter(|s| s.in_tab(tab) && s.text.ends_with('…'))
        .map(|s| s.text)
        .collect();
    assert!(cut.is_empty(), "cut with …: {cut:?}");
    let summary = shown(cx, &o)
        .into_iter()
        .find(|s| s.text.starts_with("Genesis 12 · ") && s.in_tab(tab))
        .unwrap();
    let fit = control_in(cx, &o, tab, "Fit").unwrap();
    assert!(
        summary.bounds.top() > fit.bottom(),
        "{:?} under {fit:?}",
        summary.bounds
    );
    close(cx, o);
}

/// egui's `toolbar_summary`: a summary too long even for a row of its own is cut short with
/// "…" (the whole text its tooltip, and its name for a screen reader), not wrapped: the
/// Timeline with no Passage in a side Panel.
#[gpui_kit::test]
fn a_summary_too_long_for_its_row_is_cut_short(cx: &mut TestAppContext) {
    const WHOLE: &str = "Enter a Bible reference or join a Link set to bring its events out";
    let o = harness(cx, "summary-cut");
    unlink_bible(cx, &o);
    let tab = open_tab(cx, &o, "tool.timeline", json!({}));
    until(cx, &o, "the summary", |cx, o| {
        shown(cx, o)
            .iter()
            .any(|s| s.text.starts_with("Enter a Bible") && s.in_tab(tab))
    });
    frames(cx, &o, 4);
    let edge = axis(cx, &o, tab).right();
    let summary = shown(cx, &o)
        .into_iter()
        .find(|s| s.text.starts_with("Enter a Bible") && s.in_tab(tab))
        .unwrap();
    assert!(
        summary.text.ends_with('…') && WHOLE.starts_with(summary.text.trim_end_matches('…')),
        "not cut short: {summary:?}"
    );
    assert!(
        summary.bounds.right() <= edge + px(0.5),
        "{summary:?} past {edge:?}"
    );
    assert!(
        has_label(cx, &o, WHOLE),
        "the summary's name is not its whole text"
    );
    close(cx, o);
}

/// Ports `narrow_panels_tests.rs::a_timeline_in_a_wide_panel_keeps_its_summary_beside_the_controls`:
/// the summary stays beside the controls when the Panel has room for it.
#[gpui_kit::test]
fn a_timeline_in_a_wide_panel_keeps_its_summary_beside_the_controls(cx: &mut TestAppContext) {
    let tipnr = tipnr_timeline();
    let (mut session, lab) = support::session_with("timeline-wide", JobMode::Inline);
    only(
        &mut session,
        &lab,
        &[
            obs_store::sample_resource(),
            tipnr.clone(),
            theographic(Some(&tipnr)),
        ],
    );
    let o = open_session_sized(cx, session, lab, obs_ui_gpui::tokens::WINDOW_WIDTH * 2.0);
    run(cx, &o, "layout.reset", json!({}));
    let tab = side_timeline(cx, &o);
    let summary = shown(cx, &o)
        .into_iter()
        .find(|s| s.text.starts_with("Genesis 12 · ") && s.in_tab(tab))
        .unwrap();
    let fit = control_in(cx, &o, tab, "Fit").unwrap();
    assert!(
        (summary.bounds.center().y - fit.center().y).abs() < fit.size.height,
        "{:?} beside {fit:?}",
        summary.bounds
    );
    close(cx, o);
}

/// The audit's window (the egui `keyboard_harness`): the fixtures' Starter subset, Nave's and
/// Theographic's events matched to the TIPNR, the default layout.
fn keyboard_window(cx: &mut TestAppContext, name: &str) -> Open {
    let (mut session, lab) = support::session(name);
    let tipnr = obs_engine::testing::tipnr();
    for r in [
        obs_engine::testing::topical_index("nave"),
        theographic(Some(&tipnr)),
    ] {
        support::add_resource(&mut session, &lab, &r);
    }
    let o = open_session(cx, session, lab);
    run(cx, &o, "layout.reset", json!({}));
    o
}

/// Ports `a11y_audit_tests.rs::keyboard_only_timeline` (#185): Tab reaches every entry on the
/// axis. Enter on Fit shows the whole Timeline, on an Era fits the view to it (the keyboard
/// stays on it), on an Event moves the Link set's Bible to its Passage, on a Lifespan opens the
/// person's Factbook, which Ctrl+W then closes.
#[gpui_kit::test]
fn keyboard_only_timeline(cx: &mut TestAppContext) {
    let o = keyboard_window(cx, "kb-timeline");
    let kjv = (o.shell.read_with(cx, |s, _| {
        (s.session().workspace.tabs())
            .find(|t| matches!(&t.kind, TabKind::Resource(_)))
            .map(|t| t.id)
    }))
    .unwrap();
    command(cx, &o, "timeline");
    assert_eq!(focused_kind(cx, &o), Some(TabKind::Tool(Tool::Timeline)));
    settle(cx, &o);
    assert_eq!(verse_of(cx, &o, kjv), Some(Verse::new(Book::Genesis, 1, 1)));
    let timeline = focused(cx, &o).unwrap();
    // The Bible is at Genesis 1:1, so the axis shows the Creation; Fit shows it all.
    tab_to(cx, &o, "Fit");
    press(cx, &o, "enter");
    settle(cx, &o);
    let patriarchs = "Era: Patriarchs, 1996–1635 BC";
    tab_to(cx, &o, patriarchs);
    press(cx, &o, "enter");
    settle(cx, &o);
    let (name, band) = focused_label(cx, &o).unwrap();
    assert_eq!(name, patriarchs, "Enter moved the keyboard off the Era");
    let width = axis(cx, &o, timeline).size.width;
    assert!(
        band.size.width >= width - px(60.0),
        "the view did not fit the Era: {band:?} on an axis {width:?} wide"
    );
    tab_to(cx, &o, "Event: Birth of Abraham, 1996 BC");
    press(cx, &o, "enter");
    settle(cx, &o);
    // The Link set moved there: the Timeline with it, and the Bible to the nearest Verse it
    // has (the test KJV ends at Genesis 1:3).
    assert_eq!(
        verse_of(cx, &o, timeline),
        Some(Verse::new(Book::Genesis, 11, 26)),
        "the Event's Passage did not open"
    );
    assert_eq!(
        verse_of(cx, &o, kjv),
        Some(Verse::new(Book::Genesis, 1, 3)),
        "the Bible did not follow from Genesis 1:1"
    );
    tab_to(cx, &o, "Lifespan: Abraham, 1996–1821 BC");
    press(cx, &o, "enter");
    settle(cx, &o);
    assert_eq!(focused_kind(cx, &o), Some(TabKind::Guide(Guide::Factbook)));
    let factbook = focused(cx, &o).unwrap();
    assert_eq!(
        key_of(cx, &o, factbook),
        Some(Key::Headword("Abraham@Gen.11.26-1Pe".into()))
    );
    close_tab(cx, &o, &TabKind::Guide(Guide::Factbook));
    close(cx, o);
}

/// No frame loop: once it is read the Timeline asks for no frame, and none after the wheel
/// zooms it, a drag pans it or Earlier is pressed.
#[gpui_kit::test]
fn the_timeline_asks_for_no_frames_once_idle_after_zoom_and_pan(cx: &mut TestAppContext) {
    let o = harness(cx, "idle");
    let tab = open_timeline(cx, &o, "1 Kings 6");
    until(cx, &o, "the temple on the axis", |cx, o| {
        find_in(cx, o, tab, TEMPLE).is_some()
    });
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "the Timeline kept asking for frames"
    );
    let reads = |cx: &mut TestAppContext| o.shell.read_with(cx, |s, _| s.tool_queries().reads());
    let read = reads(cx);
    let axis_at = axis(cx, &o, tab);
    // Below the rows, on the axis itself.
    let empty = point(axis_at.center().x, axis_at.bottom() - px(20.0));
    let scale = timeline_view(cx, &o, tab).scale;
    wheel(
        cx,
        &o,
        empty,
        ScrollDelta::Pixels(point(px(0.0), px(120.0))),
    );
    assert!(
        timeline_view(cx, &o, tab).scale > scale,
        "the wheel did not zoom"
    );
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "zoomed, the Timeline kept asking for frames"
    );
    let center = timeline_view(cx, &o, tab).center;
    drag(cx, &o, empty, point(empty.x + px(80.0), empty.y));
    assert!(
        timeline_view(cx, &o, tab).center < center,
        "the drag did not show earlier years"
    );
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "panned, the Timeline kept asking for frames"
    );
    click_label(cx, &o, "Earlier");
    assert!(
        scheduled_frames(cx, &o).is_some(),
        "after Earlier, it kept asking for frames"
    );
    assert_eq!(reads(cx), read, "moving the view read the Timeline again");
    close(cx, o);
}

/// #392 on the floating windows (#388): the Timeline floated into a window of its own draws its
/// axis there, and an entry pressed there opens its Factbook.
#[gpui_kit::test]
fn a_floated_timeline_draws_its_axis_and_opens_a_factbook_in_its_window(cx: &mut TestAppContext) {
    let o = harness(cx, "floated");
    let tab = open_timeline(cx, &o, "1 Kings 6");
    until(cx, &o, "the temple on the axis", |cx, o| {
        find_in(cx, o, tab, TEMPLE).is_some()
    });
    run(cx, &o, "tab.float", json!({ "tab": tab.0 }));
    let f = o.shell.read_with(cx, |s, _| {
        let w = s.floating_windows()[0];
        s.floating_window(w).expect("its window is open")
    });
    let mut david = None;
    for _ in 0..100 {
        frames(cx, &o, 1);
        david = cx
            .update_window(f, |_, window, cx| {
                window.refresh();
                window.frame(cx);
                window
                    .elements()
                    .into_iter()
                    .find(|e| e.label().is_some_and(|l| l.starts_with("Lifespan: David")))
                    .map(|e| e.bounds().center())
            })
            .unwrap();
        if david.is_some() {
            break;
        }
    }
    let david = david.expect("David's Lifespan in the floating window");
    cx.update_window(f, |_, window, cx| {
        window.pointer_move(david, cx);
        window.pointer_down(david, cx);
        window.pointer_up(david, cx);
    })
    .unwrap();
    frames(cx, &o, 3);
    let factbook = tab_of(cx, &o, &TabKind::Guide(Guide::Factbook)).expect("his Factbook");
    assert_eq!(
        key_of(cx, &o, factbook),
        Some(Key::Headword("David@Rut.4.17-Rev".into()))
    );
    let _ = cx.update_window(f, |_, window, _| window.remove_window());
    close(cx, o);
}

/// A chip's menu from the keyboard: Enter on the chip opens it with the keyboard on its first
/// item, Down moves to the next, Esc closes it and gives the keyboard back to the chip.
#[gpui_kit::test]
fn a_chips_menu_takes_the_keyboard_and_esc_gives_it_back(cx: &mut TestAppContext) {
    let o = harness_with(cx, "crowded-keys", vec![support::crowded_events()]);
    let tab = open_timeline(cx, &o, "1 Kings 6");
    until(cx, &o, "a chip of Events", |cx, o| {
        axis_buttons(cx, o, tab)
            .iter()
            .any(|(l, _)| l.ends_with(" more Events"))
    });
    let (chip, _) = axis_buttons(cx, &o, tab)
        .into_iter()
        .find(|(l, _)| l.ends_with(" more Events"))
        .unwrap();
    tab_to(cx, &o, &chip);
    press(cx, &o, "enter");
    let first = focused_label(cx, &o).map(|(l, _)| l).unwrap_or_default();
    assert!(
        first.contains(" · ") && first.ends_with(" BC"),
        "the menu's first item has no keyboard: {first:?}"
    );
    press(cx, &o, "down");
    let second = focused_label(cx, &o).map(|(l, _)| l).unwrap_or_default();
    assert!(
        second.contains(" · ") && second != first,
        "Down: {second:?}"
    );
    press(cx, &o, "escape");
    assert_eq!(
        focused_label(cx, &o).map(|(l, _)| l).as_deref(),
        Some(chip.as_str()),
        "Esc did not give the keyboard back to the chip"
    );
    let open = o.shell.read_with(cx, |s, _| {
        s.timeline_ui(tab).is_some_and(|t| t.chip_menu_open())
    });
    assert!(!open, "Esc left the menu open");
    close(cx, o);
}

/// No click after a drag (the egui axis: a drag moves it, and `clicked()` is false once the
/// pointer went past `max_click_dist`): a drag that starts on the Patriarchs Era band or on
/// David's bar pans the view and opens nothing, neither the Era's fit nor his Factbook. The
/// drag keeps panning when it leaves the axis.
#[gpui_kit::test]
fn a_drag_from_an_era_or_a_bar_pans_and_clicks_nothing(cx: &mut TestAppContext) {
    let o = harness(cx, "drag-entry");
    let tab = open_timeline(cx, &o, "Genesis 25:7");
    until(cx, &o, "the Patriarchs", |cx, o| {
        find_in(cx, o, tab, "Patriarchs").is_some()
    });
    let era = all_in(cx, &o, tab, "Patriarchs")[0].center();
    let before = timeline_view(cx, &o, tab);
    drag(cx, &o, era, point(era.x + px(80.0), era.y));
    let after = timeline_view(cx, &o, tab);
    assert!(
        after.center < before.center,
        "the drag from the Era did not pan"
    );
    assert_eq!(
        after.scale, before.scale,
        "the drag fitted the view to the Era"
    );
    run(
        cx,
        &o,
        "tab.go",
        json!({ "tab": tab.0, "text": "1 Kings 6" }),
    );
    until(cx, &o, "David", |cx, o| {
        find_in(cx, o, tab, "David").is_some()
    });
    let david = all_in(cx, &o, tab, "David")[0].center();
    let before = timeline_view(cx, &o, tab);
    drag(cx, &o, david, point(david.x - px(60.0), david.y));
    let after = timeline_view(cx, &o, tab);
    assert!(
        after.center > before.center,
        "the drag from David's bar did not pan"
    );
    assert_eq!(
        tab_of(cx, &o, &TabKind::Guide(Guide::Factbook)),
        None,
        "the drag opened David's Factbook"
    );
    // Out of the axis, below it: the drag still pans, and opens nothing.
    let axis_at = axis(cx, &o, tab);
    let david = all_in(cx, &o, tab, "David")[0].center();
    let before = timeline_view(cx, &o, tab);
    drag(
        cx,
        &o,
        david,
        point(david.x + px(120.0), axis_at.bottom() + px(200.0)),
    );
    let after = timeline_view(cx, &o, tab);
    let moved = (after.center - before.center) * after.scale;
    assert!(
        moved < -100.0,
        "the drag stopped at the axis's edge: {moved} points"
    );
    assert_eq!(tab_of(cx, &o, &TabKind::Guide(Guide::Factbook)), None);
    close(cx, o);
}

/// No click after a drag from a "+N" chip either (egui's chip is a click target on the axis,
/// `clicked()` false once the pointer went past `max_click_dist`): a press on a chip that moves
/// 8 points and comes back to be released on it opens no menu; a click opens it.
#[gpui_kit::test]
fn a_drag_from_a_chip_opens_no_menu(cx: &mut TestAppContext) {
    let o = harness_with(cx, "crowded-drag", vec![support::crowded_events()]);
    let tab = open_timeline(cx, &o, "1 Kings 6");
    until(cx, &o, "a chip of Events", |cx, o| {
        axis_buttons(cx, o, tab)
            .iter()
            .any(|(l, _)| l.ends_with(" more Events"))
    });
    let (_, chip) = axis_buttons(cx, &o, tab)
        .into_iter()
        .find(|(l, _)| l.ends_with(" more Events"))
        .unwrap();
    let open = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.timeline_ui(tab).is_some_and(|t| t.chip_menu_open())
        })
    };
    let at = chip.center();
    let there_and_back: Vec<_> = [4.0, 8.0, 4.0, 0.0]
        .into_iter()
        .map(|dx| point(at.x + px(dx), at.y))
        .collect();
    drag_through(cx, &o, at, &there_and_back);
    assert!(!open(cx), "the drag from the chip opened its menu");
    click_at(cx, &o, at, Modifiers::default());
    assert!(open(cx), "a click on the chip did not open its menu");
    close(cx, o);
}

/// Tab out of a chip's open menu (past its last item) closes it; it stayed open over the axis.
#[gpui_kit::test]
fn tab_out_of_a_chips_menu_closes_it(cx: &mut TestAppContext) {
    let o = harness_with(cx, "crowded-tab-out", vec![support::crowded_events()]);
    let tab = open_timeline(cx, &o, "1 Kings 6");
    until(cx, &o, "a chip of Events", |cx, o| {
        axis_buttons(cx, o, tab)
            .iter()
            .any(|(l, _)| l.ends_with(" more Events"))
    });
    let (chip, _) = axis_buttons(cx, &o, tab)
        .into_iter()
        .find(|(l, _)| l.ends_with(" more Events"))
        .unwrap();
    let items: usize = chip.split(' ').next().unwrap().parse().unwrap();
    tab_to(cx, &o, &chip);
    press(cx, &o, "enter");
    let open = |cx: &mut TestAppContext| {
        o.shell.read_with(cx, |s, _| {
            s.timeline_ui(tab).is_some_and(|t| t.chip_menu_open())
        })
    };
    assert!(open(cx), "Enter did not open the chip's menu");
    // Tab goes through the items, as in every menu; past the last it leaves the menu.
    for _ in 1..items {
        press(cx, &o, "tab");
        assert!(open(cx), "Tab to the next item closed the menu");
    }
    press(cx, &o, "tab");
    let now = focused_label(cx, &o).map(|(l, _)| l).unwrap_or_default();
    assert!(
        !now.contains(" · "),
        "the keyboard is still on an item: {now:?}"
    );
    assert!(!open(cx), "Tab out of the menu left it open");
    close(cx, o);
}
